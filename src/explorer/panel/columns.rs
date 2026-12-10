use gpui_kit::{Context, Empty, EntityId, IntoElement, Pixels, Render, SharedString, Window};

use crate::explorer::{
    FileEntry, display_name, format_kind, format_modified, format_permissions, format_size,
};

use super::ExplorerPanel;

pub(super) const HEADER_HEIGHT: f32 = 26.;
pub(super) const ICON_COL_WIDTH: f32 = 16.;
pub(super) const ROW_PADDING_X: f32 = 8.;
pub(super) const COLUMN_GAP: f32 = 8.;
pub(super) const NAME_MIN_WIDTH: f32 = 120.;
pub(super) const COLUMN_STRIP_WIDTH: f32 = 28.;
pub(super) const SCROLL_HINT_LABEL_WIDTH: f32 = 14.;
pub(super) const SCROLL_HINT_LABEL_HEIGHT: f32 = 112.;
pub(super) const COLUMN_MIN_WIDTH: f32 = 48.;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ListColumn {
    Name,
    Size,
    Kind,
    Modified,
    Accessed,
    Access,
    Owner,
    Group,
}

impl ListColumn {
    pub(super) const COUNT: usize = 8;
    pub(super) const ALL: [ListColumn; Self::COUNT] = [
        ListColumn::Name,
        ListColumn::Size,
        ListColumn::Kind,
        ListColumn::Modified,
        ListColumn::Accessed,
        ListColumn::Access,
        ListColumn::Owner,
        ListColumn::Group,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            ListColumn::Name => "Name",
            ListColumn::Size => "Size",
            ListColumn::Kind => "Kind",
            ListColumn::Modified => "Modified",
            ListColumn::Accessed => "Accessed",
            ListColumn::Access => "Access",
            ListColumn::Owner => "Owner",
            ListColumn::Group => "Group",
        }
    }

    pub(super) fn default_width(self) -> f32 {
        match self {
            // The real Name default is filling the viewport; this is only
            // the fallback lower bound.
            ListColumn::Name => NAME_MIN_WIDTH,
            ListColumn::Size => 72.,
            ListColumn::Kind => 64.,
            ListColumn::Modified => 110.,
            ListColumn::Accessed => 110.,
            ListColumn::Access => 72.,
            ListColumn::Owner => 72.,
            ListColumn::Group => 72.,
        }
    }

    pub(super) fn right_align(self) -> bool {
        matches!(self, ListColumn::Size)
    }
}

pub(super) struct ColumnResize {
    pub(super) column: ListColumn,
    pub(super) start_width: f32,
    pub(super) start_x: Pixels,
}

#[derive(Clone)]
pub(super) struct ColumnDrag(pub(super) EntityId);

impl Render for ColumnDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub(super) struct RowText {
    pub(super) id: SharedString,
    pub(super) path: SharedString,
    pub(super) name: SharedString,
    pub(super) size: SharedString,
    pub(super) kind: SharedString,
    modified: SharedString,
    accessed: SharedString,
    access: SharedString,
    owner: SharedString,
    group: SharedString,
}

impl RowText {
    pub(super) fn new(entry: &FileEntry) -> Self {
        let text = |value: String| SharedString::from(value);
        Self {
            id: text(format!("sftp-entry-{}", entry.path)),
            path: text(entry.path.clone()),
            name: text(display_name(&entry.name)),
            size: if entry.is_dir {
                SharedString::default()
            } else {
                text(format_size(entry.size))
            },
            kind: text(format_kind(entry)),
            modified: text(entry.modified.map(format_modified).unwrap_or_default()),
            accessed: text(entry.accessed.map(format_modified).unwrap_or_default()),
            access: text(format_permissions(entry.is_dir, entry.permissions)),
            owner: text(entry.owner.clone().unwrap_or_default()),
            group: text(entry.group.clone().unwrap_or_default()),
        }
    }

    pub(super) fn column(&self, column: ListColumn) -> SharedString {
        match column {
            ListColumn::Name => self.name.clone(),
            ListColumn::Size => self.size.clone(),
            ListColumn::Kind => self.kind.clone(),
            ListColumn::Modified => self.modified.clone(),
            ListColumn::Accessed => self.accessed.clone(),
            ListColumn::Access => self.access.clone(),
            ListColumn::Owner => self.owner.clone(),
            ListColumn::Group => self.group.clone(),
        }
    }
}

impl ExplorerPanel {
    pub(super) fn is_hidden(&self, column: ListColumn) -> bool {
        self.hidden_columns[column as usize]
    }

    pub(super) fn visible_columns(&self) -> impl Iterator<Item = ListColumn> + '_ {
        ListColumn::ALL
            .into_iter()
            .filter(|column| !self.is_hidden(*column))
    }

    /// Width of the name column; unset means fill the visible list area so
    /// the other columns start exactly past its right edge.
    pub(super) fn resolved_name_width(&self) -> f32 {
        if let Some(width) = self.column_widths[ListColumn::Name as usize] {
            return width;
        }
        let viewport = f32::from(self.h_scroll.bounds().size.width);
        if viewport > 0. {
            (viewport - (2. * ROW_PADDING_X + ICON_COL_WIDTH + COLUMN_GAP)).max(NAME_MIN_WIDTH)
        } else {
            280.
        }
    }

    pub(super) fn column_width(&self, column: ListColumn) -> f32 {
        if column == ListColumn::Name {
            return self.resolved_name_width();
        }
        self.column_widths[column as usize].unwrap_or(column.default_width())
    }

    pub(super) fn set_column_width(&mut self, column: ListColumn, width: f32) {
        let min = if column == ListColumn::Name {
            NAME_MIN_WIDTH
        } else {
            COLUMN_MIN_WIDTH
        };
        self.column_widths[column as usize] = Some(width.max(min));
    }

    pub(super) fn reset_column_width(&mut self, column: ListColumn) {
        self.column_widths[column as usize] = None;
    }
}
