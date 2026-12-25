//! What happens between asking for a refactoring and having it written.

use std::path::Path;

use knockon_protocol::{Applied, Failure, Location, Query, Signature};

use crate::app::{App, Message, Page};
use crate::dialogs::{Dialog, MoveDialog, RenameDialog};
use crate::effect::Effect;
use crate::questions::Topic;
use crate::screens::{PreviewPage, SignaturePage};
use crate::text::count;

impl App {
    pub fn ask_name(&mut self, name: String, place: Location) {
        self.dialog = Some(Dialog::Rename(RenameDialog::new(name, place)));
    }

    pub fn ask_path(&mut self, file: &Path) {
        match file.strip_prefix(&self.root) {
            Ok(file) => {
                let dialog = MoveDialog::new(self.root.clone(), file.to_owned());
                self.dialog = Some(Dialog::Move(dialog));
            }
            Err(_) => {
                let reason = "This file isn't part of the project".to_owned();
                self.message = Some(Message::Problem(reason));
            }
        }
    }

    pub fn preview(&mut self, title: String, query: Query) -> Vec<Effect> {
        self.close_preview();
        let page = PreviewPage::new(title, query.clone());
        self.pages.push(Page::Preview(Box::new(page)));
        vec![Effect::Ask(Topic::Plan, query)]
    }

    pub fn open_preview(&mut self) -> Option<&mut PreviewPage> {
        match self.pages.last_mut() {
            Some(Page::Preview(page)) => Some(page),
            _ => None,
        }
    }

    pub fn close_preview(&mut self) {
        self.pages.pop_if(|page| matches!(page, Page::Preview(_)));
    }

    pub fn show_signature(&mut self, signature: Signature) {
        // The user may have gone somewhere else since.
        if matches!(self.pages.last(), Some(Page::Code(_))) {
            let page = SignaturePage::new(signature);
            self.pages.push(Page::Signature(page));
        }
    }

    pub fn show_failed_plan(&mut self, failure: Failure) {
        match self.open_preview() {
            Some(page) if page.has_plan() => page.fail_check(failure.message),
            _ => {
                self.close_preview();
                self.message = Some(Message::Problem(failure.message));
            }
        }
    }

    // The code is no longer what the plan was made for, so a new one is needed.
    pub fn show_failed_write(&mut self, failure: Failure) -> Vec<Effect> {
        self.message = Some(Message::Problem(failure.message));
        let effect = self.open_preview().map(|page| page.restart());
        effect.into_iter().collect()
    }

    /// The daemon went away while it was writing. It may or may not have finished.
    pub fn lose_write(&mut self) {
        if !self.questions.drop(Topic::Apply).is_empty() {
            self.close_preview();
            self.message = Some(Message::Problem(UNKNOWN_WRITE.to_owned()));
        }
    }

    pub fn show_applied(&mut self, applied: &Applied) -> Vec<Effect> {
        self.close_preview();
        self.pages.pop_if(|page| matches!(page, Page::Signature(_)));
        if let Some((from, to)) = &applied.moved {
            let (from, to) = (self.root.join(from), self.root.join(to));
            for page in &mut self.pages {
                match page {
                    Page::Code(page) => page.follow(&from, &to),
                    Page::Places(page) => page.follow(&from, &to),
                    Page::Blame(_) | Page::Preview(_) | Page::Signature(_) | Page::Run => {}
                }
            }
        }
        let files = count(applied.files as usize, "file");
        let text = format!("{}: {files} written. U undoes it", applied.title);
        self.message = Some(Message::Done(text));
        self.refresh()
    }
}

const UNKNOWN_WRITE: &str =
    "The daemon stopped while it was writing. Look at your changes before you go on.";
