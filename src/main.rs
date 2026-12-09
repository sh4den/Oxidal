#![windows_subsystem = "windows"]

mod app;
mod assets;
mod cert_trust;
mod credentials;
mod dialog_window;
mod forms;
mod hardening;
mod host_keys;
mod macros;
mod master_password;
mod proxy;
mod session;
mod session_dialog;
mod settings;
mod settings_view;
mod sftp;
mod ssh_client;
mod tempdir;
mod terminal;
mod theme;
mod update;
mod vault;

use gpui_kit::component::{Root, TitleBar};
use gpui_kit::{
    App, AppContext as _, Bounds, KeyBinding, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, px, size,
};

use crate::app::OxidalApp;
use crate::terminal::view::{CopySelection, CutSelection, PasteClipboard, SendTab, SendTabPrev};

pub const APP_ID: &str = match option_env!("OXIDAL_APP_ID") {
    Some(id) => id,
    None => "oxidal",
};

macro_rules! secondary {
    ($keys:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $keys)
        } else {
            concat!("ctrl-", $keys)
        }
    };
}

fn main() {
    hardening::harden_process();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let application = gpui_kit::platform::application().with_assets(crate::assets::Assets);

    application.run(move |cx: &mut App| {
        gpui_kit::component::init(cx);

        cx.bind_keys([
            KeyBinding::new("tab", SendTab, Some("Terminal")),
            KeyBinding::new("shift-tab", SendTabPrev, Some("Terminal")),
            KeyBinding::new(secondary!("c"), CopySelection, Some("Terminal")),
            KeyBinding::new(secondary!("shift-c"), CopySelection, Some("Terminal")),
            KeyBinding::new(secondary!("x"), CutSelection, Some("Terminal")),
            KeyBinding::new(secondary!("v"), PasteClipboard, Some("Terminal")),
            KeyBinding::new(secondary!("shift-v"), PasteClipboard, Some("Terminal")),
            KeyBinding::new(
                secondary!("s"),
                crate::sftp::editor::SaveFile,
                Some("EditorWindow"),
            ),
        ]);

        let settings = settings::load_settings();
        let opacity = settings.opacity;
        cx.set_global(settings);

        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitleBar::title_bar_options()),
            app_id: Some(APP_ID.to_string()),
            window_min_size: Some(size(px(800.), px(560.))),
            window_background: if opacity < 1.0 {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..Default::default()
        };

        let opened = cx.open_window(options, |window, cx| {
            settings::apply_appearance(window, cx);
            let view = cx.new(|cx| OxidalApp::new(window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |cx| {
            opened.await.expect("failed to open window");
            cx.update(master_password::suggest_once);
        })
        .detach();
    });
}
