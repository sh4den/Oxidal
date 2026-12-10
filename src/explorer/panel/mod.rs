mod columns;
mod dialogs;
mod drag;
mod editing;
mod list;
mod menus;
mod render;
mod toolbar;
mod transfers;

use std::cell::OnceCell;
use std::path::PathBuf;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, EventEmitter, ScrollHandle, UniformListScrollHandle, Window,
};

use crate::explorer::{
    FileClient, FileDrag, FileEntry, FileEvent, PanelSide, has_parent, parent_path,
};

use columns::{ColumnResize, ListColumn, RowText};
use editing::{EDIT_POLL_INTERVAL, EditWatch};
use transfers::TransferState;

pub struct ExplorerPanel {
    client: FileClient,
    side: PanelSide,
    current_path: String,
    entries: Vec<FileEntry>,
    row_text: Vec<OnceCell<RowText>>,
    visible: Vec<usize>,
    selected: Option<String>,
    context_entry: Option<FileEntry>,
    loading: bool,
    error: Option<String>,
    closed: Option<String>,
    transfer: Option<TransferState>,
    show_hidden: bool,
    on_show_hidden_changed: Box<dyn Fn(bool, &mut gpui_kit::App)>,
    path_input: gpui_kit::Entity<InputState>,
    synced_path: String,
    list_scroll: UniformListScrollHandle,
    h_scroll: ScrollHandle,
    column_widths: [Option<f32>; ListColumn::COUNT],
    hidden_columns: [bool; ListColumn::COUNT],
    resizing: Option<ColumnResize>,
    opened_temp_dirs: Vec<PathBuf>,
    edit_watches: Vec<EditWatch>,
    pending_edits: Vec<FileEntry>,
}

