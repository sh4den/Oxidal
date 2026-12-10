use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::{
    Context, EntityId, FontWeight, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Window, div, px,
};

use crate::explorer::{FileDrag, PanelSide, move_destination};

pub(super) fn accepts_drop(
    drag: &FileDrag,
    panel: EntityId,
    side: PanelSide,
    target_dir: &str,
) -> bool {
    if drag.side != side {
        return true;
    }
    drag.source == panel
        && move_destination(side, &drag.entry_path, &drag.name, target_dir).is_some()
}

pub struct DragPreview {
    pub(super) label: SharedString,
    pub(super) detail: SharedString,
    pub(super) is_dir: bool,
    pub(super) grab: gpui_kit::Point<Pixels>,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, icon) = if self.is_dir {
            (theme.warning, IconName::Folder)
        } else {
            (theme.primary, IconName::File)
        };

        let card = h_flex()
            .items_center()
            .gap_1p5()
            .max_w(px(240.))
            .pl_1()
            .pr_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(accent.opacity(0.5))
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .font_family(theme.font_family.clone())
            .text_xs()
            .shadow_md()
            .child(
                div()
                    .flex_none()
                    .size(px(18.))
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(accent.opacity(0.18))
                    .child(Icon::new(icon).xsmall().text_color(accent)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.label.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .child(self.detail.clone()),
            );

        div()
            .pl((self.grab.x - px(13.)).max(px(0.)))
            .pt((self.grab.y - px(13.)).max(px(0.)))
            .child(card)
    }
}
