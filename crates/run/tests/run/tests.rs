use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::{fs, slice};

use knockon_run::{Plan, Test, plan_tests};

use crate::project::Project;

fn test(project: &Project, file: &str, name: Option<&str>) -> Test {
    Test {
        file: project.root.join(file),
        name: name.map(str::to_owned),
    }
}

/// What runs for one file when the package has this script.
fn shown(script: &str, file: &str, name: Option<&str>) -> String {
    let manifest = serde_json::json!({ "scripts": { "test": script } });
    let project = Project::new(&[("package.json", &manifest.to_string())]);
    let mut plan = plan_tests(&project.root, &[test(&project, file, name)]);
    plan.programs
        .pop()
        .map_or_else(String::new, |program| program.shown)
}

#[test]
fn runs_one_file_the_way_the_script_does() {
    let file = "src/users.spec.ts";
    for (script, wanted) in [
        ("jest", "jest --runTestsByPath src/users.spec.ts"),
        (
            "tsc -b && NODE_ENV=test jest src --config ./jest.json --coverage --watch",
            "tsc -b && NODE_ENV=test jest --config ./jest.json --runTestsByPath src/users.spec.ts",
        ),
        ("vitest", "vitest --run src/users.spec.ts"),
        (
            "vitest run --dir src",
            "vitest --run --dir src src/users.spec.ts",
        ),
        (
            "cross-env NODE_ENV=test mocha --timeout 10000 --require ./swc --exit --file e2e/setup.ts src/**/**/*.spec.ts",
            "cross-env NODE_ENV=test mocha --timeout 10000 --require ./swc --exit --file e2e/setup.ts src/users.spec.ts",
        ),
        (
            "mocha --exit 'src/**/*.spec.ts'",
            "mocha --exit src/users.spec.ts",
        ),
        (
            "node --test --test-reporter=spec test/*.test.mts",
            "node --test --test-reporter=spec src/users.spec.ts",
        ),
        ("echo 'no jest here'", ""),
        ("echo jest", ""),
    ] {
        assert_eq!(shown(script, file, None), wanted, "{script}");
    }
}

#[test]
fn one_test_runs_only_when_its_name_is_certain() {
    let run = |script, name| shown(script, "a.spec.ts", Some(name));
    assert_eq!(
        run("jest", "Users › finds (one) user"),
        r"jest -t 'Users finds \(one\) user$' --runTestsByPath a.spec.ts"
    );
    assert_eq!(
        run("mocha", "Users › finds it"),
        "mocha --grep 'Users finds it$' a.spec.ts"
    );
    for name in [
        "adds %i › twice",
        "adds ${count}",
        "describe(Users.name, () => {}) › finds",
    ] {
        assert_eq!(run("vitest run", name), "vitest --run a.spec.ts", "{name}");
    }
}

#[test]
fn each_package_runs_its_own_tests_in_one_go() {
    let project = Project::new(&[
        ("package.json", r#"{"scripts": {"test": "turbo test"}}"#),
        (
            "apps/api/package.json",
            r#"{"scripts": {"test:watch": "jest --watch", "test": "jest", "test:e2e": "jest --config e2e.json"}}"#,
        ),
        (
            "libs/money/package.json",
            r#"{"devDependencies": {"vitest": "4.1.0"}}"#,
        ),
    ]);
    let files = [
        "apps/api/src/users.spec.ts",
        "libs/money/src/money.test.ts",
        "apps/api/src/orders.spec.ts",
        "apps/api/src/users.spec.ts",
        "apps/api/test/app.e2e-spec.ts",
        "scripts/release.test.ts",
    ];
    let tests = files.map(|file| test(&project, file, Some("Users › finds")));
    let Plan { programs, unknown } = plan_tests(&project.root, &tests);
    let found: Vec<_> = programs
        .iter()
        .map(|program| {
            let folder = program.folder.strip_prefix(&project.root).unwrap();
            (folder.to_str().unwrap(), program.shown.as_str())
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "apps/api",
                "jest --runTestsByPath src/users.spec.ts src/orders.spec.ts"
            ),
            (
                "libs/money",
                "vitest --run -t 'Users finds$' src/money.test.ts"
            ),
            (
                "apps/api",
                "jest --config e2e.json -t 'Users finds$' --runTestsByPath test/app.e2e-spec.ts"
            ),
        ]
    );
    assert_eq!(programs[0].title, "2 test files");
    assert_eq!(unknown, [project.root.join("scripts/release.test.ts")]);
}

#[test]
fn the_runner_of_the_package_gets_the_words_unchanged() {
    let project = Project::new(&[
        (
            "package.json",
            r#"{"scripts": {"test": "MODE='a b' jest"}}"#,
        ),
        (
            "node_modules/.bin/jest",
            "#!/bin/sh\nprintf '%s|' \"$MODE\" \"$@\"\n",
        ),
    ]);
    let jest = project.root.join("node_modules/.bin/jest");
    fs::set_permissions(jest, fs::Permissions::from_mode(0o755)).unwrap();

    let name = "it's \"$HOME\" › finds a user";
    let test = test(&project, "a dir/users.spec.ts", Some(name));
    let plan = plan_tests(&project.root, slice::from_ref(&test));
    let output = plan.programs[0].command(&[]).output().unwrap();
    // The name holds a dollar sign, so the whole file runs.
    let seen = String::from_utf8(output.stdout).unwrap();
    assert_eq!(seen, "a b|--runTestsByPath|a dir/users.spec.ts|");

    let name = Some("it's \"quoted\" › finds; ls".to_owned());
    let plan = plan_tests(&project.root, &[Test { name, ..test }]);
    let output = plan.programs[0].command(&[]).output().unwrap();
    let seen = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        seen,
        "a b|-t|it's \"quoted\" finds; ls$|--runTestsByPath|a dir/users.spec.ts|"
    );
    assert_eq!(plan.unknown, Vec::<PathBuf>::new());
}
