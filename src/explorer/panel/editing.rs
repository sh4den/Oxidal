use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{ClickEvent, Context, ParentElement as _, Styled as _, Window, div, px};

use crate::config::settings::{AppSettings, EditUploadMode, RemoteOpenMode};
use crate::explorer::{
    FileClient, FileEntry, PanelSide, display_name, is_runnable, safe_local_name,
};

use super::ExplorerPanel;

pub(super) const EDIT_POLL_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const EDIT_SETTLE_TIME: Duration = Duration::from_millis(500);
pub(super) const EDITOR_MAX_BYTES: u64 = 1024 * 1024;

pub(super) struct EditWatch {
    remote: String,
    local: PathBuf,
    baseline: Option<SystemTime>,
    prompting: bool,
}

pub(super) fn file_mtime(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

pub(super) fn edited_label(local: &std::path::Path, remote: &str) -> String {
    let raw = local
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| remote.to_string());
    display_name(&raw)
}

impl ExplorerPanel {
    pub(super) fn open_entry(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        if entry.is_dir {
            self.navigate(entry.path.clone(), cx);
        } else {
            self.selected = Some(entry.path.clone());
            match self.side {
                PanelSide::Local => self.open_file(entry, cx),
                PanelSide::Remote => self.open_remote(entry, cx),
            }
            cx.notify();
        }
    }

    pub(super) fn open_remote(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        match cx.global::<AppSettings>().remote_open {
            Some(RemoteOpenMode::Editor) => self.open_in_editor(entry, cx),
            Some(RemoteOpenMode::DefaultApp) => self.open_file(entry, cx),
            Some(RemoteOpenMode::Ask) => self.choose_open_dialog(entry.clone(), cx),
            None => self.first_open_dialog(entry.clone(), cx),
        }
    }

    pub(super) fn first_open_dialog(&self, entry: FileEntry, cx: &mut Context<Self>) {
        let view = cx.entity();
        let name = display_name(&entry.name);

        crate::views::dialog::open(
            "How should remote files open?",
            px(500.),
            cx,
            move |dialog, _window, cx| {
                let choose = |mode: RemoteOpenMode| {
                    let view = view.clone();
                    let entry = entry.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui_kit::App| {
                        cx.global_mut::<AppSettings>().remote_open = Some(mode);
                        crate::config::settings::save_settings(cx.global::<AppSettings>());
                        window.remove_window();
                        view.update(cx, |panel, cx| match mode {
                            RemoteOpenMode::Editor => panel.open_in_editor(&entry, cx),
                            RemoteOpenMode::DefaultApp => panel.open_file(&entry, cx),
                            RemoteOpenMode::Ask => panel.choose_open_dialog(entry.clone(), cx),
                        });
                    }
                };

                dialog
                    .child(format!(
                        "You double-clicked \"{name}\". Oxidal can open remote files in its \
                         built-in editor or hand them to the app your system uses for that \
                         file type."
                    ))
                    .child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .p_2p5()
                            .rounded_md()
                            .border_1()
                            .border_color(cx.theme().warning.opacity(0.5))
                            .bg(cx.theme().warning.opacity(0.12))
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .small()
                                    .text_color(cx.theme().warning)
                                    .flex_none(),
                            )
                            .child(div().flex_1().min_w_0().text_sm().child(
                                "Opening with another app writes a temporary copy of the \
                                 remote file to this computer's disk. While it exists, any \
                                 process running under your account can read it, and after \
                                 deletion it may remain recoverable by anyone with access to \
                                 the disk unless the volume is encrypted. The built-in editor \
                                 keeps the file in Oxidal's memory and uploads it straight \
                                 back to the server.",
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("You can change this anytime in Settings → Files."),
                    )
                    .button(
                        Button::new("first-open-ask")
                            .label("Ask each time")
                            .on_click(choose(RemoteOpenMode::Ask)),
                    )
                    .button(
                        Button::new("first-open-default")
                            .label("Default app")
                            .on_click(choose(RemoteOpenMode::DefaultApp)),
                    )
                    .button(
                        Button::new("first-open-editor")
                            .primary()
                            .label("Built-in editor")
                            .on_click(choose(RemoteOpenMode::Editor)),
                    )
            },
        );
    }

