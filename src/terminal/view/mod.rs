mod input;
mod metrics;
mod monitor;
mod paint;
mod render;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::{
    AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, Pixels,
    ScrollHandle, Task, Window, actions,
};

use crate::config::macros::Step;
use crate::config::settings::AppSettings;
use crate::terminal::backends::{Backend, BackendEvent};
use crate::terminal::grid::{Grid, TerminalPalette};
use crate::terminal::stats::RemoteStats;

use input::Selection;
use monitor::MonitorBar;

const CPU_HISTORY_LEN: usize = 30;
const FEED_BUDGET: Duration = Duration::from_millis(4);
const FEED_PAUSE: Duration = Duration::from_millis(4);
const AUTOSCROLL_TICK: Duration = Duration::from_millis(16);
const RESIZE_SETTLE: Duration = Duration::from_millis(50);
const AUTOSCROLL_MIN: f32 = 8.;
const AUTOSCROLL_MAX: f32 = 400.;
const AUTOSCROLL_RANGE: f32 = 8.;
const AUTOSCROLL_POWER: f32 = 2.;

const CLIPBOARD_SHARES_CONTROL_KEY: bool = !cfg!(target_os = "macos");

const WORD_MOTION_USES_ALT: bool = cfg!(target_os = "macos");

actions!(
    terminal,
    [
        SendTab,
        SendTabPrev,
        CopySelection,
        CutSelection,
        PasteClipboard
    ]
);

pub struct TerminalView {
    grid: Grid,
    backend: Backend,
    focus_handle: FocusHandle,
    closed_message: Option<String>,
    monitor: Option<Entity<MonitorBar>>,
    selection: Option<Selection>,
    layout: Option<(Bounds<Pixels>, Pixels, Pixels)>,
    scroll_offset: f32,
    drag_task: Option<Task<()>>,
    resize_task: Option<Task<()>>,
    last_mouse_report: Option<(u8, usize, usize)>,
    recording: Option<Vec<u8>>,
    macro_task: Option<Task<()>>,
    macro_generation: u64,
}

