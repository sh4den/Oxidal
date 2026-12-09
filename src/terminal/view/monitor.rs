use gpui_kit::assets::IconName as Lucide;
use std::collections::VecDeque;
use std::time::Duration;

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, hover_card::HoverCard};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, CursorStyle, DragMoveEvent,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollEvent,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, Window, div, hsla,
    prelude::FluentBuilder as _, px,
};

use crate::config::settings::AppSettings;
use crate::terminal::stats::{self, RemoteStats};

use super::metrics::{
    cpu_chart, disk_details, fmt_size, fmt_uptime, logo_color, meter_bar, rate_cell, segment,
    segment_colored, segment_icon, temp_details, thermometer, who_details,
};
use super::render::surface_opacity;

pub(super) const MONITOR_BAR_HEIGHT: f32 = 24.;

pub(super) struct MonitorBar {
    pub(super) stats: Option<RemoteStats>,
    pub(super) cpu_history: VecDeque<f32>,
    pub(super) scroll: ScrollHandle,
    pub(super) visible: Vec<MonitorStat>,
    pub(super) dragging: Option<MonitorStat>,
    pub(super) preview: Option<Vec<MonitorStat>>,
}

impl Render for MonitorBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opacity = cx.global::<AppSettings>().opacity.clamp(0.3, 1.0);
        let surface_opacity = surface_opacity(opacity, cx);
        if !cx.has_active_drag() {
            self.dragging = None;
            self.preview = None;
        }
        let order = monitor_order(cx);
        let mut items = self.items(cx);
        items.sort_by_key(|(stat, _)| order.iter().position(|o| o == stat));
        self.visible = items.iter().map(|(stat, _)| *stat).collect();
        if let Some(preview) = &self.preview {
            items.sort_by_key(|(stat, _)| preview.iter().position(|o| o == stat));
        }
        let dragging = self.dragging;
        let items: Vec<AnyElement> = if items.is_empty() {
            vec![
                div()
                    .px_2()
                    .text_color(hsla(0., 0., 0.45, 1.))
                    .child(Icon::new(IconName::Loader).xsmall())
                    .into_any_element(),
            ]
        } else {
            items
                .into_iter()
                .map(|(stat, element)| draggable_stat(stat, element, dragging == Some(stat), cx))
                .collect()
        };
        let max = self.scroll.max_offset().x;
        let overflowing = max > px(0.5);
        let mut current = self.scroll.offset();
        if current.x < -max {
            current.x = -max;
            self.scroll.set_offset(current);
        }
        let offset = current.x;
        let at_start = offset >= px(0.);
        let at_end = offset <= -max;

        div()
            .flex_none()
            .flex()
            .w_full()
            .items_center()
            .h(px(MONITOR_BAR_HEIGHT))
            .text_xs()
            .text_color(hsla(0., 0., 0.75, 1.))
            .bg(hsla(0., 0., 0.11, 1.).opacity(surface_opacity))
            .border_t_1()
            .border_color(hsla(0., 0., 0.2, 1.))
            .when(overflowing, |this| {
                this.child(scroll_arrow(
                    "monitor-scroll-left",
                    IconName::ChevronLeft,
                    !at_start,
                    cx.listener(|bar, _, _, cx| bar.scroll_by(MONITOR_SCROLL_STEP, cx)),
                ))
            })
            .child(
                div()
                    .id("monitor-scroll")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_hidden()
                    .track_scroll(&self.scroll)
                    .on_drag_move::<MonitorDrag>(cx.listener(
                        |bar, event: &DragMoveEvent<MonitorDrag>, _, cx| {
                            if !event.bounds.contains(&event.event.position)
                                && bar.preview.is_some()
                            {
                                bar.preview = None;
                                cx.notify();
                            }
                        },
                    ))
                    .on_drop(cx.listener(|bar, _: &MonitorDrag, _, cx| bar.drop(cx)))
                    .on_scroll(cx.listener(|bar, event: &ScrollEvent, window, cx| {
                        let delta = event.delta.pixel_delta(window.line_height());
                        let step = if delta.x == px(0.) { delta.y } else { delta.x };
                        bar.scroll_by(step, cx);
                    }))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_1()
                            .h_full()
                            .px_1()
                            .children(items),
                    ),
            )
            .when(overflowing, |this| {
                this.child(scroll_arrow(
                    "monitor-scroll-right",
                    IconName::ChevronRight,
                    !at_end,
                    cx.listener(|bar, _, _, cx| bar.scroll_by(-MONITOR_SCROLL_STEP, cx)),
                ))
            })
    }
}

