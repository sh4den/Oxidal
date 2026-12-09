use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, IconNamed as _, Sizable as _, h_flex,
    input::{Input, InputEvent, InputState},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _,
};

use crate::config::session::{ItemColor, ItemIcon};

pub(super) const ICON_RESULTS_MAX: usize = 120;

pub(super) struct SelectedIcon {
    pub(super) icon: Option<ItemIcon>,
    query: Entity<InputState>,
}

impl SelectedIcon {
    pub(super) fn new(icon: Option<ItemIcon>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search all icons"));
        cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        Self { icon, query }
    }

    pub(super) fn select(&mut self, icon: Option<ItemIcon>, cx: &mut Context<Self>) {
        self.icon = icon;
        cx.notify();
    }
}

pub(super) struct SelectedColor(pub(super) ItemColor);

impl Render for SelectedIcon {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.icon;
        let border = cx.theme().border;
        let primary = cx.theme().primary;
        let accent = cx.theme().accent;
        let muted = cx.theme().muted_foreground;
        let query = self.query.read(cx).value().trim().to_string();
        let searching = !query.is_empty();

        let (icons, total) = if searching {
            let mut matches = ItemIcon::search(&query);
            let shown: Vec<ItemIcon> = matches.by_ref().take(ICON_RESULTS_MAX).collect();
            let total = shown.len() + matches.count();
            (shown, total)
        } else {
            let mut shown: Vec<ItemIcon> = ItemIcon::suggested().collect();
            if let Some(icon) = current
                && !icon.is_os()
                && !shown.contains(&icon)
            {
                shown.insert(0, icon);
            }
            let total = shown.len();
            (shown, total)
        };
        let os_logos: Vec<ItemIcon> = if searching {
            ItemIcon::search_os(&query).collect()
        } else {
            ItemIcon::os_logos().collect()
        };

        let swatch = move |selected: bool| {
            div()
                .h(gpui_kit::px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .cursor_pointer()
                .map(move |this| {
                    if selected {
                        this.border_color(primary).bg(primary.opacity(0.12))
                    } else {
                        this.border_color(border).hover(|this| this.bg(accent))
                    }
                })
        };

        let auto = swatch(current.is_none())
            .id("icon-default")
            .px_2()
            .child(
                div()
                    .text_xs()
                    .when(current.is_some(), |this| this.text_color(muted))
                    .child("Auto"),
            )
            .on_click(cx.listener(|this, _, _, cx| this.select(None, cx)));

        let tile = |icon: ItemIcon, cx: &mut Context<Self>| {
            let label = icon.label();
            swatch(current == Some(icon))
                .id(SharedString::new_static(icon.name()))
                .w(gpui_kit::px(28.))
                .child(Icon::empty().path(icon.path()).small())
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.select(Some(icon), cx)))
        };

        let grid = h_flex()
            .flex_wrap()
            .gap_1()
            .when(!searching, |this| this.child(auto))
            .children(icons.into_iter().map(|icon| tile(icon, cx)));

        let os_section = (!os_logos.is_empty()).then(|| {
            v_flex()
                .gap_1()
                .pt_2()
                .child(div().text_xs().text_color(muted).child("Operating systems"))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .children(os_logos.into_iter().map(|icon| tile(icon, cx))),
                )
        });
        let no_os_match = os_section.is_none();

        let note = if searching && total == 0 && no_os_match {
            Some(format!("No icon matches \"{query}\""))
        } else if total > ICON_RESULTS_MAX {
            Some(format!(
                "Showing {ICON_RESULTS_MAX} of {total} icons. Keep typing to narrow it down."
            ))
        } else {
            None
        };

        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child("Icon")
                    .when_some(current, |this, icon| {
                        this.child(div().text_xs().text_color(muted).child(icon.label()))
                    }),
            )
            .child(
                Input::new(&self.query)
                    .small()
                    .prefix(Icon::new(IconName::Search).xsmall().text_color(muted))
                    .cleanable(true),
            )
            .child(
                div()
                    .id("icon-results")
                    .max_h(gpui_kit::px(196.))
                    .overflow_y_scroll()
                    .child(grid)
                    .children(os_section),
            )
            .when_some(note, |this, note| {
                this.child(div().text_xs().text_color(muted).child(note))
            })
    }
}

pub(super) fn color_picker(state: &Entity<SelectedColor>, cx: &App) -> impl IntoElement {
    let current = state.read(cx).0;
    let border = cx.theme().border;
    let primary = cx.theme().primary;
    let foreground = cx.theme().foreground;

    v_flex()
        .gap_1()
        .child("Color")
        .child(
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(ItemColor::ALL.iter().map(|color| {
                    let color = *color;
                    let selected = current == color;
                    let state = state.clone();
                    div()
                        .id(SharedString::from(format!("color-{color:?}")))
                        .size(gpui_kit::px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .border_1()
                        .cursor_pointer()
                        .map(|this| {
                            if selected {
                                this.border_color(primary).bg(primary.opacity(0.12))
                            } else {
                                this.border_color(border)
                            }
                        })
                        .child(
                            div()
                                .size(gpui_kit::px(14.))
                                .rounded_full()
                                .bg(color.hsla().unwrap_or(foreground)),
                        )
                        .on_click(move |_, _, cx| {
                            state.update(cx, |s, cx| {
                                s.0 = color;
                                cx.notify();
                            });
                        })
                })),
        )
}
