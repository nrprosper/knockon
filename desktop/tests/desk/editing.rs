use std::fs;

use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use knockon_desktop::agent::Entry;

use crate::sandbox::{CONTROLLER, SERVICE, Sandbox};
use crate::screen::{Screen, choice};

/// Opens the service, which has an edit of the user already.
fn open_service(sandbox: &Sandbox, cx: &mut TestAppContext) -> Screen {
    let text = format!("// Mine.\n{}", sandbox.service());
    fs::write(sandbox.project().join(SERVICE), text).unwrap();
    let mut screen = Screen::open(sandbox, cx);
    let pencil = format!("edit {SERVICE}");
    screen.wait_for("pencil", |screen| {
        screen.see(|window, _| window.try_find(pencil.clone()).is_some())
    });
    screen.click(pencil);
    screen
}

#[gpui_kit::test]
fn a_small_edit_is_saved_and_checked(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("edit");
    let mut screen = open_service(&sandbox, cx);
    let before = sandbox.service();
    screen.type_text("const wrong: string = 1;\n");
    screen.wait_for_button("save");
    assert_eq!(
        sandbox.service(),
        before,
        "nothing is written before a save"
    );

    screen.press("ctrl-s");
    let after = format!("const wrong: string = 1;\n{before}");
    assert_eq!(sandbox.service(), after);
    assert_eq!(screen.label("save"), None);
    let has_error = |screen: &mut Screen| {
        let rows = screen.findings();
        rows.iter().any(|row| row.contains("not assignable"))
    };
    screen.wait_for("error", has_error);

    // What another program writes shows up here, because nothing is unsaved.
    fs::write(sandbox.project().join(SERVICE), &before).unwrap();
    screen.wait_for("better verdict", |screen| !has_error(screen));
    screen.type_text("// Again.\n");
    screen.press("ctrl-s");
    assert!(sandbox.service().contains("// Again.\n"));
    assert!(!sandbox.service().contains("wrong"));
    screen.press("escape");
    assert_eq!(screen.label("back"), None);
}

#[gpui_kit::test]
fn unsaved_text_never_gets_lost_silently(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("unsaved");
    let mut screen = open_service(&sandbox, cx);
    screen.type_text("// Typed.\n");

    // Going back and quitting both ask first.
    for key in ["escape", "ctrl-q"] {
        screen.press(key);
        screen.wait_for_button("dont-save");
        screen.press("escape");
        assert_eq!(screen.label("dont-save"), None);
    }

    // The work of somebody else isn't written over either.
    fs::write(sandbox.project().join(SERVICE), "// Theirs.\n").unwrap();
    screen.press("ctrl-s");
    screen.wait_for_button("take-theirs");
    assert_eq!(sandbox.service(), "// Theirs.\n");
    screen.click("keep-mine");
    assert!(sandbox.service().starts_with("// Typed.\n// Mine."));
    screen.press("escape");
    assert_eq!(screen.label("back"), None);
}

#[gpui_kit::test]
fn an_edit_in_a_copy_goes_with_the_work(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("copy-edit");
    let mut screen = Screen::open(&sandbox, cx);
    screen.write(&format!("edit {SERVICE}"));
    screen.wait_for("question", |screen| screen.label(choice(0)).is_some());
    screen.click(choice(1));
    screen.wait_for_verdict();

    // From an error to the place, and from there to the fix.
    let is_there = |row: &String| row.contains("not exist") && row.contains(CONTROLLER);
    let row = screen.findings().iter().position(is_there).unwrap();
    screen.click(("found", row));
    screen.press("f4");
    screen.press("shift-end");
    let copy = sandbox.copies().join("project-1").join(CONTROLLER);
    let broken = fs::read_to_string(&copy).unwrap();
    let fixed = broken.replace("users.findOne(", "users.findById(");
    assert_ne!(broken, fixed);
    let line = fixed.lines().find(|line| line.contains("users.findById("));
    screen.type_text(line.unwrap());

    // Unsaved text isn't in the patch yet, so there is no accepting without it.
    screen.click("accept");
    screen.wait_for_button("save-first");
    assert!(!sandbox.service().contains("findById"));
    screen.click("save-first");
    assert_eq!(fs::read_to_string(&copy).unwrap(), fixed);
    screen.wait_for("better verdict", |screen| {
        !screen.findings().iter().any(is_there)
    });
    screen.wait_for_verdict();
    screen.click("accept");
    screen.wait_for_button("undo");
    let mine = fs::read_to_string(sandbox.project().join(CONTROLLER)).unwrap();
    assert_eq!(mine, fixed);
    assert!(matches!(screen.said().first(), Some(Entry::You(_))));
}

#[gpui_kit::test]
fn the_own_editor_opens_at_the_same_line(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("outside");
    let mut screen = open_service(&sandbox, cx);
    let label = screen.label("open-outside");
    assert_eq!(label.as_deref(), Some("Open in WebStorm"));

    // It would show an older text than the one on the screen.
    screen.type_text("// Typed.\n\n");
    screen.press("shift-f4");
    screen.wait_for_button("dont-save");
    screen.press("escape");
    screen.press("ctrl-s");
    screen.press("shift-f4");
    let file = sandbox.project().join(SERVICE);
    let wanted = format!("--line 3 {} ", file.display());
    screen.wait_for("editor", |_| sandbox.started_editor().is_some());
    assert_eq!(sandbox.started_editor().unwrap(), wanted);
}
