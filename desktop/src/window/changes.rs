use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{
    Diff, DiffChangeIndicator, DiffDecoration, DiffHunkSeparator, DiffLineRange, DiffSide,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};

use super::Desk;
use super::frame::icon;
use super::side::{Side, Source, Whose};

impl Desk {
    pub(super) fn changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let side = self.side();
        let content = match &side.source {
            Some(source) => self.source(source, cx),
            None if side.patch.files.is_empty() => self.no_changes(cx),
            None => edits(side, cx),
        };
        v_flex()
            .size_full()
            .min_w_0()
            .child(self.tabs(cx))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (added, removed) = self.side().line_counts();
        let agent = self.task().side();
        let whose = Whose::Agent(self.task().id);
        h_flex()
            .h_9()
            .flex_none()
            .pr_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(agent.map(|side| self.tab(whose, "Claude's changes", side, cx)))
            .child(self.tab(Whose::Yours, "Your changes", &self.yours, cx))
            .when(added + removed > 0, |bar| {
                bar.child(
                    h_flex()
                        .ml_2()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .text_color(cx.theme().success)
                                .child(format!("+{added}")),
                        )
                        .child(
                            div()
                                .text_color(cx.theme().danger)
                                .child(format!("−{removed}")),
                        ),
                )
            })
            .child(div().flex_1())
            .children(self.decision(cx))
    }

    fn tab(
        &self,
        whose: Whose,
        name: &'static str,
        side: &Side,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_shown = self.shown == whose;
        let files = side.patch.files.len();
        h_flex()
            .id(name)
            .h_full()
            .px_3()
            .gap_2()
            .text_color(cx.theme().muted_foreground)
            // Always there, so that the text stays in its place.
            .border_b_2()
            .border_color(cx.theme().transparent)
            .when(is_shown, |tab| {
                tab.border_color(cx.theme().primary)
                    .text_color(cx.theme().foreground)
            })
            .when(!is_shown, |tab| tab.hover(|tab| tab.bg(cx.theme().muted)))
            .child(icon("file-diff").small())
            .child(name)
            .when(files > 0, |tab| {
                tab.child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(files.to_string()),
                )
            })
            .on_click(cx.listener(move |desk, _, _, cx| desk.show(whose, cx)))
    }

    /// Take the work over or not.
    fn decision(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let task = self.task();
        let side = task.side().filter(|_| self.shown != Whose::Yours)?;
        let is_busy = !task.is_idle() || self.is_writing;
        if task.is_taken() {
            let undo = Button::new("undo").small().ghost().label("Undo");
            let undo = undo.disabled(is_busy);
            return Some(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Accepted"),
                    )
                    .child(undo.on_click(cx.listener(|desk, _, _, cx| desk.undo(cx))))
                    .into_any_element(),
            );
        }
        if side.patch.files.is_empty() {
            return None;
        }
        if !task.clashes.is_empty() {
            return Some(self.clash(is_busy, cx));
        }
        let accept = match (side.is_checked(), side.findings.broken) {
            (true, 0) => "Accept",
            (true, _) => "Accept anyway",
            (false, _) => "Accept unchecked",
        };
        Some(
            h_flex()
                .gap_2()
                .child(self.discard_button(is_busy, cx))
                .child(
                    Button::new("accept")
                        .small()
                        .primary()
                        .label(accept)
                        .disabled(is_busy)
                        .on_click(cx.listener(|desk, _, _, cx| desk.accept(cx))),
                )
                .into_any_element(),
        )
    }

    fn discard_button(&self, is_busy: bool, cx: &mut Context<Self>) -> Button {
        let label = if self.task().is_sure {
            "Really discard?"
        } else {
            "Discard"
        };
        Button::new("discard")
            .small()
            .ghost()
            .label(label)
            .disabled(is_busy)
            .on_click(cx.listener(|desk, _, window, cx| desk.discard(window, cx)))
    }

    /// The project went on, and the work no longer fits.
    fn clash(&self, is_busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let files = self.task().clashes.iter();
        let files: Vec<_> = files.map(|file| file.display().to_string()).collect();
        let hint = format!(
            "Your project changed the same lines in {}",
            files.join(", ")
        );
        h_flex()
            .gap_2()
            .child(self.discard_button(is_busy, cx))
            .child(
                Button::new("merge")
                    .small()
                    .primary()
                    .label("Let Claude merge")
                    .tooltip(hint)
                    .disabled(is_busy)
                    .on_click(cx.listener(|desk, _, _, cx| desk.merge(cx))),
            )
            .into_any_element()
    }

    fn no_changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = match self.shown {
            Whose::Yours => "Nothing is changed since your last commit.",
            Whose::Agent(_) if self.task().is_taken() => "Everything is in your project now.",
            Whose::Agent(_) => "No file is changed yet.",
        };
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(text)
            .into_any_element()
    }

    /// A place in a file that nobody edited, but that broke.
    fn source(&self, source: &Source, cx: &mut Context<Self>) -> AnyElement {
        let row = &source.row;
        let range = DiffLineRange::new(row.file.clone(), DiffSide::Modified, row.line, row.line);
        let mark = DiffDecoration::new(range).with_background(cx.theme().danger.opacity(0.16));
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .h_9()
                    .px_2()
                    .gap_2()
                    .text_sm()
                    .child(
                        Button::new("back")
                            .xsmall()
                            .ghost()
                            .icon(IconName::ArrowLeft)
                            .label("Changes")
                            .on_click(cx.listener(|desk, _, _, cx| desk.close_source(cx))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from(row.text.clone())),
                    ),
            )
            .child(
                Diff::new(&source.diff)
                    .decorations([mark])
                    .border_0()
                    .flex_1()
                    .min_h_0()
                    .w_full(),
            )
            .into_any_element()
    }

    fn close_source(&mut self, cx: &mut Context<Self>) {
        if let Some(side) = self.side_mut(self.shown) {
            side.source = None;
        }
        cx.notify();
    }
}

fn edits(side: &Side, _: &mut Context<Desk>) -> AnyElement {
    let (rows, annotations) = side.annotations();
    let ids: Vec<_> = annotations
        .iter()
        .map(|broken| broken.id().clone())
        .collect();
    Diff::new(&side.diff)
        .hunk_separator(DiffHunkSeparator::LineInfo)
        .change_indicator(DiffChangeIndicator::Bars)
        .annotations(annotations)
        .render_annotation(move |annotation, _, cx| {
            let index = ids.iter().position(|id| id == annotation.id());
            let row = index.and_then(|index| rows.get(index));
            div()
                .px_3()
                .py_1()
                .text_sm()
                .text_color(cx.theme().danger)
                .children(row.map(|row| SharedString::from(row.text.clone())))
        })
        .border_0()
        .size_full()
        .into_any_element()
}
