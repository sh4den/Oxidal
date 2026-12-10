use std::ops::Range;

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, ExternalPaths, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
    px, relative, uniform_list,
};

use crate::explorer::{FileDrag, PanelSide, display_name};

use super::columns::{ColumnDrag, ColumnResize, HEADER_HEIGHT, ICON_COL_WIDTH, ListColumn};
use super::drag::{DragPreview, accepts_drop};
use super::{ExplorerPanel, PanelEvent};

impl ExplorerPanel {
    pub(super) fn header_cell(&self, column: ListColumn, cx: &mut Context<Self>) -> AnyElement {
        div()
            .relative()
            .w(px(self.column_width(column)))
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .when(column.right_align(), |this| this.text_right())
                    .child(column.label()),
            )
            .child(
                div()
                    .id(("sftp-col-resize", column as usize))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(-5.))
                    .w(px(7.))
                    .cursor_col_resize()
                    .occlude()
                    .flex()
                    .justify_center()
                    .child(div().w(px(1.)).h_full().bg(cx.theme().border))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |panel, event: &MouseDownEvent, _, cx| {
                            if event.click_count >= 2 {
                                panel.reset_column_width(column);
                                panel.resizing = None;
                            } else {
                                panel.resizing = Some(ColumnResize {
                                    column,
                                    start_width: panel.column_width(column),
                                    start_x: event.position.x,
                                });
                            }
                            cx.notify();
                        }),
                    )
                    .on_drag(ColumnDrag(cx.entity_id()), |drag, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| drag.clone())
                    }),
            )
            .into_any_element()
    }

    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut header = h_flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .whitespace_nowrap()
            .child(div().w(px(ICON_COL_WIDTH)).flex_none());
        for column in self.visible_columns() {
            header = header.child(self.header_cell(column, cx));
        }
        header.into_any_element()
    }

    pub(super) fn render_entries(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let mut list = uniform_list(
            "sftp-rows",
            count,
            cx.processor(|panel, range: Range<usize>, _, cx| {
                let panel = &*panel;
                let end = range.end.min(panel.visible.len());
                panel
                    .visible
                    .get(range.start..end)
                    .unwrap_or(&[])
                    .iter()
                    .filter(|index| **index < panel.entries.len())
                    .map(|index| panel.render_row(*index, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.list_scroll)
        .size_full()
        .min_w(relative(1.));
        list.style().restrict_scroll_to_axis = Some(true);
        list.into_any_element()
    }

    pub(super) fn render_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let entry = &self.entries[index];
        let text = self.row_text(index);
        let selected = self.selected.as_deref() == Some(entry.path.as_str());
        let menu_path = text.path.clone();
        let click_path = text.path.clone();

        let mut row = h_flex()
            .id(text.id.clone())
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .cursor_pointer()
            .when(selected, |this| {
                this.bg(cx.theme().sidebar_accent)
                    .text_color(cx.theme().sidebar_accent_foreground)
            })
            .when(!selected, |this| {
                this.hover(|this| this.bg(cx.theme().accent))
            })
            .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    if let Some(entry) = panel.entry_at(&click_path) {
                        panel.open_entry(&entry, cx);
                    }
                } else {
                    panel.selected = Some(click_path.to_string());
                    cx.emit(PanelEvent::SelectionChanged);
                    cx.notify();
                }
            }))
            .on_drag(
                FileDrag {
                    source: cx.entity_id(),
                    side: self.side,
                    entry_path: entry.path.clone(),
                    name: entry.name.clone(),
                    is_dir: entry.is_dir,
                },
                {
                    let kind = text.kind.clone();
                    let size = text.size.clone();
                    move |drag, grab, _, cx| {
                        let detail = if drag.is_dir {
                            kind.clone()
                        } else {
                            SharedString::from(format!("{kind} · {size}"))
                        };
                        let preview = DragPreview {
                            label: SharedString::from(display_name(&drag.name)),
                            detail,
                            is_dir: drag.is_dir,
                            grab,
                        };
                        cx.new(|_| preview)
                    }
                },
            )
            .when(entry.is_dir, |this| {
                let panel_id = cx.entity_id();
                let side = self.side;
                let target = text.path.clone();
                let drop_target = text.path.clone();
                let upload_target = text.path.clone();
                this.drag_over::<FileDrag>(move |style, drag, _, cx| {
                    if accepts_drop(drag, panel_id, side, &target) {
                        style.bg(cx.theme().primary.opacity(0.25))
                    } else {
                        style
                    }
                })
                .on_drop(cx.listener(move |panel, drag: &FileDrag, _, cx| {
                    panel.drop_into(drag, &drop_target, cx);
                }))
                .when(side == PanelSide::Remote, |this| {
                    this.drag_over::<ExternalPaths>(|style, _, _, cx| {
                        style.bg(cx.theme().primary.opacity(0.25))
                    })
                    .on_drop(cx.listener(
                        move |panel, paths: &ExternalPaths, _, cx| {
                            panel.upload_paths(paths.paths(), &upload_target, cx);
                        },
                    ))
                })
            })
            .child(
                div()
                    .w(px(ICON_COL_WIDTH))
                    .flex_none()
                    .child(if entry.is_dir {
                        Icon::new(IconName::Folder)
                            .small()
                            .text_color(cx.theme().warning)
                    } else {
                        Icon::new(IconName::File)
                            .small()
                            .text_color(cx.theme().muted_foreground)
                    }),
            )
            .child(
                div()
                    .w(px(self.resolved_name_width()))
                    .flex_none()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_sm()
                    .text_ellipsis_middle()
                    .when(entry.is_dir, |this| this.font_weight(FontWeight::MEDIUM))
                    .child(text.name.clone()),
            );

        for column in self.visible_columns() {
            if column == ListColumn::Name {
                continue;
            }
            let value = text.column(column);
            row = row.child(
                div()
                    .w(px(self.column_width(column)))
                    .flex_none()
                    .text_xs()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(cx.theme().muted_foreground)
                    .when(column.right_align(), |this| this.text_right())
                    .child(value),
            );
        }

        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |panel, _: &MouseDownEvent, _, cx| {
                panel.context_entry = panel.entry_at(&menu_path);
                panel.selected = Some(menu_path.to_string());
                cx.emit(PanelEvent::SelectionChanged);
                cx.notify();
            }),
        )
        .into_any_element()
    }
}
