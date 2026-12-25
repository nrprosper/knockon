use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::shimmer::ShimmerText;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div,
};

use super::Desk;
use super::side::Progress;
use crate::findings::{Group, Row};

impl Desk {
    /// What the shown edits break, and what they reach.
    pub(super) fn findings(&self, cx: &mut Context<Self>) -> AnyElement {
        let side = self.side();
        let groups = side.findings.groups.iter().enumerate();
        let groups: Vec<_> = groups
            .map(|(index, group)| self.group(index, group, cx))
            .collect();
        let limits = side.findings.limits.iter().map(|limit| {
            div()
                .px_3()
                .pt_3()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(limit.clone())
        });
        let limits: Vec<_> = limits.collect();
        v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
            .child(self.verdict(cx))
            .child(
                div().flex_1().min_h_0().child(
                    v_flex()
                        .id("findings")
                        .size_full()
                        .pb_4()
                        .overflow_y_scrollbar()
                        .children(groups)
                        .children(limits),
                ),
            )
            .into_any_element()
    }

    fn verdict(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let side = self.side();
        let has_edits = !side.patch.files.is_empty();
        let bar = h_flex()
            .h_11()
            .flex_none()
            .px_3()
            .text_sm()
            .border_b_1()
            .border_color(cx.theme().border);
        let quiet = cx.theme().muted_foreground;
        let waiting = |text: String| ShimmerText::new(text).id("verdict").into_any_element();
        bar.child(match &side.progress {
            Progress::Reading(_, 0) => waiting("Reading the project".to_owned()),
            Progress::Reading(done, total) => {
                waiting(format!("Reading the project, {done} of {total}"))
            }
            _ if !has_edits => div()
                .text_color(quiet)
                .child("Nothing to check")
                .into_any_element(),
            Progress::Checking => waiting("Checking what breaks".to_owned()),
            Progress::Failed(reason) => div()
                .truncate()
                .text_color(cx.theme().danger)
                .child(reason.clone())
                .into_any_element(),
            Progress::Done(_) if side.findings.broken == 0 => div()
                .text_color(cx.theme().success)
                .child("Breaks nothing")
                .into_any_element(),
            Progress::Done(_) => {
                let things = match side.findings.broken {
                    1 => "1 thing".to_owned(),
                    many => format!("{many} things"),
                };
                div()
                    .font_medium()
                    .text_color(cx.theme().danger)
                    .child(format!("Breaks {things}"))
                    .into_any_element()
            }
        })
    }

    fn group(&self, index: usize, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let rows = group.rows.iter().enumerate();
        let rows: Vec<_> = rows
            .map(|(row, found)| self.row((index * 10_000) + row, found, group.is_broken, cx))
            .collect();
        v_flex()
            .pt_3()
            .child(
                h_flex()
                    .px_3()
                    .pb_1()
                    .gap_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(group.title)
                    .child(group.rows.len().to_string()),
            )
            .children(rows)
            .into_any_element()
    }

    fn row(&self, id: usize, row: &Row, is_broken: bool, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self
            .side()
            .source
            .as_ref()
            .is_some_and(|source| source.row == *row);
        let place = format!("{}:{}", row.file, row.line);
        let target = row.clone();
        v_flex()
            .id(("found", id))
            .role(Role::Button)
            .aria_label(format!("{} {place}", row.text))
            .test_support()
            .px_3()
            .py_1()
            .when(is_open, |line| line.bg(cx.theme().accent))
            .hover(|line| line.bg(cx.theme().muted))
            .child(
                div()
                    .text_sm()
                    .when(is_broken, |text| text.line_clamp(3))
                    .when(!is_broken, |text| text.truncate())
                    .child(row.text.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(place),
            )
            .when(is_broken && !row.note.is_empty(), |line| {
                line.child(
                    div()
                        .text_xs()
                        .truncate()
                        .text_color(cx.theme().muted_foreground)
                        .child(row.note.clone()),
                )
            })
            .on_click(cx.listener(move |desk, _, _, cx| {
                if let Some(side) = desk.side_mut(desk.shown) {
                    side.open(&target, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}
