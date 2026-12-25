//! Small edits in the window. Larger ones happen in the user's own editor.

use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{Editor as CodeEditor, EditorState, InputEvent, Position};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Styled as _, Subscription, Window, div,
};

use super::frame::icon;
use super::side::Whose;
use super::task::Task;
use super::{Desk, LeaveFile, SaveFile};
use crate::findings::Row;
use crate::text_file::{Saved, TextFile};

/// A file that is open for editing.
pub struct Edit {
    /// From the root of the project or the copy.
    pub file: String,
    on_disk: TextFile,
    editor: Entity<EditorState>,
    /// The text as it is on disk.
    saved: String,
    pub is_unsaved: bool,
    question: Option<Question>,
    _typing: Subscription,
}

/// Something that has to be decided before anything else happens to the text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Question {
    Unsaved,
    ChangedMeanwhile,
    Failed(String),
}

impl Edit {
    fn open(
        whose: Whose,
        root: &Path,
        file: &str,
        window: &mut Window,
        cx: &mut Context<Desk>,
    ) -> Result<Self, String> {
        let (on_disk, text) = TextFile::open(root, file)?;
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language(file))
                .folding(false)
                .default_value(text.clone())
        });
        let typing = cx.subscribe(&editor, move |desk, _, event, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(edit) = desk.edit_mut(whose)
            {
                // The window is only drawn again when something outside of the text changed.
                if edit.compare(cx) {
                    cx.notify();
                }
            }
        });
        Ok(Self {
            file: file.to_owned(),
            on_disk,
            editor,
            saved: text,
            is_unsaved: false,
            question: None,
            _typing: typing,
        })
    }

    /// Whether the text differs from the disk, and gives whether that is new.
    fn compare(&mut self, cx: &Context<Desk>) -> bool {
        let text = self.editor.read(cx).text();
        let was_unsaved = self.is_unsaved;
        self.is_unsaved = text.len() != self.saved.len() || *text != *self.saved.as_str();
        if !self.is_unsaved {
            self.question = None;
        }
        self.is_unsaved != was_unsaved
    }

    fn go_to(&self, line: usize, window: &mut Window, cx: &mut Context<Desk>) {
        let line = u32::try_from(line.saturating_sub(1)).unwrap_or(0);
        self.editor.update(cx, |editor, cx| {
            editor.set_cursor_position(Position::new(line, 0), window, cx);
        });
    }

    fn line(&self, cx: &Context<Desk>) -> usize {
        self.editor.read(cx).cursor_position().line as usize + 1
    }

    fn save(&mut self, over_theirs: bool, cx: &Context<Desk>) -> bool {
        let text = self.editor.read(cx).value().to_string();
        let saved = if over_theirs {
            self.on_disk.overwrite(&text).map(|()| Saved::Yes)
        } else {
            self.on_disk.save(&text)
        };
        self.question = match saved {
            Ok(Saved::Yes) => {
                self.saved = text;
                self.is_unsaved = false;
                None
            }
            Ok(Saved::ChangedMeanwhile) => Some(Question::ChangedMeanwhile),
            Err(error) => Some(Question::Failed(format!("Not saved: {error}"))),
        };
        self.question.is_none()
    }

    /// Takes the text from the disk, and leaves the cursor and the focus where they are.
    fn read_again(&mut self, root: &Path, window: &mut Window, cx: &mut Context<Desk>) {
        let (on_disk, text) = match TextFile::open(root, &self.file) {
            Ok(opened) => opened,
            Err(reason) => {
                self.question = Some(Question::Failed(reason));
                return;
            }
        };
        let focused = window.focused(cx);
        self.editor.update(cx, |editor, cx| {
            let place = editor.cursor_position();
            editor.set_value(text.clone(), window, cx);
            editor.set_cursor_position(place, window, cx);
        });
        if let Some(focused) = focused {
            focused.focus(window, cx);
        }
        self.on_disk = on_disk;
        self.saved = text;
        self.is_unsaved = false;
        self.question = None;
    }

    /// Marks the lines that broke. They no longer fit once somebody types.
    pub fn mark<'a>(&self, rows: impl Iterator<Item = &'a Row>, cx: &mut Context<Desk>) {
        if self.is_unsaved {
            return;
        }
        let lines: Vec<_> = self.saved.lines().collect();
        let marks = rows.filter(|row| row.file == self.file).filter_map(|row| {
            let index = row.line.checked_sub(1)?;
            let line = lines.get(index)?;
            let start = line.len() - line.trim_start().len();
            let at = |column: usize| {
                let units = line[..column].encode_utf16().count();
                Some(Position::new(
                    u32::try_from(index).ok()?,
                    u32::try_from(units).ok()?,
                ))
            };
            let mark = Diagnostic::new(at(start)?..at(line.len())?, row.text.clone());
            Some(mark.with_severity(DiagnosticSeverity::Error))
        });
        let marks: Vec<_> = marks.collect();
        self.editor.update(cx, |editor, cx| {
            if let Some(shown) = editor.diagnostics_mut() {
                shown.clear();
                shown.extend(marks);
                cx.notify();
            }
        });
    }
}

