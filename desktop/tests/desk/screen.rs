use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext, Window, px, size,
};
use knockon_desktop::agent::Entry;
use knockon_desktop::window::{self, Desk};

use crate::sandbox::Sandbox;

const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The window as somebody in front of it uses it.
pub struct Screen {
    window: AnyWindowHandle,
    desk: Entity<Desk>,
    cx: TestAppContext,
}

impl Screen {
    pub fn open(sandbox: &Sandbox, cx: &mut TestAppContext) -> Self {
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

    pub fn see<R>(&mut self, look: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.run_until_parked();
        let seen = self
            .cx
            .update_window(self.window, |_, window, cx| look(window, cx));
        seen.unwrap()
    }

    pub fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.see(|window, _| {
            let found = window.try_find(id)?;
            Some(found.label()?.to_string())
        })
    }

    pub fn wait_for(&mut self, what: &str, mut is_there: impl FnMut(&mut Self) -> bool) {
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
    pub fn wait_for_verdict(&mut self) {
        self.wait_for("verdict", |screen| {
            let desk = &screen.desk;
            let is_running = desk.read_with(&screen.cx, |desk, _| desk.story().is_running());
            !is_running && screen.label("accept").as_deref() == Some("Accept anyway")
        });
    }

    pub fn mode(&mut self) -> String {
        self.label("mode").unwrap()
    }

    pub fn switch(&mut self) {
        self.see(|window, cx| window.press("shift-tab", cx));
    }

    pub fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.see(|window, cx| window.click(id, cx));
    }

    pub fn press(&mut self, key: &str) {
        self.see(|window, cx| window.press(key, cx));
    }

    pub fn wait_for_button(&mut self, id: &'static str) {
        self.wait_for(id, |screen| screen.label(id).is_some());
    }

    pub fn type_text(&mut self, text: &str) {
        self.see(|window, cx| window.input(text, cx));
    }

    pub fn write(&mut self, text: &str) {
        self.see(|window, cx| {
            window.input(text, cx);
            window.press("enter", cx);
        });
    }

    pub fn said(&mut self) -> Vec<Entry> {
        self.desk
            .read_with(&self.cx, |desk, _| desk.story().entries.clone())
    }

    /// Every row on the right, as it is read out.
    pub fn findings(&mut self) -> Vec<String> {
        let ids = (0..6).flat_map(|group| (0..20).map(move |row| group * 10_000 + row));
        let ids: Vec<usize> = ids.collect();
        ids.into_iter()
            .filter_map(|id| self.label(("found", id)))
            .collect()
    }
}

/// A part of the list of tasks. The first one that was made is number 0.
pub fn row(part: &'static str, number: usize) -> (&'static str, usize) {
    (part, number)
}

/// One of the answers to a question of the agent.
pub fn choice(number: usize) -> (&'static str, usize) {
    ("choice", number)
}
