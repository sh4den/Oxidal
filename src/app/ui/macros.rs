use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{
    App, AppContext as _, Context, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, div, prelude::FluentBuilder as _, px,
};

use gpui_kit::component::button::Button;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    button::ButtonVariants as _,
    h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    v_flex,
};

use crate::app::OxidalApp;
use crate::config::macros::{self, Macro};

const SCRIPT_HELP: &str = "Each line is typed into the terminal and followed by Enter. \
    End a line with \\ to skip its Enter. {wait 2s} pauses, and {ctrl+c} {esc} {tab} \
    {enter} {backspace} {up} {down} {left} {right} {home} {end} send keys. \
    Write \\{ for a literal brace and \\\\ for a backslash.";

struct ScriptError(Option<String>);

pub(in crate::app) fn open_macro_editor(
    existing: Option<Macro>,
    script: String,
    weak_app: WeakEntity<OxidalApp>,
    cx: &mut App,
) {
    let title = if existing.is_some() {
        "Edit Macro"
    } else {
        "New Macro"
    };
    crate::views::dialog_window::open_with(title, px(560.), cx, move |window, cx| {
        let id = existing.as_ref().map(|m| m.id);
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Macro name")
                .default_value(
                    existing
                        .as_ref()
                        .map(|m| m.name.clone())
                        .unwrap_or_default(),
                )
        });
        name.read(cx).focus_handle(cx).focus(window, cx);
        let script = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(10)
                .placeholder("uptime\ndf -h")
                .default_value(script.clone())
        });
        let error = cx.new(|_| ScriptError(None));

        let save: Rc<dyn Fn(&mut App) -> bool> = {
            let name = name.clone();
            let script = script.clone();
            let error = error.clone();
            Rc::new(move |cx: &mut App| {
                let name_value = name.read(cx).value().trim().to_string();
                let script_value = script.read(cx).value().to_string();
                let problem = if name_value.is_empty() {
                    Some("Give the macro a name".to_string())
                } else {
                    macros::parse_script(&script_value).err()
                };
                if let Some(problem) = problem {
                    error.update(cx, |error, cx| {
                        error.0 = Some(problem);
                        cx.notify();
                    });
                    return false;
                }
                let mut item = Macro::new(name_value, script_value);
                if let Some(id) = id {
                    item.id = id;
                }
                let _ = weak_app.update(cx, |app, cx| app.save_macro(item, cx));
                true
            })
        };

        move |dialog, _window, cx| {
            let problem = error.read(cx).0.clone();
            dialog
                .child(v_flex().gap_1().child("Name").child(Input::new(&name)))
                .child(
                    v_flex()
                        .gap_1()
                        .child("Script")
                        .child(
                            Textarea::new(&script).font_family(cx.theme().mono_font_family.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(SCRIPT_HELP),
                        ),
                )
                .child(div().when_some(problem, |this, problem| {
                    this.text_xs().text_color(cx.theme().danger).child(problem)
                }))
                .button(
                    Button::new("cancel")
                        .label("Cancel")
                        .on_click(|_, window, _| window.remove_window()),
                )
                .button(Button::new("save").primary().label("Save").on_click({
                    let save = save.clone();
                    move |_, window, cx| {
                        if save(cx) {
                            window.remove_window();
                        }
                    }
                }))
        }
    });
}

