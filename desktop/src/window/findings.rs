use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::shimmer::ShimmerText;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::Desk;
use super::frame::{Tool, icon};
use super::side::Progress;
use crate::findings::{About, Group, Row};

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
        let verdict = self.verdict(cx);
        v_flex()
            .size_full()
            .child(self.tool_header(Tool::Findings, verdict, cx))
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

    fn verdict(&self, cx: &mut Context<Self>) -> AnyElement {
        let side = self.side();
        let has_edits = !side.patch.files.is_empty();
        let quiet = cx.theme().muted_foreground;
        let waiting = |text: String| ShimmerText::new(text).id("verdict").into_any_element();
        match &side.progress {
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
        }
    }

    fn group(&self, index: usize, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let title = group.title;
        let is_folded = self.folded.contains(&title);
        let rows = group.rows.iter().enumerate();
        let rows: Vec<_> = rows
            .filter(|_| !is_folded)
            .map(|(row, found)| self.row((index * 10_000) + row, found, group, cx))
            .collect();
        let arrow = if is_folded {
            "chevron-right"
        } else {
            "chevron-down"
        };
        v_flex()
            .pb_1()
            .child(
                h_flex()
                    .id(title)
                    .role(Role::Button)
                    .aria_label(title)
                    .test_support()
                    .mx_1()
                    .h_7()
                    .px_1()
                    .gap_1()
                    .rounded(cx.theme().radius)
                    .hover(|line| line.bg(cx.theme().muted))
                    .child(icon(arrow).xsmall().text_color(cx.theme().muted_foreground))
                    .child(div().font_medium().child(title))
                    .child(
                        div()
                            .pl_1()
                            .text_color(cx.theme().muted_foreground)
                            .child(group.rows.len().to_string()),
                    )
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        if desk.folded.contains(&title) {
                            desk.folded.retain(|folded| *folded != title);
                        } else {
                            desk.folded.push(title);
                        }
                        cx.notify();
                    })),
            )
            .children(rows)
            .into_any_element()
    }

    fn row(&self, id: usize, row: &Row, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let source = self.side().source.as_ref();
        let is_open = source.is_some_and(|source| source.row == *row);
        let place = format!("{}:{}", row.file, row.line);
        let (folder, file) = row.file.rsplit_once('/').unwrap_or(("", &row.file));
        let quiet = cx.theme().muted_foreground;
        let picture = match group.about {
            About::Broken => icon("circle-x").text_color(cx.theme().danger),
            About::Routes => icon("route").text_color(quiet),
            About::Tests => icon("flask-conical").text_color(quiet),
        };
        let target = row.clone();
        h_flex()
            .id(("found", id))
            .role(Role::Button)
            .aria_label(format!("{} {place}", row.text))
            .test_support()
            .items_start()
            .mx_1()
            .pl_5()
            .pr_2()
            .py_1()
            .gap_2()
            .rounded(cx.theme().radius)
            .hover(|line| line.bg(cx.theme().muted))
            .when(is_open, |line| line.bg(cx.theme().list_active))
            .child(div().flex_none().pt(px(3.)).child(picture.small()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .when(group.is_broken(), |text| text.line_clamp(3))
                            .when(!group.is_broken(), |text| text.truncate())
                            .child(row.text.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .text_xs()
                            .text_color(quiet)
                            .child(div().flex_none().child(format!("{file}:{}", row.line)))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .opacity(0.8)
                                    .child(folder.to_owned()),
                            ),
                    )
                    .when(group.is_broken() && !row.note.is_empty(), |line| {
                        line.child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(quiet)
                                .child(row.note.clone()),
                        )
                    }),
            )
            .on_click(cx.listener(move |desk, _, _, cx| {
                if let Some(side) = desk.side_mut(desk.shown) {
                    side.open(&target, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}
