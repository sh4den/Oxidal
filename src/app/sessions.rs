use std::time::Duration;

use crate::config::session::{self, Session, SessionFolder};
use crate::config::settings::AppSettings;
use crate::security::credentials::Protection;
use crate::security::master_password::{self, Action, ProtectionState};
use crate::views::session_dialog;
use secrecy::{ExposeSecret as _, SecretString};

use gpui_kit::{Context, Window};

use uuid::Uuid;

use super::drag::{DropTarget, FolderDrop, reorder_folders, reorder_sessions};
use super::{OxidalApp, SidebarMode};

fn store_changed_secrets(previous: Option<&Session>, session: &Session) {
    let changed = |old: Option<&SecretString>, new: &SecretString| match old {
        Some(old) => old.expose_secret() != new.expose_secret(),
        None => !new.expose_secret().is_empty(),
    };
    if changed(previous.map(|p| &p.password), &session.password) {
        crate::security::credentials::store_password(session.id, &session.password);
    }
    if changed(previous.map(|p| &p.key_passphrase), &session.key_passphrase) {
        crate::security::credentials::store_key_passphrase(session.id, &session.key_passphrase);
    }
    if changed(previous.map(|p| &p.proxy_password), &session.proxy_password) {
        crate::security::credentials::store_proxy_password(session.id, &session.proxy_password);
    }
}

pub(super) fn matches_filter(session: &Session, query: &str) -> bool {
    query.is_empty()
        || [
            session.name.as_str(),
            session.host.as_str(),
            session.username.as_str(),
            session.kind.label(),
        ]
        .iter()
        .any(|field| field.to_lowercase().contains(query))
}

impl OxidalApp {
    pub fn folders(&self) -> &[SessionFolder] {
        &self.folders
    }

