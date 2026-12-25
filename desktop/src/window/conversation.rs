use std::path::Path;

use agent_client_protocol::v1::schema::{ToolCallStatus, ToolKind};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::message_scroller::MessageScroller;
use gpui_kit::component::shimmer::ShimmerText;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, StyleRefinement, Styled as _, div, px,
};

use super::Desk;
use super::frame::Tool;
use super::pane::reused;
use crate::agent::{Entry, State, Step};

impl Desk {
    pub(super) fn conversation(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .size_full()
            .child(self.tool_header(Tool::Claude, "Claude".into_any_element(), cx))
            .child(div().flex_1().min_h_0().child(reused(&self.story_pane)))
            .children(self.activity(cx))
            .children(self.question(cx))
            .child(self.composer(cx))
            .into_any_element()
    }

    /// Everything above the text box.
    pub(super) fn story_so_far(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.story.entries.is_empty() {
            self.introduction(cx).into_any_element()
        } else {
            self.messages(cx).into_any_element()
        }
    }

    fn introduction(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let says = format!(
            "It works in a copy of {}, your uncommitted edits included. \
             You see what the change breaks before any of it reaches your files.",
            self.project.name()
        );
        v_flex()
            .p_4()
            .gap_1()
            .child(div().font_medium().child("Give Claude a task"))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(says),
            )
    }

    fn messages(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = cx.entity().downgrade();
        MessageScroller::new("messages", self.scroller.clone(), move |index, _, cx| {
            let row = desk.upgrade().and_then(|desk| {
                let desk = desk.read(cx);
                let entries = &desk.story.entries;
                let is_after_step = index > 0 && matches!(entries[index - 1], Entry::Step(_));
                let root = desk.task.as_ref().map(|task| task.side.root.as_path());
                Some(entry(index, entries.get(index)?, is_after_step, root, cx))
            });
            row.unwrap_or_else(|| div().into_any_element())
        })
        .with_row_style(StyleRefinement::default().pb_0())
        .size_full()
    }

    /// What the agent does right now.
    fn activity(&self, _: &mut Context<Self>) -> Option<impl IntoElement> {
        let is_starting = self.task.as_ref().is_none_or(|task| task.name.is_none());
        let is_asking = self
            .task
            .as_ref()
            .is_some_and(|task| !task.permissions.is_empty());
        let text = match self.story.state {
            State::Idle | State::Writing => return None,
            _ if is_asking => return None,
            _ if self.is_working => "Copying the project",
            _ if is_starting => "Starting Claude",
            State::Thinking => "Thinking",
            State::Busy => "Working",
        };
        Some(
            div()
                .px_4()
                .pb_2()
                .text_sm()
                .child(ShimmerText::new(text).id("activity")),
        )
    }

    fn question(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let permission = self.task.as_ref()?.permissions.front()?;
        let choices = permission
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let button = Button::new(("choice", index))
                    .small()
                    .label(choice.name.clone());
                let button = if index == 0 && choice.is_yes {
                    button.primary()
                } else {
                    button.ghost()
                };
                button.on_click(cx.listener(move |desk, _, _, cx| desk.choose(index, cx)))
            });
        Some(
            v_flex()
                .id("question")
                .mx_3()
                .mb_2()
                .p_3()
                .gap_2()
                .rounded(cx.theme().radius_lg)
                .bg(cx.theme().muted)
                .children(match &permission.plan {
                    Some(plan) => [
                        div().text_sm().child("Claude's plan, ready to start:"),
                        div().child(
                            div()
                                .id("question-text")
                                .max_h_96()
                                .overflow_y_scroll()
                                .text_sm()
                                .child(TextView::markdown("plan", plan.clone()).selectable(true)),
                        ),
                    ],
                    None => [
                        div().text_sm().child("Claude asks before it does this:"),
                        div().child(
                            div()
                                .id("question-text")
                                .max_h_40()
                                .overflow_y_scroll()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_xs()
                                .child(permission.title.clone()),
                        ),
                    ],
                })
                .child(h_flex().gap_2().flex_wrap().children(choices)),
        )
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(task) = &mut self.task else {
            return;
        };
        if let Some(permission) = task.permissions.pop_front() {
            match permission.choices.get(index).cloned() {
                Some(choice) => permission.choose(&choice),
                None => permission.cancel(),
            }
        }
        cx.notify();
    }

    fn mode_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let desk = cx.entity().downgrade();
        let modes = self.modes.clone();
        Button::new("mode")
            .small()
            .ghost()
            .label(modes.name().to_owned())
            .dropdown_caret(true)
            .tooltip("How much Claude may do before it asks (Shift+Tab)")
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                let menu = menu.min_w(px(280.));
                modes.offered.iter().fold(menu, |menu, mode| {
                    let (desk, chosen) = (desk.clone(), mode.id.clone());
                    let (name, about) = (mode.name.clone(), mode.about.clone());
                    let item = PopupMenuItem::element(move |_, cx| {
                        let about = Some(about.clone()).filter(|about| !about.is_empty());
                        v_flex()
                            .py_1()
                            .child(name.clone())
                            .children(about.map(|about| {
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(about)
                            }))
                    });
                    let item = item.accessibility_label(mode.name.clone());
                    menu.item(
                        item.checked(mode.id == modes.current)
                            .on_click(move |_, _, cx| {
                                let _ = desk.update(cx, |desk, cx| desk.switch(&chosen, cx));
                            }),
                    )
                })
            })
    }

    fn composer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_running = self.story.is_running();
        let is_empty = self.composer.read(cx).value().trim().is_empty();
        let button = if is_running {
            Button::new("stop")
                .icon(IconName::Square)
                .tooltip("Stop")
                .on_click(cx.listener(|desk, _, _, cx| desk.stop(cx)))
        } else {
            Button::new("send")
                .primary()
                .icon(IconName::ArrowUp)
                .tooltip("Send")
                .disabled(is_empty || self.is_working)
                .on_click(cx.listener(|desk, _, window, cx| desk.send(window, cx)))
        };
        v_flex()
            .m_3()
            .mt_0()
            .p_2()
            .gap_1()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().input)
            .bg(cx.theme().background)
            .child(Textarea::new(&self.composer).appearance(false))
            .child(
                h_flex()
                    .justify_between()
                    .child(self.mode_menu(cx))
                    .child(button.small()),
            )
    }
}

