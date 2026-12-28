use gpui_kit::{
    AnyElement, AnyView, AppContext as _, Context, IntoElement, Render, StyleRefinement,
    Styled as _, WeakEntity, Window, div,
};

use super::Desk;

type Draw = fn(&Desk, &mut Context<Desk>) -> AnyElement;

/// A part of the window that is only drawn again when something in it changed.
pub struct Pane {
    desk: WeakEntity<Desk>,
    draw: Draw,
}

impl Pane {
    pub fn view(draw: Draw, cx: &mut Context<Desk>) -> AnyView {
        let desk = cx.entity();
        let pane = cx.new(|cx| {
            cx.observe(&desk, |_, _, cx| cx.notify()).detach();
            let desk = desk.downgrade();
            Self { desk, draw }
        });
        pane.into()
    }
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let draw = self.draw;
        let drawn = self.desk.update(cx, |desk, cx| draw(desk, cx));
        drawn.unwrap_or_else(|_| div().into_any_element())
    }
}

/// Shows a pane as it was drawn last, unless it says that it changed.
pub fn reused(pane: &AnyView) -> impl IntoElement + use<> {
    pane.clone().cached(StyleRefinement::default().size_full())
}
