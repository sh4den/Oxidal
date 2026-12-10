use std::rc::Rc;

use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState},
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, div, prelude::FluentBuilder as _, px,
};
use uuid::Uuid;

use crate::app::OxidalApp;
use crate::config::session::{
    ItemColor, SessionFolder, folder_is_within, folder_path, folders_in_tree_order,
};

use super::appearance::{SelectedColor, SelectedIcon, color_picker};

pub fn open_new_folder_dialog(
    parent_id: Option<Uuid>,
    folders: Vec<SessionFolder>,
    weak_app: gpui_kit::WeakEntity<OxidalApp>,
    cx: &mut App,
) {
    open_folder_window(None, parent_id, folders, weak_app, cx);
}

pub fn open_edit_folder_dialog(
    folder: SessionFolder,
    folders: Vec<SessionFolder>,
    weak_app: gpui_kit::WeakEntity<OxidalApp>,
    cx: &mut App,
) {
    let parent_id = folder.parent_id;
    open_folder_window(Some(folder), parent_id, folders, weak_app, cx);
}

pub(super) struct SelectedParent(Option<Uuid>);

pub(super) fn parent_picker(
    state: &Entity<SelectedParent>,
    folders: &[SessionFolder],
    editing: Option<Uuid>,
    cx: &App,
) -> impl IntoElement {
    let current = state.read(cx).0;
    let option = |id: Option<Uuid>, label: SharedString| {
        let state = state.clone();
        Button::new(SharedString::from(match id {
            Some(id) => format!("parent-{id}"),
            None => "parent-none".to_string(),
        }))
        .xsmall()
        .when(current == id, |b| b.primary())
        .when(current != id, |b| b.outline())
        .label(label)
        .on_click(move |_, _, cx| {
            state.update(cx, |s, cx| {
                s.0 = id;
                cx.notify();
            });
        })
    };
    let candidates = folders_in_tree_order(folders)
        .into_iter()
        .filter(|f| editing.is_none_or(|editing| !folder_is_within(folders, f.id, editing)));

    v_flex().gap_1().child("Parent Folder").child(
        h_flex()
            .flex_wrap()
            .gap_1()
            .child(option(None, "None".into()))
            .children(
                candidates
                    .map(|f| option(Some(f.id), SharedString::from(folder_path(folders, f.id)))),
            ),
    )
}

pub(super) fn open_folder_window(
    existing: Option<SessionFolder>,
    parent_id: Option<Uuid>,
    folders: Vec<SessionFolder>,
    weak_app: gpui_kit::WeakEntity<OxidalApp>,
    cx: &mut App,
) {
    let title = if existing.is_some() {
        "Edit Folder"
    } else {
        "New Folder"
    };
    crate::views::dialog::open_with(title, px(420.), cx, move |window, cx| {
        let folder_id = existing.as_ref().map(|folder| folder.id);
        let name = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("Folder name");
            match &existing {
                Some(folder) => state.default_value(folder.name.clone()),
                None => state,
            }
        });
        crate::views::forms::confirm_on_enter(&name, window, cx);
        name.read(cx).focus_handle(cx).focus(window, cx);
        let icon = existing.as_ref().and_then(|folder| folder.icon);
        let selected_icon = cx.new(|cx| SelectedIcon::new(icon, window, cx));
        let color = existing
            .as_ref()
            .map_or(ItemColor::Default, |folder| folder.color);
        let selected_color = cx.new(|_cx| SelectedColor(color));
        let selected_parent = cx.new(|_cx| SelectedParent(parent_id));

        let do_save: Rc<dyn Fn(&mut App)> = {
            let name = name.clone();
            let selected_icon = selected_icon.clone();
            let selected_color = selected_color.clone();
            let selected_parent = selected_parent.clone();
            Rc::new(move |cx: &mut App| {
                let value = name.read(cx).value().trim().to_string();
                if value.is_empty() {
                    return;
                }
                let mut folder = SessionFolder::new(value);
                folder.icon = selected_icon.read(cx).icon;
                folder.color = selected_color.read(cx).0;
                folder.parent_id = selected_parent.read(cx).0;
                let _ = weak_app.update(cx, |app, cx| match folder_id {
                    Some(id) => {
                        folder.id = id;
                        app.update_folder(folder, cx);
                    }
                    None => app.add_folder(folder, cx),
                });
            })
        };

        move |dialog, _window, cx| {
            dialog
                .child(v_flex().gap_1().child("Name").child(Input::new(&name)))
                .child(selected_icon.clone())
                .child(color_picker(&selected_color, cx))
                .child(div().when(!folders.is_empty(), |this| {
                    this.child(parent_picker(&selected_parent, &folders, folder_id, cx))
                }))
                .button(
                    Button::new("cancel")
                        .label("Cancel")
                        .on_click(|_, window, _| window.remove_window()),
                )
                .button(Button::new("save").primary().label("Save").on_click({
                    let do_save = do_save.clone();
                    move |_, window, cx| {
                        do_save(cx);
                        window.remove_window();
                    }
                }))
                .on_ok({
                    let do_save = do_save.clone();
                    move |_, cx| do_save(cx)
                })
        }
    });
}
