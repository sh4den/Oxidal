use gpui_kit::assets::IconName as Lucide;
use std::collections::VecDeque;

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, App, Div, FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div,
    hsla, prelude::FluentBuilder as _, px, relative, rgb,
};

use crate::terminal::stats::{DiskInfo, TempInfo};

use super::CPU_HISTORY_LEN;

pub(super) fn segment(icon: IconName) -> Div {
    segment_colored(icon, hsla(0., 0., 0.5, 1.))
}

pub(super) fn segment_colored(icon: IconName, color: Hsla) -> Div {
    segment_icon(Icon::new(icon), color)
}

pub(super) fn segment_icon(icon: Icon, color: Hsla) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .child(div().text_color(color).child(icon.xsmall()))
}

pub(super) fn logo_color(hex: u32) -> Hsla {
    let mut color: Hsla = rgb(hex).into();
    color.l = color.l.clamp(0.5, 0.75);
    color
}

pub(super) fn fmt_uptime(secs: u64) -> String {
    let (days, hours, mins) = (secs / 86_400, secs / 3_600 % 24, secs / 60 % 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

pub(super) fn thermometer() -> Icon {
    Icon::new(Lucide::Thermometer)
}

pub(super) fn rate_cell(bytes_per_sec: f64) -> Div {
    div()
        .flex_none()
        .w(px(72.))
        .whitespace_nowrap()
        .text_right()
        .child(fmt_rate(bytes_per_sec))
}

pub(super) fn cpu_chart(history: &VecDeque<f32>) -> AnyElement {
    div()
        .flex()
        .items_end()
        .justify_end()
        .gap(px(1.))
        .w(px(CPU_HISTORY_LEN as f32 * 3.))
        .h(px(14.))
        .rounded_sm()
        .overflow_hidden()
        .bg(hsla(0., 0., 0.16, 1.))
        .children(history.iter().map(|&value| {
            let value = value.clamp(0., 1.);
            div()
                .w(px(2.))
                .h(px((13. * value).max(1.)))
                .bg(meter_color(value))
        }))
        .into_any_element()
}

pub(super) fn who_details(who: &[String], cx: &App) -> AnyElement {
    const MAX_ROWS: usize = 10;
    let muted = cx.theme().muted_foreground;

    let mut rows: Vec<AnyElement> = vec![
        div()
            .flex()
            .items_center()
            .gap_2()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_color(muted)
            .child(Icon::new(IconName::User).xsmall())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Logged in users"),
            )
            .into_any_element(),
    ];

    for line in who.iter().take(MAX_ROWS) {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap_or_default().to_string();
        let tty = fields.next().unwrap_or_default().to_string();
        let rest = fields.collect::<Vec<_>>().join(" ");
        rows.push(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(div().flex_none().text_color(muted).child(tty))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_right()
                        .text_color(muted)
                        .child(rest),
                )
                .into_any_element(),
        );
    }

    if who.len() > MAX_ROWS {
        rows.push(
            div()
                .text_color(muted)
                .child(format!("+{} more sessions", who.len() - MAX_ROWS))
                .into_any_element(),
        );
    }
    if who.is_empty() {
        rows.push(
            div()
                .text_color(muted)
                .child("No sessions reported")
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_2()
        .w(px(300.))
        .text_xs()
        .children(rows)
        .into_any_element()
}

pub(super) fn disk_details(disks: &[DiskInfo], cx: &App) -> AnyElement {
    const MAX_ROWS: usize = 8;
    let muted = cx.theme().muted_foreground;
    let track = cx.theme().muted;

    let mut rows: Vec<AnyElement> = vec![
        div()
            .flex()
            .items_center()
            .gap_2()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_color(muted)
            .child(Icon::new(IconName::HardDrive).xsmall())
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Storage"))
            .into_any_element(),
    ];

    for disk in disks.iter().take(MAX_ROWS) {
        let frac = (disk.used as f32 / disk.total.max(1) as f32).clamp(0., 1.);
        rows.push(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(disk.mount.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(meter_color(frac))
                                .child(format!("{:.0}%", frac * 100.)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(track)
                        .child(
                            div()
                                .w(relative(frac))
                                .h_full()
                                .rounded_full()
                                .bg(meter_color(frac)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(muted)
                        .child(div().flex_none().child(format!(
                            "{} of {}",
                            fmt_size(disk.used),
                            fmt_size(disk.total)
                        )))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_right()
                                .child(disk.filesystem.clone()),
                        ),
                )
                .into_any_element(),
        );
    }

    if disks.len() > MAX_ROWS {
        rows.push(
            div()
                .text_color(muted)
                .child(format!("+{} more filesystems", disks.len() - MAX_ROWS))
                .into_any_element(),
        );
    }
    if disks.is_empty() {
        rows.push(
            div()
                .text_color(muted)
                .child("No disk details reported")
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_3()
        .w(px(280.))
        .text_xs()
        .children(rows)
        .into_any_element()
}

pub(super) fn temp_details(temps: &[TempInfo], cx: &App) -> AnyElement {
    const MAX_ROWS: usize = 12;
    let muted = cx.theme().muted_foreground;

    let mut rows: Vec<AnyElement> = vec![
        div()
            .flex()
            .items_center()
            .gap_2()
            .pb_2()
            .mb_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_color(muted)
            .child(thermometer().xsmall())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Temperatures"),
            )
            .into_any_element(),
    ];

    let mut chip = "";
    for temp in temps.iter().take(MAX_ROWS) {
        if temp.chip != chip {
            chip = &temp.chip;
            rows.push(
                div()
                    .when(rows.len() > 1, |this| this.mt_1())
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(muted)
                    .child(temp.chip.clone())
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(temp.label.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(meter_color(temp.fraction()))
                        .child(format!("{:.1}°C", temp.value)),
                )
                .into_any_element(),
        );
    }

    if temps.len() > MAX_ROWS {
        rows.push(
            div()
                .mt_1()
                .text_color(muted)
                .child(format!("+{} more sensors", temps.len() - MAX_ROWS))
                .into_any_element(),
        );
    }
    if temps.is_empty() {
        rows.push(
            div()
                .text_color(muted)
                .child(
                    "No sensors reported. This usually means the kernel drivers are not loaded yet. Running sensors-detect on the host may fix it.",
                )
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_1()
        .w(px(260.))
        .text_xs()
        .children(rows)
        .into_any_element()
}

pub(super) fn meter_bar(frac: f32) -> AnyElement {
    let frac = frac.clamp(0., 1.);
    div()
        .w(px(40.))
        .h(px(5.))
        .rounded_full()
        .overflow_hidden()
        .bg(hsla(0., 0., 0.22, 1.))
        .child(div().w(relative(frac)).h_full().bg(meter_color(frac)))
        .into_any_element()
}

pub(super) fn meter_color(frac: f32) -> Hsla {
    if frac < 0.7 {
        hsla(120. / 360., 0.45, 0.45, 1.)
    } else if frac < 0.9 {
        hsla(40. / 360., 0.6, 0.5, 1.)
    } else {
        hsla(0., 0.55, 0.5, 1.)
    }
}

pub(super) fn fmt_size(bytes: u64) -> String {
    const G: f64 = 1024. * 1024. * 1024.;
    const M: f64 = 1024. * 1024.;
    let bytes = bytes as f64;
    if bytes >= G {
        format!("{:.1}G", bytes / G)
    } else if bytes >= M {
        format!("{:.0}M", bytes / M)
    } else {
        format!("{:.0}K", bytes / 1024.)
    }
}

pub(super) fn fmt_rate(bytes_per_sec: f64) -> String {
    let mbps = bytes_per_sec.max(0.) * 8. / 1_000_000.;
    if mbps >= 1000. {
        format!("{:.2} Gb/s", mbps / 1000.)
    } else if mbps >= 100. {
        format!("{mbps:.0} Mb/s")
    } else if mbps >= 10. {
        format!("{mbps:.1} Mb/s")
    } else {
        format!("{mbps:.2} Mb/s")
    }
}
