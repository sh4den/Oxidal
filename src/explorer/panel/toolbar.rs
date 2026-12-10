use gpui_kit::assets::IconName as Lucide;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
};
use gpui_kit::{
    Anchor, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, div, prelude::FluentBuilder as _, px,
};

use crate::explorer::{FileDrag, PanelSide};

use super::ExplorerPanel;
use super::drag::accepts_drop;

impl ExplorerPanel {
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.entity();
        let show_hidden = self.show_hidden;
        let is_remote = self.side == PanelSide::Remote;
        let parent_dir = self.parent_dir();
        let up_button = Button::new("sftp-up")
            .ghost()
            .xsmall()
            .icon(IconName::ArrowUp)
            .tooltip("Up a directory")
            .disabled(parent_dir.is_none())
            .on_click(cx.listener(|panel, _, _, cx| panel.go_up(cx)));
        h_flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(match parent_dir {
                Some(parent) => {
                    let panel_id = cx.entity_id();
                    let side = self.side;
                    div()
                        .rounded_md()
                        .drag_over::<FileDrag>({
                            let parent = parent.clone();
                            move |style, drag, _, cx| {
                                if accepts_drop(drag, panel_id, side, &parent) {
                                    style.bg(cx.theme().primary.opacity(0.25))
                                } else {
                                    style
                                }
                            }
                        })
                        .on_drop(cx.listener(move |panel, drag: &FileDrag, _, cx| {
                            panel.drop_into(drag, &parent, cx);
                        }))
                        .child(up_button)
                        .into_any_element()
                }
                None => up_button.into_any_element(),
            })
            .child(
                Button::new("sftp-home")
                    .ghost()
                    .xsmall()
                    .icon(IconName::FolderOpen)
                    .tooltip("Home directory")
                    .on_click(cx.listener(|panel, _, _, cx| {
                        let home = match panel.side {
                            PanelSide::Local => {
                                crate::explorer::home_dir().to_string_lossy().to_string()
                            }
                            PanelSide::Remote => ".".to_string(),
                        };
                        panel.navigate(home, cx);
                    })),
            )
            .child(
                Button::new("sftp-refresh")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(Lucide::RefreshCw))
                    .tooltip("Refresh")
                    .on_click(cx.listener(|panel, _, _, cx| panel.refresh(cx))),
            )
            .child(
                Button::new("sftp-new-file")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(Lucide::FilePlus))
                    .tooltip("New file")
                    .on_click(cx.listener(|panel, _, _window, cx| {
                        panel.new_entry_dialog(false, cx);
                    })),
            )
            .child(
                Button::new("sftp-new-folder")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(Lucide::FolderPlus))
                    .tooltip("New folder")
                    .on_click(cx.listener(|panel, _, _window, cx| {
                        panel.new_entry_dialog(true, cx);
                    })),
            )
            .when(is_remote, |this| {
                this.child(div().mx_1().w(px(1.)).h(px(14.)).bg(cx.theme().border))
                    .child(
                        Button::new("sftp-upload-files")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::FileUp))
                            .tooltip("Upload files")
                            .on_click(
                                cx.listener(|panel, _, _, cx| panel.upload_prompt(false, cx)),
                            ),
                    )
                    .child(
                        Button::new("sftp-upload")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::FolderUp))
                            .tooltip("Upload folders")
                            .on_click(cx.listener(|panel, _, _, cx| panel.upload_prompt(true, cx))),
                    )
            })
            .child(div().flex_1())
            .child(
                Button::new("sftp-more")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Ellipsis)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, _cx| {
                        menu.item(
                            PopupMenuItem::new("Show hidden files")
                                .checked(show_hidden)
                                .on_click(window.listener_for(&view, |panel, _, _, cx| {
                                    panel.show_hidden = !panel.show_hidden;
                                    panel.rebuild_visible();
                                    (panel.on_show_hidden_changed)(panel.show_hidden, cx);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}