pub(super) const MONITOR_SCROLL_STEP: Pixels = px(160.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MonitorStat {
    Os,
    Cpu,
    Memory,
    Upload,
    Download,
    Connections,
    User,
    Uptime,
    Temperature,
    Disk,
}

impl MonitorStat {
    pub(super) const ALL: [MonitorStat; 10] = [
        MonitorStat::Os,
        MonitorStat::Cpu,
        MonitorStat::Memory,
        MonitorStat::Upload,
        MonitorStat::Download,
        MonitorStat::Connections,
        MonitorStat::User,
        MonitorStat::Uptime,
        MonitorStat::Temperature,
        MonitorStat::Disk,
    ];

    pub(super) fn key(self) -> &'static str {
        match self {
            MonitorStat::Os => "os",
            MonitorStat::Cpu => "cpu",
            MonitorStat::Memory => "memory",
            MonitorStat::Upload => "upload",
            MonitorStat::Download => "download",
            MonitorStat::Connections => "connections",
            MonitorStat::User => "user",
            MonitorStat::Uptime => "uptime",
            MonitorStat::Temperature => "temperature",
            MonitorStat::Disk => "disk",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            MonitorStat::Os => "System",
            MonitorStat::Cpu => "CPU",
            MonitorStat::Memory => "Memory",
            MonitorStat::Upload => "Upload",
            MonitorStat::Download => "Download",
            MonitorStat::Connections => "Connections",
            MonitorStat::User => "User",
            MonitorStat::Uptime => "Uptime",
            MonitorStat::Temperature => "Temperature",
            MonitorStat::Disk => "Disk",
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            MonitorStat::Os => Icon::new(IconName::Globe),
            MonitorStat::Cpu => Icon::new(IconName::Cpu),
            MonitorStat::Memory => Icon::new(IconName::MemoryStick),
            MonitorStat::Upload => Icon::new(IconName::ArrowUp),
            MonitorStat::Download => Icon::new(IconName::ArrowDown),
            MonitorStat::Connections => Icon::new(IconName::Network),
            MonitorStat::User => Icon::new(IconName::User),
            MonitorStat::Uptime => Icon::new(Lucide::Clock),
            MonitorStat::Temperature => thermometer(),
            MonitorStat::Disk => Icon::new(IconName::HardDrive),
        }
    }
}

pub(super) fn monitor_order(cx: &App) -> Vec<MonitorStat> {
    let saved = &cx.global::<AppSettings>().monitor_order;
    let mut order: Vec<MonitorStat> = saved
        .iter()
        .filter_map(|key| MonitorStat::ALL.into_iter().find(|stat| stat.key() == key))
        .collect();
    for stat in MonitorStat::ALL {
        if !order.contains(&stat) {
            order.push(stat);
        }
    }
    order
}

pub(super) fn preview_step(
    mut order: Vec<MonitorStat>,
    dragged: MonitorStat,
    hovered: MonitorStat,
    past_middle: bool,
) -> Vec<MonitorStat> {
    let (Some(from), Some(to)) = (
        order.iter().position(|s| *s == dragged),
        order.iter().position(|s| *s == hovered),
    ) else {
        return order;
    };
    if (from < to && past_middle) || (from > to && !past_middle) {
        let stat = order.remove(from);
        order.insert(to, stat);
    }
    order
}

pub(super) fn merged_order(saved: Vec<MonitorStat>, visible: &[MonitorStat]) -> Vec<MonitorStat> {
    let mut shown = visible.iter().copied();
    saved
        .into_iter()
        .map(|stat| {
            if visible.contains(&stat) {
                shown.next().unwrap_or(stat)
            } else {
                stat
            }
        })
        .collect()
}

