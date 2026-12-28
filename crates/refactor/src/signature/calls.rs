use std::ops::Range;
use std::path::{Path, PathBuf};

use knockon_engine::{Kind, Node};
use knockon_protocol::{Location, NewParameter};

use super::declaration::{Declaration, is_optional};
use super::list::{List, list_at};
use crate::draft::Draft;
use crate::error::{Result, refuse};
use crate::text::Text;

/// One call, with its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    file: PathBuf,
    pub range: Range<usize>,
    /// Nothing for `new User` without parentheses.
    list: Option<List>,
    after_name: usize,
    arguments: Vec<Argument>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Argument {
    range: Range<usize>,
    is_spread: bool,
    /// Leaving it out would also leave out something that it does.
    acts: bool,
}

/// The call that a name is the function of.
pub fn call_at(file: &Path, text: &Text, name: Node<'_>) -> Option<Call> {
    let mut callee = name;
    let call = loop {
        let parent = callee.parent()?;
        let is_first = parent
            .parts()
            .next()
            .is_some_and(|part| part.index() == callee.index());
        match parent.kind() {
            Kind::Call | Kind::New if is_first => break parent,
            // Of `users.find`, only `find` is called.
            Kind::Member if !is_first => callee = parent,
            Kind::Element if !is_first => callee = parent,
            Kind::NotNull | Kind::Brackets => callee = parent,
            _ => return None,
        }
    };
    let bytes =
        |range: Range<u32>| Some(text.byte(range.start as usize)?..text.byte(range.end as usize)?);
    let range = bytes(call.range())?;
    let after_name = bytes(callee.range())?.end;
    let list = list_at(text.content(), after_name).filter(|list| list.inside.end < range.end);
    let is_inside = |argument: &Range<usize>| {
        let list = list.as_ref();
        list.is_some_and(|list| list.inside.start <= argument.start)
    };
    let mut arguments = Vec::new();
    for node in call.listed() {
        let range = bytes(node.range())?;
        if is_inside(&range) {
            let kinds = [Kind::Call, Kind::New, Kind::Await];
            let acts = |node: Node<'_>| kinds.contains(&node.kind());
            arguments.push(Argument {
                range,
                is_spread: node.kind() == Kind::Spread,
                acts: node.kind() != Kind::Function && (acts(node) || node.within().any(acts)),
            });
        }
    }
    Some(Call {
        file: file.to_owned(),
        range,
        list,
        after_name,
        arguments,
    })
}

impl Call {
    pub fn rewrite(
        &self,
        draft: &mut Draft<'_>,
        main: &Declaration,
        new: &[NewParameter],
    ) -> Result<()> {
        let text = draft.text(&self.file)?;
        let (line, column) = text.place(self.range.start);
        let place = Location {
            file: self.file.clone(),
            line,
            column,
        };
        let count = main.parameters.len();
        let old: Vec<_> = new
            .iter()
            .map(|parameter| parameter.from.map(|from| from as usize))
            .collect();
        // A list such as `...rest` stays where it is, with everything behind it.
        let spread = self
            .arguments
            .iter()
            .position(|argument| argument.is_spread);
        let has_rest = main
            .parameters
            .last()
            .is_some_and(|last| last.text.trim_start().contains("..."));
        let fixed = match (spread, has_rest) {
            (Some(spread), true) => spread.min(count - 1),
            (Some(spread), false) => spread,
            (None, true) => count - 1,
            (None, false) => count,
        };
        let end: Vec<_> = (fixed.min(count)..count).map(Some).collect();
        if (spread.is_some() || has_rest) && !old.ends_with(&end) {
            let text = "has arguments for a `...` that moved. Change this call by hand";
            draft.note(text, place);
            return Ok(());
        }
        let mut items: Vec<Option<String>> = Vec::new();
        for (new, old) in new.iter().zip(&old).take(new.len() - end.len()) {
            let item = match old {
                Some(old) => match self.arguments.get(*old) {
                    Some(argument) => Some(draft.rendered(&self.file, argument.range.clone())?),
                    None => None,
                },
                None => new_argument(new, main)?,
            };
            items.push(item);
        }
        for argument in self.arguments.iter().skip(fixed) {
            items.push(Some(draft.rendered(&self.file, argument.range.clone())?));
        }
        for (index, argument) in self.arguments.iter().enumerate().take(fixed.min(count)) {
            if argument.acts && !old.contains(&Some(index)) {
                let dropped = text.slice(argument.range.clone());
                let dropped = dropped.lines().next().unwrap_or_default();
                draft.note(format!("no longer runs {dropped}"), place.clone());
            }
        }
        while items.last().is_some_and(Option::is_none) {
            items.pop();
        }
        let items: Vec<_> = items
            .into_iter()
            .map(|item| item.unwrap_or_else(|| "undefined".to_owned()))
            .collect();
        let mut before = Vec::with_capacity(self.arguments.len());
        for argument in &self.arguments {
            before.push(draft.rendered(&self.file, argument.range.clone())?);
        }
        if before == items {
            return Ok(());
        }
        match &self.list {
            Some(list) => {
                let written = list.write(&text, &items);
                draft.replace(&self.file, list.outside(), written)
            }
            None => {
                let written = format!("({})", items.join(", "));
                draft.replace(&self.file, self.after_name..self.after_name, written)
            }
        }
    }
}

fn new_argument(new: &NewParameter, main: &Declaration) -> Result<Option<String>> {
    let argument = new.argument.as_deref().map(str::trim);
    match argument.filter(|argument| !argument.is_empty()) {
        Some(argument) => Ok(Some(argument.to_owned())),
        None if is_optional(&new.text) => Ok(None),
        None => refuse(format!(
            "{} is called already. Say what those calls pass for “{}”",
            main.name,
            new.text.trim()
        )),
    }
}
