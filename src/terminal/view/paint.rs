use gpui_kit::{
    Bounds, Font, Hsla, PaintQuad, Pixels, Point, ShapedLine, SharedString, StrikethroughStyle,
    TextRun, UnderlineStyle, Window, fill, point, px, size,
};

use crate::terminal::grid::{Cell, Color, Grid, TerminalPalette};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct RunStyle {
    color: Hsla,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

pub(super) struct RunFonts {
    regular: Font,
    bold: Font,
    italic: Font,
    bold_italic: Font,
}

impl RunFonts {
    pub(super) fn new(base: &Font) -> Self {
        Self {
            regular: base.clone(),
            bold: base.clone().bold(),
            italic: base.clone().italic(),
            bold_italic: base.clone().bold().italic(),
        }
    }

    pub(super) fn run(&self, style: RunStyle, len: usize) -> TextRun {
        let font = match (style.bold, style.italic) {
            (false, false) => &self.regular,
            (true, false) => &self.bold,
            (false, true) => &self.italic,
            (true, true) => &self.bold_italic,
        };
        TextRun {
            len,
            font: font.clone(),
            color: style.color,
            background_color: None,
            underline: style.underline.then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(style.color),
                wavy: false,
            }),
            strikethrough: style.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: Some(style.color),
            }),
        }
    }
}

#[derive(Default)]
pub(super) struct ColorCache {
    last: Option<(Color, Hsla)>,
}

impl ColorCache {
    pub(super) fn resolve(&mut self, color: Color, palette: &TerminalPalette) -> Hsla {
        if let Some((cached, hsla)) = self.last
            && cached == color
        {
            return hsla;
        }
        let hsla = color.as_fg(palette);
        self.last = Some((color, hsla));
        hsla
    }
}

pub(super) fn build_paint(
    grid: &Grid,
    top: f64,
    selection: Option<((usize, usize), (usize, usize))>,
    bounds: Bounds<Pixels>,
    char_width: Pixels,
    line_height: Pixels,
    font_size: Pixels,
    base_font: &Font,
    palette: &TerminalPalette,
    window: &Window,
) -> (Vec<PaintQuad>, Vec<(ShapedLine, Point<Pixels>)>) {
    let mut quads = Vec::with_capacity(grid.rows + 1);
    let mut lines = Vec::with_capacity(grid.rows + 1);

    let first = top.floor().max(0.);
    let shift = line_height * (top - first) as f32;
    let top_line = first as usize;
    let cursor = grid
        .cursor_visible
        .then_some((grid.screen_top_line() + grid.cursor_row, grid.cursor_col));
    let fonts = RunFonts::new(base_font);
    let mut fg_cache = ColorCache::default();

    for row in 0..=grid.rows {
        let line_id = top_line + row;
        let Some(cells) = grid.line_cells(line_id) else {
            continue;
        };
        let y = bounds.origin.y + line_height * row as f32 - shift;
        let cell = |col: usize| -> Cell { cells.get(col).copied().unwrap_or(Cell::BLANK) };

        let cell_bg = |col: usize| -> Option<Hsla> {
            let cell = cell(col);
            if cursor == Some((line_id, col)) {
                Some(palette.cursor)
            } else if selection
                .is_some_and(|(start, end)| (line_id, col) >= start && (line_id, col) <= end)
            {
                Some(palette.selection)
            } else {
                cell.bg.as_bg(palette)
            }
        };
        let mut col = 0;
        while col < grid.cols {
            let bg = cell_bg(col);
            let start = col;
            col += 1;
            while col < grid.cols && cell_bg(col) == bg {
                col += 1;
            }
            if let Some(color) = bg {
                let origin = point(bounds.origin.x + char_width * start as f32, y);
                quads.push(fill(
                    Bounds::new(origin, size(char_width * (col - start) as f32, line_height)),
                    color,
                ));
            }
        }

        let mut text = String::with_capacity(grid.cols);
        let mut runs: Vec<TextRun> = Vec::new();
        let mut style: Option<RunStyle> = None;
        let mut run_start = 0;
        let mut visible_end = 0;

        for col in 0..grid.cols {
            let cell = cell(col);
            let is_cursor = cursor == Some((line_id, col));
            let mut color = if is_cursor {
                palette.background
            } else {
                fg_cache.resolve(cell.fg, palette)
            };
            if cell.dim() {
                color.a *= 0.6;
            }
            let cell_style = RunStyle {
                color,
                bold: cell.bold(),
                italic: cell.italic(),
                underline: cell.underline(),
                strike: cell.strike(),
            };
            if style != Some(cell_style) {
                if let Some(previous) = style {
                    runs.push(fonts.run(previous, text.len() - run_start));
                }
                style = Some(cell_style);
                run_start = text.len();
            }
            let ch = cell.ch();
            text.push(ch);
            if !ch.is_whitespace() || cell_style.underline || cell_style.strike {
                visible_end = text.len();
            }
        }
        if let Some(last) = style {
            runs.push(fonts.run(last, text.len() - run_start));
        }
        if visible_end == 0 {
            continue;
        }
        text.truncate(visible_end);
        let mut remaining = visible_end;
        runs.retain_mut(|run| {
            if remaining == 0 {
                return false;
            }
            run.len = run.len.min(remaining);
            remaining -= run.len;
            true
        });
        let shaped = window.text_system().shape_line(
            SharedString::from(text),
            font_size,
            &runs,
            Some(char_width),
        );
        lines.push((shaped, point(bounds.origin.x, y)));
    }

    (quads, lines)
}