impl Drop for ExplorerPanel {
    fn drop(&mut self) {
        for dir in &self.opened_temp_dirs {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl ExplorerPanel {
    pub fn new(
        host: String,
        port: u16,
        credentials: crate::net::ssh::SshCredentials,
        proxy: Option<crate::net::proxy::ProxyConfig>,
        show_hidden: bool,
        on_show_hidden_changed: impl Fn(bool, &mut gpui_kit::App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let client = super::spawn(host, port, credentials, proxy, ".".to_string());
        Self::from_client(
            FileClient::Remote(client),
            show_hidden,
            on_show_hidden_changed,
            window,
            cx,
        )
    }

    pub fn local(
        start_dir: std::path::PathBuf,
        show_hidden: bool,
        on_show_hidden_changed: impl Fn(bool, &mut gpui_kit::App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::from_client(
            FileClient::Local(super::spawn_local(start_dir)),
            show_hidden,
            on_show_hidden_changed,
            window,
            cx,
        )
    }

    pub fn from_client(
        client: FileClient,
        show_hidden: bool,
        on_show_hidden_changed: impl Fn(bool, &mut gpui_kit::App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let side = client.side();
        let placeholder = match side {
            PanelSide::Local => super::home_dir().to_string_lossy().to_string(),
            PanelSide::Remote => "/".to_string(),
        };
        let path_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(
            &path_input,
            |panel: &mut Self, input, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let path = input.read(cx).value().trim().to_string();
                    if !path.is_empty() {
                        panel.navigate(path, cx);
                    }
                }
            },
        )
        .detach();

        let events = client.events();
        cx.spawn(async move |this, cx| {
            loop {
                match events.recv().await {
                    Ok(FileEvent::Listing { path, entries }) => {
                        if this
                            .update(cx, |panel, cx| {
                                panel.current_path = path;
                                panel.set_entries(entries);
                                panel.loading = false;
                                panel.error = None;
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::Error(message)) => {
                        if this
                            .update(cx, |panel, cx| {
                                panel.loading = false;
                                panel.error = Some(message);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::Reconnecting(message)) => {
                        if this
                            .update(cx, |panel, cx| {
                                panel.loading = true;
                                panel.transfer = None;
                                panel.error = Some(message);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::TransferStarted { label, total }) => {
                        if this
                            .update(cx, |panel, cx| {
                                panel.transfer = Some(TransferState {
                                    label,
                                    transferred: 0,
                                    total,
                                });
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::TransferProgress { transferred }) => {
                        if this
                            .update(cx, |panel, cx| {
                                if let Some(transfer) = panel.transfer.as_mut() {
                                    transfer.transferred = transferred;
                                }
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::TransferFinished {
                        error,
                        local_changed,
                    }) => {
                        if this
                            .update(cx, |panel, cx| {
                                panel.transfer = None;
                                if let Some(err) = error {
                                    panel.error = Some(err);
                                }
                                panel.arm_edit_watches();
                                cx.emit(PanelEvent::TransferFinished { local_changed });
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::FileLoaded { remote, result }) => {
                        if this
                            .update(cx, |panel, cx| {
                                panel.finish_editor_load(&remote, result, cx);
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(FileEvent::Closed(message)) => {
                        let _ = this.update(cx, |panel, cx| {
                            panel.closed =
                                Some(message.unwrap_or_else(|| "Connection closed".to_string()));
                            cx.notify();
                        });
                        break;
                    }
                    Err(_) => break,
                }
            }
        })
        .detach();

        if side == PanelSide::Remote {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(EDIT_POLL_INTERVAL).await;
                    let alive = this.update_in(cx, |panel, _, cx| {
                        panel.poll_edit_watches(cx);
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }

        Self {
            client,
            side,
            current_path: "/".to_string(),
            entries: Vec::new(),
            row_text: Vec::new(),
            visible: Vec::new(),
            selected: None,
            context_entry: None,
            loading: true,
            error: None,
            closed: None,
            transfer: None,
            show_hidden,
            on_show_hidden_changed: Box::new(on_show_hidden_changed),
            path_input,
            synced_path: String::new(),
            list_scroll: UniformListScrollHandle::new(),
            h_scroll: ScrollHandle::new(),
            column_widths: [None; ListColumn::COUNT],
            hidden_columns: [false; ListColumn::COUNT],
            resizing: None,
            opened_temp_dirs: Vec::new(),
            edit_watches: Vec::new(),
            pending_edits: Vec::new(),
        }
    }

    fn navigate(&mut self, path: String, cx: &mut Context<Self>) {
        self.loading = true;
        self.selected = None;
        self.client.list(path);
        cx.notify();
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        if !has_parent(self.side, &self.current_path) {
            return;
        }
        let parent = parent_path(self.side, &self.current_path);
        self.navigate(parent, cx);
    }

    pub fn current_path(&self) -> &str {
        &self.current_path
    }

    fn set_entries(&mut self, entries: Vec<FileEntry>) {
        self.row_text = std::iter::repeat_with(OnceCell::new)
            .take(entries.len())
            .collect();
        self.entries = entries;
        self.rebuild_visible();
    }

    fn row_text(&self, index: usize) -> &RowText {
        self.row_text[index].get_or_init(|| RowText::new(&self.entries[index]))
    }

    fn rebuild_visible(&mut self) {
        let show_hidden = self.show_hidden;
        let mut visible = std::mem::take(&mut self.visible);
        visible.clear();
        visible.extend(
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| show_hidden || !entry.name.starts_with('.'))
                .map(|(index, _)| index),
        );
        self.visible = visible;
    }

    fn entry_at(&self, path: &str) -> Option<FileEntry> {
        self.entries
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
    }

    pub fn selected_entry(&self) -> Option<&FileEntry> {
        let selected = self.selected.as_deref()?;
        self.entries.iter().find(|entry| entry.path == selected)
    }

    pub fn refresh_listing(&mut self, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.navigate(self.current_path.clone(), cx);
    }
}

pub enum PanelEvent {
    TransferRequested { drag: FileDrag, dest_dir: String },
    TransferFinished { local_changed: bool },
    SelectionChanged,
}

impl EventEmitter<PanelEvent> for ExplorerPanel {}
