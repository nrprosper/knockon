//! Finds tests that ask for a route by its path, such as `request(app).get('/users/1')`.

use std::path::Path;

use knockon_engine::{EngineError, Kind, Node, Version};
use knockon_protocol::{AffectedTest, NestRoute};

use crate::analysis::Compared;
use crate::error::ImpactError;
use crate::files::code_in;
use crate::reach::Explorer;

const VERBS: [&str; 7] = ["get", "post", "put", "patch", "delete", "head", "options"];

struct Request {
    method: String,
    /// Unknown parts are written as `…`.
    path: String,
    test: AffectedTest,
}

/// The requests in all tests, read when they are first needed.
pub struct Requests<'a> {
    compared: &'a Compared<'a>,
    all: Option<Vec<Request>>,
}

impl<'a> Requests<'a> {
    pub fn new(compared: &'a Compared<'a>) -> Self {
        Self {
            compared,
            all: None,
        }
    }

    pub fn tests_of(
        &mut self,
        routes: &[&NestRoute],
        explorer: &mut Explorer<'_>,
    ) -> Result<Vec<AffectedTest>, ImpactError> {
        if routes.is_empty() {
            return Ok(Vec::new());
        }
        if self.all.is_none() {
            self.all = Some(read(self.compared, explorer)?);
        }
        let mut found: Vec<AffectedTest> = Vec::new();
        for request in self.all.iter().flatten() {
            let fits = |route: &&NestRoute| asks_for(&request.method, &request.path, route);
            if routes.iter().any(fits) && !found.contains(&request.test) {
                found.push(request.test.clone());
            }
        }
        Ok(found)
    }
}

fn read(compared: &Compared<'_>, explorer: &mut Explorer<'_>) -> Result<Vec<Request>, ImpactError> {
    let calls = VERBS
        .iter()
        .flat_map(|verb| ["'", "\"", "`"].map(|quote| format!(".{verb}({quote}/")));
    let calls: Vec<_> = calls.collect();
    let files = compared.repository.files_with_texts(&calls)?;
    let files = code_in(compared.repository, files);
    // Tests are read from disk, because that's what the user opens.
    let trees = compared
        .engine
        .syntax(&Version::default(), &files, compared.cancel)?;
    let mut requests = Vec::new();
    for (file, tree) in files.iter().zip(trees) {
        let nodes = tree.iter().filter_map(|tree| tree.root());
        let nodes = nodes.flat_map(Node::within);
        for call in nodes.filter(|node| node.kind() == Kind::Call) {
            let Some((method, path)) = request(call) else {
                continue;
            };
            if let Some(test) = test_of(explorer, file, call)? {
                requests.push(Request { method, path, test });
            }
        }
    }
    Ok(requests)
}

fn test_of(
    explorer: &mut Explorer<'_>,
    file: &Path,
    call: Node<'_>,
) -> Result<Option<AffectedTest>, EngineError> {
    // A chain of calls can start far above the path.
    let path = call.arguments().first().map(|path| path.place());
    let (line, _) = path.unwrap_or(call.place());
    explorer.test_at(file, line)
}

fn request(call: Node<'_>) -> Option<(String, String)> {
    let callee = call.parts().next()?;
    if callee.kind() != Kind::Member {
        return None;
    }
    let method = callee.parts().last()?.text();
    if !VERBS.contains(&method.as_str()) {
        return None;
    }
    let path = *call.arguments().first()?;
    let text = match path.kind() {
        Kind::Text => path.text(),
        Kind::Template => without_values(path),
        _ => return None,
    };
    let text = text.trim_matches(['\'', '"', '`']);
    let end = text.find(['?', '#']).unwrap_or(text.len());
    text.starts_with('/')
        .then(|| (method.to_uppercase(), text[..end].to_owned()))
}

fn without_values(template: Node<'_>) -> String {
    let start = template.part(Kind::TemplateStart).map(Node::text);
    let mut text = start.unwrap_or_default().trim_end_matches("${").to_owned();
    for part in template.listed() {
        let rest = part.parts().last().map(Node::text).unwrap_or_default();
        text += "…";
        text += rest.trim_start_matches('}').trim_end_matches("${");
    }
    text
}

/// Tests often start the app without its prefix, so both paths count.
fn asks_for(method: &str, path: &str, route: &NestRoute) -> bool {
    let is_method = route.method == method || route.method == "ALL";
    is_method && (fits(&route.path, path) || fits(&route.own_path, path))
}

fn fits(route: &str, path: &str) -> bool {
    let parts = |path: &str| -> Vec<String> {
        let parts = path.split('/').filter(|part| !part.is_empty());
        parts.map(str::to_owned).collect()
    };
    let (route, path) = (parts(route), parts(path));
    route.len() == path.len()
        && route.iter().zip(&path).all(|(expected, asked)| {
            expected.starts_with(':') || may_equal(expected, asked) || may_equal(asked, expected)
        })
}

/// Compares two parts of a path, when the first can hold unknown text.
fn may_equal(with_gaps: &str, text: &str) -> bool {
    match with_gaps.split_once('…') {
        Some((start, end)) => {
            let end = end.rsplit('…').next().unwrap_or_default();
            text.len() >= start.len() + end.len() && text.starts_with(start) && text.ends_with(end)
        }
        None => with_gaps == text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_fit_the_routes_they_ask_for() {
        for (route, path) in [
            ("/users/:id", "/users/1"),
            ("/users/:id", "/users/…"),
            ("/…v1/users", "/v1/users"),
            ("/users/:id/orders", "/…/1/orders"),
        ] {
            assert!(fits(route, path), "{route} {path}");
        }
        for (route, path) in [
            ("/users/:id", "/users"),
            ("/users", "/orders"),
            ("/admin/users", "/users"),
            ("/…v1/users", "/v2/users"),
        ] {
            assert!(!fits(route, path), "{route} {path}");
        }
    }
}
