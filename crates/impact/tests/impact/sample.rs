use std::fs;

use serde_json::Value;

use crate::support::Project;

fn strings(list: &Value) -> Vec<String> {
    let items = list.as_array().unwrap().iter();
    let mut strings: Vec<_> = items
        .map(|item| item.as_str().unwrap().to_owned())
        .collect();
    strings.sort();
    strings
}

#[test]
fn every_labelled_change_reaches_what_it_should() {
    let project = Project::sample("labelled");
    let labels = fs::read_to_string(project.root.join("expected.json")).unwrap();
    let labels: Value = serde_json::from_str(&labels).unwrap();
    for change in labels["changes"].as_array().unwrap() {
        let text = |key: &str| change[key].as_str().unwrap();
        project.replace(text("file"), text("replace"), text("with"));
        let found = project.impact();
        let name = text("name");
        assert_eq!(found.touches, strings(&change["touches"]), "{name}");
        assert_eq!(found.used_at, strings(&change["usedAt"]), "{name}");
        assert_eq!(found.tests, strings(&change["tests"]), "{name}");
        assert_eq!(found.routes, strings(&change["routes"]), "{name}");
        assert_eq!((found.missing.len(), found.lost_routes.len()), (0, 0));
        let breaks = strings(&change["breaks"]);
        let breaks: Vec<_> = breaks
            .iter()
            .map(|label| label.split(' ').next().unwrap())
            .collect();
        assert_eq!(found.breaks, breaks, "{name}");
        project.replace(text("file"), text("with"), text("replace"));
    }
    assert_eq!(project.impact().touches, [""; 0]);
    for change in labels["startupBreaks"].as_array().unwrap() {
        let text = |key: &str| change[key].as_str().unwrap();
        project.replace(text("file"), text("replace"), text("with"));
        let found = project.impact();
        assert_eq!(
            found.missing,
            strings(&change["missing"]),
            "{}",
            text("name")
        );
        project.git(&["checkout", "--quiet", "--", text("file")]);
        project.changed(text("file"));
    }
}
