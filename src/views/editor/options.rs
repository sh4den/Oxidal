use std::io::Read as _;
use std::path::Path;

use gpui_kit::component::{ActiveTheme as _, h_flex, select::SelectItem};
use gpui_kit::{
    App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serialport::SerialPortType;

#[derive(Clone, PartialEq)]
pub(super) struct KeyOption {
    label: SharedString,
    detail: SharedString,
    pub(super) path: SharedString,
}

impl KeyOption {
    pub(super) fn none() -> Self {
        Self {
            label: "No private key".into(),
            detail: "".into(),
            path: "".into(),
        }
    }

    pub(super) fn from_path(path: &Path) -> Self {
        Self {
            label: path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string())
                .into(),
            detail: path
                .parent()
                .map(|parent| parent.display().to_string())
                .unwrap_or_default()
                .into(),
            path: path.display().to_string().into(),
        }
    }
}

impl SelectItem for KeyOption {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.path
    }

    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.label.to_lowercase().contains(&query) || self.path.to_lowercase().contains(&query)
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.path.is_empty() {
            self.label.clone().into_any_element()
        } else {
            h_flex()
                .w_full()
                .gap_2()
                .justify_between()
                .child(div().flex_none().child(self.label.clone()))
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .text_ellipsis_start()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.detail.clone()),
                )
                .into_any_element()
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct PortOption {
    pub(super) name: SharedString,
    detail: SharedString,
}

impl SelectItem for PortOption {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.name
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(self.name.clone())
            .when(!self.detail.is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.detail.clone()),
                )
            })
    }
}

pub(super) fn key_options_without_scan(extra: Option<&str>) -> Vec<KeyOption> {
    let mut options = vec![KeyOption::none()];
    if let Some(extra) = extra.filter(|p| !p.trim().is_empty()) {
        options.push(KeyOption::from_path(Path::new(extra)));
    }
    options
}

pub(super) fn key_options(extra: Option<&str>) -> Vec<KeyOption> {
    let mut options = vec![KeyOption::none()];
    if let Some(ssh_dir) = dirs::home_dir().map(|home| home.join(".ssh"))
        && let Ok(entries) = std::fs::read_dir(ssh_dir)
    {
        let mut found: Vec<_> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| is_private_key(path))
            .collect();
        found.sort();
        options.extend(found.iter().map(|path| KeyOption::from_path(path)));
    }
    if let Some(extra) = extra.filter(|p| !p.trim().is_empty())
        && !options.iter().any(|o| o.path.as_ref() == extra)
    {
        options.push(KeyOption::from_path(Path::new(extra)));
    }
    options
}

pub(super) fn is_private_key(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("pub") | Some("ppk")
    ) {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 48];
    let Ok(n) = file.read(&mut head) else {
        return false;
    };
    let head = String::from_utf8_lossy(&head[..n]);
    head.starts_with("-----BEGIN") && head.contains("PRIVATE KEY")
}

pub(super) fn port_options(extra: Option<&str>) -> Vec<PortOption> {
    let mut options: Vec<PortOption> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|port| PortOption {
            name: SharedString::from(port.port_name),
            detail: SharedString::from(match port.port_type {
                SerialPortType::UsbPort(usb) => usb
                    .product
                    .or(usb.manufacturer)
                    .unwrap_or_else(|| "USB serial device".to_string()),
                SerialPortType::BluetoothPort => "Bluetooth".to_string(),
                SerialPortType::PciPort => "PCI".to_string(),
                SerialPortType::Unknown => String::new(),
            }),
        })
        .collect();
    options.sort_by(|a, b| a.name.cmp(&b.name));
    extra_port(options, extra)
}

pub(super) fn extra_port(mut options: Vec<PortOption>, extra: Option<&str>) -> Vec<PortOption> {
    if let Some(extra) = extra.filter(|p| !p.trim().is_empty())
        && !options.iter().any(|o| o.name.as_ref() == extra)
    {
        options.push(PortOption {
            name: extra.to_string().into(),
            detail: "Not detected".into(),
        });
    }
    options
}
