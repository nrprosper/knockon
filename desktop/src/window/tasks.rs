//! The tasks above the conversation, when there is more than one.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::Desk;
use super::frame::Tool;
use super::task::{Doing, Task};

impl Desk {
    pub(super) fn new_task_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("new-task")
            .small()
            .ghost()
            .icon(IconName::Plus)
            .tooltip("New task  Ctrl+N")
            .on_click(cx.listener(|desk, _, window, cx| desk.add_task(window, cx)))
    }

    /// Somebody waits for an answer in a place that isn't on the screen.
    pub(super) fn has_hidden_question(&self) -> bool {
        let is_open = self.is_open(Tool::Claude);
        let mut tasks = self.tasks.iter().enumerate();
        tasks.any(|(index, task)| {
            !task.permissions.is_empty() && !(is_open && index == self.current)
        })
    }

    pub(super) fn task_list(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.tasks.len() == 1 {
            return None;
        }
        let tasks = self.tasks.iter().enumerate();
        let rows: Vec<_> = tasks
            .map(|(index, task)| self.task_row(index, task, cx).into_any_element())
            .collect();
        Some(
            v_flex()
                .id("tasks")
                .flex_none()
                .max_h(px(200.))
                .overflow_y_scroll()
                .px_1()
                .pb_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .children(rows),
        )
    }

    fn task_row(
        &self,
        index: usize,
        task: &Task,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_shown = index == self.current;
        let (says, colour) = in_words(task.doing(), cx);
        let (id, title) = (task.id, task.title().to_owned());
        let group = format!("task-{id}");
        let close = task.is_empty().then(|| {
            let close = Button::new(("close-task", id))
                .xsmall()
                .ghost()
                .icon(IconName::Close)
                .tooltip("Close this task");
            div()
                .flex_none()
                .invisible()
                .group_hover(group.clone(), |button| button.visible())
                .child(close.on_click(cx.listener(move |desk, _, window, cx| {
                    cx.stop_propagation();
                    desk.remove(id, window, cx);
                })))
        });
        h_flex()
            .id(("task", id))
            .role(Role::Button)
            .aria_label(format!("{title}: {says}"))
            .test_support()
            .group(group)
            .h_7()
            .px_2()
            .gap_2()
            .rounded(cx.theme().radius)
            .when(is_shown, |row| row.bg(cx.theme().list_active))
            .when(!is_shown, |row| row.hover(|row| row.bg(cx.theme().muted)))
            .child(div().flex_none().size_1p5().rounded_full().bg(colour))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .children(close)
            .child(div().flex_none().text_xs().text_color(colour).child(says))
            .on_click(cx.listener(move |desk, _, window, cx| desk.go_to(index, window, cx)))
    }
}

fn in_words(doing: Doing, cx: &App) -> (String, Hsla) {
    let theme = cx.theme();
    let (says, colour) = match doing {
        Doing::New => ("Not started", theme.muted_foreground),
        Doing::Asks => ("Asks you", theme.warning),
        Doing::Works => ("Working", theme.primary),
        Doing::Clashes => ("Conflict", theme.danger),
        Doing::Accepted => ("Accepted", theme.muted_foreground),
        Doing::Quiet => ("No changes", theme.muted_foreground),
        Doing::Unchecked => ("Checking", theme.muted_foreground),
        Doing::Breaks(count) => return (format!("Breaks {count}"), theme.danger),
        Doing::BreaksNothing => ("Breaks nothing", theme.success),
    };
    (says.to_owned(), colour)
}
