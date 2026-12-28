use knockon_engine::Version;
use knockon_git::{Edit, Edits, Replaced};
use knockon_impact::Planned;

use crate::support::Project;

const OLD: &str = "class User {}\nUser.create();\nUser.create(1);\n";

/// Puts another text into `a.ts`, where every line was edited.
fn planned(project: &Project, new: &str) -> Planned {
    let file = project.root.join("a.ts");
    let mut version = Version::default();
    version.texts.insert(file.clone(), new.to_owned());
    let edit = Edit {
        path: "a.ts".into(),
        old_path: Some("a.ts".into()),
        old: Some(OLD.to_owned()),
        new: Some(new.to_owned()),
        replaced: vec![Replaced {
            old: 1..4,
            new: 1..4,
        }],
    };
    Planned {
        edits: Edits {
            files: vec![edit],
            ..Edits::default()
        },
        version,
        files: vec![file],
        renamed: Some(("User".to_owned(), "Client".to_owned())),
    }
}

#[test]
fn an_old_error_with_the_new_name_is_not_new() {
    let project = Project::with("plan-old-error", &[("a.ts", OLD)]);
    let plan = planned(&project, &OLD.replace("User", "Client"));
    assert_eq!(project.check(&plan).breaks, [""; 0]);
}

#[test]
fn an_error_that_the_edits_would_cause_is_found() {
    let project = Project::with("plan-new-error", &[("a.ts", OLD)]);
    let plan = planned(
        &project,
        "class Client {}\nClient.create();\nUser.create(1);\n",
    );
    assert_eq!(project.check(&plan).breaks, ["a.ts:3"]);
}
