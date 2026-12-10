use gpui_kit::Window;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

use crate::explorer::FileEntry;

use super::ExplorerPanel;

pub(super) fn entry_menu(
    menu: PopupMenu,
    view: &gpui_kit::Entity<ExplorerPanel>,
    entry: FileEntry,
    is_remote: bool,
    window: &mut Window,
) -> PopupMenu {
    let mut menu = menu;
    if !entry.is_dir && is_remote {
        let edit_entry = entry.clone();
        menu = menu.item(PopupMenuItem::new("Edit").on_click(
            window.listener_for(view, move |panel, _, _, cx| {
                panel.open_in_editor(&edit_entry, cx)
            }),
        ));
    }
    if !entry.is_dir {
        let open_entry = entry.clone();
        let label = if is_remote {
            "Open in default app"
        } else {
            "Open"
        };
        menu = menu.item(PopupMenuItem::new(label).on_click(
            window.listener_for(view, move |panel, _, _, cx| {
                panel.open_file(&open_entry, cx)
            }),
        ));
    }
    if is_remote {
        let target = entry.clone();
        menu = menu.item(PopupMenuItem::new("Download").on_click(
            window.listener_for(view, move |panel, _, _, cx| {
                panel.download(target.clone(), cx)
            }),
        ));
    }
    if !entry.is_dir || is_remote {
        menu = menu.separator();
    }
    let renamed = entry.clone();
    menu = menu.item(PopupMenuItem::new("Rename").on_click(
        window.listener_for(view, move |panel, _, _window, cx| {
            panel.rename_dialog(renamed.clone(), cx)
        }),
    ));
    menu.item(PopupMenuItem::new("Delete").on_click(
        window.listener_for(view, move |panel, _, _window, cx| {
            panel.delete_dialog(entry.clone(), cx)
        }),
    ))
}

pub(super) fn folder_menu(
    menu: PopupMenu,
    view: &gpui_kit::Entity<ExplorerPanel>,
    is_remote: bool,
    window: &mut Window,
) -> PopupMenu {
    let mut menu = menu
        .item(PopupMenuItem::new("New File").on_click(
            window.listener_for(view, |panel, _, _window, cx| {
                panel.new_entry_dialog(false, cx)
            }),
        ))
        .item(PopupMenuItem::new("New Folder").on_click(
            window.listener_for(view, |panel, _, _window, cx| {
                panel.new_entry_dialog(true, cx)
            }),
        ));
    if is_remote {
        menu = menu
            .item(PopupMenuItem::new("Upload Files...").on_click(
                window.listener_for(view, |panel, _, _, cx| panel.upload_prompt(false, cx)),
            ))
            .item(PopupMenuItem::new("Upload Folders...").on_click(
                window.listener_for(view, |panel, _, _, cx| panel.upload_prompt(true, cx)),
            ));
    }
    menu.separator().item(
        PopupMenuItem::new("Refresh")
            .on_click(window.listener_for(view, |panel, _, _, cx| panel.refresh(cx))),
    )
}