    pub(super) fn open_session_window(
        &mut self,
        existing: Option<Session>,
        cx: &mut Context<Self>,
    ) {
        let key = existing.as_ref().map(|s| s.id);
        if let Some(&handle) = self.session_windows.get(&key)
            && handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            return;
        }
        let weak_app = cx.entity().downgrade();
        let folders = self.folders.clone();
        let opened = session_dialog::open_session_window(existing, folders, weak_app, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = opened.await {
                let _ = this.update(cx, |app, _| app.session_windows.insert(key, handle));
            }
        })
        .detach();
    }

    pub(super) fn when_unlocked(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if !crate::security::credentials::is_locked() {
            then(self, window, cx);
            return;
        }
        if let Some(handle) = self.unlock_window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        let app = cx.weak_entity();
        let main_window = window.window_handle();
        let opened = master_password::open(Action::Unlock, cx, move |cx| {
            let _ = main_window.update(cx, |_, window, cx| {
                let _ = app.update(cx, |app, cx| then(app, window, cx));
            });
        });
        cx.spawn(async move |this, cx| {
            if let Ok(handle) = opened.await {
                let _ = this.update(cx, |app, _| app.unlock_window = Some(handle));
            }
        })
        .detach();
    }

    pub(super) fn auto_lock(&mut self, cx: &mut Context<Self>) {
        self.session_windows
            .retain(|_, handle| handle.update(cx, |_, _, _| {}).is_ok());
        let minutes = cx.global::<AppSettings>().auto_lock_minutes;
        if minutes == 0 || !self.session_windows.is_empty() {
            return;
        }
        if crate::security::credentials::lock_if_idle(Duration::from_secs(u64::from(minutes) * 60))
        {
            master_password::refresh(cx);
        }
    }

    pub(super) fn forget_secrets_when_locked(&mut self, cx: &mut Context<Self>) {
        if cx.global::<ProtectionState>().0 == Protection::Locked {
            self.sessions.iter_mut().for_each(Session::forget_secrets);
        }
    }

    pub(super) fn edit_session(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.when_unlocked(window, cx, move |app, _, cx| {
            if let Some(session) = app.session_with_secrets(id) {
                app.open_session_window(Some(session), cx);
            }
        });
    }

    pub(super) fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.when_unlocked(window, cx, |app, _, cx| app.open_session_window(None, cx));
    }

    pub fn add_session(&mut self, new_session: Session, cx: &mut Context<Self>) {
        store_changed_secrets(None, &new_session);
        self.sessions.push(new_session);
        session::save_sessions(&self.sessions);
        cx.notify();
    }

    pub fn update_session(&mut self, updated: Session, cx: &mut Context<Self>) {
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == updated.id) {
            let mut updated = updated;
            updated.show_hidden_files = existing.show_hidden_files;
            store_changed_secrets(existing.secrets_loaded().then_some(&*existing), &updated);
            *existing = updated;
            session::save_sessions(&self.sessions);
            cx.notify();
        }
    }

    pub(super) fn set_session_show_hidden(&mut self, id: Uuid, value: bool) {
        if let Some(session) = self.sessions.iter_mut().find(|s| s.id == id) {
            session.show_hidden_files = value;
            session::save_sessions(&self.sessions);
        }
    }

    pub(super) fn delete_session(&mut self, id: Uuid, cx: &mut Context<Self>) {
        crate::security::credentials::delete_password(id);
        if let Some(handle) = self.session_windows.remove(&Some(id)) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        self.sessions.retain(|s| s.id != id);
        session::save_sessions(&self.sessions);
        if self.selected_session == Some(id) {
            self.selected_session = None;
        }
        let tab_count_before = self.tabs.len();
        self.save_recording_before_closing(|_, tab| tab.session_id == Some(id), cx);
        self.tabs.retain(|t| t.session_id != Some(id));
        if self.tabs.len() != tab_count_before {
            self.active_tab = if self.tabs.is_empty() { None } else { Some(0) };
            if self.tabs.is_empty() && self.sidebar_mode == SidebarMode::Explorer {
                self.sidebar_mode = SidebarMode::Sessions;
            }
        }
        cx.notify();
    }

    pub fn add_folder(&mut self, folder: SessionFolder, cx: &mut Context<Self>) {
        self.folders.push(folder);
        session::save_folders(&self.folders);
        cx.notify();
    }

    pub fn update_folder(&mut self, updated: SessionFolder, cx: &mut Context<Self>) {
        if let Some(folder) = self.folders.iter_mut().find(|f| f.id == updated.id) {
            *folder = updated;
            session::save_folders(&self.folders);
            cx.notify();
        }
    }

    pub(super) fn delete_folder(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(parent_id) = self
            .folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.parent_id)
        else {
            return;
        };
        self.folders.retain(|f| f.id != id);
        for folder in self.folders.iter_mut() {
            if folder.parent_id == Some(id) {
                folder.parent_id = parent_id;
            }
        }
        session::save_folders(&self.folders);
        for session in self.sessions.iter_mut() {
            if session.folder_id == Some(id) {
                session.folder_id = parent_id;
            }
        }
        session::save_sessions(&self.sessions);
        self.collapsed_folders.remove(&id);
        cx.notify();
    }

    pub(super) fn toggle_folder_collapsed(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if !self.collapsed_folders.remove(&id) {
            self.collapsed_folders.insert(id);
        }
        cx.notify();
    }

    pub(super) fn move_session(&mut self, id: Uuid, target: DropTarget, cx: &mut Context<Self>) {
        if !reorder_sessions(&mut self.sessions, id, target) {
            return;
        }
        if let DropTarget::Into(Some(folder_id)) = target {
            self.collapsed_folders.remove(&folder_id);
        }
        session::save_sessions(&self.sessions);
        cx.notify();
    }

    pub(super) fn move_folder(&mut self, id: Uuid, target: DropTarget, cx: &mut Context<Self>) {
        self.folder_drop = None;
        if !reorder_folders(&mut self.folders, id, target) {
            cx.notify();
            return;
        }
        if let DropTarget::Into(Some(parent_id)) = target {
            self.collapsed_folders.remove(&parent_id);
        }
        session::save_folders(&self.folders);
        cx.notify();
    }

    pub(super) fn set_folder_drop(&mut self, hint: Option<FolderDrop>, cx: &mut Context<Self>) {
        if self.folder_drop != hint {
            self.folder_drop = hint;
            cx.notify();
        }
    }

    pub(super) fn folder_session_count(&self, folder_id: Uuid, query: &str) -> usize {
        self.sessions
            .iter()
            .filter(|s| {
                s.folder_id
                    .is_some_and(|id| session::folder_is_within(&self.folders, id, folder_id))
                    && matches_filter(s, query)
            })
            .count()
    }

    pub(super) fn filter_query(&self, cx: &gpui_kit::App) -> String {
        self.filter.read(cx).value().trim().to_lowercase()
    }

    pub(super) fn is_open(&self, id: Uuid) -> bool {
        self.tabs.iter().any(|tab| tab.session_id == Some(id))
    }

    pub(super) fn session_with_secrets(&mut self, id: Uuid) -> Option<Session> {
        let session = self.sessions.iter_mut().find(|s| s.id == id)?;
        session.ensure_secrets();
        crate::security::credentials::touch();
        Some(session.clone())
    }
}

#[cfg(test)]
#[path = "../../tests/app/sessions.rs"]
mod tests;
