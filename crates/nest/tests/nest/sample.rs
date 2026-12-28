use std::fs;

use knockon_nest::Nest;
use serde_json::Value;

use crate::support::{Project, routes};

fn labels(project: &Project) -> Value {
    let labels = fs::read_to_string(project.root.join("expected.json")).unwrap();
    serde_json::from_str(&labels).unwrap()
}

fn sorted(lines: impl Iterator<Item = String>) -> Vec<String> {
    let mut lines: Vec<_> = lines.collect();
    lines.sort();
    lines
}

fn text<'a>(label: &'a Value, key: &str) -> &'a str {
    label[key].as_str().unwrap()
}

fn list(label: &Value, key: &str) -> String {
    let items = label[key].as_array().unwrap().iter();
    let items: Vec<_> = items.map(|item| item.as_str().unwrap()).collect();
    items.join(", ")
}

fn labelled<'a>(labels: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> + use<'a> {
    labels[key].as_array().unwrap().iter()
}

#[test]
fn the_sample_has_the_labelled_routes_modules_and_providers() {
    let project = Project::sample("sample");
    let labels = labels(&project);
    let nest = project.read();

    let expected = labelled(&labels, "routes").map(|route| {
        let (method, path, handler) = (
            text(route, "method"),
            text(route, "path"),
            text(route, "handler"),
        );
        format!("{method} {path} {handler} [{}]", list(route, "guards"))
    });
    assert_eq!(routes(&nest), sorted(expected));

    let expected = labelled(&labels, "modules").map(|module| {
        let parts = ["imports", "controllers", "exports"].map(|part| list(module, part));
        format!("{} [{}]", text(module, "name"), parts.join("] ["))
    });
    assert_eq!(modules(&nest), sorted(expected));

    let expected = labelled(&labels, "providers").map(|provider| {
        let names = ["module", "token", "implementation"].map(|key| text(provider, key));
        format!("{} {}", names.join(" "), provider["exported"])
    });
    let found = nest.modules.iter().flat_map(|module| {
        module.providers.iter().map(|provider| {
            let (token, implementation) = (&provider.token, &provider.implementation);
            format!(
                "{} {token} {implementation} {}",
                module.name, provider.is_exported
            )
        })
    });
    assert_eq!(sorted(found), sorted(expected));

    let expected = labelled(&labels, "injections").map(|need| {
        let names = ["class", "needs", "from"].map(|key| text(need, key));
        names.join(" ")
    });
    let found = nest.modules.iter().flat_map(|module| {
        module.providers.iter().flat_map(|provider| {
            let users = provider.used_by.iter();
            users.map(|user| format!("{} {} {}", user.name, provider.token, module.name))
        })
    });
    assert_eq!(sorted(found), sorted(expected));
    assert_eq!(nest.missing(), []);
}

fn modules(nest: &Nest) -> Vec<String> {
    let names = |list: &[knockon_protocol::NestName]| {
        let names: Vec<_> = list.iter().map(|name| name.name.as_str()).collect();
        names.join(", ")
    };
    sorted(nest.modules.iter().map(|module| {
        assert!(!module.is_partial && !module.is_global, "{module:?}");
        let (imports, controllers) = (names(&module.imports), names(&module.controllers));
        format!(
            "{} [{imports}] [{controllers}] [{}]",
            module.name,
            module.exports.join(", ")
        )
    }))
}

#[test]
fn labelled_changes_stop_the_app_from_starting() {
    let project = Project::sample("startup");
    let labels = labels(&project);
    let before = project.read();
    for change in labelled(&labels, "startupBreaks") {
        let (old, new) = (text(change, "replace"), text(change, "with"));
        let after = project.read_with(text(change, "file"), old, new);
        let expected = list(change, "missing");
        let missing = project.missing(&after.missing());
        assert_eq!(missing.join(", "), expected, "{}", text(change, "name"));
        let new = project.missing(&after.missing_since(&before));
        assert_eq!(new.join(", "), expected, "{}", text(change, "name"));
        assert_eq!(before.missing_since(&after), []);
    }
}
