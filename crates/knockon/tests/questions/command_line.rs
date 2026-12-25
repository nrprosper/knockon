use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;

use knockon_protocol::{ClientMessage, Query};

use crate::sample::{Sample, labels, places, text, texts};
use crate::shared;

// The labels use the numbers of TypeScript 5.9. TypeScript 7 gives this one another number.
const NUMBERED_DIFFERENTLY: (&str, &str) = ("users.ts:11 TS2345", "users.ts:11 TS2741");

#[test]
fn finds_exactly_the_labelled_usages() {
    let sample = Sample::new("cli-usages");
    for label in labels("usages") {
        let answer = sample.json(&["usages", text(&label, "symbol")]);
        let mut expected = texts(&label["usages"]);
        expected.sort_unstable();
        assert_eq!(places(&answer["usages"]), expected, "{label}");
        assert_eq!(
            places(&answer["declarations"]),
            [text(&label, "declaration")]
        );
    }
    let said = sample.ask(&["usages", "UsersService.findOne"]);
    assert_eq!(said.code, Some(0));
    let first = "5 usages of UsersService.findOne in 4 files, \
                 declared at src/modules/users/services/users.ts:15\n";
    assert!(said.output.starts_with(first), "{}", said.output);
    assert!(
        said.output
            .contains("\ntest/users.spec.ts\n  8: expect(users.findOne(id).email)")
    );
}

#[test]
fn tells_which_symbol_is_meant() {
    let sample = Sample::new("cli-target");
    let place = "src/modules/users/services/users.ts";
    let declared = [format!("{place}:15")];
    for target in [
        format!("{place}:findOne"),
        format!("{place}:UsersService.findOne"),
        format!("{place}:15"),
        format!("{place}:15:3"),
        format!("{place}:22:findOne"),
        "src/modules/orders/services/orders.ts:19:findOne".to_owned(),
    ] {
        let answer = sample.json(&["usages", &target]);
        assert_eq!(places(&answer["declarations"]), declared, "{target}");
    }
    let refused = |words: &[&str], reason: &str| {
        let said = sample.ask(words);
        assert_eq!((said.code, &*said.output), (Some(2), ""), "{words:?}");
        assert!(said.errors.contains(reason), "{words:?}: {}", said.errors);
    };
    refused(&["usages", "findOne"], "can mean 4 symbols");
    refused(
        &["usages", "findOne"],
        "method OrdersService.findOne at src/modules/orders",
    );
    refused(
        &["usages", "nothingLikeIt"],
        "nothing is called nothingLikeIt",
    );
    refused(
        &["usages", &format!("{place}:14:findOne")],
        "but in line 15, 22",
    );
    refused(&["usages", &format!("{place}:900")], "has no line 900");
    refused(&["outline", "/etc/passwd"], "outside the project");
    refused(&["outline", "src/none.ts"], "there is no src/none.ts");
    refused(&["usages"], "needs one symbol");
}

#[test]
fn fails_when_an_edit_breaks_something() {
    let sample = Sample::new("cli-impact");
    let calm = sample.ask(&["impact"]);
    assert_eq!(calm.code, Some(0), "{calm:?}");
    assert!(calm.output.contains("no code has changed"));

    for label in labels("changes") {
        let (file, old) = (text(&label, "file"), text(&label, "replace"));
        sample.replace(file, old, text(&label, "with"));
        let answer = sample.json(&["impact"]);
        let problems = answer["impact"]["problems"].as_array().unwrap().iter();
        let breaks: Vec<_> = problems
            .map(|new| {
                let problem = &new["problem"];
                let start = &problem["start"];
                let (file, line, code) = (text(start, "file"), &start["line"], &problem["code"]);
                format!("{file}:{line} TS{code}")
            })
            .collect();
        let (old_number, new_number) = NUMBERED_DIFFERENTLY;
        let expected: Vec<_> = texts(&label["breaks"])
            .iter()
            .map(|place| place.replace(old_number, new_number))
            .collect();
        assert_eq!(breaks, expected, "{label}");

        let said = sample.ask(&["impact"]);
        assert_eq!(said.code, Some(i32::from(!breaks.is_empty())), "{label}");
        for expected in texts(&label["routes"])
            .iter()
            .chain(&texts(&label["tests"]))
        {
            let mentions = said.output.matches(expected).count();
            assert_eq!(mentions, 1, "{expected} in {}", said.output);
        }
        sample.replace(file, text(&label, "with"), old);
    }
}

#[test]
fn checks_only_what_is_staged() {
    let sample = Sample::new("cli-staged");
    let label = &labels("changes")[0];
    let file = text(label, "file");
    sample.replace(file, text(label, "replace"), text(label, "with"));
    assert_eq!(sample.ask(&["impact", "--staged"]).code, Some(0));
    assert_eq!(sample.ask(&["problems", "src/main.ts"]).code, Some(0));
    assert_eq!(sample.ask(&["problems"]).code, Some(1));
    assert_eq!(sample.ask(&["problems", "--all"]).code, Some(1));
    sample.git(&["add", "--all"]);
    assert_eq!(sample.ask(&["impact", "--staged"]).code, Some(1));
}

