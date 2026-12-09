use gpui_kit::{Context, Entity, Window, px};
use uuid::Uuid;

use crate::config::macros::{self, Macro};
use crate::terminal::TerminalView;

use super::{OpenTab, OxidalApp, SidebarMode, TabContent};

impl OxidalApp {
    pub(super) fn active_terminal(&self) -> Option<Entity<TerminalView>> {
        self.active_tab
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| match &tab.content {
                TabContent::Terminal(terminal) | TabContent::SshSession { terminal, .. } => {
                    Some(terminal.clone())
                }
                _ => None,
            })
    }

    pub(super) fn recording_terminal(&self, cx: &gpui_kit::App) -> Option<Entity<TerminalView>> {
        self.recording
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .filter(|terminal| terminal.read(cx).is_recording())
    }

    pub(super) fn recording_tab_title(&self, cx: &gpui_kit::App) -> Option<String> {
        let recording = self.recording_terminal(cx)?;
        self.tabs.iter().find_map(|tab| match &tab.content {
            TabContent::Terminal(terminal) | TabContent::SshSession { terminal, .. }
                if *terminal == recording =>
            {
                Some(tab.title.to_string())
            }
            _ => None,
        })
    }

    pub(super) fn save_recording_before_closing(
        &mut self,
        closing: impl Fn(usize, &OpenTab) -> bool,
        cx: &mut Context<Self>,
    ) {
        let Some(recording) = self.recording_terminal(cx) else {
            return;
        };
        let closes = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(index, tab)| closing(*index, tab))
            .any(|(_, tab)| {
                matches!(
                    &tab.content,
                    TabContent::Terminal(terminal) | TabContent::SshSession { terminal, .. }
                        if *terminal == recording
                )
            });
        if closes {
            self.toggle_macro_recording(cx);
        }
    }

    pub(super) fn stop_active_macro(&mut self, cx: &mut Context<Self>) {
        if let Some(terminal) = self.active_terminal() {
            terminal.update(cx, |terminal, cx| terminal.stop_macro(cx));
        }
    }

    pub(super) fn toggle_macro_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(terminal) = self.recording_terminal(cx) {
            let recorded = terminal.update(cx, |terminal, cx| terminal.stop_recording(cx));
            self.recording = None;
            cx.notify();
            if let Some(bytes) = recorded.filter(|bytes| !bytes.is_empty()) {
                let script = macros::format_bytes(&bytes);
                super::ui::open_macro_editor(None, script, cx.weak_entity(), cx);
            }
            return;
        }
        let Some(terminal) = self.active_terminal() else {
            return;
        };
        terminal.update(cx, |terminal, cx| terminal.start_recording(cx));
        self.recording = Some(terminal.downgrade());
        cx.notify();
    }

    pub fn save_macro(&mut self, item: Macro, cx: &mut Context<Self>) {
        match self.macros.iter_mut().find(|m| m.id == item.id) {
            Some(existing) => *existing = item,
            None => self.macros.push(item),
        }
        macros::save_macros(&self.macros);
        self.sidebar_mode = SidebarMode::Macros;
        cx.notify();
    }

    pub(super) fn delete_macro(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.macros.retain(|m| m.id != id);
        macros::save_macros(&self.macros);
        cx.notify();
    }

    pub(super) fn play_macro(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.macros.iter().find(|m| m.id == id) else {
            return;
        };
        let Some(terminal) = self.active_terminal() else {
            return;
        };
        match macros::parse_script(&item.script) {
            Ok(steps) => {
                terminal.update(cx, |terminal, cx| terminal.play_macro(steps, window, cx));
            }
            Err(err) => {
                let message = format!("\"{}\" can't run: {err}", item.name);
                crate::views::dialog_window::open(
                    "Macro Error",
                    px(420.),
                    cx,
                    move |dialog, _, _| {
                        dialog.child(message.clone()).button(
                            gpui_kit::component::button::Button::new("ok")
                                .label("OK")
                                .on_click(|_, window, _| window.remove_window()),
                        )
                    },
                );
            }
        }
    }
}
