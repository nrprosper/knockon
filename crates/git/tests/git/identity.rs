use std::env;
use std::process::Command;

use crate::support::Sandbox;

const TEST: &str = "identity::git_never_guesses_an_address";
const IS_ALONE: &str = "KNOCKON_TEST_WITHOUT_IDENTITY";

#[test]
fn git_never_guesses_an_address() {
    if env::var_os(IS_ALONE).is_some() {
        return without_identity();
    }
    // The settings of whoever runs the tests would hide the problem.
    let run = Command::new(env::current_exe().unwrap())
        .args(["--exact", TEST])
        .env(IS_ALONE, "yes")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("EMAIL")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && said.contains("1 passed"), "{said}");
}

fn without_identity() {
    let sandbox = Sandbox::new();
    sandbox.write("a.ts", "1\n");
    sandbox.commit_all("first");
    sandbox.git(&["config", "--unset", "user.email"]);

    sandbox.repository.create_branch("next").unwrap();
    let noted = sandbox.git(&["log", "--walk-reflogs", "-1", "--format=%gE %gs"]);
    assert!(noted.contains("unknown checkout: moving"), "{noted}");

    sandbox.write("a.ts", "2\n");
    sandbox.git(&["add", "--all"]);
    let refused = sandbox.repository.commit("second").unwrap_err();
    assert!(
        refused.to_string().contains("auto-detection is disabled"),
        "{refused}"
    );
    sandbox.git(&["config", "user.email", "ada@example.com"]);
    sandbox.repository.commit("second").unwrap();
}
