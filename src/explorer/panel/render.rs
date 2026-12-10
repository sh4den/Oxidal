use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
    progress::Progress,
    scroll::Scrollbar,
    skeleton::Skeleton,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    Anchor, Context, DragMoveEvent, ExternalPaths, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, Render, ScrollEvent,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative, svg,
};

use crate::config::settings::AppSettings;
use crate::explorer::{FileDrag, PanelSide};

use super::columns::{
    COLUMN_GAP, COLUMN_STRIP_WIDTH, ColumnDrag, HEADER_HEIGHT, ICON_COL_WIDTH, ListColumn,
    ROW_PADDING_X, SCROLL_HINT_LABEL_HEIGHT, SCROLL_HINT_LABEL_WIDTH,
};
use super::menus::{entry_menu, folder_menu};
use super::{ExplorerPanel, PanelEvent};

impl Render for ExplorerPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(closed) = &self.closed {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .p_4()
                .child(Icon::new(IconName::TriangleAlert).with_size(px(28.)))
                .child(
                    div()
                        .text_sm()
                        .text_center()
                        .text_color(cx.theme().muted_foreground)
                        .child(SharedString::from(closed.clone())),
                )
                .into_any_element();
        }

        if self.synced_path != self.current_path {
            self.synced_path = self.current_path.clone();
            let value = self.current_path.clone();
            self.path_input
                .update(cx, |state, cx| state.set_value(value, window, cx));
        }

        let view = cx.entity();
        let columns_view = cx.entity();
        let hidden_columns = self.hidden_columns;
        let is_remote_panel = self.side == PanelSide::Remote;
        let visible_count = self.visible.len();
        let no_rows = visible_count == 0;
        let entry_list = (!no_rows).then(|| self.render_entries(visible_count, cx));
        let name_width = self.resolved_name_width();
        let group_name = SharedString::from(format!("sftp-list-{}", cx.entity_id()));
        // Explicit strip width: a flex child would otherwise be shrunk to the
        // scroll container's width, leaving nothing to scroll horizontally.
        let content_width = 2. * ROW_PADDING_X
            + ICON_COL_WIDTH
            + self.visible_columns().count() as f32 * COLUMN_GAP
            + self
                .visible_columns()
                .map(|column| self.column_width(column))
                .sum::<f32>();
        let viewport_width = f32::from(self.h_scroll.bounds().size.width);
        let has_more_columns = viewport_width > 0. && content_width > viewport_width + 1.;
        let show_column_hint = has_more_columns && cx.global::<AppSettings>().show_column_hint;

        v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
            .child(self.render_toolbar(cx))
            .child(
                div()
                    .w_full()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(Input::new(&self.path_input).small()),
            )
            .when_some(self.error.clone(), |this, message| {
                this.child(
                    h_flex()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .bg(cx.theme().danger.opacity(0.1))
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(Icon::new(IconName::TriangleAlert).xsmall())
                        .child(SharedString::from(message)),
                )
            })
            .child(
                div()
                    .id("sftp-list-area")
                    .group(group_name.clone())
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .when(self.resizing.is_some(), |this| this.cursor_col_resize())
                    .drag_over::<FileDrag>({
                        let side = self.side;
                        move |style, drag, _, cx| {
                            if drag.side == side {
                                style
                            } else {
                                style.bg(cx.theme().primary.opacity(0.08))
                            }
                        }
                    })
                    .on_drop(cx.listener(|panel, drag: &FileDrag, _, cx| {
                        if drag.side == panel.side {
                            return;
                        }
                        cx.emit(PanelEvent::TransferRequested {
                            drag: drag.clone(),
                            dest_dir: panel.current_path.clone(),
                        });
                    }))
                    .when(is_remote_panel, |this| {
                        this.drag_over::<ExternalPaths>(|style, _, _, cx| {
                            style.bg(cx.theme().primary.opacity(0.08))
                        })
                        .on_drop(cx.listener(
                            |panel, paths: &ExternalPaths, _, cx| {
                                let remote_dir = panel.current_path.clone();
                                panel.upload_paths(paths.paths(), &remote_dir, cx);
                            },
                        ))
                    })
                    .on_drag_move(
                        cx.listener(|panel, event: &DragMoveEvent<ColumnDrag>, _, cx| {
                            let ColumnDrag(entity_id) = event.drag(cx);
                            if *entity_id != cx.entity_id() {
                                return;
                            }
                            if let Some(resize) = &panel.resizing {
                                let width = resize.start_width
                                    + f32::from(event.event.position.x - resize.start_x);
                                panel.set_column_width(resize.column, width);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|panel, _: &MouseUpEvent, _, cx| {
                            if panel.resizing.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|panel, _: &MouseUpEvent, _, cx| {
                            if panel.resizing.take().is_some() {
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        div()
                            .id("sftp-hscroll")
                            .size_full()
                            .overflow_x_hidden()
                            .track_scroll(&self.h_scroll)
                            .on_scroll(cx.listener(|panel, event: &ScrollEvent, window, cx| {
                                if !event.modifiers.shift {
                                    return;
                                }
                                let delta = event.delta.pixel_delta(window.line_height());
                                let step = if delta.x == px(0.) { delta.y } else { delta.x };
                                let mut offset = panel.h_scroll.offset();
                                let max = panel.h_scroll.max_offset().x;
                                offset.x = (offset.x + step).clamp(-max, px(0.));
                                panel.h_scroll.set_offset(offset);
                                cx.notify();
                            }))
                            .child(
                                v_flex()
                                    .h_full()
                                    .w(px(content_width))
                                    .min_w(relative(1.))
                                    .flex_none()
                                    .child(self.render_header(cx))
                                    .child(
                                        div()
                                            .id("sftp-entries")
                                            .flex_1()
                                            .min_h_0()
                                            .when_some(entry_list, |this, list| this.child(list))
                                            .when(no_rows && self.loading, |this| {
                                                const BAR_WIDTHS: [f32; 8] =
                                                    [0.45, 0.7, 0.55, 0.8, 0.35, 0.65, 0.5, 0.75];
                                                this.child(v_flex().min_w(relative(1.)).children(
                                                    (0..8).map(|ix| {
                                                        h_flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .px_2()
                                                            .py_1()
                                                            .child(
                                                                Skeleton::new()
                                                                    .size_4()
                                                                    .rounded_full()
                                                                    .flex_none(),
                                                            )
                                                            .child(
                                                                Skeleton::new()
                                                                    .secondary()
                                                                    .h_3()
                                                                    .w(px(
                                                                        name_width * BAR_WIDTHS[ix]
                                                                    ))
                                                                    .rounded_md(),
                                                            )
                                                    }),
                                                ))
                                            })
                                            .capture_any_mouse_down(cx.listener(
                                                |panel, event: &MouseDownEvent, _, _| {
                                                    if event.button == MouseButton::Right {
                                                        panel.context_entry = None;
                                                    }
                                                },
                                            ))
                                            .context_menu(move |menu, window, cx| {
                                                match view.read(cx).context_entry.clone() {
                                                    Some(entry) => entry_menu(
                                                        menu,
                                                        &view,
                                                        entry,
                                                        is_remote_panel,
                                                        window,
                                                    ),
                                                    None => folder_menu(
                                                        menu,
                                                        &view,
                                                        is_remote_panel,
                                                        window,
                                                    ),
                                                }
                                            }),
                                    ),
                            ),
                    )
                    .when(no_rows && !self.loading, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top(px(HEADER_HEIGHT))
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .p_4()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_sm()
                                .text_center()
                                .text_color(cx.theme().muted_foreground)
                                .child(if self.entries.is_empty() {
                                    "Empty directory"
                                } else {
                                    "Only hidden files here"
                                }),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(HEADER_HEIGHT))
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .child(Scrollbar::vertical(&self.list_scroll)),
                    )
                    .child(Scrollbar::horizontal(&self.h_scroll))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .h(px(HEADER_HEIGHT))
                            .w(px(COLUMN_STRIP_WIDTH))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(cx.theme().sidebar)
                            .border_b_1()
                            .border_l_1()
                            .border_color(cx.theme().border)
                            .child(
                                Button::new("sftp-columns")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::EllipsisVertical)
                                    .tooltip("Show or hide columns")
                                    .dropdown_menu_with_anchor(Anchor::TopRight, {
                                        move |menu, window, _cx| {
                                            let mut menu = menu;
                                            for column in ListColumn::ALL.into_iter().skip(1) {
                                                let columns_view = columns_view.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new(column.label())
                                                        .checked(!hidden_columns[column as usize])
                                                        .on_click(window.listener_for(
                                                            &columns_view,
                                                            move |panel, _, _, cx| {
                                                                let index = column as usize;
                                                                panel.hidden_columns[index] =
                                                                    !panel.hidden_columns[index];
                                                                cx.notify();
                                                            },
                                                        )),
                                                );
                                            }
                                            menu
                                        }
                                    }),
                            ),
                    )
                    .when(show_column_hint, |this| {
                        this.child(
                            v_flex()
                                .id("sftp-scroll-hint")
                                .occlude()
                                .absolute()
                                .top(px(HEADER_HEIGHT))
                                .bottom_0()
                                .right_0()
                                .w(px(COLUMN_STRIP_WIDTH))
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .bg(cx.theme().popover)
                                .border_l_1()
                                .border_color(cx.theme().border)
                                .text_xs()
                                .text_color(cx.theme().foreground)
                                .cursor_pointer()
                                .tooltip(|window, cx| {
                                    Tooltip::new(
                                        "Hold Shift and scroll to see the other columns. \
                                         Click to hide this hint.",
                                    )
                                    .build(window, cx)
                                })
                                .invisible()
                                .group_hover(group_name, |this| this.visible())
                                .hover(|style| style.visible().bg(cx.theme().accent))
                                .on_click(cx.listener(|panel, _, _window, cx| {
                                    panel.hide_column_hint_dialog(cx);
                                }))
                                .child(
                                    svg()
                                        .path("icons/oxidal/scroll-hint.svg")
                                        .w(px(SCROLL_HINT_LABEL_WIDTH))
                                        .h(px(SCROLL_HINT_LABEL_HEIGHT))
                                        .flex_none()
                                        .text_color(cx.theme().foreground),
                                )
                                .child(Icon::new(IconName::ChevronRight).xsmall()),
                        )
                    }),
            )
            .when_some(self.transfer.as_ref(), |this, transfer| {
                this.child(
                    v_flex()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(
                            h_flex()
                                .justify_between()
                                .text_xs()
                                .child(SharedString::from(transfer.label.clone()))
                                .child(format!("{:.0}%", transfer.percent())),
                        )
                        .child(
                            Progress::new("sftp-transfer")
                                .value(transfer.percent())
                                .small(),
                        ),
                )
            })
            .into_any_element()
    }
}
