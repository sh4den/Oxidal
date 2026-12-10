use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::settings::config_dir;

const MAX_WAIT_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub script: String,
}

impl Macro {
    pub fn new(name: impl Into<String>, script: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            script: script.into(),
        }
    }

    pub fn summary(&self) -> String {
        let lines = self.script.lines().filter(|l| !l.trim().is_empty()).count();
        match lines {
            0 => "Empty".to_string(),
            1 => self
                .script
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim()
                .to_string(),
            n => format!("{n} lines"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
}

impl Key {
    const NAMES: [(&'static str, Key); 6] = [
        ("up", Key::Up),
        ("down", Key::Down),
        ("right", Key::Right),
        ("left", Key::Left),
        ("home", Key::Home),
        ("end", Key::End),
    ];

    fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(_, key)| *key == self)
            .map(|(name, _)| *name)
            .unwrap_or("up")
    }

    fn final_byte(self) -> u8 {
        match self {
            Key::Up => b'A',
            Key::Down => b'B',
            Key::Right => b'C',
            Key::Left => b'D',
            Key::Home => b'H',
            Key::End => b'F',
        }
    }

    pub fn bytes(self, application_cursor_keys: bool) -> Vec<u8> {
        let lead = if application_cursor_keys { b'O' } else { b'[' };
        vec![0x1b, lead, self.final_byte()]
    }

    fn from_sequence(bytes: &[u8]) -> Option<Key> {
        match bytes {
            [0x1b, b'[' | b'O', last] => Self::NAMES
                .iter()
                .map(|(_, key)| *key)
                .find(|key| key.final_byte() == *last),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Send(Vec<u8>),
    Key(Key),
    Wait(Duration),
}

const NAMED_BYTES: [(&str, &[u8]); 7] = [
    ("enter", b"\r"),
    ("tab", b"\t"),
    ("esc", b"\x1b"),
    ("backspace", b"\x7f"),
    ("delete", b"\x1b[3~"),
    ("pageup", b"\x1b[5~"),
    ("pagedown", b"\x1b[6~"),
];

fn parse_tag(tag: &str) -> Result<Step, String> {
    let lower = tag.trim().to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("wait") {
        let rest = rest.trim();
        let ms = if let Some(secs) = rest.strip_suffix("ms") {
            secs.trim().parse::<u64>().ok()
        } else if let Some(secs) = rest.strip_suffix('s') {
            secs.trim()
                .parse::<f64>()
                .ok()
                .filter(|s| s.is_finite() && *s >= 0.)
                .map(|s| (s * 1000.).round() as u64)
        } else {
            rest.parse::<u64>().ok()
        };
        return match ms {
            Some(ms) if ms <= MAX_WAIT_MS => Ok(Step::Wait(Duration::from_millis(ms))),
            Some(_) => Err("{wait} is limited to 10 minutes".to_string()),
            None => Err(format!(
                "\"{{{tag}}}\" needs a number, like {{wait 500}} or {{wait 2s}}"
            )),
        };
    }
    if let Some(letter) = lower.strip_prefix("ctrl+")
        && let [byte] = letter.as_bytes()
    {
        return match byte {
            b'a'..=b'z' => Ok(Step::Send(vec![byte - b'a' + 1])),
            b'[' => Ok(Step::Send(vec![0x1b])),
            b'\\' => Ok(Step::Send(vec![0x1c])),
            b']' => Ok(Step::Send(vec![0x1d])),
            _ => Err(format!("unknown key \"{{{tag}}}\"")),
        };
    }
    if let Some((_, key)) = Key::NAMES.iter().find(|(name, _)| *name == lower) {
        return Ok(Step::Key(*key));
    }
    if let Some((_, bytes)) = NAMED_BYTES.iter().find(|(name, _)| *name == lower) {
        return Ok(Step::Send(bytes.to_vec()));
    }
    Err(format!("unknown tag \"{{{tag}}}\""))
}

fn hex_value(c: char) -> Option<u8> {
    c.to_digit(16).map(|d| d as u8)
}

struct LineState {
    started: bool,
    has_input: bool,
    has_wait: bool,
}

impl LineState {
    fn new() -> Self {
        Self {
            started: false,
            has_input: false,
            has_wait: false,
        }
    }

    fn presses_enter(&self) -> bool {
        self.started && !(self.has_wait && !self.has_input)
    }
}

pub fn parse_script(script: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let mut text: Vec<u8> = Vec::new();
    let flush = |text: &mut Vec<u8>, steps: &mut Vec<Step>| {
        if !text.is_empty() {
            steps.push(Step::Send(std::mem::take(text)));
        }
    };
    let script = script.replace("\r\n", "\n");
    let mut chars = script.chars().peekable();
    let mut line = 1;
    let mut state = LineState::new();

    while let Some(c) = chars.next() {
        if c == '\n' {
            state.started = true;
            if state.presses_enter() {
                text.push(b'\r');
            }
            state = LineState::new();
            line += 1;
            continue;
        }
        state.started = true;
        match c {
            '\\' => match chars.next() {
                Some('\n') => {
                    state = LineState::new();
                    line += 1;
                    continue;
                }
                None => {
                    state = LineState::new();
                    continue;
                }
                Some(escaped) => {
                    let byte = match escaped {
                        '\\' => b'\\',
                        '{' => b'{',
                        '}' => b'}',
                        'n' => b'\n',
                        'r' => b'\r',
                        't' => b'\t',
                        'e' => 0x1b,
                        'x' => {
                            let high = chars.next().and_then(hex_value);
                            let low = chars.next().and_then(hex_value);
                            match (high, low) {
                                (Some(high), Some(low)) => high << 4 | low,
                                _ => return Err(format!("line {line}: \\x needs two hex digits")),
                            }
                        }
                        other => {
                            return Err(format!("line {line}: unknown escape \"\\{other}\""));
                        }
                    };
                    text.push(byte);
                    state.has_input = true;
                }
            },
            '{' => {
                let mut tag = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some('\n') | None => {
                            return Err(format!("line {line}: \"{{\" is never closed"));
                        }
                        Some(c) => tag.push(c),
                    }
                }
                match parse_tag(&tag).map_err(|err| format!("line {line}: {err}"))? {
                    Step::Send(bytes) => {
                        text.extend_from_slice(&bytes);
                        state.has_input = true;
                    }
                    Step::Wait(duration) => {
                        flush(&mut text, &mut steps);
                        steps.push(Step::Wait(duration));
                        state.has_wait = true;
                    }
                    step => {
                        flush(&mut text, &mut steps);
                        steps.push(step);
                        state.has_input = true;
                    }
                }
            }
            c => {
                let mut buf = [0u8; 4];
                text.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                state.has_input = true;
            }
        }
    }
    if state.presses_enter() {
        text.push(b'\r');
    }
    flush(&mut text, &mut steps);
    Ok(steps)
}

fn format_control(byte: u8, out: &mut String) {
    match byte {
        b'\r' => out.push('\n'),
        b'\n' => out.push_str("\\n"),
        b'\t' => out.push_str("{tab}"),
        0x1b => out.push_str("{esc}"),
        0x7f => out.push_str("{backspace}"),
        0x01..=0x1a => {
            out.push_str("{ctrl+");
            out.push((b'a' + byte - 1) as char);
            out.push('}');
        }
        _ => out.push_str(&format!("\\x{byte:02x}")),
    }
}

pub fn format_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        if rest[0] == 0x1b {
            if let Some(key) = rest.get(..3).and_then(Key::from_sequence) {
                out.push('{');
                out.push_str(key.name());
                out.push('}');
                rest = &rest[3..];
                continue;
            }
            if let Some((name, seq)) = NAMED_BYTES
                .iter()
                .find(|(_, seq)| seq.len() > 1 && rest.starts_with(seq))
            {
                out.push('{');
                out.push_str(name);
                out.push('}');
                rest = &rest[seq.len()..];
                continue;
            }
        }
        let text_len = rest
            .iter()
            .position(|b| b.is_ascii_control())
            .unwrap_or(rest.len());
        if text_len == 0 {
            format_control(rest[0], &mut out);
            rest = &rest[1..];
            continue;
        }
        for chunk in rest[..text_len].utf8_chunks() {
            for c in chunk.valid().chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '{' => out.push_str("\\{"),
                    c => out.push(c),
                }
            }
            for byte in chunk.invalid() {
                out.push_str(&format!("\\x{byte:02x}"));
            }
        }
        rest = &rest[text_len..];
    }
    if !bytes.is_empty() && !bytes.ends_with(b"\r") {
        out.push('\\');
    }
    out
}

fn macros_path() -> PathBuf {
    config_dir().join("macros.json")
}

pub fn load_macros() -> Vec<Macro> {
    let mut macros: Vec<Macro> = match fs::read_to_string(macros_path()) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    for item in &mut macros {
        item.name = item.name.trim().to_string();
    }
    macros
}

pub fn save_macros(macros: &[Macro]) {
    if crate::config::settings::prepare_config_dir().is_err() {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(macros) {
        let _ = crate::config::settings::write_private(&macros_path(), &json);
    }
}

#[cfg(test)]
#[path = "../../tests/config/macros.rs"]
mod tests;
