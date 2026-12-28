//! Changes the parameters of a function, and the arguments of everything that calls it.

mod calls;
mod declaration;
mod list;

use std::collections::BTreeSet;
use std::path::PathBuf;

use knockon_engine::{Kind, Node, Position};
use knockon_protocol::{Location, NewParameter, Signature};

use self::calls::{Call, call_at};
use self::declaration::{Declaration, declared_at};
use crate::draft::Draft;
use crate::error::{Result, refuse};
use crate::plan::Plan;
use crate::project::{Project, add_new, position};
use crate::rename;

/// The parameters of the function, method or constructor that a name stands for.
pub fn signature(project: Project<'_>, at: &Position) -> Result<Signature> {
    let mut draft = Draft::new(project);
    let declaration = find(project, &mut draft, at)?;
    let parameters = declaration.parameters.iter();
    Ok(Signature {
        name: declaration.name.clone(),
        location: declaration.place.clone(),
        parameters: parameters.map(|parameter| parameter.text.clone()).collect(),
    })
}

/// Plans other parameters. `new` says for each one where it was before.
pub fn change_signature(project: Project<'_>, at: &Position, new: &[NewParameter]) -> Result<Plan> {
    let mut draft = Draft::new(project);
    let main = find(project, &mut draft, at)?;
    check(&main, new)?;
    let start = position(&main.place);
    let usages = project.engine.usages(&start, project.cancel)?;
    let (declarations, calls) = sort_out(project, &mut draft, &main, &usages)?;
    for declaration in &declarations {
        rename_parameters(project, &mut draft, declaration, &main, new)?;
    }
    // The inner ones come first, so that the outer ones can take their new text over.
    let mut sites: Vec<_> = declarations
        .iter()
        .map(Site::Declaration)
        .chain(calls.iter().map(Site::Call))
        .collect();
    sites.sort_by_key(Site::length);
    for site in sites {
        match site {
            Site::Declaration(declaration) => declaration.rewrite(&mut draft, &main, new)?,
            Site::Call(call) => call.rewrite(&mut draft, &main, new)?,
        }
    }
    if draft.is_empty() {
        return refuse("These are the parameters it already has");
    }
    let mut plan = Plan::new(format!("Change the parameters of {}", main.name));
    (plan.files, plan.notes) = draft.finish();
    add_new(
        &mut plan.reached,
        usages.into_iter().map(|usage| usage.file),
    );
    Ok(plan)
}

enum Site<'a> {
    Declaration(&'a Declaration),
    Call(&'a Call),
}

impl Site<'_> {
    fn length(&self) -> usize {
        match self {
            Self::Declaration(declaration) => declaration.list.outside().len(),
            Self::Call(call) => call.range.len(),
        }
    }
}

fn check(main: &Declaration, new: &[NewParameter]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for parameter in new {
        if parameter.text.trim().is_empty() {
            return refuse("A parameter needs a name");
        }
        if let Some(from) = parameter.from {
            if from as usize >= main.parameters.len() {
                return refuse(format!("{} was edited in the meantime", main.name));
            }
            if !seen.insert(from) {
                return refuse("A parameter can't be in two places");
            }
        }
    }
    Ok(())
}

fn find(project: Project<'_>, draft: &mut Draft<'_>, at: &Position) -> Result<Declaration> {
    let here = declared_at(project, draft, at)?;
    if let Some(declaration) = here {
        return Ok(declaration);
    }
    for place in project.engine.definition(at, project.cancel)? {
        if !project.owns(&place.file) {
            let short = project.short(&place.file);
            return refuse(format!(
                "It is declared in {short}, which isn't part of the project's own code"
            ));
        }
        if let Some(declaration) = declared_at(project, draft, &position(&place))? {
            return Ok(declaration);
        }
    }
    let name = rename::name_of(draft, at)?;
    refuse(format!(
        "{name} isn't a function, method or class with a constructor"
    ))
}

/// Tells the declarations from the calls, and notes everything that is neither.
fn sort_out(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    main: &Declaration,
    usages: &[Location],
) -> Result<(Vec<Declaration>, Vec<Call>)> {
    let mut declarations = vec![main.clone()];
    let mut calls: Vec<Call> = Vec::new();
    let mut left_out: BTreeSet<PathBuf> = BTreeSet::new();
    for usage in usages.iter().filter(|usage| **usage != main.place) {
        if !project.owns(&usage.file) {
            if left_out.insert(usage.file.clone()) {
                draft.note(
                    "uses it, and knockon doesn't change this file",
                    usage.clone(),
                );
            }
            continue;
        }
        if let Some(declaration) = declared_at(project, draft, &position(usage))? {
            let is_overload = declarations
                .iter()
                .any(|other| other.place.file == usage.file && other.holder == declaration.holder);
            if is_overload && declaration.name == main.name {
                let reason = format!("{} has several overloads. Change them by hand", main.name);
                return refuse(reason);
            }
            declarations.push(declaration);
            continue;
        }
        let syntax = project.syntax(&usage.file)?;
        let Some(name) = syntax.at(usage.line, usage.column) else {
            continue;
        };
        let text = draft.text(&usage.file)?;
        if let Some(call) = call_at(&usage.file, &text, name) {
            if !calls.contains(&call) {
                calls.push(call);
            }
        } else if !only_names_it(name) {
            draft.note(
                "is used here without a call. Look at it yourself",
                usage.clone(),
            );
        }
    }
    Ok((declarations, calls))
}

// An import, an export or a type like `typeof find` has no arguments.
fn only_names_it(name: Node<'_>) -> bool {
    let kinds = [
        Kind::ImportName,
        Kind::ImportClause,
        Kind::ImportStar,
        Kind::ExportName,
        Kind::Export,
    ];
    let parent = name.parent();
    parent.is_some_and(|parent| kinds.contains(&parent.kind()))
}

/// Renames a parameter in the body too, when only its name is new.
fn rename_parameters(
    project: Project<'_>,
    draft: &mut Draft<'_>,
    declaration: &Declaration,
    main: &Declaration,
    new: &[NewParameter],
) -> Result<()> {
    for (parameter, new) in declaration.renamed(main, new) {
        crate::names::check(&parameter.name, &new)?;
        if crate::names::is_reserved(&new) {
            return refuse(format!("“{new}” is a word of the language"));
        }
        let file = declaration.place.file.clone();
        let text = draft.text(&file)?;
        let (line, column) = text.place(parameter.at);
        let start = Position { file, line, column };
        let edits = rename::collect(project, draft, &start, &parameter.name, &new)?;
        for ((file, start, end), text) in edits {
            draft.replace(&file, start..end, text)?;
        }
    }
    Ok(())
}
