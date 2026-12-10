mod backends;
pub mod editor;
mod panel;
mod workspace;

pub use panel::ExplorerPanel;
pub use workspace::ExplorerWorkspace;

use backends::local;

use std::path::PathBuf;

#[derive(Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<u64>,
    pub accessed: Option<u64>,
    pub permissions: Option<u32>,
    pub owner: Option<String>,
    pub group: Option<String>,
}

enum RemoteCommand {
    List {
        path: String,
    },
    CreateDir {
        name: String,
    },
    CreateFile {
        name: String,
    },
    Rename {
        from: String,
        to: String,
    },
    Move {
        from: String,
        to: String,
    },
    RemoveFile {
        path: String,
    },
    RemoveDir {
        path: String,
    },
    Upload {
        local: PathBuf,
        remote: String,
    },
    Download {
        remote: String,
        local: PathBuf,
        open_when_done: bool,
    },
    Read {
        remote: String,
    },
    Write {
        remote: String,
        bytes: Vec<u8>,
        ack: async_channel::Sender<Option<String>>,
    },
    UploadDir {
        local: PathBuf,
        remote: String,
    },
    DownloadDir {
        remote: String,
        local: PathBuf,
    },
}

enum LocalCommand {
    List { path: String },
    CreateDir { name: String },
    CreateFile { name: String },
    Rename { from: String, to: String },
    Move { from: String, to: String },
    RemoveFile { path: String },
    RemoveDir { path: String },
}

enum FileEvent {
    Listing {
        path: String,
        entries: Vec<FileEntry>,
    },
    Error(String),
    Reconnecting(String),
    TransferStarted {
        label: String,
        total: Option<u64>,
    },
    TransferProgress {
        transferred: u64,
    },
    TransferFinished {
        error: Option<String>,
        local_changed: bool,
    },
    FileLoaded {
        remote: String,
        result: Result<Vec<u8>, String>,
    },
    Closed(Option<String>),
}

#[derive(Clone)]
pub struct RemoteClient {
    events: async_channel::Receiver<FileEvent>,
    commands: async_channel::Sender<RemoteCommand>,
}

impl RemoteClient {
    pub fn list(&self, path: impl Into<String>) {
        let _ = self
            .commands
            .send_blocking(RemoteCommand::List { path: path.into() });
    }

    pub fn create_dir(&self, name: impl Into<String>) {
        let _ = self
            .commands
            .send_blocking(RemoteCommand::CreateDir { name: name.into() });
    }

    pub fn create_file(&self, name: impl Into<String>) {
        let _ = self
            .commands
            .send_blocking(RemoteCommand::CreateFile { name: name.into() });
    }

    pub fn rename(&self, from: impl Into<String>, to: impl Into<String>) {
        let _ = self.commands.send_blocking(RemoteCommand::Rename {
            from: from.into(),
            to: to.into(),
        });
    }

    pub fn move_entry(&self, from: impl Into<String>, to: impl Into<String>) {
        let _ = self.commands.send_blocking(RemoteCommand::Move {
            from: from.into(),
            to: to.into(),
        });
    }

    pub fn remove_file(&self, path: impl Into<String>) {
        let _ = self
            .commands
            .send_blocking(RemoteCommand::RemoveFile { path: path.into() });
    }

    pub fn remove_dir(&self, path: impl Into<String>) {
        let _ = self
            .commands
            .send_blocking(RemoteCommand::RemoveDir { path: path.into() });
    }

    pub fn upload(&self, local: PathBuf, remote: impl Into<String>) {
        let _ = self.commands.send_blocking(RemoteCommand::Upload {
            local,
            remote: remote.into(),
        });
    }

    pub fn download(&self, remote: impl Into<String>, local: PathBuf) {
        let _ = self.commands.send_blocking(RemoteCommand::Download {
            remote: remote.into(),
            local,
            open_when_done: false,
        });
    }

    pub fn download_and_open(&self, remote: impl Into<String>, local: PathBuf) {
        let _ = self.commands.send_blocking(RemoteCommand::Download {
            remote: remote.into(),
            local,
            open_when_done: true,
        });
    }

