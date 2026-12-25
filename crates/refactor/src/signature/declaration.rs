use knockon_engine::{Kind, Node, Position};
use knockon_protocol::{Location, NewParameter};

use super::list::{List, after_bracket, list_at, skip_blanks};
use crate::draft::Draft;
use crate::error::{Result, refuse};
use crate::names::{is_letter, name_at};
use crate::project::Project;
use crate::text::Text;

/// A function, method or constructor, with or without a body.
#[derive(Clone, Debug)]
pub struct Declaration {
    pub name: String,
    pub place: Location,
    /// The number of what it is declared in, such as its class.
    pub holder: Option<usize>,
    pub list: List,
    pub parameters: Vec<Parameter>,
    /// Interfaces and abstract methods can't have default values.
    has_body: bool,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub text: String,
    /// Comments in front of it.
    before: String,
    /// Empty for a pattern such as `{ id }`.
    pub name: String,
    pub at: usize,
}

impl Declaration {
    /// The text for each new parameter, or nothing for one that this declaration never had.
    fn items(&self, main: &Self, new: &[NewParameter], indent: &str) -> Vec<Option<String>> {
        let item = |new: &NewParameter| {
            let Some(from) = new.from.map(|from| from as usize) else {
                return Some(self.fitting(new.text.trim()));
            };
            let own = self.parameters.get(from)?;
            let text = if own.text == main.parameters[from].text {
                new.text.trim()
            } else {
                own.text.as_str()
            };
            Some(own.with_comments(text, indent))
        };
        new.iter().map(item).collect()
    }

    // `limit = 10` becomes `limit?: number` where there is no body to use the value.
    fn fitting(&self, text: &str) -> String {
        if self.has_body {
            return text.to_owned();
        }
        let Some(left) = before_default(text) else {
            return text.to_owned();
        };
        match left.split_once(':') {
            Some((name, kind)) if !name.trim_end().ends_with('?') => {
                format!("{}?:{kind}", name.trim_end())
            }
            _ => left.to_owned(),
        }
    }

    pub fn rewrite(&self, draft: &mut Draft<'_>, main: &Self, new: &[NewParameter]) -> Result<()> {
        let file = &self.place.file;
        let text = draft.text(file)?;
        let indent = self.list.indent(&text);
        let mut items = self.items(main, new, indent);
        // An implementation may leave out the last parameters.
        while items.last().is_some_and(Option::is_none) {
            items.pop();
        }
        let whole = |(item, new): (Option<String>, &NewParameter)| {
            item.unwrap_or_else(|| self.fitting(new.text.trim()))
        };
        let items: Vec<_> = items.into_iter().zip(new).map(whole).collect();
        let old = self.parameters.iter();
        let old = old.map(|own| own.with_comments(&own.text, indent));
        if old.eq(items.iter().cloned()) {
            return Ok(());
        }
        let written = self.list.write(&text, &items);
        draft.replace(file, self.list.outside(), written)
    }

    /// Parameters whose name is the only thing that tells old and new apart, or one of them.
    pub fn renamed(&self, main: &Self, new: &[NewParameter]) -> Vec<(Parameter, String)> {
        let renamed = new.iter().filter_map(|new| {
            let from = new.from? as usize;
            let own = self.parameters.get(from)?;
            let name = name_of(&new.text)?;
            let is_same = own.text == main.parameters[from].text;
            (is_same && !own.name.is_empty() && name != own.name).then(|| (own.clone(), name))
        });
        renamed.collect()
    }
}

impl Parameter {
    fn with_comments(&self, text: &str, indent: &str) -> String {
        match self.before.as_str() {
            "" => text.to_owned(),
            before if before.contains("//") => format!("{before}\n{indent}{text}"),
            before => format!("{before} {text}"),
        }
    }
}

/// The declaration whose name is at a position. A class stands for its constructor.
pub fn declared_at(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    at: &Position,
) -> Result<Option<Declaration>> {
    let syntax = project.syntax(&at.file)?;
    let Some(node) = syntax.at(at.line, at.column) else {
        return Ok(None);
    };
    let Some(function) = function_of(node) else {
        return Ok(None);
    };
    let text = draft.text(&at.file)?;
    let name = match function.kind() {
        Kind::Constructor => {
            let class = function.parent().and_then(Node::name);
            class.map_or_else(|| "this class".to_owned(), Node::text)
        }
        _ => node.text(),
    };
    let Some((list, name_byte)) = parameter_list(&text, function, node) else {
        return refuse(format!("The parameters of {name} can't be read"));
    };
    let parameters = function
        .listed()
        .filter(|part| part.kind() == Kind::Parameter)
        .map(|node| parameter(&text, node));
    let Some(parameters) = parameters.collect::<Option<Vec<_>>>() else {
        return refuse(format!("The parameters of {name} can't be read"));
    };
    if parameters.iter().any(|parameter| parameter.name == "this") {
        return refuse(format!(
            "{name} has a parameter called this. Change it by hand"
        ));
    }
    let (line, column) = text.place(name_byte);
    Ok(Some(Declaration {
        name,
        place: Location {
            file: at.file.clone(),
            line,
            column,
        },
        holder: function.parent().map(Node::index),
        list,
        parameters,
        has_body: function.part(Kind::Block).is_some() || function.after("=>").is_some(),
    }))
}

