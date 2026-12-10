use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    select::{SearchableVec, Select},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
    px,
};

use crate::config::session::{FtpSecurity, SessionKind, folder_path, folders_in_tree_order};

use super::SessionWindow;
use super::appearance::color_picker;
use super::options::{key_options, port_options};
use super::probe::TestState;

pub(super) fn cleartext_warning(message: &'static str, cx: &App) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_start()
        .p_2()
        .rounded_md()
        .bg(cx.theme().muted)
        .child(
            Icon::new(IconName::TriangleAlert)
                .xsmall()
                .text_color(cx.theme().warning),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(message),
        )
}

impl SessionWindow {
    pub(super) fn render_tiles(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = self.kind;
        h_flex()
            .gap_2()
            .pb_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(SessionKind::ALL.iter().map(|tile_kind| {
                let tile_kind = *tile_kind;
                let is_selected = tile_kind == kind;
                let available = tile_kind.is_available();
                div()
                    .id(SharedString::from(format!("kind-{}", tile_kind.label())))
                    .flex_1()
                    .h(px(64.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .rounded_md()
                    .border_1()
                    .map(|this| {
                        if is_selected {
                            this.border_color(cx.theme().primary)
                                .bg(cx.theme().primary.opacity(0.12))
                                .text_color(cx.theme().primary)
                        } else if available {
                            this.border_color(cx.theme().border)
                                .text_color(cx.theme().muted_foreground)
                                .hover(|this| this.bg(cx.theme().accent))
                        } else {
                            this.border_color(cx.theme().border)
                                .text_color(cx.theme().muted_foreground)
                        }
                    })
                    .map(|this| {
                        if available {
                            this.cursor_pointer().on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.set_kind(tile_kind, window, cx);
                                },
                            ))
                        } else {
                            this.opacity(0.4)
                                .cursor_not_allowed()
                                .tooltip(|window, cx| {
                                    Tooltip::new("Not available yet").build(window, cx)
                                })
                        }
                    })
                    .child(Icon::new(tile_kind.icon()).large())
                    .child(div().text_xs().child(tile_kind.label()))
            }))
    }

    pub(super) fn render_host_row(&self) -> impl IntoElement {
        h_flex()
            .gap_2()
            .items_start()
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .child("Host")
                    .child(Input::new(&self.host)),
            )
            .when(!matches!(self.kind, SessionKind::Telnet), |this| {
                this.child(
                    v_flex()
                        .w(px(180.))
                        .gap_1()
                        .child("Username")
                        .child(Input::new(&self.username)),
                )
            })
            .child(
                v_flex()
                    .w(px(110.))
                    .gap_1()
                    .child("Port")
                    .child(Input::new(&self.port)),
            )
    }

    pub(super) fn render_serial(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .items_start()
            .child(
                v_flex().flex_1().gap_1().child("Serial Port").child(
                    h_flex()
                        .gap_2()
                        .child(
                            Select::new(&self.serial_port)
                                .placeholder("Select a port")
                                .flex_1(),
                        )
                        .child(
                            Button::new("rescan-ports")
                                .outline()
                                .icon(IconName::Redo2)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.serial_port.update(cx, |state, cx| {
                                        let selected = state.selected_value().cloned();
                                        state.set_items(
                                            port_options(selected.as_deref()),
                                            window,
                                            cx,
                                        );
                                        if let Some(value) = selected {
                                            state.set_selected_value(&value, window, cx);
                                        }
                                    });
                                })),
                        ),
                ),
            )
            .child(
                v_flex()
                    .w(px(110.))
                    .gap_1()
                    .child("Baud Rate")
                    .child(Input::new(&self.baud)),
            )
    }

    pub(super) fn render_s3_location(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child("Endpoint")
                            .child(Input::new(&self.host)),
                    )
                    .child(
                        v_flex()
                            .w(px(180.))
                            .gap_1()
                            .child("Region")
                            .child(Input::new(&self.s3_region)),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child("Bucket")
                    .child(Input::new(&self.s3_bucket))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "Leave the endpoint empty for AWS, or enter the URL of an \
                                 S3-compatible service such as MinIO, Cloudflare R2 or Wasabi. \
                                 Leave the bucket empty to browse every bucket the keys can see",
                            ),
                    ),
            )
    }

    pub(super) fn render_s3_auth(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let path_style = self.s3_path_style;
        let style_button = |id: &'static str, label: &'static str, value: bool| {
            Button::new(id)
                .xsmall()
                .label(label)
                .when(path_style == value, |b| b.primary())
                .when(path_style != value, |b| b.outline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.s3_path_style = value;
                    this.test_state = TestState::Idle;
                    cx.notify();
                }))
        };
        let note = |text: &'static str| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };

        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child("Access Key ID")
                    .child(Input::new(&self.username)),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child("Secret Access Key")
                    .child(Input::new(&self.password))
                    .child(note("Saved encrypted in your system credential store")),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child("Addressing")
                    .child(
                        h_flex()
                            .gap_2()
                            .child(style_button("s3-virtual-host", "Virtual-hosted", false))
                            .child(style_button("s3-path-style", "Path-style", true)),
                    )
                    .child(note(if path_style {
                        "The bucket goes in the URL path (endpoint/bucket). Needed by MinIO and \
                         most self-hosted servers"
                    } else {
                        "The bucket goes in the host name (bucket.endpoint), as AWS expects"
                    })),
            )
    }

    pub(super) fn render_auth(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if matches!(self.kind, SessionKind::S3) {
            return self.render_s3_auth(cx).into_any_element();
        }
        let key_selected = self
            .private_key
            .read(cx)
            .selected_value()
            .is_some_and(|value| !value.trim().is_empty());
        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child("Password")
                    .child(Input::new(&self.password))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if matches!(self.kind, SessionKind::Ftp) {
                                "Saved encrypted in your system credential store. Leave the \
                                 username empty to log in anonymously"
                            } else {
                                "Saved encrypted in your system credential store"
                            }),
                    ),
            )
            .when(matches!(self.kind, SessionKind::Ftp), |this| {
                this.child(self.render_ftp_options(cx))
            })
            .when(
                matches!(self.kind, SessionKind::Ssh | SessionKind::Sftp),
                |this| {
                    this.child(
                        v_flex().gap_1().child("Private Key (optional)").child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Select::new(&self.private_key)
                                        .search_placeholder("Search keys...")
                                        .menu_max_h(px(220.))
                                        .flex_1(),
                                )
                                .child(
                                    Button::new("browse-key")
                                        .outline()
                                        .icon(IconName::FolderOpen)
                                        .on_click({
                                            let private_key = self.private_key.clone();
                                            move |_, window, cx| {
                                                let rx = cx.prompt_for_paths(PathPromptOptions {
                                                    files: true,
                                                    directories: false,
                                                    multiple: false,
                                                    prompt: None,
                                                });
                                                let private_key = private_key.clone();
                                                window
                                                    .spawn(cx, async move |cx| {
                                                        let Ok(Ok(Some(paths))) = rx.await else {
                                                            return;
                                                        };
                                                        let Some(path) = paths.into_iter().next()
                                                        else {
                                                            return;
                                                        };
                                                        let value = SharedString::from(
                                                            path.display().to_string(),
                                                        );
                                                        let _ = private_key.update_in(
                                                            cx,
                                                            |state, window, cx| {
                                                                state.set_items(
                                                                    SearchableVec::new(
                                                                        key_options(Some(
                                                                            value.as_ref(),
                                                                        )),
                                                                    ),
                                                                    window,
                                                                    cx,
                                                                );
                                                                state.set_selected_value(
                                                                    &value, window, cx,
                                                                );
                                                            },
                                                        );
                                                    })
                                                    .detach();
                                            }
                                        }),
                                ),
                        ),
                    )
                    .when(key_selected, |this| {
                        this.child(
                            v_flex()
                                .gap_1()
                                .child("Key Passphrase")
                                .child(Input::new(&self.passphrase))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(
                                            "Only needed if the key is encrypted. Saved \
                                             encrypted in your system credential store",
                                        ),
                                ),
                        )
                    })
                    .child(self.render_legacy_algorithms(cx))
                    .child(self.render_post_quantum_only(cx))
                },
            )
            .into_any_element()
    }

    pub(super) fn render_post_quantum_only(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.post_quantum_only;
        let toggle = |id: &'static str, label: &'static str, value: bool| {
            Button::new(id)
                .xsmall()
                .label(label)
                .when(enabled == value, |b| b.primary())
                .when(enabled != value, |b| b.outline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.post_quantum_only = value;
                    this.legacy_algorithms &= !value;
                    this.test_state = TestState::Idle;
                    cx.notify();
                }))
        };

        v_flex()
            .gap_1()
            .child("Post-Quantum Only")
            .child(
                h_flex()
                    .gap_2()
                    .child(toggle("post-quantum-off", "Off", false))
                    .child(toggle("post-quantum-on", "On", true)),
            )
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                if enabled {
                    "Refuses to connect unless the server offers a post-quantum hybrid key                      exchange (OpenSSH 9.0 or newer)"
                } else {
                    "Post-quantum key exchange is already preferred whenever the server offers                      it. Turn on to refuse servers that don't, so recorded traffic can't be                      decrypted by a future quantum computer"
                },
            ))
    }

    pub(super) fn render_legacy_algorithms(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.legacy_algorithms;
        let toggle = |id: &'static str, label: &'static str, value: bool| {
            Button::new(id)
                .xsmall()
                .label(label)
                .when(enabled == value, |b| b.primary())
                .when(enabled != value, |b| b.outline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.legacy_algorithms = value;
                    this.post_quantum_only &= !value;
                    this.test_state = TestState::Idle;
                    cx.notify();
                }))
        };

        v_flex()
            .gap_1()
            .child("Legacy Algorithms")
            .child(
                h_flex()
                    .gap_2()
                    .child(toggle("legacy-algorithms-off", "Off", false))
                    .child(toggle("legacy-algorithms-on", "On", true)),
            )
            .child(if enabled {
                cleartext_warning(
                    "Also offers SHA-1 key exchange, CBC ciphers and SHA-1 MACs. They're only \
                     used when the server supports nothing newer, but they're weak: keep this \
                     for old routers, switches and NAS that need it.",
                    cx,
                )
                .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Turn on for old devices that fail with \"no matching key exchange \
                         method\"",
                    )
                    .into_any_element()
            })
    }

    pub(super) fn render_proxy(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child("SOCKS5 Proxy Host")
                            .child(Input::new(&self.proxy_host))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Leave empty to connect directly"),
                            ),
                    )
                    .child(
                        v_flex()
                            .w(px(110.))
                            .gap_1()
                            .child("Port")
                            .child(Input::new(&self.proxy_port)),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child("Username (optional)")
                            .child(Input::new(&self.proxy_username)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child("Password (optional)")
                            .child(Input::new(&self.proxy_password))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Saved encrypted in your system credential store"),
                            ),
                    ),
            )
    }

    pub(super) fn render_ftp_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let security = self.ftp_security;
        let active = self.ftp_active_mode;
        let security_button = |id: &'static str, label: &'static str, value: FtpSecurity| {
            Button::new(id)
                .xsmall()
                .label(label)
                .when(security == value, |b| b.primary())
                .when(security != value, |b| b.outline())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_ftp_security(value, window, cx);
                }))
        };
        let mode_button = |id: &'static str, label: &'static str, value: bool| {
            Button::new(id)
                .xsmall()
                .label(label)
                .when(active == value, |b| b.primary())
                .when(active != value, |b| b.outline())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ftp_active_mode = value;
                    this.test_state = TestState::Idle;
                    cx.notify();
                }))
        };
        let note = |text: &'static str| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };

        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child("Encryption")
                    .child(
                        h_flex()
                            .gap_2()
                            .child(security_button(
                                "ftp-explicit",
                                "Explicit TLS",
                                FtpSecurity::Explicit,
                            ))
                            .child(security_button(
                                "ftp-implicit",
                                "Implicit TLS",
                                FtpSecurity::Implicit,
                            ))
                            .child(security_button("ftp-plain", "None", FtpSecurity::None)),
                    )
                    .child(note(match security {
                        FtpSecurity::Explicit => {
                            "Connects in plain text and upgrades with AUTH TLS before logging \
                             in. The connection is refused if the server can't do TLS"
                        }
                        FtpSecurity::Implicit => "TLS from the first byte, usually on port 990",
                        FtpSecurity::None => "No encryption at all",
                    })),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child("Transfer Mode")
                    .child(
                        h_flex()
                            .gap_2()
                            .child(mode_button("ftp-passive", "Passive", false))
                            .child(mode_button("ftp-active", "Active", true)),
                    )
                    .child(note(if active {
                        "The server connects back to this computer for each transfer. Rarely \
                         works behind a router or firewall, and never through a proxy"
                    } else {
                        "This computer opens the data connections. Works behind most routers \
                         and firewalls"
                    })),
            )
    }

    pub(super) fn render_monitoring(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.monitoring;
        v_flex()
            .gap_1()
            .child("Resource Monitoring")
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("monitoring-on")
                            .xsmall()
                            .label("On")
                            .when(enabled, |b| b.primary())
                            .when(!enabled, |b| b.outline())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.monitoring = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("monitoring-off")
                            .xsmall()
                            .label("Off")
                            .when(!enabled, |b| b.primary())
                            .when(enabled, |b| b.outline())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.monitoring = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Runs a second channel that samples CPU, memory, network and disk once a \
                         second for the whole session. Turn it off on hosts where the extra \
                         commands are unwelcome or audited.",
                    ),
            )
    }

    pub(super) fn render_label_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let folders = &self.folders;
        let current_folder = self.folder_id;
        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child("Name")
                    .child(Input::new(&self.name))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Shown in the sessions list. Leave empty to use host (user)"),
                    ),
            )
            .child(self.selected_icon.clone())
            .child(color_picker(&self.selected_color, cx))
            .child(
                v_flex().gap_1().child("Folder").child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            Button::new("folder-none")
                                .xsmall()
                                .when(current_folder.is_none(), |b| b.primary())
                                .when(current_folder.is_some(), |b| b.outline())
                                .label("No Folder")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.folder_id = None;
                                    cx.notify();
                                })),
                        )
                        .children(folders_in_tree_order(folders).into_iter().map(|folder| {
                            let folder_id = folder.id;
                            Button::new(SharedString::from(format!("folder-{folder_id}")))
                                .xsmall()
                                .when(current_folder == Some(folder_id), |b| b.primary())
                                .when(current_folder != Some(folder_id), |b| b.outline())
                                .label(SharedString::from(folder_path(folders, folder_id)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.folder_id = Some(folder_id);
                                    cx.notify();
                                }))
                        })),
                ),
            )
    }
}