pub(super) fn save_monitor_order(order: Vec<MonitorStat>, cx: &mut App) {
    let keys: Vec<String> = order.iter().map(|s| s.key().to_string()).collect();
    if cx.global::<AppSettings>().monitor_order != keys {
        cx.global_mut::<AppSettings>().monitor_order = keys;
        crate::config::settings::save_settings(cx.global::<AppSettings>());
    }
}

#[derive(Clone, Copy)]
pub(super) struct MonitorDrag {
    stat: MonitorStat,
}

impl Render for MonitorDrag {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().primary;
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(22.))
            .px_2p5()
            .rounded(px(6.))
            .bg(hsla(0., 0., 0.16, 0.96))
            .border_1()
            .border_color(accent)
            .shadow_md()
            .text_xs()
            .text_color(hsla(0., 0., 0.92, 1.))
            .child(div().text_color(accent).child(self.stat.icon().xsmall()))
            .child(self.stat.label())
    }
}

pub(super) fn draggable_stat(
    stat: MonitorStat,
    element: AnyElement,
    dragged: bool,
    cx: &mut Context<MonitorBar>,
) -> AnyElement {
    let primary = cx.theme().primary;
    div()
        .id(("monitor-stat", stat as usize))
        .flex_none()
        .flex()
        .items_center()
        .h(px(18.))
        .px_1p5()
        .rounded(px(4.))
        .cursor(CursorStyle::OpenHand)
        .when(dragged, |this| this.opacity(0.45).bg(primary.opacity(0.18)))
        .when(!dragged, |this| {
            this.hover(|style| style.bg(hsla(0., 0., 1., 0.05)))
        })
        .on_drag(MonitorDrag { stat }, |drag, _, _, cx| cx.new(|_| *drag))
        .on_drag_move::<MonitorDrag>(cx.listener(
            move |bar, event: &DragMoveEvent<MonitorDrag>, _, cx| {
                let position = event.event.position;
                if !event.bounds.contains(&position) {
                    return;
                }
                let past_middle = position.x > event.bounds.center().x;
                let dragged = event.drag(cx).stat;
                bar.hover_stat(dragged, stat, past_middle, cx);
            },
        ))
        .on_drop(cx.listener(|bar, _: &MonitorDrag, _, cx| bar.drop(cx)))
        .child(element)
        .into_any_element()
}

pub(super) fn scroll_arrow(
    id: &'static str,
    icon: IconName,
    enabled: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .w(px(20.))
        .h_full()
        .border_color(hsla(0., 0., 0.2, 1.))
        .when(id.ends_with("left"), |this| this.border_r_1())
        .when(id.ends_with("right"), |this| this.border_l_1())
        .text_color(if enabled {
            hsla(0., 0., 0.85, 1.)
        } else {
            hsla(0., 0., 0.35, 1.)
        })
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| style.bg(hsla(0., 0., 0.2, 1.)))
                .on_click(on_click)
        })
        .child(Icon::new(icon).xsmall())
}

impl MonitorBar {
    pub(super) fn hover_stat(
        &mut self,
        dragged: MonitorStat,
        hovered: MonitorStat,
        past_middle: bool,
        cx: &mut Context<Self>,
    ) {
        let current = self.preview.clone().unwrap_or_else(|| self.visible.clone());
        let next = preview_step(current, dragged, hovered, past_middle);
        if self.dragging != Some(dragged) || self.preview.as_ref() != Some(&next) {
            self.dragging = Some(dragged);
            self.preview = Some(next);
            cx.notify();
        }
    }

    pub(super) fn drop(&mut self, cx: &mut Context<Self>) {
        if let Some(preview) = self.preview.take() {
            save_monitor_order(merged_order(monitor_order(cx), &preview), cx);
        }
        self.dragging = None;
        cx.notify();
    }

    pub(super) fn scroll_by(&mut self, step: Pixels, cx: &mut Context<Self>) {
        let max = self.scroll.max_offset().x;
        let mut offset = self.scroll.offset();
        let x = (offset.x + step).clamp(-max, px(0.));
        if x != offset.x {
            offset.x = x;
            self.scroll.set_offset(offset);
            cx.notify();
        }
    }

