mod appearance;
mod folders;
mod options;
mod probe;
mod sections;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, Root, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{InputEvent, InputState},
    select::{SearchableVec, SelectState},
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TitlebarOptions, WeakEntity,
    Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::FluentBuilder as _, px, size,
};
use secrecy::{ExposeSecret as _, SecretString};
use uuid::Uuid;

use crate::app::OxidalApp;
use crate::config::session::{
    FtpSecurity, ItemColor, Session, SessionFolder, SessionKind, default_proxy_port,
};

use appearance::{SelectedColor, SelectedIcon};
pub use folders::{open_edit_folder_dialog, open_new_folder_dialog};
use options::{
    KeyOption, PortOption, extra_port, key_options, key_options_without_scan, port_options,
};
use probe::{TestState, proxy_config};
use sections::cleartext_warning;

fn scrollable_body(
    id: &'static str,
    body: impl IntoElement,
    scroll: &ScrollHandle,
    max_height: gpui_kit::Pixels,
    cx: &App,
) -> impl IntoElement {
    let remaining = scroll.max_offset().y + scroll.offset().y;
    let background = cx.theme().background;
    let border = cx.theme().border;
    let popover = cx.theme().popover;
    let muted_foreground = cx.theme().muted_foreground;

    div()
        .relative()
        .w_full()
        .child(
            div()
                .id(id)
                .w_full()
                .max_h(max_height)
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(body),
        )
        .when(remaining > gpui_kit::px(4.), |this| {
            this.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(gpui_kit::px(48.))
                    .pb_1()
                    .flex()
                    .items_end()
                    .justify_center()
                    .bg(gpui_kit::linear_gradient(
                        180.,
                        gpui_kit::linear_color_stop(background.opacity(0.), 0.),
                        gpui_kit::linear_color_stop(background, 0.7),
                    ))
                    .child(
                        h_flex()
                            .h(gpui_kit::px(22.))
                            .px_2()
                            .gap_1()
                            .items_center()
                            .rounded_full()
                            .bg(popover)
                            .border_1()
                            .border_color(border)
                            .text_color(muted_foreground)
                            .shadow_sm()
                            .child(Icon::new(IconName::ChevronDown).xsmall())
                            .child(div().text_xs().child("Scroll down"))
                            .child(Icon::new(IconName::ChevronDown).xsmall()),
                    ),
            )
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Auth,
    Proxy,
    Monitoring,
    Label,
}

impl SettingsTab {
    fn label(self) -> &'static str {
        match self {
            SettingsTab::Auth => "Auth",
            SettingsTab::Proxy => "Proxy",
            SettingsTab::Monitoring => "Monitoring",
            SettingsTab::Label => "Label",
        }
    }

    fn available(kind: SessionKind) -> &'static [SettingsTab] {
        match kind {
            SessionKind::Ssh => &[
                SettingsTab::Auth,
                SettingsTab::Proxy,
                SettingsTab::Monitoring,
                SettingsTab::Label,
            ],
            SessionKind::Sftp | SessionKind::Ftp => {
                &[SettingsTab::Auth, SettingsTab::Proxy, SettingsTab::Label]
            }
            SessionKind::S3 => &[SettingsTab::Auth, SettingsTab::Label],
            SessionKind::Telnet => &[SettingsTab::Proxy, SettingsTab::Label],
            SessionKind::Rdp => &[SettingsTab::Auth, SettingsTab::Label],
            SessionKind::Serial | SessionKind::Local => &[SettingsTab::Label],
        }
    }
}

