use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext, Window, px, size,
};
use knockon_desktop::agent::Entry;
use knockon_desktop::window::{self, Desk};

use crate::sandbox::{SERVICE, Sandbox};

const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The window as somebody in front of it uses it.
struct Screen {
    window: AnyWindowHandle,
    desk: Entity<Desk>,
    cx: TestAppContext,
}

impl Screen {
    fn open(sandbox: &Sandbox, cx: &mut TestAppContext) -> Self {
        // The engine and the agent are real programs, so waiting for them is fine.
        cx.executor().allow_parking();
        cx.update(window::init);
        let mut desk = None;
        let window = cx.open_window(size(px(1440.), px(880.)), |window, cx| {
            let view = cx.new(|cx| Desk::new(sandbox.opened(), window, cx));
            desk = Some(view.clone());
            Root::new(view, window, cx)
        });
        Self {
            window: window.into(),
            desk: desk.unwrap(),
            cx: cx.clone(),
        }
    }

    fn see<R>(&mut self, look: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.run_until_parked();
        let seen = self
            .cx
            .update_window(self.window, |_, window, cx| look(window, cx));
        seen.unwrap()
    }

    fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.see(|window, _| {
            let found = window.try_find(id)?;
            Some(found.label()?.to_string())
        })
    }

    fn wait_for(&mut self, what: &str, mut is_there: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + LONGEST_WAIT;
        loop {
            self.cx.run_until_parked();
            if is_there(self) {
                return;
            }
            let said = self.said();
            assert!(
                Instant::now() < end,
                "still no {what}. The agent said: {said:?}"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The buttons are off for as long as the agent works.
    fn wait_for_verdict(&mut self) {
        self.wait_for("verdict", |screen| {
            let desk = &screen.desk;
            let is_running = desk.read_with(&screen.cx, |desk, _| desk.story().is_running());
            !is_running && screen.label("accept").as_deref() == Some("Accept anyway")
        });
    }

    fn mode(&mut self) -> String {
        self.label("mode").unwrap()
    }

    fn switch(&mut self) {
        self.see(|window, cx| window.press("shift-tab", cx));
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.see(|window, cx| window.click(id, cx));
    }

    fn write(&mut self, text: &str) {
        self.see(|window, cx| {
            window.input(text, cx);
            window.press("enter", cx);
        });
    }

    fn said(&mut self) -> Vec<Entry> {
        self.desk
            .read_with(&self.cx, |desk, _| desk.story().entries.clone())
    }

    /// Every row on the right, as it is read out.
    fn findings(&mut self) -> Vec<String> {
        let ids = (0..6).flat_map(|group| (0..20).map(move |row| group * 10_000 + row));
        let ids: Vec<usize> = ids.collect();
        ids.into_iter()
            .filter_map(|id| self.label(("found", id)))
            .collect()
    }
}

#[gpui_kit::test]
fn work_reaches_the_project_only_after_a_yes(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("yes");
    fs::write(sandbox.project().join("mine.ts"), "export {};\n").unwrap();
    let (before, status) = (sandbox.service(), sandbox.git(&["status", "--porcelain"]));
    let mut screen = Screen::open(&sandbox, cx);
    screen.write(&format!("edit {SERVICE}"));

    // The edit of the copy needs no question, the command does.
    screen.wait_for("question", |screen| screen.label(choice(0)).is_some());
    assert_eq!(screen.label(choice(0)).unwrap(), "Yes");
    assert_eq!(screen.label(choice(1)).unwrap(), "No");
    assert_eq!(screen.label(choice(2)), None, "a lasting yes is offered");
    let copy = sandbox.copies().join("project-1");
    let copied = fs::read_to_string(copy.join(SERVICE)).unwrap();
    assert!(copied.contains("findById"));
    assert!(copy.join("mine.ts").exists());
    assert_eq!(sandbox.service(), before);
    screen.click(choice(1));

    // The caller in another module is in no patch, and still found.
    screen.wait_for_verdict();
    let findings = screen.findings();
    for place in [
        "src/modules/orders/services/orders.ts:19",
        "users/controllers/users.ts:15",
    ] {
        let is_found = findings.iter().any(|row| row.ends_with(place));
        assert!(is_found, "{place} is not in {findings:?}");
    }
    let said = format!("{:?}", screen.said());
    assert!(said.contains("Mode default."), "{said}");
    assert!(said.contains("The answer was no."), "{said}");
    assert_eq!(sandbox.service(), before);
    assert_eq!(sandbox.git(&["status", "--porcelain"]), status);

    screen.click("accept");
    screen.wait_for("way back", |screen| screen.label("undo").is_some());
    assert_eq!(sandbox.service(), copied);
    assert!(sandbox.project().join("mine.ts").exists());

    screen.click("undo");
    screen.wait_for("patch", |screen| screen.label("accept").is_some());
    assert_eq!(sandbox.service(), before);
    assert_eq!(sandbox.git(&["status", "--porcelain"]), status);

    // Once is not enough to lose the work.
    screen.click("discard");
    assert_eq!(screen.label("discard").unwrap(), "Really discard?");
    assert!(copy.exists());
    screen.click("discard");
    screen.wait_for("empty folder", |_| !copy.exists());
    assert_eq!(sandbox.git(&["worktree", "list"]).lines().count(), 1);
    assert_eq!(sandbox.git(&["status", "--porcelain"]), status);
}

#[gpui_kit::test]
fn a_patch_that_no_longer_fits_is_refused(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("conflict");
    let mut screen = Screen::open(&sandbox, cx);
    screen.write(&format!("edit {SERVICE}"));
    screen.wait_for("question", |screen| screen.label(choice(0)).is_some());
    screen.click(choice(0));
    screen.wait_for_verdict();

    // Meanwhile the user changed the same line.
    let mine = sandbox.service().replace("findOne(id", "findUser(id");
    fs::write(sandbox.project().join(SERVICE), &mine).unwrap();
    screen.click("accept");
    screen.wait_for("refusal", |screen| {
        let said = screen.said();
        matches!(said.last(), Some(Entry::Note(note)) if note.starts_with("Nothing was written"))
    });
    assert_eq!(sandbox.service(), mine);
    assert_eq!(screen.label("undo"), None);
}

#[gpui_kit::test]
fn work_that_the_window_has_not_seen_survives_quitting(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("quit");
    let mut screen = Screen::open(&sandbox, cx);
    screen.write("edit nothing.ts");
    screen.wait_for("question", |screen| screen.label(choice(0)).is_some());
    let written = sandbox.copies().join("project-1/late.ts");
    fs::write(&written, "export {};\n").unwrap();
    cx.quit();
    assert!(written.exists());
}

#[gpui_kit::test]
fn a_copy_without_work_goes_away(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("empty");
    let mut screen = Screen::open(&sandbox, cx);
    screen.write("edit nothing.ts");
    screen.wait_for("question", |screen| screen.label(choice(0)).is_some());
    cx.quit();
    assert!(!sandbox.copies().join("project-1").exists());
}

#[gpui_kit::test]
fn the_mode_on_the_screen_is_the_one_in_effect(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("modes");
    let mut screen = Screen::open(&sandbox, cx);
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push(screen.mode());
        screen.switch();
    }
    assert_eq!(seen, ["Manual", "Accept edits", "Plan", "Auto", "Manual"]);

    // This agent has no such mode and falls back to another.
    screen.switch();
    screen.switch();
    assert_eq!(screen.mode(), "Auto");
    screen.write("edit nothing.ts");
    screen.wait_for("question", |screen| screen.label(choice(0)).is_some());
    assert_eq!(screen.mode(), "Accept edits");
    assert!(format!("{:?}", screen.said()).contains("Mode acceptEdits."));

    // It refuses to plan, so nothing changes.
    screen.switch();
    screen.wait_for("refusal", |screen| {
        let said = screen.said();
        matches!(said.last(), Some(Entry::Note(note)) if note == "Still in Accept edits: not now")
    });
    assert_eq!(screen.mode(), "Accept edits");
}

#[gpui_kit::test]
fn a_hidden_panel_comes_back_for_a_question(cx: &mut TestAppContext) {
    let sandbox = Sandbox::new("panels");
    let mut screen = Screen::open(&sandbox, cx);
    let press = |screen: &mut Screen, key: &str| {
        let key = key.to_owned();
        screen.see(move |window, cx| window.press(&key, cx));
    };
    press(&mut screen, "alt-1");
    assert_eq!(screen.label("mode"), None);
    // The text box had the keyboard, and the keys still work without it.
    press(&mut screen, "alt-1");
    assert!(screen.label("mode").is_some());

    screen.write(&format!("edit {SERVICE}"));
    press(&mut screen, "alt-1");
    assert_eq!(screen.label("mode"), None);
    screen.wait_for("question", |screen| screen.label(choice(1)).is_some());
    screen.click(choice(1));

    screen.wait_for_verdict();
    let found = screen.findings().len();
    screen.click("New errors");
    assert!(screen.findings().len() < found, "nothing was folded");
    screen.click("New errors");
    assert_eq!(screen.findings().len(), found);
    screen.click("What breaks");
    assert!(screen.findings().is_empty());
}

/// One of the answers to a question of the agent.
fn choice(number: usize) -> (&'static str, usize) {
    ("choice", number)
}
