use std::collections::BTreeSet;
use std::process::Command;

use serde_json::Value;

const ALLOWED: [(&str, &[&str]); 15] = [
    ("knockon-protocol", &[]),
    ("knockon-engine", &["knockon-protocol"]),
    ("knockon-client", &["knockon-protocol"]),
    (
        "knockon-ask",
        &["knockon-client", "knockon-git", "knockon-protocol"],
    ),
    (
        "knockon-cli",
        &["knockon-ask", "knockon-client", "knockon-protocol"],
    ),
    (
        "knockon-mcp",
        &["knockon-ask", "knockon-client", "knockon-protocol"],
    ),
    ("knockon-git", &[]),
    ("knockon-run", &[]),
    (
        "knockon-daemon",
        &[
            "knockon-engine",
            "knockon-git",
            "knockon-impact",
            "knockon-nest",
            "knockon-protocol",
            "knockon-refactor",
        ],
    ),
    (
        "knockon-refactor",
        &["knockon-engine", "knockon-git", "knockon-protocol"],
    ),
    (
        "knockon-impact",
        &[
            "knockon-engine",
            "knockon-git",
            "knockon-nest",
            "knockon-protocol",
        ],
    ),
    (
        "knockon-nest",
        &["knockon-engine", "knockon-git", "knockon-protocol"],
    ),
    (
        "knockon-tui",
        &[
            "knockon-client",
            "knockon-git",
            "knockon-protocol",
            "knockon-run",
        ],
    ),
    (
        "knockon",
        &[
            "knockon-ask",
            "knockon-cli",
            "knockon-client",
            "knockon-daemon",
            "knockon-engine",
            "knockon-git",
            "knockon-mcp",
            "knockon-protocol",
            "knockon-run",
            "knockon-tui",
        ],
    ),
    (
        "knockon-bench",
        &["knockon-client", "knockon-git", "knockon-protocol"],
    ),
];

#[test]
fn crates_depend_only_on_what_the_architecture_allows() {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ])
        .output()
        .unwrap();
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    assert_eq!(packages.len(), ALLOWED.len(), "add new crates to this list");

    for package in packages {
        let name = package["name"].as_str().unwrap();
        let (_, allowed) = ALLOWED.iter().find(|(known, _)| *known == name).unwrap();
        let used: BTreeSet<_> = package["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|dependency| dependency["kind"].is_null())
            .filter_map(|dependency| dependency["name"].as_str())
            .filter(|dependency| dependency.starts_with("knockon"))
            .collect();
        let forbidden: Vec<_> = used.iter().filter(|used| !allowed.contains(used)).collect();
        assert!(
            forbidden.is_empty(),
            "{name} must not depend on {forbidden:?}"
        );
    }
}
