use std::path::PathBuf;

use gpui_kit::Context;

use crate::config::settings::AppSettings;
use crate::explorer::{
    FileClient, FileDrag, FileEntry, has_parent, join_remote, move_destination, parent_path,
    safe_local_name, unique_destination,
};

use super::{ExplorerPanel, PanelEvent};

pub(super) struct TransferState {
    pub(super) label: String,
    pub(super) transferred: u64,
    pub(super) total: Option<u64>,
}

impl TransferState {
    pub(super) fn percent(&self) -> f32 {
        match self.total {
            Some(total) if total > 0 => (self.transferred as f32 / total as f32 * 100.0).min(100.0),
            _ => 0.0,
        }
    }
}

impl ExplorerPanel {
    pub(super) fn drop_into(&mut self, drag: &FileDrag, target_dir: &str, cx: &mut Context<Self>) {
        if drag.side != self.side {
            cx.emit(PanelEvent::TransferRequested {
                drag: drag.clone(),
                dest_dir: target_dir.to_string(),
            });
            return;
        }
        if drag.source != cx.entity_id() {
            return;
        }
        if let Some(destination) =
            move_destination(self.side, &drag.entry_path, &drag.name, target_dir)
        {
            self.client.move_entry(drag.entry_path.clone(), destination);
            cx.notify();
        }
    }

    pub(super) fn parent_dir(&self) -> Option<String> {
        has_parent(self.side, &self.current_path)
            .then(|| parent_path(self.side, &self.current_path))
    }

    pub(super) fn upload_paths(&self, paths: &[PathBuf], remote_dir: &str, cx: &mut Context<Self>) {
        let FileClient::Remote(client) = &self.client else {
            return;
        };
        for local in paths {
            let name = local
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let remote = join_remote(remote_dir, &name);
            if local.is_dir() {
                client.upload_dir(local.clone(), remote);
            } else {
                client.upload(local.clone(), remote);
            }
        }
        cx.notify();
    }

    pub(super) fn download(&mut self, entry: FileEntry, cx: &mut Context<Self>) {
        let FileClient::Remote(client) = self.client.clone() else {
            return;
        };
        let folder = cx.global::<AppSettings>().resolved_download_dir();
        if let Err(err) = std::fs::create_dir_all(&folder) {
            self.error = Some(format!("Couldn't use {}: {err}", folder.display()));
            cx.notify();
            return;
        }
        let destination = unique_destination(&folder, &safe_local_name(&entry.name));
        if entry.is_dir {
            client.download_dir(entry.path, destination);
        } else {
            client.download(entry.path, destination);
        }
        cx.notify();
    }
}
