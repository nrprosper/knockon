use std::rc::Rc;
use std::{env, iter};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::{h_resizable, resizable_panel};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, TitleBar, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Role, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::pane::reused;
use super::side::{Progress, Whose};
use super::{
    Desk, EditFile, NewTask, NextMode, NextTask, OpenOutside, PreviousTask, Quit, ShowAgent,
    ShowYours, StopAgent, ToggleClaude, ToggleFindings,
};

/// A panel at the side that an icon opens and closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Findings,
}

pub fn icon(name: &str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg"))
}

/// A rounded panel on the frame, with a gap to its neighbours.
fn island(content: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .size_full()
        .px(px(3.))
        .child(
            div()
                .size_full()
                .overflow_hidden()
                .rounded(px(10.))
                .bg(cx.theme().background)
                .child(content),
        )
        .into_any_element()
}

impl Desk {
    /// The name and the button that closes a panel at the side.
    pub(super) fn tool_header(
        &self,
        tool: Tool,
        title: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .h_9()
            .flex_none()
            .pl_3()
            .pr_1()
            .justify_between()
            .child(title)
            .child(div().flex_1())
            .children((tool == Tool::Claude).then(|| self.new_task_button(cx)))
            .child(
                Button::new(("hide", tool as usize))
                    .small()
                    .ghost()
                    .icon(icon("minus"))
                    .tooltip("Hide")
                    .on_click(cx.listener(move |desk, _, window, cx| {
                        desk.toggle(tool, window, cx);
                    })),
            )
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = self.project.name();
        let initials: String = name
            .chars()
            .filter(|letter| letter.is_alphanumeric())
            .take(2)
            .collect();
        TitleBar::new().child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .size_5()
                        .items_center()
                        .justify_center()
                        .rounded(cx.theme().radius)
                        .bg(cx.theme().primary)
                        .text_color(cx.theme().primary_foreground)
                        .text_size(px(10.))
                        .font_bold()
                        .child(initials.to_uppercase()),
                )
                .child(div().font_medium().child(name))
                .when(!self.branch.is_empty(), |bar| {
                    bar.child(
                        h_flex()
                            .ml_3()
                            .gap_1()
                            .text_color(cx.theme().muted_foreground)
                            .child(icon("git-branch").small())
                            .child(self.branch.clone()),
                    )
                }),
        )
    }

    fn stripe(&self, tool: Tool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (name, picture, hint) = match tool {
            Tool::Claude => ("Claude", "message-square", "Claude  Alt+1"),
            Tool::Findings => ("What breaks", "triangle-alert", "What breaks  Alt+2"),
        };
        let is_open = self.is_open(tool);
        let has_news = match tool {
            Tool::Claude => self.has_hidden_question(),
            Tool::Findings => self.side().findings.broken > 0,
        };
        v_flex().w_10().flex_none().items_center().pt_1().child(
            div()
                .id(name)
                .role(Role::Button)
                .aria_label(name)
                .test_support()
                .relative()
                .flex()
                .size_8()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_color(cx.theme().muted_foreground)
                .when(is_open, |button| {
                    button
                        .bg(cx.theme().accent)
                        .text_color(cx.theme().foreground)
                })
                .hover(|button| button.bg(cx.theme().accent))
                .tooltip(move |window, cx| Tooltip::new(hint).build(window, cx))
                .child(icon(picture))
                .when(has_news, |button| {
                    button.child(
                        div()
                            .absolute()
                            .top_1()
                            .right_1()
                            .size_1p5()
                            .rounded_full()
                            .bg(match tool {
                                Tool::Claude => cx.theme().warning,
                                Tool::Findings => cx.theme().danger,
                            }),
                    )
                })
                .on_click(cx.listener(move |desk, _, window, cx| desk.toggle(tool, window, cx))),
        )
    }

    fn status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = self.side();
        let edited = side.edit.as_ref().map(|edit| &edit.file);
        let file = edited.or(side.source.as_ref().map(|source| &source.row.file));
        let place = match file {
            Some(file) => iter::once(self.project.name())
                .chain(file.split('/').map(str::to_owned))
                .collect::<Vec<_>>()
                .join("  ›  "),
            None => in_home(&self.project.root.to_string_lossy()),
        };
        let engine = match &side.progress {
            Progress::Reading(_, 0) => "Reading the project".to_owned(),
            Progress::Reading(done, total) => format!("Reading the project: {done} of {total}"),
            Progress::Failed(_) => "The check failed".to_owned(),
            Progress::Checking | Progress::Done(_) if side.patch.files.is_empty() => {
                "Up to date".to_owned()
            }
            Progress::Checking => "Checking".to_owned(),
            Progress::Done(took) => format!("Checked in {} ms", took.as_millis()),
        };
        StatusBar::new()
            .h_7()
            .flex_none()
            .px_3()
            .border_t_0()
            .bg(cx.theme().title_bar)
            .left(place)
            .right(engine)
    }

    fn panels(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_resizable("panes")
            // The gap between two panels is divider enough.
            .with_handle_appearance(Rc::new(|_, _, _| {
                Some(div().w(px(6.)).h_full().into_any_element())
            }))
            .child(
                resizable_panel()
                    .size(px(400.))
                    .size_range(px(300.)..px(640.))
                    .fixed()
                    .visible(self.is_open(Tool::Claude))
                    .child(island(self.conversation(cx), cx)),
            )
            .child(resizable_panel().child(island(reused(&self.changes_pane), cx)))
            .child(
                resizable_panel()
                    .size(px(340.))
                    .size_range(px(240.)..px(560.))
                    .fixed()
                    .visible(self.is_open(Tool::Findings))
                    .child(island(reused(&self.findings_pane), cx)),
            )
    }
}