#[test]
fn runs_the_projects_own_typescript_only_when_allowed() {
    let sample = Sample::new("cli-trust");
    sample.replace("src/main.ts", "bootstrap()", "bootstrap(1)");
    let before = sample.ask(&["problems"]).output;
    assert!(before.contains("TS2554"), "{before}");
    assert!(!before.contains("own TypeScript"), "{before}");
    let query = Query::SetTrust { is_allowed: true };
    shared::tell_daemon(
        &sample.folder,
        &sample.root,
        ClientMessage::Request { id: 1, query },
    );
    let deadline = Instant::now() + shared::WAIT;
    while !sample
        .ask(&["problems"])
        .output
        .contains("the project's own TypeScript 5.9")
    {
        assert!(Instant::now() < deadline, "it was never asked");
    }
}

#[test]
fn a_hook_stops_every_kind_of_broken_commit() {
    let sample = Sample::new("cli-hook");
    let label = &labels("changes")[0];
    let file = text(label, "file");
    let hook = sample.root.join(".git/hooks/pre-commit");
    let program = env!("CARGO_BIN_EXE_knockon");
    fs::write(
        &hook,
        format!("#!/bin/sh\nexec '{program}' impact --staged\n"),
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let commit = |more: &[&str]| {
        let words = [&["commit", "--message", "fix: users"], more].concat();
        let commit = sample.git_command(&words).output().unwrap();
        (
            commit.status.success(),
            String::from_utf8(commit.stderr).unwrap(),
        )
    };

    sample.replace(file, text(label, "replace"), text(label, "with"));
    // The first one also starts the daemon.
    for more in [&["--all"][..], &[file]] {
        let (is_done, said) = commit(more);
        assert!(!is_done && said.contains("TS2532"), "{more:?}: {said}");
        assert!(said.contains("every uncommitted edit is checked"), "{said}");
    }
    sample.git(&["add", "--all"]);
    let (is_done, said) = commit(&[]);
    assert!(!is_done && !said.contains("every uncommitted"), "{said}");

    sample.replace(file, text(label, "with"), text(label, "replace"));
    sample.replace(
        file,
        "return this.findOne(id).email;",
        "return `${this.findOne(id).email}`;",
    );
    sample.git(&["add", "--all"]);
    let (is_done, said) = commit(&[]);
    assert!(is_done, "{said}");
}

#[test]
fn reads_the_nest_app() {
    let sample = Sample::new("cli-nest");
    let answer = sample.json(&["routes"]);
    let known: BTreeSet<_> = labels("routes")
        .iter()
        .map(|route| format!("{} {}", text(route, "method"), text(route, "path")))
        .collect();
    let routes = answer["routes"].as_array().unwrap().iter();
    let found: BTreeSet<_> = routes
        .map(|route| format!("{} {}", text(route, "method"), text(route, "path")))
        .collect();
    assert_eq!(found, known);

    let one = sample.ask(&["routes", "post", "ORDERS"]);
    assert_eq!(one.output.lines().count(), 1, "{}", one.output);
    assert!(
        one.output
            .starts_with("POST /orders  OrdersController.place")
    );
    let gateway = sample.ask(&["providers", "PAYMENT"]).output;
    assert!(gateway.starts_with("PAYMENT_GATEWAY = CardGateway in OrdersModule"));
    assert!(gateway.contains("used by: OrdersService"));
    let modules = sample.ask(&["modules", "users"]).output;
    assert!(modules.contains("\n  exports: UsersService\n"), "{modules}");
}

#[test]
fn writes_only_after_a_yes_and_can_undo_it() {
    let sample = Sample::new("cli-rename");
    let label = &labels("renames")[0];
    let (place, name) = (text(label, "declaration"), text(label, "to"));
    let rename = ["rename", place, name];

    let piped = sample.ask(&rename);
    assert_eq!(piped.code, Some(1));
    assert!(piped.output.contains("+  getOne(id: number): User {"));
    assert!(piped.errors.contains("Nothing was written"));
    sample.assert_untouched();

    for refusal in ["n\n", "\n", "\u{4}"] {
        let said = sample.ask_and_type(&rename, refusal);
        assert_eq!(said.code, Some(1), "{said:?}");
        assert!(said.output.contains("Write it?"), "{said:?}");
        sample.assert_untouched();
    }
    let json = sample.ask_and_type(&["rename", place, name, "--json"], "y\n");
    assert_eq!(json.code, Some(1));
    sample.assert_untouched();

    let said = sample.ask_and_type(&rename, "y\n");
    assert_eq!(said.code, Some(0), "{said:?}");
    for (place, code) in label["lines"].as_object().unwrap() {
        assert_eq!(sample.line(place), code.as_str().unwrap());
    }
    assert_eq!(sample.ask(&["impact"]).code, Some(0));

    assert_eq!(sample.ask(&["undo"]).code, Some(1));
    assert!(!sample.git(&["status", "--porcelain"]).is_empty());
    assert_eq!(sample.ask_and_type(&["undo"], "y\n").code, Some(0));
    sample.assert_untouched();
}