    pub fn read_file(&self, remote: impl Into<String>) {
        let _ = self.commands.send_blocking(RemoteCommand::Read {
            remote: remote.into(),
        });
    }

    pub fn write_file(
        &self,
        remote: impl Into<String>,
        bytes: Vec<u8>,
    ) -> async_channel::Receiver<Option<String>> {
        let (ack_tx, ack_rx) = async_channel::bounded(1);
        let _ = self.commands.send_blocking(RemoteCommand::Write {
            remote: remote.into(),
            bytes,
            ack: ack_tx,
        });
        ack_rx
    }

    pub fn upload_dir(&self, local: PathBuf, remote: impl Into<String>) {
        let _ = self.commands.send_blocking(RemoteCommand::UploadDir {
            local,
            remote: remote.into(),
        });
    }

    pub fn download_dir(&self, remote: impl Into<String>, local: PathBuf) {
        let _ = self.commands.send_blocking(RemoteCommand::DownloadDir {
            remote: remote.into(),
            local,
        });
    }
}

#[derive(Clone)]
pub struct LocalClient {
    events: async_channel::Receiver<FileEvent>,
    commands: async_channel::Sender<LocalCommand>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelSide {
    Local,
    Remote,
}

#[derive(Clone)]
pub struct FileDrag {
    pub source: gpui_kit::EntityId,
    pub side: PanelSide,
    pub entry_path: String,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Clone)]
pub enum FileClient {
    Local(LocalClient),
    Remote(RemoteClient),
}

impl FileClient {
    fn events(&self) -> async_channel::Receiver<FileEvent> {
        match self {
            FileClient::Local(client) => client.events.clone(),
            FileClient::Remote(client) => client.events.clone(),
        }
    }

    pub fn side(&self) -> PanelSide {
        match self {
            FileClient::Local(_) => PanelSide::Local,
            FileClient::Remote(_) => PanelSide::Remote,
        }
    }

    pub fn list(&self, path: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client
                    .commands
                    .send_blocking(LocalCommand::List { path: path.into() });
            }
            FileClient::Remote(client) => client.list(path),
        }
    }

    pub fn create_dir(&self, name: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client
                    .commands
                    .send_blocking(LocalCommand::CreateDir { name: name.into() });
            }
            FileClient::Remote(client) => client.create_dir(name),
        }
    }

    pub fn create_file(&self, name: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client
                    .commands
                    .send_blocking(LocalCommand::CreateFile { name: name.into() });
            }
            FileClient::Remote(client) => client.create_file(name),
        }
    }

    pub fn rename(&self, from: impl Into<String>, to: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client.commands.send_blocking(LocalCommand::Rename {
                    from: from.into(),
                    to: to.into(),
                });
            }
            FileClient::Remote(client) => client.rename(from, to),
        }
    }

    pub fn move_entry(&self, from: impl Into<String>, to: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client.commands.send_blocking(LocalCommand::Move {
                    from: from.into(),
                    to: to.into(),
                });
            }
            FileClient::Remote(client) => client.move_entry(from, to),
        }
    }

    pub fn remove_file(&self, path: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client
                    .commands
                    .send_blocking(LocalCommand::RemoveFile { path: path.into() });
            }
            FileClient::Remote(client) => client.remove_file(path),
        }
    }

    pub fn remove_dir(&self, path: impl Into<String>) {
        match self {
            FileClient::Local(client) => {
                let _ = client
                    .commands
                    .send_blocking(LocalCommand::RemoveDir { path: path.into() });
            }
            FileClient::Remote(client) => client.remove_dir(path),
        }
    }
}

pub use backends::ftp::{FtpTarget, check as check_ftp, spawn as spawn_ftp};
pub use backends::local::{home_dir, spawn as spawn_local};
pub use backends::s3::{S3Target, check as check_s3, endpoint_host, spawn as spawn_s3};
pub use backends::sftp::spawn;

fn is_deceptive(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}')
}

pub fn display_name(name: &str) -> String {
    name.chars()
        .map(|c| if is_deceptive(c) { '\u{fffd}' } else { c })
        .collect()
}