fn in_home(path: &str) -> String {
    let home = env::var("HOME").unwrap_or_default();
    match path.strip_prefix(&home) {
        Some(inside) if !home.is_empty() => format!("~{inside}"),
        _ => path.to_owned(),
    }
}

impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("desk")
            .key_context("Desk")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.theme().title_bar)
            .text_color(cx.theme().foreground)
            .text_sm()
            .on_action(cx.listener(|desk, _: &Quit, window, cx| {
                if !desk.show_unsaved(window, cx) {
                    cx.quit();
                }
            }))
            .on_action(cx.listener(|desk, _: &EditFile, window, cx| desk.edit_shown(window, cx)))
            .on_action(cx.listener(|desk, _: &OpenOutside, _, cx| desk.open_outside(cx)))
            .on_action(cx.listener(|desk, _: &StopAgent, _, cx| desk.stop(cx)))
            .on_action(cx.listener(|desk, _: &NextMode, _, cx| desk.switch_to_next(cx)))
            .on_action(
                cx.listener(|desk, _: &ShowAgent, _, cx| {
                    desk.show(Whose::Agent(desk.task().id), cx)
                }),
            )
            .on_action(cx.listener(|desk, _: &ShowYours, _, cx| desk.show(Whose::Yours, cx)))
            .on_action(cx.listener(|desk, _: &ToggleClaude, window, cx| {
                desk.toggle(Tool::Claude, window, cx);
            }))
            .on_action(cx.listener(|desk, _: &ToggleFindings, window, cx| {
                desk.toggle(Tool::Findings, window, cx);
            }))
            .on_action(cx.listener(|desk, _: &NewTask, window, cx| desk.add_task(window, cx)))
            .on_action(cx.listener(|desk, _: &NextTask, window, cx| {
                desk.go_round(1, window, cx);
            }))
            .on_action(cx.listener(|desk, _: &PreviousTask, window, cx| {
                desk.go_round(desk.tasks.len() - 1, window, cx);
            }))
            .child(self.toolbar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.stripe(Tool::Claude, cx))
                    .child(div().flex_1().min_w_0().h_full().child(self.panels(cx)))
                    .child(self.stripe(Tool::Findings, cx)),
            )
            .child(self.status(cx))
    }
}