pub fn open_session_window(
    existing: Option<Session>,
    folders: Vec<SessionFolder>,
    weak_app: WeakEntity<OxidalApp>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let bounds = Bounds::centered(None, size(px(680.), px(700.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Session".into()),
                ..Default::default()
            }),
            is_minimizable: false,
            app_id: Some(crate::APP_ID.to_string()),
            window_min_size: Some(size(px(600.), px(480.))),
            ..Default::default()
        },
        move |window, cx| {
            crate::config::settings::apply_window_appearance(window, cx);
            let view = cx.new(|cx| SessionWindow::new(existing, folders, weak_app, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
}

pub struct SessionWindow {
    weak_app: WeakEntity<OxidalApp>,
    _app_observer: Option<Subscription>,
    folders: Vec<SessionFolder>,
    editing_id: Option<Uuid>,
    kind: SessionKind,
    tab: SettingsTab,
    folder_id: Option<Uuid>,
    monitoring: bool,
    legacy_algorithms: bool,
    post_quantum_only: bool,
    ftp_security: FtpSecurity,
    ftp_active_mode: bool,
    s3_path_style: bool,
    test_state: TestState,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    passphrase: Entity<InputState>,
    baud: Entity<InputState>,
    s3_region: Entity<InputState>,
    s3_bucket: Entity<InputState>,
    proxy_host: Entity<InputState>,
    proxy_port: Entity<InputState>,
    proxy_username: Entity<InputState>,
    proxy_password: Entity<InputState>,
    private_key: Entity<SelectState<SearchableVec<KeyOption>>>,
    serial_port: Entity<SelectState<Vec<PortOption>>>,
    selected_icon: Entity<SelectedIcon>,
    selected_color: Entity<SelectedColor>,
    focus_handle: FocusHandle,
    body_scroll: ScrollHandle,
}

fn text_field(
    value: String,
    placeholder: &'static str,
    masked: bool,
    window: &mut Window,
    cx: &mut Context<SessionWindow>,
) -> Entity<InputState> {
    let input = cx.new(|cx| {
        let mut state = InputState::new(window, cx).default_value(value);
        if !placeholder.is_empty() {
            state = state.placeholder(placeholder);
        }
        if masked {
            state = state.masked(true);
        }
        state
    });
    cx.subscribe_in(
        &input,
        window,
        |this: &mut SessionWindow, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.save(window, cx);
            }
        },
    )
    .detach();
    input
}

impl SessionWindow {
    fn new(
        existing: Option<Session>,
        folders: Vec<SessionFolder>,
        weak_app: WeakEntity<OxidalApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let app_observer = weak_app.upgrade().map(|app| {
            cx.observe(&app, |this, app, cx| {
                let folders = app.read(cx).folders();
                if this.folders.as_slice() != folders {
                    this.folders = folders.to_vec();
                    cx.notify();
                }
            })
        });
        let session = existing.as_ref();
        let editing_id = session.map(|s| s.id);
        let kind = session.map(|s| s.kind).unwrap_or(SessionKind::Ssh);

        window.set_window_title(&window_title(editing_id.is_some(), kind));

        let existing_key = session.and_then(|s| s.private_key_path.clone());
        let key_choices = key_options_without_scan(existing_key.as_deref());
        let key_index = existing_key
            .as_deref()
            .and_then(|path| key_choices.iter().position(|o| o.path.as_ref() == path))
            .unwrap_or(0);
        let key_searchable = key_choices.len() > 8;
        let private_key = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(key_choices),
                Some(IndexPath::default().row(key_index)),
                window,
                cx,
            )
            .searchable(key_searchable)
        });

        let existing_port = session
            .filter(|s| matches!(s.kind, SessionKind::Serial))
            .map(|s| s.host.clone())
            .filter(|h| !h.is_empty());
        let port_choices = extra_port(Vec::new(), existing_port.as_deref());
        let serial_index = existing_port
            .as_deref()
            .and_then(|p| port_choices.iter().position(|o| o.name.as_ref() == p))
            .map(|i| IndexPath::default().row(i));
        let serial_port = cx.new(|cx| SelectState::new(port_choices, serial_index, window, cx));

        cx.spawn_in(window, async move |this, cx| {
            let (keys, ports) = cx
                .background_spawn(async move {
                    (
                        key_options(existing_key.as_deref()),
                        port_options(existing_port.as_deref()),
                    )
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.apply_scan(keys, ports, window, cx);
            });
        })
        .detach();

        Self {
            _app_observer: app_observer,
            folders,
            editing_id,
            kind,
            tab: SettingsTab::available(kind)[0],
            folder_id: session.and_then(|s| s.folder_id),
            monitoring: session.is_none_or(|s| s.monitoring),
            legacy_algorithms: session.is_some_and(|s| s.legacy_algorithms),
            post_quantum_only: session.is_some_and(|s| s.post_quantum_only),
            ftp_security: session.map(|s| s.ftp_security).unwrap_or_default(),
            ftp_active_mode: session.is_some_and(|s| s.ftp_active_mode),
            s3_path_style: session.is_some_and(|s| s.s3_path_style),
            test_state: TestState::Idle,
            name: text_field(
                session.map(|s| s.name.clone()).unwrap_or_default(),
                "host (user)",
                false,
                window,
                cx,
            ),
            host: text_field(
                session.map(|s| s.host.clone()).unwrap_or_default(),
                "example.com",
                false,
                window,
                cx,
            ),
            port: text_field(
                session
                    .map(|s| s.port)
                    .unwrap_or_else(|| kind.default_port())
                    .to_string(),
                "",
                false,
                window,
                cx,
            ),
            username: text_field(
                session.map(|s| s.username.clone()).unwrap_or_default(),
                "username",
                false,
                window,
                cx,
            ),
            password: text_field(
                session
                    .map(|s| s.password.expose_secret().to_string())
                    .unwrap_or_default(),
                "",
                true,
                window,
                cx,
            ),
            passphrase: text_field(
                session
                    .map(|s| s.key_passphrase.expose_secret().to_string())
                    .unwrap_or_default(),
                "",
                true,
                window,
                cx,
            ),
            baud: text_field(
                session.map(|s| s.baud_rate).unwrap_or(115_200).to_string(),
                "",
                false,
                window,
                cx,
            ),
            s3_region: text_field(
                session.map(|s| s.s3_region.clone()).unwrap_or_default(),
                "us-east-1",
                false,
                window,
                cx,
            ),
            s3_bucket: text_field(
                session.map(|s| s.s3_bucket.clone()).unwrap_or_default(),
                "All buckets",
                false,
                window,
                cx,
            ),
            proxy_host: text_field(
                session.map(|s| s.proxy_host.clone()).unwrap_or_default(),
                "proxy.example.com",
                false,
                window,
                cx,
            ),
            proxy_port: text_field(
                session
                    .map(|s| s.proxy_port)
                    .unwrap_or_else(default_proxy_port)
                    .to_string(),
                "",
                false,
                window,
                cx,
            ),
            proxy_username: text_field(
                session
                    .map(|s| s.proxy_username.clone())
                    .unwrap_or_default(),
                "username",
                false,
                window,
                cx,
            ),
            proxy_password: text_field(
                session
                    .map(|s| s.proxy_password.expose_secret().to_string())
                    .unwrap_or_default(),
                "",
                true,
                window,
                cx,
            ),
            private_key,
            serial_port,
            selected_icon: cx.new(|cx| SelectedIcon::new(session.and_then(|s| s.icon), window, cx)),
            selected_color: cx
                .new(|_cx| SelectedColor(session.map(|s| s.color).unwrap_or(ItemColor::Default))),
            focus_handle: cx.focus_handle(),
            body_scroll: ScrollHandle::new(),
            weak_app,
        }
    }

    fn apply_scan(
        &mut self,
        keys: Vec<KeyOption>,
        ports: Vec<PortOption>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected_key = self.private_key.read(cx).selected_value().cloned();
        let key_index = selected_key
            .and_then(|path| keys.iter().position(|o| o.path == path))
            .unwrap_or(0);
        let key_searchable = keys.len() > 8;
        self.private_key = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(keys),
                Some(IndexPath::default().row(key_index)),
                window,
                cx,
            )
            .searchable(key_searchable)
        });
        self.serial_port.update(cx, |state, cx| {
            let selected = state.selected_value().cloned();
            state.set_items(ports, window, cx);
            if let Some(value) = selected {
                state.set_selected_value(&value, window, cx);
            }
        });
        cx.notify();
    }

    fn set_kind(&mut self, kind: SessionKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind == kind {
            return;
        }
        let prev_port = self.default_port_for(self.kind);
        self.kind = kind;
        window.set_window_title(&window_title(self.editing_id.is_some(), kind));
        if self.port.read(cx).value() == prev_port.to_string() {
            let port = self.default_port_for(kind);
            self.port.update(cx, |state, cx| {
                state.set_value(port.to_string(), window, cx)
            });
        }
        self.test_state = TestState::Idle;
        let tabs = SettingsTab::available(kind);
        if !tabs.contains(&self.tab) {
            self.tab = tabs[0];
        }
        cx.notify();
    }

    fn default_port_for(&self, kind: SessionKind) -> u16 {
        match (kind, self.ftp_security) {
            (SessionKind::Ftp, FtpSecurity::Implicit) => FtpSecurity::IMPLICIT_PORT,
            _ => kind.default_port(),
        }
    }

    fn set_ftp_security(
        &mut self,
        security: FtpSecurity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev_port = self.default_port_for(self.kind);
        self.ftp_security = security;
        if self.port.read(cx).value() == prev_port.to_string() {
            let port = self.default_port_for(self.kind);
            self.port.update(cx, |state, cx| {
                state.set_value(port.to_string(), window, cx)
            });
        }
        self.test_state = TestState::Idle;
        cx.notify();
    }

    fn ftp_target(&self, cx: &App) -> crate::explorer::FtpTarget {
        crate::explorer::FtpTarget {
            host: self.host.read(cx).value().trim().to_string(),
            port: self
                .port
                .read(cx)
                .value()
                .to_string()
                .parse()
                .unwrap_or_else(|_| self.default_port_for(SessionKind::Ftp)),
            username: self.username.read(cx).value().trim().to_string(),
            password: SecretString::from(self.password.read(cx).value().to_string()),
            security: self.ftp_security,
            active_mode: self.ftp_active_mode,
            proxy: proxy_config(
                SessionKind::Ftp,
                self.proxy_host.read(cx).value().trim(),
                self.proxy_port.read(cx).value().trim(),
                self.proxy_username.read(cx).value().trim(),
                &self.proxy_password.read(cx).value(),
            ),
        }
    }

    fn s3_target(&self, cx: &App) -> crate::explorer::S3Target {
        crate::explorer::S3Target {
            endpoint: self.host.read(cx).value().trim().to_string(),
            region: self.s3_region.read(cx).value().trim().to_string(),
            bucket: self.s3_bucket.read(cx).value().trim().to_string(),
            access_key: self.username.read(cx).value().trim().to_string(),
            secret_key: SecretString::from(self.password.read(cx).value().to_string()),
            path_style: self.s3_path_style,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.kind;
        let label = self.name.read(cx).value().trim().to_string();
        let mut session = Session::new(label, kind);
        if let Some(id) = self.editing_id {
            session.id = id;
        }
        session.host = if matches!(kind, SessionKind::Serial) {
            self.serial_port
                .read(cx)
                .selected_value()
                .map(|v| v.to_string())
                .unwrap_or_default()
        } else {
            self.host.read(cx).value().to_string()
        };
        session.port = self
            .port
            .read(cx)
            .value()
            .to_string()
            .parse()
            .unwrap_or_else(|_| kind.default_port());
        session.username = self.username.read(cx).value().to_string();
        session.password = SecretString::from(self.password.read(cx).value().to_string());
        session.baud_rate = self
            .baud
            .read(cx)
            .value()
            .to_string()
            .parse()
            .unwrap_or(115_200);
        session.private_key_path = self
            .private_key
            .read(cx)
            .selected_value()
            .map(|v| v.to_string())
            .filter(|v| !v.trim().is_empty());
        session.key_passphrase = match session.private_key_path {
            Some(_) => SecretString::from(self.passphrase.read(cx).value().to_string()),
            None => SecretString::default(),
        };
        if let Some(proxy) = proxy_config(
            kind,
            self.proxy_host.read(cx).value().trim(),
            self.proxy_port.read(cx).value().trim(),
            self.proxy_username.read(cx).value().trim(),
            &self.proxy_password.read(cx).value(),
        ) {
            session.proxy_host = proxy.host;
            session.proxy_port = proxy.port;
            session.proxy_username = proxy.username;
            session.proxy_password = proxy.password;
        }
        session.folder_id = self.folder_id;
        session.icon = self.selected_icon.read(cx).icon;
        session.color = self.selected_color.read(cx).0;
        session.monitoring = self.monitoring;
        session.legacy_algorithms = self.legacy_algorithms;
        session.post_quantum_only = self.post_quantum_only;
        session.ftp_security = self.ftp_security;
        session.ftp_active_mode = self.ftp_active_mode;
        if matches!(kind, SessionKind::S3) {
            session.host = session.host.trim().to_string();
            session.s3_region = self.s3_region.read(cx).value().trim().to_string();
            session.s3_bucket = self.s3_bucket.read(cx).value().trim().to_string();
            session.s3_path_style = self.s3_path_style;
        }
        if session.name.is_empty() {
            session.name = session.default_name();
        }

        let editing = self.editing_id.is_some();
        let _ = self.weak_app.update(cx, |app, cx| {
            if editing {
                app.update_session(session, cx);
            } else {
                app.add_session(session, cx);
            }
        });
        window.remove_window();
    }
}