    pub(super) fn choose_open_dialog(&self, entry: FileEntry, cx: &mut Context<Self>) {
        let view = cx.entity();
        let title = format!("Open \"{}\"", display_name(&entry.name));

        crate::views::dialog::open(title, px(440.), cx, move |dialog, _window, _cx| {
            let default_view = view.clone();
            let default_entry = entry.clone();
            let editor_view = view.clone();
            let editor_entry = entry.clone();

            dialog
                .child(
                    "The built-in editor keeps the file in memory. The default app writes a \
                     temporary copy to this computer's disk.",
                )
                .button(
                    Button::new("choose-open-default")
                        .label("Default app")
                        .on_click(move |_, window, cx| {
                            window.remove_window();
                            default_view
                                .update(cx, |panel, cx| panel.open_file(&default_entry, cx));
                        }),
                )
                .button(
                    Button::new("choose-open-editor")
                        .primary()
                        .label("Built-in editor")
                        .on_click(move |_, window, cx| {
                            window.remove_window();
                            editor_view
                                .update(cx, |panel, cx| panel.open_in_editor(&editor_entry, cx));
                        }),
                )
        });
    }

    pub(super) fn open_file(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        if self.side == PanelSide::Local {
            if let Err(err) = open::that_detached(&entry.path) {
                self.error = Some(format!(
                    "Couldn't open {}: {err}",
                    display_name(&entry.name)
                ));
                cx.notify();
            }
            return;
        }

        let name = safe_local_name(&entry.name);
        if is_runnable(&name) {
            self.error = Some(format!(
                "\"{}\" is the kind of file the system would run rather than show. Download it \
                 with the arrow button and open it yourself if you trust this server.",
                display_name(&entry.name)
            ));
            cx.notify();
            return;
        }

        self.download_and_watch(entry, cx);
    }

    pub(super) fn download_and_watch(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        let name = safe_local_name(&entry.name);
        let dir = match crate::platform::tempdir::private_dir("oxidal-open") {
            Ok(dir) => dir,
            Err(err) => {
                self.error = Some(format!("Couldn't prepare temp folder: {err}"));
                cx.notify();
                return;
            }
        };
        if let FileClient::Remote(client) = &self.client {
            let local = dir.join(name);
            client.download_and_open(entry.path.clone(), local.clone());
            self.opened_temp_dirs.push(dir);
            self.edit_watches.retain(|watch| watch.remote != entry.path);
            self.edit_watches.push(EditWatch {
                remote: entry.path.clone(),
                local,
                baseline: None,
                prompting: false,
            });
        }
    }

    pub(super) fn open_in_editor(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        let FileClient::Remote(client) = &self.client else {
            return;
        };
        if entry.size > EDITOR_MAX_BYTES {
            self.error = Some(format!(
                "\"{}\" is {}, too large for the built-in editor. Right-click it and choose \
                 \"Open in default app\" or \"Download\".",
                display_name(&entry.name),
                crate::explorer::format_size(entry.size)
            ));
            cx.notify();
            return;
        }
        self.pending_edits
            .retain(|pending| pending.path != entry.path);
        self.pending_edits.push(entry.clone());
        client.read_file(entry.path.clone());
        cx.notify();
    }

