use gpui_kit::{ClipboardItem, Context, KeyDownEvent, Pixels, Point, Window, px};

use super::{
    AUTOSCROLL_MAX, AUTOSCROLL_MIN, AUTOSCROLL_POWER, AUTOSCROLL_RANGE, AUTOSCROLL_TICK,
    RESIZE_SETTLE, TerminalView, WORD_MOTION_USES_ALT,
};

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub(super) anchor: (usize, usize),
    pub(super) head: (usize, usize),
    pub(super) dragging: bool,
}

impl Selection {
    pub(super) fn range(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }
}

pub(super) fn sanitize_paste(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\r');
            }
            '\n' => out.push('\r'),
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }

    out
}

impl TerminalView {
    pub(super) fn handle_key(&mut self, event: &KeyDownEvent) {
        if event.keystroke.modifiers.shift && !self.grid.alt_active() {
            let page = self.grid.rows.max(1);
            match event.keystroke.key.as_str() {
                "pageup" => {
                    self.scroll_by(page as f32);
                    return;
                }
                "pagedown" => {
                    self.scroll_by(-(page as f32));
                    return;
                }
                _ => {}
            }
        }
        if let Some(bytes) = translate_key(event, self.grid.application_cursor_keys) {
            self.selection = None;
            self.send_input(&bytes);
        }
    }

    pub(super) fn scroll_by(&mut self, lines: f32) {
        let max = self.grid.scrollback_len() as f32;
        self.scroll_offset = (self.scroll_offset + lines).clamp(0., max);
    }

    pub(super) fn top_line(&self) -> f64 {
        self.grid.screen_top_line() as f64 - self.scroll_offset as f64
    }

    pub(super) fn autoscroll_speed(&self, position: Point<Pixels>) -> f32 {
        let Some((bounds, _, line_height)) = self.layout else {
            return 0.;
        };
        if line_height <= px(0.) {
            return 0.;
        }
        let over = if position.y < bounds.origin.y {
            (bounds.origin.y - position.y) / line_height
        } else if position.y > bounds.bottom() {
            -((position.y - bounds.bottom()) / line_height)
        } else {
            return 0.;
        };
        let ratio = (over.abs() / AUTOSCROLL_RANGE).clamp(0., 1.);
        let speed =
            AUTOSCROLL_MIN + (AUTOSCROLL_MAX - AUTOSCROLL_MIN) * ratio.powf(AUTOSCROLL_POWER);
        if over > 0. { speed } else { -speed }
    }

    pub(super) fn drag_scroll_tick(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.selection.is_some_and(|selection| selection.dragging) {
            return false;
        }
        let position = window.mouse_position();
        let speed = self.autoscroll_speed(position);
        let before = self.scroll_offset;
        if speed != 0. {
            self.scroll_by(speed * AUTOSCROLL_TICK.as_secs_f32());
        }
        let mut changed = self.scroll_offset != before;
        if let Some(cell) = self.cell_at(position, true)
            && let Some(selection) = self.selection.as_mut()
            && selection.head != cell
        {
            selection.head = cell;
            changed = true;
        }
        if changed {
            cx.notify();
        }
        true
    }