    pub(super) fn items(&self, cx: &App) -> Vec<(MonitorStat, AnyElement)> {
        let mut items: Vec<(MonitorStat, AnyElement)> = Vec::new();
        if let Some(stats) = &self.stats {
            if let Some(sysname) = &stats.sysname {
                let os = match stats.os {
                    Some(logo) => segment_icon(
                        Icon::default().path(format!("icons/oxidal/os/{}.svg", logo.icon)),
                        logo_color(logo.color),
                    ),
                    None => segment(IconName::Globe),
                };
                items.push((
                    MonitorStat::Os,
                    os.child(sysname.clone()).into_any_element(),
                ));
            }
            items.push((
                MonitorStat::Cpu,
                segment(IconName::Cpu)
                    .child(cpu_chart(&self.cpu_history))
                    .when_some(stats.cpu, |this, cpu| {
                        this.child(format!("{:.0}%", cpu * 100.))
                    })
                    .into_any_element(),
            ));
            if let Some((used, total)) = stats.mem {
                let frac = used as f32 / total.max(1) as f32;
                items.push((
                    MonitorStat::Memory,
                    segment(IconName::MemoryStick)
                        .child(meter_bar(frac))
                        .child(format!("{}/{}", fmt_size(used), fmt_size(total)))
                        .into_any_element(),
                ));
            }
            if let Some((rx, tx)) = stats.net {
                items.push((
                    MonitorStat::Upload,
                    segment_colored(IconName::ArrowUp, hsla(0.75, 0.6, 0.65, 1.))
                        .child(rate_cell(tx))
                        .into_any_element(),
                ));
                items.push((
                    MonitorStat::Download,
                    segment_colored(IconName::ArrowDown, hsla(0.36, 0.55, 0.5, 1.))
                        .child(rate_cell(rx))
                        .into_any_element(),
                ));
            }
            if let Some((count, port)) = stats.connections {
                items.push((
                    MonitorStat::Connections,
                    segment(IconName::Network)
                        .child(format!("Connections: {count} (port {port})"))
                        .into_any_element(),
                ));
            }
            if let Some(user) = &stats.user {
                items.push((
                    MonitorStat::User,
                    HoverCard::new("monitor-who")
                        .anchor(Anchor::BottomLeft)
                        .open_delay(Duration::from_millis(250))
                        .trigger(segment(IconName::User).child(user.clone()))
                        .child(who_details(&stats.who, cx))
                        .into_any_element(),
                ));
            }
            if let Some(uptime) = stats.uptime {
                items.push((
                    MonitorStat::Uptime,
                    segment_icon(Icon::new(Lucide::Clock), hsla(0., 0., 0.5, 1.))
                        .child(fmt_uptime(uptime))
                        .into_any_element(),
                ));
            }
            if let Some(temps) = &stats.temps {
                let label = stats::headline_temp(temps)
                    .map(|t| format!("{:.0}°C", t.value))
                    .unwrap_or_else(|| "--".to_string());
                items.push((
                    MonitorStat::Temperature,
                    HoverCard::new("monitor-temps")
                        .anchor(Anchor::BottomLeft)
                        .open_delay(Duration::from_millis(250))
                        .trigger(segment_icon(thermometer(), hsla(0., 0., 0.5, 1.)).child(label))
                        .child(temp_details(temps, cx))
                        .into_any_element(),
                ));
            }
            if let Some((used, total)) = stats.disk {
                let frac = used as f32 / total.max(1) as f32;
                items.push((
                    MonitorStat::Disk,
                    HoverCard::new("monitor-disks")
                        .anchor(Anchor::BottomLeft)
                        .open_delay(Duration::from_millis(250))
                        .trigger(
                            segment(IconName::HardDrive)
                                .child(meter_bar(frac))
                                .child(format!("{:.0}%", frac * 100.)),
                        )
                        .child(disk_details(&stats.disks, cx))
                        .into_any_element(),
                ));
            }
        }
        items
    }
}