fn function_of(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == Kind::Constructor {
        return Some(node);
    }
    let parent = node.parent()?;
    let is_name = parent
        .name()
        .is_some_and(|name| name.index() == node.index());
    match parent.kind() {
        Kind::Method | Kind::MethodSignature | Kind::Function if is_name => Some(parent),
        Kind::Class if is_name => parent
            .listed()
            .find(|part| part.kind() == Kind::Constructor),
        Kind::Variable | Kind::Property | Kind::Assignment if is_name => {
            parent.part(Kind::Function)
        }
        _ => None,
    }
}

/// The list, and the byte of the name by which usages are found.
fn parameter_list(text: &Text, function: Node<'_>, name: Node<'_>) -> Option<(List, usize)> {
    let content = text.content();
    let start = text.byte(function.start() as usize)?;
    if function.kind() == Kind::Constructor {
        let at = start + content[start..].find("constructor")?;
        return Some((list_at(content, at + "constructor".len())?, at));
    }
    let name_range = name.range();
    let name_start = text.byte(name_range.start as usize)?;
    let name_end = text.byte(name_range.end as usize)?;
    if name_start >= start {
        let at = skip_blanks(content, name_end);
        let at = at + usize::from(content[at..].starts_with('?'));
        return Some((list_at(content, at)?, name_start));
    }
    // A function that a variable or property holds has its own words in front of the list.
    let mut at = start;
    for word in ["async", "function"] {
        let rest = &content[at..];
        if rest
            .strip_prefix(word)
            .is_some_and(|rest| !rest.starts_with(is_letter))
        {
            at = skip_blanks(content, at + word.len());
        }
    }
    at += usize::from(content[at..].starts_with('*'));
    at = skip_blanks(content, at);
    if let Some(name) = name_at(content, at).filter(|name| name.start == at) {
        let after = skip_blanks(content, name.end);
        if content[after..].starts_with("=>") {
            let list = List {
                inside: name,
                has_parentheses: false,
            };
            return Some((list, name_start));
        }
        at = after;
    }
    Some((list_at(content, at)?, name_start))
}

fn parameter(text: &Text, node: Node<'_>) -> Option<Parameter> {
    let byte = |unit: u32| text.byte(unit as usize);
    let (start, end) = (byte(node.start())?, byte(node.range().end)?);
    let before = text.slice(byte(node.full_range().start)?..start).trim();
    let name = node.parts().find(|part| part.kind() == Kind::Name);
    let at = match name {
        Some(name) => byte(name.start())?,
        None => start,
    };
    // In `{ id }: Query`, the first name belongs to the type or the value.
    let is_pattern = name_of(text.slice(start..end)).is_none();
    let name = name.filter(|_| !is_pattern).map(Node::text);
    Some(Parameter {
        text: text.slice(start..end).to_owned(),
        before: before.to_owned(),
        name: name.unwrap_or_default(),
        at,
    })
}

/// The name in `@Body() private readonly user?: User`, or nothing for a pattern.
pub fn name_of(parameter: &str) -> Option<String> {
    let mut at = skip_blanks(parameter, 0);
    while parameter[at..].starts_with('@') {
        let end = parameter[at + 1..].find(|letter| !is_letter(letter) && letter != '.');
        at = skip_blanks(parameter, at + 1 + end?);
        if parameter[at..].starts_with('(') {
            at = skip_blanks(parameter, after_bracket(parameter, at)?);
        }
    }
    if parameter[at..].starts_with("...") {
        at += 3;
    }
    loop {
        let name = name_at(parameter, at).filter(|name| name.start == at)?;
        let next = skip_blanks(parameter, name.end);
        // Another word follows a modifier such as `private`.
        if !parameter[next..].starts_with(is_letter) {
            return Some(parameter[name].to_owned());
        }
        at = next;
    }
}

/// The `limit: number` in `limit: number = 10`.
fn before_default(parameter: &str) -> Option<&str> {
    let mut at = 0;
    while at < parameter.len() {
        let rest = &parameter[at..];
        if rest.starts_with("=>") {
            at += 2;
        } else if rest.starts_with('=') {
            return Some(parameter[..at].trim_end());
        } else if rest.starts_with(['(', '[', '{', '\'', '"', '`']) {
            at = after_bracket(parameter, at)?;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    None
}

/// Whether calls may leave the parameter out.
pub fn is_optional(parameter: &str) -> bool {
    let has_mark = name_of(parameter).is_some_and(|name| {
        let after = crate::names::find_word(parameter, &name).map(|at| at + name.len());
        after.is_some_and(|after| parameter[skip_blanks(parameter, after)..].starts_with('?'))
    });
    has_mark || before_default(parameter).is_some() || parameter.trim_start().starts_with("...")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_parameter_is_found() {
        for text in [
            "user",
            "user?: User",
            "...user: User[]",
            "private readonly user: User",
            "@Body() user: User",
            "@Inject(forwardRef(() => A)) private user = 1",
            "@ns.Param('id', Pipe) user: string",
        ] {
            assert_eq!(name_of(text).as_deref(), Some("user"), "{text}");
        }
        assert_eq!(name_of("{ user }: Query"), None);
        assert_eq!(name_of(""), None);
    }

    #[test]
    fn a_default_value_or_a_question_mark_makes_it_optional() {
        for text in ["a?: string", "a = 1", "a: () => void = b", "...a: string[]"] {
            assert!(is_optional(text), "{text}");
        }
        for text in ["a: string", "a: () => void", "a: { b?: string }"] {
            assert!(!is_optional(text), "{text}");
        }
    }
}
