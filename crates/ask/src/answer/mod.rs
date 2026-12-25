use std::path::PathBuf;

use knockon_protocol::{
    ImpactPage, ImpactScope, Location, MissingProvider, NestModule, NestRoute, OutlineSymbol, Plan,
    Signature, Symbol,
};
use serde::Serialize;
use serde_json::Value;

use crate::target::Found;
use crate::text::{Text, count, kind};
use crate::{NestPart, Project};

mod impact;
mod nest;
mod plan;
mod problems;

pub use impact::join as join_impact;
pub use problems::{Checked, SecondOpinion};

/// A whole answer. Places are full paths here, and start at the project once they are shown.
#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Answer {
    Symbols {
        text: String,
        symbols: Vec<Symbol>,
        is_partial: bool,
    },
    Description {
        symbol: Found,
        text: Option<String>,
        declarations: Vec<Location>,
        implementations: Vec<Location>,
    },
    Usages {
        symbol: Found,
        declarations: Vec<Location>,
        usages: Vec<Location>,
    },
    Outline {
        file: PathBuf,
        symbols: Vec<OutlineSymbol>,
    },
    Problems {
        checked: u32,
        problems: Vec<Checked>,
        second_opinion: Option<SecondOpinion>,
    },
    Impact {
        scope: ImpactScope,
        impact: ImpactPage,
    },
    Routes {
        routes: Vec<NestRoute>,
    },
    Modules {
        modules: Vec<NestModule>,
        missing: Vec<MissingProvider>,
    },
    Providers {
        providers: Vec<nest::Provider>,
        missing: Vec<MissingProvider>,
    },
    Parameters(Signature),
    Plan {
        plan: Plan,
        /// What the plan would break once it is written.
        breaks: ImpactPage,
    },
}

impl Answer {
    pub(crate) fn nest(part: NestPart, app: knockon_protocol::NestPage, words: &str) -> Self {
        nest::pick(part, app, words)
    }

    /// Whether it found something that is broken.
    pub fn is_bad_news(&self) -> bool {
        match self {
            Self::Problems { problems, .. } => !problems.is_empty(),
            Self::Impact { impact, .. } => impact::breaks(impact) > 0,
            _ => false,
        }
    }

    /// The number to confirm, when it is a plan that changes something.
    pub fn plan(&self) -> Option<u64> {
        match self {
            Self::Plan { plan, .. } if plan.files > 0 => Some(plan.id),
            _ => None,
        }
    }

    /// Lists are cut at `limit` rows, and say so.
    pub fn text(&self, project: &Project, limit: Option<usize>) -> String {
        let mut text = Text::new(project, limit);
        match self {
            Self::Symbols {
                text: wanted,
                symbols,
                is_partial,
            } => write_symbols(&mut text, wanted, symbols, *is_partial),
            Self::Description {
                symbol,
                text: description,
                declarations,
                implementations,
            } => {
                text.line(&symbol.name);
                for line in description.iter().flat_map(|text| text.lines()) {
                    text.line(line);
                }
                if !declarations.is_empty() {
                    text.title("Declared");
                    text.places(declarations);
                }
                if !implementations.is_empty() {
                    text.title("Implemented");
                    text.places(implementations);
                }
            }
            Self::Usages {
                symbol,
                declarations,
                usages,
            } => write_usages(&mut text, &symbol.name, declarations, usages),
            Self::Outline { file, symbols } => {
                let file = text.file(file);
                text.line(file);
                text.list(symbols, |text, symbol| {
                    let indent = "  ".repeat(symbol.depth as usize);
                    let kind = kind(symbol.kind);
                    text.line(format!(
                        "{:>5}  {indent}{kind} {}",
                        symbol.line, symbol.name
                    ));
                });
            }
            Self::Problems {
                checked,
                problems,
                second_opinion,
            } => problems::write(&mut text, *checked, problems, second_opinion.as_ref()),
            Self::Impact { scope, impact } => impact::write(&mut text, *scope, impact),
            Self::Routes { routes } => nest::write_routes(&mut text, routes),
            Self::Modules { modules, missing } => nest::write_modules(&mut text, modules, missing),
            Self::Providers { providers, missing } => {
                nest::write_providers(&mut text, providers, missing);
            }
            Self::Parameters(signature) => {
                let place = text.place(&signature.location);
                text.line(format!("{} at {place}", signature.name));
                for (index, parameter) in signature.parameters.iter().enumerate() {
                    text.line(format!("  {index}: {parameter}"));
                }
                if signature.parameters.is_empty() {
                    text.line("  no parameters");
                }
            }
            Self::Plan { plan, breaks } => plan::write(&mut text, plan, breaks),
        }
        text.finish()
    }

    pub fn json(&self, project: &Project) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        let root = format!("{}/", project.root.display());
        shorten(&mut value, &root);
        value
    }
}

fn shorten(value: &mut Value, root: &str) {
    match value {
        Value::String(text) => {
            if let Some(short) = text.strip_prefix(root) {
                *text = short.to_owned();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| shorten(item, root)),
        Value::Object(fields) => fields.values_mut().for_each(|field| shorten(field, root)),
        _ => {}
    }
}

fn write_symbols(text: &mut Text, wanted: &str, symbols: &[Symbol], is_partial: bool) {
    if symbols.is_empty() {
        return text.line(format!("No symbol fits {wanted}"));
    }
    text.list(symbols, |text, symbol| {
        let place = text.place(&symbol.location);
        let container = symbol.container.as_deref().filter(|name| !name.is_empty());
        let container = container.map(|name| format!("{name}.")).unwrap_or_default();
        let kind = kind(symbol.kind);
        text.line(format!("{kind} {container}{}  {place}", symbol.name));
    });
    if is_partial {
        text.line("  … and more that fit less well");
    }
}

fn write_usages(text: &mut Text, name: &str, declarations: &[Location], usages: &[Location]) {
    let places: Vec<_> = declarations.iter().map(|place| text.place(place)).collect();
    let declared = match places.as_slice() {
        [] => String::new(),
        places => format!(", declared at {}", places.join(" and ")),
    };
    if usages.is_empty() {
        return text.line(format!("Nothing uses {name}{declared}"));
    }
    let mut files: Vec<_> = usages.iter().map(|usage| &usage.file).collect();
    files.dedup();
    let (found, files) = (count(usages.len(), "usage"), count(files.len(), "file"));
    text.line(format!("{found} of {name} in {files}{declared}"));
    text.places(usages);
}