fn sort_entries(entries: &mut [FileEntry]) {
    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
}

const WINDOWS_RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn safe_local_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*' => '_',
            c if is_deceptive(c) => '_',
            c => c,
        })
        .collect();

    let trimmed = sanitized.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return "_".to_string();
    }

    let stem = trimmed.split('.').next().unwrap_or(trimmed).to_lowercase();
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        return format!("_{trimmed}");
    }
    trimmed.to_string()
}

const RUNNABLE: [&str; 26] = [
    "app", "appimage", "bat", "cmd", "com", "command", "cpl", "deb", "desktop", "dmg", "exe",
    "hta", "jar", "js", "jse", "lnk", "msi", "pkg", "ps1", "reg", "scr", "sh", "vb", "vbe", "vbs",
    "wsf",
];

fn is_runnable(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((_, extension)) => RUNNABLE.contains(&extension.to_lowercase().as_str()),
        None => false,
    }
}

fn unique_destination(dir: &std::path::Path, name: &str) -> PathBuf {
    let taken = dir.join(name);
    if !taken.exists() {
        return taken;
    }
    let as_path = std::path::Path::new(name);
    let (stem, extension) = match as_path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => (
            as_path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(name),
            format!(".{ext}"),
        ),
        None => (name, String::new()),
    };
    for suffix in 1..1000 {
        let candidate = dir.join(format!("{stem} ({suffix}){extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    taken
}

fn join_remote(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

fn join_path(side: PanelSide, dir: &str, name: &str) -> String {
    match side {
        PanelSide::Local => local::join_local(dir, name),
        PanelSide::Remote => join_remote(dir, name),
    }
}

fn parent_path(side: PanelSide, path: &str) -> String {
    match side {
        PanelSide::Local => local::parent_local(path),
        PanelSide::Remote => parent_remote(path),
    }
}

fn has_parent(side: PanelSide, path: &str) -> bool {
    match side {
        PanelSide::Local => local::has_parent(path),
        PanelSide::Remote => path != "/",
    }
}

fn is_within(side: PanelSide, path: &str, ancestor: &str) -> bool {
    match side {
        PanelSide::Local => std::path::Path::new(path).starts_with(ancestor),
        PanelSide::Remote => {
            let ancestor = ancestor.trim_end_matches('/');
            ancestor.is_empty()
                || path == ancestor
                || path
                    .strip_prefix(ancestor)
                    .is_some_and(|rest| rest.starts_with('/'))
        }
    }
}

fn move_destination(side: PanelSide, from: &str, name: &str, target_dir: &str) -> Option<String> {
    if is_within(side, target_dir, from) {
        return None;
    }
    let destination = join_path(side, target_dir, name);
    let unchanged = match side {
        PanelSide::Local => std::path::Path::new(&destination) == std::path::Path::new(from),
        PanelSide::Remote => destination.trim_end_matches('/') == from.trim_end_matches('/'),
    };
    (!unchanged).then_some(destination)
}

fn parent_remote(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        Some(("", _)) => "/".to_string(),
        Some((parent, _)) => parent.to_string(),
        None => "/".to_string(),
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

pub fn format_modified(unix_secs: u64) -> String {
    i64::try_from(unix_secs)
        .ok()
        .and_then(|secs| jiff::Timestamp::from_second(secs).ok())
        .map(|time| time.strftime("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

pub fn format_kind(entry: &FileEntry) -> String {
    if entry.is_dir {
        return "Folder".to_string();
    }
    if entry.is_symlink {
        return "Symlink".to_string();
    }
    match entry.name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_uppercase(),
        _ => "File".to_string(),
    }
}

pub fn format_permissions(is_dir: bool, mode: Option<u32>) -> String {
    let Some(mode) = mode else {
        return String::new();
    };
    let mut out = String::with_capacity(10);
    out.push(if is_dir { 'd' } else { '-' });
    for shift in [6u32, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        out.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        out.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    out
}

#[cfg(test)]
#[path = "../../tests/explorer.rs"]
mod tests;