fn entry(
    index: usize,
    entry: &Entry,
    is_after_step: bool,
    root: Option<&Path>,
    cx: &App,
) -> AnyElement {
    let row = div().id(("entry", index)).w_full().min_w_0().px_4().pt_3();
    match entry {
        Entry::You(text) => row
            .child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(cx.theme().radius_lg)
                    .bg(cx.theme().muted)
                    .child(text.clone()),
            )
            .into_any_element(),
        Entry::Agent(text) => row
            .child(
                TextView::markdown(("said", index), text.clone())
                    .inline_code_style(StyleRefinement::default().bg(cx.theme().transparent))
                    .selectable(true),
            )
            .into_any_element(),
        Entry::Step(step) => row
            .when(is_after_step, |row| row.pt_1())
            .child(self::step(step, root, cx))
            .into_any_element(),
        Entry::Note(text) => row
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(text.clone())
            .into_any_element(),
    }
}

fn step(step: &Step, root: Option<&Path>, cx: &App) -> impl IntoElement {
    let verb = match step.kind {
        ToolKind::Read => "Read",
        ToolKind::Edit => "Edit",
        ToolKind::Delete => "Delete",
        ToolKind::Move => "Move",
        ToolKind::Search => "Search",
        ToolKind::Execute => "Run",
        ToolKind::Fetch => "Fetch",
        _ => "",
    };
    let what = match (step.kind, step.files.first(), root) {
        (ToolKind::Read | ToolKind::Edit | ToolKind::Delete, Some(file), Some(root)) => {
            let file = file.strip_prefix(root).unwrap_or(file);
            file.to_string_lossy().into_owned()
        }
        _ => {
            let title = step.title.replace(['`', '\n'], " ");
            title.trim().trim_start_matches(verb).trim().to_owned()
        }
    };
    let has_failed = step.status == ToolCallStatus::Failed;
    h_flex()
        .gap_2()
        .min_w_0()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .when(!verb.is_empty(), |row| {
            row.child(div().flex_none().child(verb))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(step.is_open(), |text| {
                    text.text_color(cx.theme().foreground)
                })
                .child(what),
        )
        .when(has_failed, |row| {
            row.child(
                div()
                    .flex_none()
                    .text_color(cx.theme().danger)
                    .child("failed"),
            )
        })
}
