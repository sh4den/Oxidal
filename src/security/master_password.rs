use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Root, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, FontWeight, Global, IntoElement,
    ParentElement as _, Render, Styled as _, Task, TaskExt as _, Window, WindowHandle, div,
    prelude::FluentBuilder as _, px,
};
use secrecy::SecretString;

use crate::config::settings::{self, AppSettings};
use crate::security::credentials::{self, Protection};

const MIN_LENGTH: usize = 12;

pub struct ProtectionState(pub Protection);

impl Global for ProtectionState {}

pub fn refresh(cx: &mut App) {
    cx.set_global(ProtectionState(credentials::protection()));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Set,
    Change,
    Remove,
    Unlock,
}

impl Action {
    fn title(self) -> &'static str {
        match self {
            Action::Set => "Set Master Password",
            Action::Change => "Change Master Password",
            Action::Remove => "Turn Off Master Password",
            Action::Unlock => "Unlock Saved Passwords",
        }
    }

    fn button(self) -> &'static str {
        match self {
            Action::Set => "Set",
            Action::Change => "Change",
            Action::Remove => "Turn off",
            Action::Unlock => "Unlock",
        }
    }

    fn asks_current(self) -> bool {
        self != Action::Set
    }

    fn asks_new(self) -> bool {
        matches!(self, Action::Set | Action::Change)
    }

    fn run(self, current: &SecretString, new: &SecretString) -> anyhow::Result<()> {
        match self {
            Action::Set => credentials::set_master_password(new),
            Action::Change => credentials::change_master_password(current, new),
            Action::Remove => credentials::remove_master_password(current),
            Action::Unlock => credentials::unlock(current),
        }
    }
}

fn check_new(new: &str, confirm: &str) -> Result<(), String> {
    if new.chars().count() < MIN_LENGTH {
        return Err(format!("Use at least {MIN_LENGTH} characters"));
    }
    let strength = zxcvbn::zxcvbn(new, &["oxidal"]);
    if strength.score() < zxcvbn::Score::Three {
        let mut message = String::from("This password is too easy to guess.");
        if let Some(feedback) = strength.feedback() {
            let warning = feedback.warning().map(|w| w.to_string());
            let suggestion = feedback.suggestions().first().map(|s| s.to_string());
            for hint in warning.into_iter().chain(suggestion) {
                message.push(' ');
                message.push_str(&hint);
            }
        }
        return Err(message);
    }
    if new != confirm {
        return Err("The passwords don't match".to_string());
    }
    Ok(())
}

pub fn recommendation(cx: &App) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_start()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().warning)
        .child(
            Icon::new(IconName::TriangleAlert)
                .small()
                .text_color(cx.theme().warning),
        )
        .child(div().flex_1().min_w_0().text_sm().child(
            "A master password is recommended, unless your system asks for Windows Hello or \
             Touch ID every time an app reads a saved password. Using them only to sign in isn't \
             enough: malware running under your account could still read your saved passwords.",
        ))
}

pub fn suggest_once(cx: &mut App) {
    if cx.global::<AppSettings>().master_password_suggested
        || credentials::protection() != Protection::Off
    {
        return;
    }
    let opened = open_suggestion(cx);
    cx.spawn(async move |cx| {
        if opened.await.is_ok() {
            cx.update(|cx| {
                cx.global_mut::<AppSettings>().master_password_suggested = true;
                settings::save_settings(cx.global::<AppSettings>());
            });
        }
    })
    .detach();
}

fn benefit(icon: Lucide, title: &'static str, text: &'static str, cx: &App) -> impl IntoElement {
    h_flex()
        .gap_3()
        .items_start()
        .child(
            div()
                .flex_none()
                .p_2()
                .rounded_lg()
                .bg(cx.theme().primary.opacity(0.12))
                .text_color(cx.theme().primary)
                .child(Icon::new(icon).with_size(px(18.))),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                ),
        )
}