    pub(super) fn finish_editor_load(
        &mut self,
        remote: &str,
        result: Result<Vec<u8>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self
            .pending_edits
            .iter()
            .position(|pending| pending.path == remote)
        else {
            return;
        };
        let entry = self.pending_edits.remove(ix);
        match result {
            Err(err) => {
                self.error = Some(err);
                cx.notify();
            }
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => {
                    let FileClient::Remote(client) = &self.client else {
                        return;
                    };
                    let opened = crate::explorer::editor::open(
                        client.clone(),
                        entry.path.clone(),
                        entry.name.clone(),
                        text,
                        cx,
                    );
                    cx.spawn(async move |this, cx| {
                        if let Err(err) = opened.await {
                            let _ = this.update(cx, |panel, cx| {
                                panel.error = Some(format!(
                                    "Couldn't open an editor window for {}: {err}",
                                    display_name(&entry.name)
                                ));
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
                Err(_) => {
                    self.error = Some(format!(
                        "\"{}\" isn't a text file, so the built-in editor can't show it. \
                         Right-click it and choose \"Open in default app\" or \"Download\".",
                        display_name(&entry.name)
                    ));
                    cx.notify();
                }
            },
        }
    }

    pub(super) fn arm_edit_watches(&mut self) {
        for watch in &mut self.edit_watches {
            if watch.baseline.is_none() {
                watch.baseline = file_mtime(&watch.local);
            }
        }
    }

    pub(super) fn poll_edit_watches(&mut self, cx: &mut Context<Self>) {
        let FileClient::Remote(client) = self.client.clone() else {
            return;
        };
        for ix in 0..self.edit_watches.len() {
            let watch = &self.edit_watches[ix];
            if watch.prompting {
                continue;
            }
            let Some(baseline) = watch.baseline else {
                continue;
            };
            let Some(mtime) = file_mtime(&watch.local) else {
                continue;
            };
            if mtime == baseline {
                continue;
            }
            if matches!(mtime.elapsed(), Ok(age) if age < EDIT_SETTLE_TIME) {
                continue;
            }
            let remote = watch.remote.clone();
            let local = watch.local.clone();
            match cx.global::<AppSettings>().edit_upload {
                Some(EditUploadMode::Auto) => {
                    self.edit_watches[ix].baseline = Some(mtime);
                    client.upload(local, remote);
                }
                Some(EditUploadMode::Ask) => {
                    self.edit_watches[ix].prompting = true;
                    self.ask_edit_upload_dialog(remote, local, cx);
                }
                None => {
                    self.edit_watches[ix].prompting = true;
                    self.first_edit_upload_dialog(remote, local, cx);
                }
            }
        }
    }

    pub(super) fn resolve_edit_upload(
        &mut self,
        remote: &str,
        upload: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(watch) = self
            .edit_watches
            .iter_mut()
            .find(|watch| watch.remote == remote)
        else {
            return;
        };
        watch.prompting = false;
        watch.baseline = file_mtime(&watch.local);
        if upload && let FileClient::Remote(client) = &self.client {
            client.upload(watch.local.clone(), remote.to_string());
        }
        cx.notify();
    }

    pub(super) fn first_edit_upload_dialog(
        &self,
        remote: String,
        local: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity();
        let name = edited_label(&local, &remote);

        crate::views::dialog::open(
            "Upload edited file?",
            px(460.),
            cx,
            move |dialog, _window, _cx| {
                let choose = |mode: EditUploadMode| {
                    let view = view.clone();
                    let remote = remote.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui_kit::App| {
                        cx.global_mut::<AppSettings>().edit_upload = Some(mode);
                        crate::config::settings::save_settings(cx.global::<AppSettings>());
                        view.update(cx, |panel, cx| panel.resolve_edit_upload(&remote, true, cx));
                        window.remove_window();
                    }
                };

                dialog
                    .child(format!(
                        "\"{name}\" has changed on your computer. Oxidal can send your edits \
                         back to the server whenever you save. You can change this later in \
                         Settings."
                    ))
                    .on_close({
                        let view = view.clone();
                        let remote = remote.clone();
                        move |_, cx| {
                            view.update(cx, |panel, cx| {
                                panel.resolve_edit_upload(&remote, false, cx)
                            });
                        }
                    })
                    .button(
                        Button::new("edit-upload-ask")
                            .label("Ask each time")
                            .on_click(choose(EditUploadMode::Ask)),
                    )
                    .button(
                        Button::new("edit-upload-auto")
                            .primary()
                            .label("Always upload")
                            .on_click(choose(EditUploadMode::Auto)),
                    )
            },
        );
    }

    pub(super) fn ask_edit_upload_dialog(
        &self,
        remote: String,
        local: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity();
        let name = edited_label(&local, &remote);

        crate::views::dialog::open(
            "Upload changes?",
            px(440.),
            cx,
            move |dialog, _window, _cx| {
                let resolve = |upload: bool| {
                    let view = view.clone();
                    let remote = remote.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui_kit::App| {
                        view.update(cx, |panel, cx| {
                            panel.resolve_edit_upload(&remote, upload, cx)
                        });
                        window.remove_window();
                    }
                };

                dialog
                    .child(format!(
                        "\"{name}\" has changed on your computer. Upload it back to {}?",
                        display_name(&remote)
                    ))
                    .on_ok({
                        let view = view.clone();
                        let remote = remote.clone();
                        move |_, cx| {
                            view.update(cx, |panel, cx| {
                                panel.resolve_edit_upload(&remote, true, cx)
                            });
                        }
                    })
                    .on_close({
                        let view = view.clone();
                        let remote = remote.clone();
                        move |_, cx| {
                            view.update(cx, |panel, cx| {
                                panel.resolve_edit_upload(&remote, false, cx)
                            });
                        }
                    })
                    .button(
                        Button::new("edit-upload-skip")
                            .label("Skip")
                            .on_click(resolve(false)),
                    )
                    .button(
                        Button::new("edit-upload-send")
                            .primary()
                            .label("Upload")
                            .on_click(resolve(true)),
                    )
            },
        );
    }
}