impl OxidalApp {
    fn render_macro_row(
        &self,
        item: &Macro,
        can_play: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = item.id;
        let group = SharedString::from(format!("macro-{id}"));
        let name = SharedString::from(item.name.clone());
        let hover_bg = cx.theme().sidebar_accent.opacity(0.5);

        h_flex()
            .id(SharedString::from(format!("macro-{id}")))
            .group(group.clone())
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .mx_1()
            .rounded_md()
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(
                cx.listener(move |view, event: &gpui_kit::ClickEvent, window, cx| {
                    if event.click_count() >= 2 {
                        view.play_macro(id, window, cx);
                    }
                }),
            )
            .child(
                div()
                    .flex_none()
                    .size(px(24.))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(cx.theme().sidebar_foreground.opacity(0.1))
                    .child(Icon::new(Lucide::SquareTerminal).small()),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_sm().child(name.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(item.summary()),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("play-macro-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Play))
                            .tooltip(if can_play {
                                "Play in the current terminal"
                            } else {
                                "Open a terminal tab to play macros"
                            })
                            .disabled(!can_play)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.play_macro(id, window, cx);
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .invisible()
                            .group_hover(group, |this| this.visible())
                            .child(
                                Button::new(SharedString::from(format!("edit-macro-{id}")))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Settings2)
                                    .tooltip("Edit")
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        let Some(item) =
                                            view.macros.iter().find(|m| m.id == id).cloned()
                                        else {
                                            return;
                                        };
                                        let script = item.script.clone();
                                        open_macro_editor(Some(item), script, cx.weak_entity(), cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("delete-macro-{id}")))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Delete)
                                    .tooltip("Delete")
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        confirm_delete(id, name.clone(), cx.weak_entity(), cx);
                                    })),
                            ),
                    ),
            )
    }

    pub(super) fn render_macros_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let recording_in = self.recording_tab_title(cx);
        let recording = self.recording_terminal(cx).is_some();
        let has_terminal = self
            .active_terminal()
            .is_some_and(|terminal| !terminal.read(cx).is_closed());
        let playing = self
            .active_terminal()
            .is_some_and(|terminal| terminal.read(cx).is_playing_macro());

        let record_button = if recording {
            Button::new("macro-record")
                .ghost()
                .xsmall()
                .icon(Icon::new(Lucide::Square).text_color(cx.theme().danger))
                .tooltip("Stop Recording")
        } else {
            Button::new("macro-record")
                .ghost()
                .xsmall()
                .icon(Icon::new(Lucide::CircleDot))
                .tooltip(if has_terminal {
                    "Record Keystrokes"
                } else {
                    "Open a terminal tab to record a macro"
                })
                .disabled(!has_terminal)
        }
        .on_click(cx.listener(|view, _, _, cx| view.toggle_macro_recording(cx)));

        let rows: Vec<gpui_kit::AnyElement> = self
            .macros
            .iter()
            .map(|item| {
                self.render_macro_row(item, has_terminal, cx)
                    .into_any_element()
            })
            .collect();

        v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Macros"),
                    )
                    .child(
                        h_flex().gap_1().child(record_button).child(
                            Button::new("macro-add")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Plus)
                                .tooltip("New Macro")
                                .on_click(cx.listener(|_, _, _, cx| {
                                    open_macro_editor(None, String::new(), cx.weak_entity(), cx);
                                })),
                        ),
                    ),
            )
            .when(recording, |this| {
                this.child(
                    h_flex()
                        .mx_2()
                        .mb_2()
                        .p_2()
                        .gap_2()
                        .items_start()
                        .rounded_md()
                        .bg(cx.theme().danger.opacity(0.12))
                        .child(
                            div()
                                .flex_none()
                                .mt(px(5.))
                                .size(px(8.))
                                .rounded_full()
                                .bg(cx.theme().danger),
                        )
                        .child(div().text_xs().child(match recording_in {
                            Some(title) => format!(
                                "Recording what you type in \"{title}\". Press stop to save it \
                                     as a macro."
                            ),
                            None => "Recording. Press stop to save it as a macro.".to_string(),
                        })),
                )
            })
            .when(playing, |this| {
                this.child(
                    h_flex()
                        .mx_2()
                        .mb_2()
                        .p_2()
                        .gap_2()
                        .items_center()
                        .rounded_md()
                        .bg(cx.theme().primary.opacity(0.12))
                        .child(
                            Icon::new(Lucide::Play)
                                .xsmall()
                                .text_color(cx.theme().primary),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .child("Playing a macro in this terminal"),
                        )
                        .child(
                            Button::new("macro-stop-playback")
                                .xsmall()
                                .outline()
                                .label("Stop")
                                .on_click(cx.listener(|view, _, _, cx| view.stop_active_macro(cx))),
                        ),
                )
            })
            .child(
                v_flex()
                    .id("macros-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .py_1()
                    .children(rows)
                    .when(self.macros.is_empty(), |this| {
                        this.child(div().px_3().py_4().text_xs().text_color(muted).child(
                            "No macros yet. Press the record button to capture what you type \
                                 in a terminal, or + to write one.",
                        ))
                    }),
            )
    }
}

fn confirm_delete(
    id: uuid::Uuid,
    name: SharedString,
    weak_app: WeakEntity<OxidalApp>,
    cx: &mut App,
) {
    crate::views::dialog_window::open("Delete Macro", px(400.), cx, move |dialog, _, _| {
        let weak_app = weak_app.clone();
        dialog
            .child(format!("Delete the macro \"{name}\"?"))
            .button(
                Button::new("cancel")
                    .label("Cancel")
                    .on_click(|_, window, _| window.remove_window()),
            )
            .button(Button::new("delete").danger().label("Delete").on_click(
                move |_, window, cx| {
                    let _ = weak_app.update(cx, |app, cx| app.delete_macro(id, cx));
                    window.remove_window();
                },
            ))
    });
}