pub enum TerminalEvent {
    MacroStateChanged,
    Closed,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl TerminalView {
    pub fn new(
        backend: Backend,
        rows: usize,
        cols: usize,
        stats_rx: Option<async_channel::Receiver<RemoteStats>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let events = backend.events.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(event) = events.recv().await else {
                    break;
                };
                let closed = match event {
                    BackendEvent::Data(bytes) => {
                        match this.update(cx, |view: &mut Self, cx| view.feed(bytes, &events, cx)) {
                            Ok(closed) => closed,
                            Err(_) => break,
                        }
                    }
                    BackendEvent::Closed(message) => Some(message),
                };
                if let Some(message) = closed {
                    let _ = this.update(cx, |view: &mut Self, cx| {
                        view.closed_message =
                            Some(message.unwrap_or_else(|| "Connection closed".to_string()));
                        view.stop_macro(cx);
                        cx.emit(TerminalEvent::Closed);
                        cx.notify();
                    });
                    break;
                }
                if !events.is_empty() {
                    cx.background_executor().timer(FEED_PAUSE).await;
                }
            }
        })
        .detach();

        cx.observe_global::<AppSettings>(|_, cx| cx.notify())
            .detach();

        let monitor = stats_rx.map(|rx| {
            cx.new(|cx| {
                cx.spawn(async move |this, cx| {
                    while let Ok(stats) = rx.recv().await {
                        if this
                            .update(cx, |bar: &mut MonitorBar, cx| {
                                if let Some(cpu) = stats.cpu {
                                    bar.cpu_history.push_back(cpu);
                                    while bar.cpu_history.len() > CPU_HISTORY_LEN {
                                        bar.cpu_history.pop_front();
                                    }
                                }
                                bar.stats = Some(stats);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                cx.observe_global::<AppSettings>(|_, cx| cx.notify())
                    .detach();
                MonitorBar {
                    stats: None,
                    cpu_history: VecDeque::new(),
                    scroll: ScrollHandle::new(),
                    visible: Vec::new(),
                    dragging: None,
                    preview: None,
                }
            })
        });

        Self {
            grid: Grid::new(rows, cols),
            backend,
            focus_handle,
            closed_message: None,
            monitor,
            selection: None,
            layout: None,
            scroll_offset: 0.,
            drag_task: None,
            resize_task: None,
            last_mouse_report: None,
            recording: None,
            macro_task: None,
            macro_generation: 0,
        }
    }

    fn send_input(&mut self, bytes: &[u8]) {
        self.scroll_offset = 0.;
        if let Some(recording) = self.recording.as_mut() {
            recording.extend_from_slice(bytes);
        }
        self.backend.write_input(bytes);
    }

    pub fn is_closed(&self) -> bool {
        self.closed_message.is_some()
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn start_recording(&mut self, cx: &mut Context<Self>) {
        self.recording = Some(Vec::new());
        cx.emit(TerminalEvent::MacroStateChanged);
        cx.notify();
    }

    pub fn stop_recording(&mut self, cx: &mut Context<Self>) -> Option<Vec<u8>> {
        let recorded = self.recording.take();
        cx.emit(TerminalEvent::MacroStateChanged);
        cx.notify();
        recorded
    }

    pub fn is_playing_macro(&self) -> bool {
        self.macro_task.is_some()
    }

    pub fn stop_macro(&mut self, cx: &mut Context<Self>) {
        if self.macro_task.take().is_some() {
            cx.emit(TerminalEvent::MacroStateChanged);
            cx.notify();
        }
    }

    fn finish_macro(&mut self, generation: u64, cx: &mut Context<Self>) {
        if self.macro_generation == generation && self.macro_task.take().is_some() {
            cx.emit(TerminalEvent::MacroStateChanged);
            cx.notify();
        }
    }

    pub fn play_macro(&mut self, steps: Vec<Step>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_closed() {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.selection = None;
        self.macro_generation += 1;
        let generation = self.macro_generation;
        cx.emit(TerminalEvent::MacroStateChanged);
        self.macro_task = Some(cx.spawn(async move |this, cx| {
            for step in steps {
                let sent = match step {
                    Step::Wait(duration) => {
                        cx.background_executor().timer(duration).await;
                        true
                    }
                    Step::Send(bytes) => this
                        .update(cx, |view, cx| {
                            view.send_input(&bytes);
                            cx.notify();
                        })
                        .is_ok(),
                    Step::Key(key) => this
                        .update(cx, |view, cx| {
                            let bytes = key.bytes(view.grid.application_cursor_keys);
                            view.send_input(&bytes);
                            cx.notify();
                        })
                        .is_ok(),
                };
                if !sent {
                    return;
                }
            }
            let _ = this.update(cx, |view, cx| view.finish_macro(generation, cx));
        }));
        cx.notify();
    }

    fn feed(
        &mut self,
        mut bytes: Vec<u8>,
        events: &async_channel::Receiver<BackendEvent>,
        cx: &mut Context<Self>,
    ) -> Option<Option<String>> {
        let deadline = Instant::now() + FEED_BUDGET;
        let top_before = self.grid.screen_top_line();
        let mut closed = None;
        loop {
            let replies = self.grid.feed(&bytes);
            if !replies.is_empty() {
                self.backend.write_input(&replies);
            }
            if Instant::now() >= deadline {
                break;
            }
            match events.try_recv() {
                Ok(BackendEvent::Data(more)) => bytes = more,
                Ok(BackendEvent::Closed(message)) => {
                    closed = Some(message);
                    break;
                }
                Err(_) => break,
            }
        }
        if self.scroll_offset > 0. {
            let pushed = self.grid.screen_top_line() - top_before;
            self.scroll_offset =
                (self.scroll_offset + pushed as f32).min(self.grid.scrollback_len() as f32);
        }
        cx.notify();
        closed
    }
}

#[cfg(test)]
#[path = "../../../tests/terminal/view.rs"]
mod tests;