impl Desk {
    fn edit_mut(&mut self, whose: Whose) -> Option<&mut Edit> {
        self.side_mut(whose)?.edit.as_mut()
    }

    /// Opens a file of the shown side at a line, unless another one waits to be saved.
    pub(super) fn edit(
        &mut self,
        file: &str,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let whose = self.shown;
        if self.edit_mut(whose).is_none_or(|edit| edit.file != file) {
            if !self.put_away(cx) {
                return;
            }
            let root = self.side().root.clone();
            let edit = match Edit::open(whose, &root, file, window, cx) {
                Ok(edit) => edit,
                Err(reason) => {
                    self.trouble = Some(reason);
                    return;
                }
            };
            if let Some(side) = self.side_mut(whose) {
                edit.mark(side.findings.errors(), cx);
                side.edit = Some(edit);
            }
        }
        self.trouble = None;
        if let Some(edit) = &self.side().edit {
            edit.go_to(line, window, cx);
        }
    }

    /// Opens what is on the screen now.
    pub(super) fn edit_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((file, line)) = self.shown_place(cx) {
            self.edit(&file, line, window, cx);
        }
    }

    /// Goes to something that was found: in the open file, in the edits, or in the file it is in.
    pub(super) fn open_row(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .side()
            .edit
            .as_ref()
            .is_some_and(|edit| edit.file == row.file)
        {
            self.edit(&row.file, row.line, window, cx);
        } else if self.put_away(cx)
            && let Some(side) = self.side_mut(self.shown)
        {
            side.open(row, cx);
        }
    }

    fn shown_place(&self, cx: &Context<Self>) -> Option<(String, usize)> {
        let side = self.side();
        if let Some(edit) = &side.edit {
            return Some((edit.file.clone(), edit.line(cx)));
        }
        if let Some(source) = &side.source {
            return Some((source.row.file.clone(), source.row.line));
        }
        side.top_place(cx)
    }

    /// Closes the open file. Unsaved text asks first and stays.
    pub(super) fn put_away(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let Some(side) = self.side_mut(self.shown) else {
            return true;
        };
        match &mut side.edit {
            Some(edit) if edit.is_unsaved => {
                edit.question.get_or_insert(Question::Unsaved);
                false
            }
            _ => {
                side.edit = None;
                true
            }
        }
    }

    pub(super) fn leave_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Going back a second time answers the question with "stay here".
        if let Some(edit) = self.edit_mut(self.shown)
            && edit.question.take().is_some()
        {
            cx.notify();
            return;
        }
        if self.put_away(cx) {
            self.focus.focus(window, cx);
        }
    }

    pub(super) fn save_file(&mut self, over_theirs: bool, cx: &mut Context<Self>) -> bool {
        cx.notify();
        // Both write into the same folder, so one waits for the other.
        let is_busy =
            self.is_writing || matches!(self.shown, Whose::Agent(_)) && self.task().is_working;
        let Some(side) = self.side_mut(self.shown) else {
            return true;
        };
        let Some(edit) = &mut side.edit else {
            return true;
        };
        if is_busy {
            let why = "Not saved: other changes are being written, so try again";
            edit.question = Some(Question::Failed(why.to_owned()));
            return false;
        }
        let is_saved = edit.save(over_theirs, cx);
        side.look();
        is_saved
    }

    fn drop_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(side) = self.side_mut(self.shown) {
            side.edit = None;
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn take_theirs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.side().root.clone();
        if let Some(edit) = self.edit_mut(self.shown) {
            edit.read_again(&root, window, cx);
        }
        cx.notify();
    }

    /// Shows what others wrote into an open file, unless there is unsaved text in it.
    pub(super) fn refresh(&mut self, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.side_mut(whose).map(|side| side.root.clone()) else {
            return;
        };
        let Some(edit) = self.edit_mut(whose) else {
            return;
        };
        if !edit.is_unsaved && edit.on_disk.has_changed() {
            edit.read_again(&root, window, cx);
        }
    }

    /// Goes to a file with unsaved text, if there is any.
    pub(super) fn show_unsaved(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.yours.is_unsaved() {
            self.show(Whose::Yours, cx);
        } else if let Some(index) = self.tasks.iter().position(Task::is_unsaved) {
            if index != self.current {
                self.go_to(index, window, cx);
            }
            self.show(Whose::Agent(self.task().id), cx);
        } else {
            return false;
        }
        self.put_away(cx);
        true
    }

    /// Hands the file on the screen to the user's own editor.
    pub(super) fn open_outside(&mut self, cx: &mut Context<Self>) {
        let is_unsaved = self.side().is_unsaved();
        if is_unsaved {
            // The other editor would show an older text.
            self.put_away(cx);
            return;
        }
        if let Some((file, line)) = self.shown_place(cx) {
            self.start_editor(&file, line, cx);
        }
    }

    pub(super) fn start_editor(&mut self, file: &str, line: usize, cx: &mut Context<Self>) {
        cx.notify();
        let Some(editor) = &self.project.programs.editor else {
            let what = "No editor with a window was found";
            self.trouble = Some(format!("{what}. Set VISUAL to yours, for example to code"));
            return;
        };
        let path = self.side().root.join(file);
        let mut command = editor.command(&path, u32::try_from(line).unwrap_or(1));
        self.trouble = start(&mut command, &self.side().root)
            .err()
            .map(|error| format!("{} didn't start: {error}", editor.name()));
    }

    /// The open file, in place of the changes.
    pub(super) fn editing(&self, edit: &Edit, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .size_full()
            .key_context("OpenFile")
            .on_action(cx.listener(|desk, _: &SaveFile, _, cx| {
                desk.save_file(false, cx);
            }))
            .on_action(cx.listener(|desk, _: &LeaveFile, window, cx| {
                desk.leave_file(window, cx);
            }))
            .child(self.edit_bar(edit, cx))
            .child(
                div().flex_1().min_h_0().child(
                    CodeEditor::new(&edit.editor)
                        .appearance(false)
                        .bordered(false)
                        .h_full(),
                ),
            )
            .into_any_element()
    }

    fn edit_bar(&self, edit: &Edit, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let choices = match &edit.question {
            Some(question) => self.choices(question, cx),
            None => self.edit_buttons(edit, cx),
        };
        h_flex()
            .flex_none()
            .h_9()
            .px_2()
            .gap_2()
            .child(
                Button::new("back")
                    .xsmall()
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .label("Changes")
                    .on_click(cx.listener(|desk, _, window, cx| desk.leave_file(window, cx))),
            )
            .child(div().min_w_0().truncate().child(edit.file.clone()))
            .when(edit.is_unsaved, |bar| {
                let dot = div().size_1p5().flex_none().rounded_full();
                bar.child(dot.bg(cx.theme().warning))
            })
            .child(div().flex_1())
            .child(choices)
    }

    fn edit_buttons(&self, edit: &Edit, cx: &mut Context<Self>) -> AnyElement {
        let outside = self.project.programs.editor.as_ref().map(|editor| {
            Button::new("open-outside")
                .xsmall()
                .ghost()
                .icon(icon("external-link"))
                .label(format!("Open in {}", editor.name()))
                .tooltip("Shift+F4")
                .on_click(cx.listener(|desk, _, _, cx| desk.open_outside(cx)))
        });
        let save = edit.is_unsaved.then(|| {
            Button::new("save")
                .xsmall()
                .primary()
                .label("Save")
                .tooltip("Ctrl+S")
                .on_click(cx.listener(|desk, _, _, cx| {
                    desk.save_file(false, cx);
                }))
        });
        let buttons = h_flex().flex_none().gap_2();
        buttons.children(outside).children(save).into_any_element()
    }

    fn choices(&self, question: &Question, cx: &mut Context<Self>) -> AnyElement {
        let button = |id: &'static str, label: &'static str| Button::new(id).xsmall().label(label);
        let (says, choices) = match question {
            Question::Unsaved => (
                "This file isn't saved".to_owned(),
                vec![
                    button("dont-save", "Don't save")
                        .ghost()
                        .on_click(cx.listener(|desk, _, window, cx| desk.drop_edit(window, cx))),
                    button("save-first", "Save").primary().on_click(cx.listener(
                        |desk, _, window, cx| {
                            if desk.save_file(false, cx) {
                                desk.drop_edit(window, cx);
                            }
                        },
                    )),
                ],
            ),
            Question::ChangedMeanwhile => (
                "Somebody else changed this file".to_owned(),
                vec![
                    button("take-theirs", "Take theirs")
                        .ghost()
                        .on_click(cx.listener(|desk, _, window, cx| desk.take_theirs(window, cx))),
                    button("keep-mine", "Write mine over it")
                        .ghost()
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.save_file(true, cx);
                        })),
                ],
            ),
            Question::Failed(reason) => (
                reason.clone(),
                vec![
                    button("try-again", "Try again")
                        .ghost()
                        .on_click(cx.listener(|desk, _, _, cx| {
                            desk.save_file(false, cx);
                        })),
                ],
            ),
        };
        h_flex()
            .flex_none()
            .gap_2()
            .child(div().text_color(cx.theme().warning).child(says))
            .children(choices)
            .into_any_element()
    }
}

fn start(command: &mut Command, folder: &Path) -> std::io::Result<()> {
    command.current_dir(folder).stdin(Stdio::null());
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Waiting for it keeps a closed editor from staying behind as a zombie.
    thread::spawn(move || child.wait());
    Ok(())
}

fn language(file: &str) -> &'static str {
    match file.rsplit('.').next() {
        Some("ts" | "mts" | "cts" | "js" | "mjs" | "cjs") => "typescript",
        Some("tsx" | "jsx") => "tsx",
        Some("json") => "json",
        _ => "text",
    }
}
