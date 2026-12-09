use gpui_kit::assets::IconName as Lucide;

use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::{
    App, Bounds, Context, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Render, ScrollEvent,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, TextAlign,
    TextRun, Window, canvas, div, hsla, prelude::FluentBuilder as _, px,
};

use crate::config::settings::AppSettings;
use crate::terminal::grid::TerminalPalette;

use super::input::Selection;
use super::monitor::MONITOR_BAR_HEIGHT;
use super::paint::build_paint;
use super::{
    CLIPBOARD_SHARES_CONTROL_KEY, CopySelection, CutSelection, PasteClipboard, SendTab,
    SendTabPrev, TerminalView,
};

impl Render for TerminalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (font_family, font_size, opacity) = {
            let settings = cx.global::<AppSettings>();
            (
                SharedString::from(settings.font_family.clone()),
                settings.font_size.clamp(8.0, 32.0),
                settings.opacity.clamp(0.3, 1.0),
            )
        };
        let line_height = font_size * 1.43;
        let closed_message = self.closed_message.clone();
        let recording = self.recording.is_some();
        let playing = self.macro_task.is_some();

        if self.grid.alt_active() {
            self.scroll_offset = 0.;
        }
        self.scroll_offset = self
            .scroll_offset
            .clamp(0., self.grid.scrollback_len() as f32);
        let scrolled_lines = self.scroll_offset.round() as usize;

        let surface_opacity = surface_opacity(opacity, cx);
        let (surface, surface_foreground) = {
            let palette = cx.global::<TerminalPalette>();
            (palette.background, palette.foreground)
        };
        self.grid.set_reported_colors(surface_foreground, surface);

        let measure = {
            let weak = cx.entity().downgrade();
            let font_family = font_family.clone();
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut gpui_kit::App| {
                let run = TextRun {
                    len: 1,
                    font: gpui_kit::font(font_family.clone()),
                    color: hsla(0., 0., 0., 1.),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from("M"),
                    px(font_size),
                    &[run],
                    None,
                );
                let char_width = shaped.width();
                if char_width > px(0.) {
                    let cols = ((bounds.size.width / char_width).floor() as usize).clamp(10, 500);
                    let rows =
                        ((bounds.size.height / px(line_height)).floor() as usize).clamp(4, 200);
                    let _ = weak.update(cx, |view, cx| {
                        view.layout = Some((bounds, char_width, px(line_height)));
                        view.resize(rows, cols, cx);
                    });
                }
                char_width
            }
        };

        let paint = {
            let entity = cx.entity().clone();
            let font_family = font_family.clone();
            move |bounds: Bounds<Pixels>,
                  char_width: Pixels,
                  window: &mut Window,
                  cx: &mut gpui_kit::App| {
                if char_width <= px(0.) {
                    return;
                }
                let base_font = gpui_kit::font(font_family.clone());
                let (quads, lines) = {
                    let palette = cx.global::<TerminalPalette>().clone();
                    let view = entity.read(cx);
                    let selection = view.selection.map(|s| s.range());
                    build_paint(
                        &view.grid,
                        view.top_line(),
                        selection,
                        bounds,
                        char_width,
                        px(line_height),
                        px(font_size),
                        &base_font,
                        &palette,
                        window,
                    )
                };
                for quad in quads {
                    window.paint_quad(quad);
                }
                for (line, origin) in lines {
                    let _ = line.paint(
                        origin,
                        px(line_height),
                        TextAlign::default(),
                        None,
                        window,
                        cx,
                    );
                }
            }
        };

        div()
            .track_focus(&self.focus_handle)
            .key_context("Terminal")
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _window, cx| {
                view.handle_key(event);
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &SendTab, _window, cx| {
                view.send_input(b"\t");
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &SendTabPrev, _window, cx| {
                view.send_input(b"\x1b[Z");
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &CopySelection, _window, cx| {
                if !view.copy_selection(cx) && CLIPBOARD_SHARES_CONTROL_KEY {
                    view.send_input(b"\x03");
                }
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &CutSelection, _window, cx| {
                if !view.copy_selection(cx) && CLIPBOARD_SHARES_CONTROL_KEY {
                    view.send_input(b"\x18");
                }
                cx.notify();
            }))
            .on_action(cx.listener(|view, _: &PasteClipboard, _window, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    view.paste(&text);
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.focus_handle.focus(window, cx);
                    if view.grid.mouse_mode != 0 && !event.modifiers.shift {
                        if let Some((row, col)) = view.cell_at(event.position, false) {
                            view.send_mouse(0, row, col, true, false);
                        }
                        view.selection = None;
                    } else {
                        view.selection =
                            view.cell_at(event.position, false).map(|cell| Selection {
                                anchor: cell,
                                head: cell,
                                dragging: true,
                            });
                        if view.selection.is_some() {
                            view.start_drag_scroll(window, cx);
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|view, event: &MouseDownEvent, _window, _cx| {
                    if view.grid.mouse_mode != 0
                        && !event.modifiers.shift
                        && let Some((row, col)) = view.cell_at(event.position, false)
                    {
                        view.send_mouse(1, row, col, true, false);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    if view.grid.mouse_mode != 0 && !event.modifiers.shift {
                        if let Some((row, col)) = view.cell_at(event.position, false) {
                            view.send_mouse(2, row, col, true, false);
                        }
                        return;
                    }
                    view.focus_handle.focus(window, cx);
                    if !view.copy_selection(cx)
                        && let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    {
                        view.paste(&text);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, _window, cx| {
                    if view.grid.mouse_mode != 0
                        && !event.modifiers.shift
                        && let Some((row, col)) = view.cell_at(event.position, true)
                    {
                        view.send_mouse(0, row, col, false, false);
                    }
                    view.end_drag();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|view, event: &MouseUpEvent, _window, _cx| {
                    if view.grid.mouse_mode != 0
                        && !event.modifiers.shift
                        && let Some((row, col)) = view.cell_at(event.position, true)
                    {
                        view.send_mouse(1, row, col, false, false);
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|view, event: &MouseUpEvent, _window, _cx| {
                    if view.grid.mouse_mode != 0
                        && !event.modifiers.shift
                        && let Some((row, col)) = view.cell_at(event.position, true)
                    {
                        view.send_mouse(2, row, col, false, false);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _event: &MouseUpEvent, _window, cx| {
                    view.end_drag();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _window, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    let cell = view.cell_at(event.position, true);
                    if let (Some(cell), Some(selection)) = (cell, view.selection.as_mut())
                        && selection.dragging
                        && selection.head != cell
                    {
                        selection.head = cell;
                        cx.notify();
                    }
                }
                if view.grid.mouse_mode >= 1002 && !event.modifiers.shift {
                    let code = match event.pressed_button {
                        Some(MouseButton::Left) => 0,
                        Some(MouseButton::Middle) => 1,
                        Some(MouseButton::Right) => 2,
                        _ => return,
                    };
                    if let Some((row, col)) = view.cell_at(event.position, true)
                        && view.last_mouse_report != Some((code, row, col))
                    {
                        view.last_mouse_report = Some((code, row, col));
                        view.send_mouse(code, row, col, true, true);
                    }
                }
            }))
            .on_scroll(cx.listener(|view, event: &ScrollEvent, _window, cx| {
                let Some((_, _, line_height)) = view.layout else {
                    return;
                };
                let dy = event.delta.pixel_delta(line_height).y;
                if dy == px(0.) {
                    return;
                }
                let scrolled = dy / line_height;
                let lines = ((dy.abs() / line_height).ceil() as usize).clamp(1, 5);
                let up = dy > px(0.);
                if view.grid.mouse_mode != 0 && !event.modifiers.shift {
                    if let Some((row, col)) = view.cell_at(event.position, true) {
                        let button = if up { 64 } else { 65 };
                        let report = view.mouse_report(button, row, col, true, false);
                        view.backend.write_input(&report.repeat(lines));
                    }
                } else if view.grid.alt_active() {
                    let seq: &[u8] = match (up, view.grid.application_cursor_keys) {
                        (true, true) => b"\x1bOA",
                        (true, false) => b"\x1b[A",
                        (false, true) => b"\x1bOB",
                        (false, false) => b"\x1b[B",
                    };
                    view.backend.write_input(&seq.repeat(lines));
                } else {
                    view.scroll_by(scrolled);
                }
                cx.notify();
            }))
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(surface.opacity(surface_opacity))
            .text_color(surface_foreground)
            .font_family(font_family)
            .text_size(px(font_size))
            .line_height(px(line_height))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .flex()
                    .flex_col()
                    .relative()
                    .child(canvas(measure, paint).w_full().flex_1().min_h_0())
                    .when(playing, |this| {
                        this.child(
                            div()
                                .id("macro-playing")
                                .absolute()
                                .bottom(px(10.))
                                .right(px(14.))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(hsla(0., 0., 0.16, 0.9))
                                .text_xs()
                                .text_color(hsla(0., 0., 0.85, 1.))
                                .cursor_pointer()
                                .hover(|style| style.bg(hsla(0., 0., 0.22, 0.95)))
                                .on_click(cx.listener(|view, _, _, cx| view.stop_macro(cx)))
                                .child(Icon::new(Lucide::Play).xsmall())
                                .child("Playing macro")
                                .child(div().text_color(hsla(0., 0.75, 0.65, 1.)).child("Stop")),
                        )
                    })
                    .when(recording, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top(px(6.))
                                .left(px(14.))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(hsla(0., 0., 0.16, 0.9))
                                .text_xs()
                                .text_color(hsla(0., 0., 0.85, 1.))
                                .child(
                                    div()
                                        .size(px(8.))
                                        .rounded_full()
                                        .bg(hsla(0., 0.75, 0.55, 1.)),
                                )
                                .child("Recording macro"),
                        )
                    })
                    .when(scrolled_lines > 0, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top(px(6.))
                                .right(px(14.))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(hsla(0., 0., 0.16, 0.9))
                                .text_xs()
                                .text_color(hsla(0., 0., 0.7, 1.))
                                .child(if scrolled_lines == 1 {
                                    "1 line up".to_string()
                                } else {
                                    format!("{scrolled_lines} lines up")
                                }),
                        )
                    })
                    .when_some(closed_message, |this, msg| {
                        this.child(
                            div()
                                .mt_2()
                                .text_color(hsla(0., 0.6, 0.6, 1.))
                                .child(format!("[session ended: {}]", msg)),
                        )
                    }),
            )
            .when_some(self.monitor.clone(), |this, monitor| {
                this.child(
                    monitor.cached(
                        StyleRefinement::default()
                            .flex_none()
                            .w_full()
                            .h(px(MONITOR_BAR_HEIGHT)),
                    ),
                )
            })
    }
}

pub(super) fn surface_opacity(opacity: f32, cx: &App) -> f32 {
    if opacity < 1.0 && cx.theme().mode.is_dark() {
        0.
    } else {
        opacity
    }
}