impl Render for SessionWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = self.kind;
        let tabs = SettingsTab::available(kind);
        let active_index = tabs.iter().position(|tab| *tab == self.tab).unwrap_or(0);
        let testing = matches!(self.test_state, TestState::Testing);

        let mut body = v_flex().gap_3().w_full().child(self.render_tiles(cx));
        body = match kind {
            SessionKind::Local => body,
            SessionKind::Serial => body.child(self.render_serial(cx)),
            SessionKind::S3 => body.child(self.render_s3_location(cx)),
            SessionKind::Ssh
            | SessionKind::Sftp
            | SessionKind::Ftp
            | SessionKind::Telnet
            | SessionKind::Rdp => body
                .child(self.render_host_row())
                .when(matches!(kind, SessionKind::Telnet), |this| {
                    this.child(cleartext_warning(
                        "Telnet carries everything you type, passwords included, in the clear. \
                         Anyone between you and the host can read it.",
                        cx,
                    ))
                })
                .when(
                    matches!(kind, SessionKind::Ftp)
                        && matches!(self.ftp_security, FtpSecurity::None),
                    |this| {
                        this.child(cleartext_warning(
                            "Plain FTP sends the password and every file in the clear. Anyone \
                             between you and the server can read them.",
                            cx,
                        ))
                    },
                ),
        };

        let tab_bar = TabBar::new("session-settings-tabs")
            .underline()
            .selected_index(active_index)
            .on_click(cx.listener(|this, index: &usize, _, cx| {
                if let Some(tab) = SettingsTab::available(this.kind).get(*index).copied() {
                    this.tab = tab;
                    cx.notify();
                }
            }))
            .children(tabs.iter().map(|tab| Tab::new().label(tab.label())));

        let tab_content = match tabs[active_index] {
            SettingsTab::Auth => self.render_auth(cx).into_any_element(),
            SettingsTab::Proxy => self.render_proxy(cx).into_any_element(),
            SettingsTab::Monitoring => self.render_monitoring(cx).into_any_element(),
            SettingsTab::Label => self.render_label_tab(cx).into_any_element(),
        };

        body = body
            .child(tab_bar)
            .child(div().w_full().min_h(px(240.)).child(tab_content));

        body = match &self.test_state {
            TestState::Idle => body,
            TestState::Testing => body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Testing connection..."),
            ),
            TestState::Success(msg) => body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().success)
                    .child(SharedString::from(msg.clone())),
            ),
            TestState::Failed(msg) => body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(SharedString::from(msg.clone())),
            ),
        };

        let footer = h_flex()
            .p_3()
            .gap_2()
            .justify_end()
            .border_t_1()
            .border_color(cx.theme().border)
            .when(!matches!(kind, SessionKind::Local), |this| {
                this.child(
                    Button::new("test-connection")
                        .outline()
                        .label(if testing { "Testing..." } else { "Test" })
                        .disabled(testing)
                        .on_click(cx.listener(|this, _, _, cx| this.run_test(cx))),
                )
            })
            .child(
                Button::new("cancel")
                    .label("Cancel")
                    .on_click(|_, window, _| window.remove_window()),
            )
            .child(
                Button::new("save")
                    .primary()
                    .label("Save")
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            );

        let body_max = window.viewport_size().height - px(85.);

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            }))
            .child(div().flex_1().min_h_0().p_4().child(scrollable_body(
                "session-form",
                body,
                &self.body_scroll,
                body_max,
                cx,
            )))
            .child(footer)
    }
}

fn window_title(editing: bool, kind: SessionKind) -> String {
    format!(
        "{} {} Session",
        if editing { "Edit" } else { "New" },
        kind.label()
    )
}
