use std::rc::Rc;

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
};
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, PathPromptOptions, SharedString, Window, px,
};

use crate::config::settings::AppSettings;
use crate::explorer::{FileClient, FileEntry, display_name, join_path, parent_path};
use crate::views::dialog::DialogContent;

use super::ExplorerPanel;

impl ExplorerPanel {
    pub(super) fn hide_column_hint_dialog(&self, cx: &mut Context<Self>) {
        crate::views::dialog::open(
            "Hide the scroll hint",
            px(420.),
            cx,
            |dialog, _window, _cx| {
                dialog
                    .child(
                        "This strip appears when the columns are wider than the panel. Hiding \
                         it stops it showing in every file list. You can bring it back from \
                         Settings.",
                    )
                    .button(
                        Button::new("keep-column-hint")
                            .label("Keep it")
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .button(
                        Button::new("hide-column-hint")
                            .primary()
                            .label("Hide")
                            .on_click(|_, window, cx| {
                                cx.global_mut::<AppSettings>().show_column_hint = false;
                                crate::config::settings::save_settings(cx.global::<AppSettings>());
                                cx.refresh_windows();
                                window.remove_window();
                            }),
                    )
            },
        );
    }

    pub(super) fn new_entry_dialog(&self, is_dir: bool, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let (title, placeholder) = if is_dir {
            ("New Folder", "New folder name")
        } else {
            ("New File", "New file name")
        };

        crate::views::dialog::open_with(title, px(360.), cx, move |window, cx| {
            let name = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            crate::views::forms::confirm_on_enter(&name, window, cx);
            name.read(cx).focus_handle(cx).focus(window, cx);
            let submit = {
                let name = name.clone();
                Rc::new(move |cx: &mut gpui_kit::App| {
                    let value = name.read(cx).value().trim().to_string();
                    match (value.is_empty(), is_dir) {
                        (true, _) => {}
                        (false, true) => client.create_dir(value),
                        (false, false) => client.create_file(value),
                    }
                })
            };
            text_prompt(name, "create", "Create", submit)
        });
    }

    pub(super) fn rename_dialog(&self, entry: FileEntry, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let side = self.side;
        let parent = parent_path(side, &entry.path);
        let title = format!("Rename \"{}\"", display_name(&entry.name));

        crate::views::dialog::open_with(title, px(360.), cx, move |window, cx| {
            let name = cx.new(|cx| InputState::new(window, cx).default_value(entry.name.clone()));
            crate::views::forms::confirm_on_enter(&name, window, cx);
            name.read(cx).focus_handle(cx).focus(window, cx);
            let submit = {
                let name = name.clone();
                Rc::new(move |cx: &mut gpui_kit::App| {
                    let value = name.read(cx).value().trim().to_string();
                    if !value.is_empty() {
                        client.rename(entry.path.clone(), join_path(side, &parent, &value));
                    }
                })
            };
            text_prompt(name, "rename", "Rename", submit)
        });
    }

    pub(super) fn delete_dialog(&self, entry: FileEntry, cx: &mut Context<Self>) {
        let client = self.client.clone();

        crate::views::dialog::open("Delete", px(400.), cx, move |dialog, _window, _cx| {
            let client = client.clone();
            let entry = entry.clone();

            dialog
                .child(format!(
                    "Delete {} \"{}\"? This cannot be undone.",
                    if entry.is_dir { "folder" } else { "file" },
                    display_name(&entry.name)
                ))
                .button(
                    Button::new("cancel")
                        .label("Cancel")
                        .on_click(|_, window, _| window.remove_window()),
                )
                .button(Button::new("delete").danger().label("Delete").on_click(
                    move |_, window, _| {
                        if entry.is_dir {
                            client.remove_dir(entry.path.clone());
                        } else {
                            client.remove_file(entry.path.clone());
                        }
                        window.remove_window();
                    },
                ))
        });
    }

    pub(super) fn upload_prompt(&self, directories: bool, cx: &mut Context<Self>) {
        if !matches!(self.client, FileClient::Remote(_)) {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: true,
            prompt: Some(SharedString::from("Upload")),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |panel, cx| {
                    let remote_dir = panel.current_path.clone();
                    panel.upload_paths(&paths, &remote_dir, cx)
                });
            }
        })
        .detach();
    }
}

pub(super) fn text_prompt(
    name: Entity<InputState>,
    id: &'static str,
    label: &'static str,
    submit: Rc<dyn Fn(&mut gpui_kit::App)>,
) -> impl Fn(DialogContent, &mut Window, &mut gpui_kit::App) -> DialogContent {
    move |dialog, _window, _cx| {
        dialog
            .child(Input::new(&name))
            .button(
                Button::new("cancel")
                    .label("Cancel")
                    .on_click(|_, window, _| window.remove_window()),
            )
            .button(Button::new(id).primary().label(label).on_click({
                let submit = submit.clone();
                move |_, window, cx| {
                    submit(cx);
                    window.remove_window();
                }
            }))
            .on_ok({
                let submit = submit.clone();
                move |_, cx| submit(cx)
            })
    }
}