    pub(super) fn start_drag_scroll(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.drag_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(AUTOSCROLL_TICK).await;
                let running = this
                    .update_in(cx, |view, window, cx| view.drag_scroll_tick(window, cx))
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        }));
    }

    pub(super) fn resize(&mut self, rows: usize, cols: usize, cx: &mut Context<Self>) {
        if rows == self.grid.rows && cols == self.grid.cols {
            return;
        }
        self.grid.resize(rows, cols);
        self.resize_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESIZE_SETTLE).await;
            let _ = this.update(cx, |view, _| view.backend.resize(rows as u16, cols as u16));
        }));
        self.selection = None;
        cx.notify();
    }

    pub(super) fn cell_at(&self, position: Point<Pixels>, clamp: bool) -> Option<(usize, usize)> {
        let (bounds, char_width, line_height) = self.layout?;
        if char_width <= px(0.) || line_height <= px(0.) {
            return None;
        }
        if !clamp && !bounds.contains(&position) {
            return None;
        }
        let col = ((position.x - bounds.origin.x) / char_width).floor() as isize;
        let top = self.top_line();
        let offset = ((position.y - bounds.origin.y) / line_height) as f64;
        let first = top.floor().max(0.);
        let last = (top + self.grid.rows as f64).ceil() - 1.;
        let line = (top + offset).floor().clamp(first, last.max(first));
        Some((
            line.max(0.) as usize,
            col.clamp(0, self.grid.cols as isize - 1) as usize,
        ))
    }

    pub(super) fn send_mouse(
        &mut self,
        button: u8,
        line: usize,
        col: usize,
        press: bool,
        drag: bool,
    ) {
        if self.grid.mouse_mode == 0 {
            return;
        }
        if !drag {
            self.last_mouse_report = None;
        }
        let bytes = self.mouse_report(button, line, col, press, drag);
        self.backend.write_input(&bytes);
    }

    pub(super) fn mouse_report(
        &self,
        button: u8,
        line: usize,
        col: usize,
        press: bool,
        drag: bool,
    ) -> Vec<u8> {
        let row = line.saturating_sub(self.grid.screen_top_line());
        let code = button + if drag { 32 } else { 0 };
        if self.grid.mouse_sgr {
            format!(
                "\x1b[<{};{};{}{}",
                code,
                col + 1,
                row + 1,
                if press { 'M' } else { 'm' }
            )
            .into_bytes()
        } else {
            let cb = 32 + if press { code } else { 3 };
            let cx = 32 + (col + 1).min(223) as u8;
            let cy = 32 + (row + 1).min(223) as u8;
            vec![0x1b, b'[', b'M', cb, cx, cy]
        }
    }

    pub(super) fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection.as_ref()?.range();
        let mut out = String::new();
        for line_id in start.0..=end.0 {
            let Some(cells) = self.grid.line_cells(line_id) else {
                continue;
            };
            let last = cells.len().saturating_sub(1);
            let from = if line_id == start.0 { start.1 } else { 0 };
            let to = if line_id == end.0 {
                end.1.min(last)
            } else {
                last
            };
            let mut line: String = cells
                .get(from..=to)
                .unwrap_or_default()
                .iter()
                .map(|cell| cell.ch())
                .collect();
            while line.ends_with(' ') {
                line.pop();
            }
            if line_id != start.0 {
                out.push('\n');
            }
            out.push_str(&line);
        }
        Some(out)
    }

    pub(super) fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selected_text().filter(|text| !text.is_empty()) else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.selection = None;
        true
    }

    pub(super) fn paste(&mut self, text: &str) {
        self.scroll_offset = 0.;
        self.selection = None;
        let text = sanitize_paste(text);
        if self.grid.bracketed_paste {
            let mut bytes = b"\x1b[200~".to_vec();
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
            self.backend.write_input(&bytes);
            if let Some(recording) = self.recording.as_mut() {
                recording.extend_from_slice(text.as_bytes());
            }
        } else {
            self.send_input(text.as_bytes());
        }
    }

    pub(super) fn end_drag(&mut self) {
        self.drag_task = None;
        if let Some(selection) = self.selection.as_mut() {
            selection.dragging = false;
        }
        if self.selection.is_some_and(|s| s.anchor == s.head) {
            self.selection = None;
        }
    }
}

pub(super) fn translate_key(
    event: &KeyDownEvent,
    application_cursor_keys: bool,
) -> Option<Vec<u8>> {
    let keystroke = &event.keystroke;

    if keystroke.modifiers.control && keystroke.key.len() == 1 {
        let c = keystroke.key.chars().next()?;
        if c.is_ascii_alphabetic() {
            let byte = (c.to_ascii_uppercase() as u8) - b'A' + 1;
            return Some(vec![byte]);
        }
    }

    let modifiers = &keystroke.modifiers;

    if WORD_MOTION_USES_ALT && modifiers.alt && !modifiers.control && !modifiers.platform {
        match keystroke.key.as_str() {
            "left" => return Some(b"\x1bb".to_vec()),
            "right" => return Some(b"\x1bf".to_vec()),
            _ => {}
        }
    }

    let modifier_code = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.control);
    if modifier_code > 1 {
        let final_byte = match keystroke.key.as_str() {
            "up" => Some('A'),
            "down" => Some('B'),
            "right" => Some('C'),
            "left" => Some('D'),
            "end" => Some('F'),
            "home" => Some('H'),
            _ => None,
        };
        if let Some(final_byte) = final_byte {
            return Some(format!("\x1b[1;{modifier_code}{final_byte}").into_bytes());
        }
    }

    let app_mode = application_cursor_keys;
    let bytes: &[u8] = match keystroke.key.as_str() {
        "enter" => b"\r",
        "backspace" => b"\x7f",
        "tab" => b"\t",
        "escape" => b"\x1b",
        "space" => b" ",
        "up" if app_mode => b"\x1bOA",
        "down" if app_mode => b"\x1bOB",
        "right" if app_mode => b"\x1bOC",
        "left" if app_mode => b"\x1bOD",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "home" if app_mode => b"\x1bOH",
        "end" if app_mode => b"\x1bOF",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "delete" => b"\x1b[3~",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        _ => {
            if let Some(key_char) = &keystroke.key_char {
                return Some(key_char.as_bytes().to_vec());
            }
            return None;
        }
    };
    Some(bytes.to_vec())
}