fn open_suggestion(cx: &mut App) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let set = |cx: &mut App| {
        open(Action::Set, cx, |_| {}).detach_and_log_err(cx);
    };
    crate::views::dialog_window::spawn(
        "Protect Your Passwords",
        px(480.),
        cx,
        move |dialog, _, cx| {
            let theme = cx.theme();
            dialog
            .child(
                v_flex()
                    .items_center()
                    .gap_3()
                    .pt_4()
                    .pb_2()
                    .child(
                        div()
                            .p_4()
                            .rounded_full()
                            .bg(theme.primary.opacity(0.12))
                            .text_color(theme.primary)
                            .child(Icon::new(Lucide::ShieldCheck).with_size(px(40.))),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .px_2p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(theme.warning.opacity(0.2))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .xsmall()
                                    .text_color(theme.warning),
                            )
                            .child("Strongly recommended"),
                    )
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Set a master password"),
                    )
                    .child(
                        div()
                            .max_w(px(380.))
                            .text_center()
                            .text_color(theme.muted_foreground)
                            .child(
                                "Without one, malware running under your account could read the \
                                 passwords you save in Oxidal.",
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_4()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .child(benefit(
                        Lucide::Bug,
                        "Useless to password stealers",
                        "Copied passwords stay encrypted without your master password.",
                        cx,
                    ))
                    .child(benefit(
                        Lucide::LockKeyhole,
                        "Strong encryption",
                        "Argon2id and XChaCha20-Poly1305 protect every saved secret.",
                        cx,
                    ))
                    .child(benefit(
                        Lucide::KeyRound,
                        "Asked once per launch",
                        "Enter it the first time you connect after starting Oxidal.",
                        cx,
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_center()
                    .text_color(theme.muted_foreground)
                    .child("You can also set it later in Settings > Security."),
            )
            .button(
                Button::new("later")
                    .ghost()
                    .label("Not now")
                    .on_click(|_, window, _| window.remove_window()),
            )
            .button(
                Button::new("set-master-password")
                    .primary()
                    .icon(Icon::new(Lucide::ShieldCheck))
                    .label("Set master password")
                    .on_click(move |_, window, cx| {
                        set(cx);
                        window.remove_window();
                    }),
            )
            .on_ok(move |_, cx| set(cx))
        },
    )
}

type OnDone = Box<dyn FnOnce(&mut App)>;

struct Form {
    action: Action,
    current: Entity<InputState>,
    new: Entity<InputState>,
    confirm: Entity<InputState>,
    error: Option<String>,
    busy: bool,
    confirm_reset: bool,
    on_done: Option<OnDone>,
}

impl Form {
    fn new(action: Action, on_done: OnDone, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let [current, new, confirm] = [(); 3].map(|_| {
            let input = cx.new(|cx| InputState::new(window, cx).masked(true));
            cx.subscribe_in(&input, window, |form, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    form.submit(window, cx);
                }
            })
            .detach();
            input
        });
        let first = if action.asks_current() {
            &current
        } else {
            &new
        };
        first.read(cx).focus_handle(cx).focus(window, cx);
        Self {
            action,
            current,
            new,
            confirm,
            error: None,
            busy: false,
            confirm_reset: false,
            on_done: Some(on_done),
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let new = self.new.read(cx).value();
        if self.action.asks_new()
            && let Err(err) = check_new(&new, &self.confirm.read(cx).value())
        {
            self.error = Some(err);
            cx.notify();
            return;
        }
        let action = self.action;
        let current = SecretString::from(self.current.read(cx).value().to_string());
        let new = SecretString::from(new.to_string());
        self.run(move || action.run(&current, &new), true, window, cx);
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.confirm_reset {
            self.confirm_reset = true;
            cx.notify();
            return;
        }
        self.run(credentials::forget_everything, false, window, cx);
    }

    fn run(
        &mut self,
        job: impl FnOnce() -> anyhow::Result<()> + Send + 'static,
        continue_after: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(job());
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = rx
                .recv()
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Something went wrong")));
            let _ = this.update_in(cx, |form, window, cx| {
                refresh(cx);
                form.busy = false;
                match result {
                    Ok(()) => {
                        if let Some(on_done) = form.on_done.take()
                            && continue_after
                        {
                            cx.defer(on_done);
                        }
                        window.remove_window();
                    }
                    Err(err) => form.error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Form {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let field = |label: &'static str, input: &Entity<InputState>| {
            v_flex().gap_1().child(label).child(Input::new(input))
        };
        let current_label = if self.action == Action::Change {
            "Current master password"
        } else {
            "Master password"
        };

        v_flex()
            .gap_3()
            .when(self.action.asks_current(), |this| {
                this.child(field(current_label, &self.current))
            })
            .when(self.action.asks_new(), |this| {
                this.child(field("New master password", &self.new))
                    .child(field("Confirm", &self.confirm))
                    .child(div().text_xs().text_color(muted).child(
                        "It can't be recovered. If you forget it, you'll have to enter your saved \
                         passwords again.",
                    ))
            })
            .when(self.confirm_reset, |this| {
                this.child(div().text_xs().text_color(cx.theme().danger).child(
                    "This deletes every saved password, key passphrase and S3 key. Your \
                         sessions stay.",
                ))
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_color(cx.theme().danger).child(error))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .when(self.action == Action::Unlock, |this| {
                        let label = if self.confirm_reset {
                            "Delete saved passwords"
                        } else {
                            "Forgot it?"
                        };
                        this.child(
                            Button::new("reset")
                                .when(self.confirm_reset, |b| b.danger())
                                .when(!self.confirm_reset, |b| b.ghost())
                                .label(label)
                                .disabled(self.busy)
                                .on_click(cx.listener(|form, _, window, cx| {
                                    form.reset(window, cx);
                                })),
                        )
                        .child(div().flex_1())
                    })
                    .child(
                        Button::new("cancel")
                            .label("Cancel")
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        Button::new("submit")
                            .primary()
                            .label(self.action.button())
                            .loading(self.busy)
                            .disabled(self.busy)
                            .on_click(cx.listener(|form, _, window, cx| form.submit(window, cx))),
                    ),
            )
    }
}

pub fn open(
    action: Action,
    cx: &mut App,
    on_done: impl FnOnce(&mut App) + 'static,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    crate::views::dialog_window::spawn_with(action.title(), px(440.), cx, move |window, cx| {
        let form = cx.new(|cx| Form::new(action, Box::new(on_done), window, cx));
        move |dialog, _, _| dialog.child(form.clone())
    })
}

#[cfg(test)]
#[path = "../../tests/security/master_password.rs"]
mod tests;
