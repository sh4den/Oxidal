use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use s3::Bucket;
use s3::Region;
use s3::creds::Credentials;
use s3::error::S3Error;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt as _, ReadBuf};

use super::sftp::{MAX_READ, create_new, finish_transfer, plan_upload, send_error, transfer_label};
use crate::explorer::{FileEntry, FileEvent, RemoteClient, RemoteCommand, join_remote};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const DEFAULT_REGION: &str = "us-east-1";

#[derive(Clone)]
pub struct S3Target {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub access_key: String,
    pub secret_key: SecretString,
    pub path_style: bool,
}

impl S3Target {
    pub fn label(&self) -> String {
        match self.fixed_bucket() {
            Some(bucket) => format!("s3://{bucket} · {}", self.place()),
            None => format!("S3 · {}", self.place()),
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "{} · {}",
            self.fixed_bucket().unwrap_or("All buckets"),
            self.place()
        )
    }

    fn place(&self) -> &str {
        if self.endpoint.trim().is_empty() {
            self.region_name()
        } else {
            endpoint_host(&self.endpoint)
        }
    }

    fn region_name(&self) -> &str {
        match self.region.trim() {
            "" => DEFAULT_REGION,
            region => region,
        }
    }

    fn region(&self) -> Region {
        let region = self.region_name().to_string();
        let endpoint = match self.endpoint.trim() {
            "" => format!("https://s3.{region}.amazonaws.com"),
            endpoint => normalize_endpoint(endpoint),
        };
        Region::Custom { region, endpoint }
    }

    fn credentials(&self) -> anyhow::Result<Credentials> {
        let access_key = self.access_key.trim();
        let secret_key = self.secret_key.expose_secret();
        if access_key.is_empty() || secret_key.is_empty() {
            anyhow::bail!("Enter an access key ID and a secret access key");
        }
        Ok(Credentials::new(
            Some(access_key),
            Some(secret_key),
            None,
            None,
            None,
        )?)
    }

    fn fixed_bucket(&self) -> Option<&str> {
        Some(self.bucket.trim()).filter(|bucket| !bucket.is_empty())
    }
}

fn normalize_endpoint(endpoint: &str) -> String {
    let endpoint = endpoint.trim().trim_end_matches('/');
    if endpoint.contains("://") {
        endpoint.to_string()
    } else {
        format!("https://{endpoint}")
    }
}

pub fn endpoint_host(endpoint: &str) -> &str {
    let endpoint = endpoint.trim();
    let without_scheme = endpoint
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest);
    without_scheme.trim_end_matches('/')
}

#[derive(Debug, PartialEq, Eq)]
struct Location {
    bucket: String,
    key: String,
}

impl Location {
    fn prefix(&self) -> String {
        if self.key.is_empty() {
            String::new()
        } else {
            format!("{}/", self.key)
        }
    }

    fn child(&self, name: &str) -> String {
        if self.key.is_empty() {
            name.to_string()
        } else {
            format!("{}/{name}", self.key)
        }
    }
}

fn locate(fixed_bucket: Option<&str>, path: &str) -> Option<Location> {
    let trimmed = path.trim_matches('/');
    match fixed_bucket {
        Some(bucket) => Some(Location {
            bucket: bucket.to_string(),
            key: trimmed.to_string(),
        }),
        None if trimmed.is_empty() => None,
        None => {
            let (bucket, key) = trimmed.split_once('/').unwrap_or((trimmed, ""));
            Some(Location {
                bucket: bucket.to_string(),
                key: key.trim_matches('/').to_string(),
            })
        }
    }
}

fn normalize_dir(path: &str) -> String {
    format!("/{}", path.trim_matches('/'))
}

fn encode_copy_source(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for byte in key.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn xml_tag<'a>(body: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].trim()).filter(|text| !text.is_empty())
}

fn describe(err: S3Error) -> anyhow::Error {
    match err {
        S3Error::HttpFailWithBody(status, body) => {
            let detail = xml_tag(&body, "Message").or_else(|| xml_tag(&body, "Code"));
            match (status, detail) {
                (_, Some(detail)) => anyhow::anyhow!("{detail} (HTTP {status})"),
                (403, None) => anyhow::anyhow!("access denied (HTTP 403)"),
                (404, None) => anyhow::anyhow!("not found (HTTP 404)"),
                (status, None) => anyhow::anyhow!("the server answered HTTP {status}"),
            }
        }
        other => anyhow::anyhow!(other),
    }
}

fn is_not_found(err: &S3Error) -> bool {
    matches!(err, S3Error::HttpFailWithBody(404, _))
}

fn parse_timestamp(value: &str) -> Option<u64> {
    let time: jiff::Timestamp = value.parse().ok()?;
    u64::try_from(time.as_second()).ok()
}

fn entry(name: &str, path: String, is_dir: bool, size: u64, modified: Option<u64>) -> FileEntry {
    FileEntry {
        name: name.to_string(),
        path,
        is_dir,
        is_symlink: false,
        size,
        modified,
        accessed: None,
        permissions: None,
        owner: None,
        group: None,
    }
}

struct Reporter<'a> {
    out_tx: &'a async_channel::Sender<FileEvent>,
    done: u64,
    last: Instant,
}

impl<'a> Reporter<'a> {
    fn new(out_tx: &'a async_channel::Sender<FileEvent>) -> Self {
        Self {
            out_tx,
            done: 0,
            last: Instant::now(),
        }
    }

    fn add(&mut self, bytes: usize) {
        self.done += bytes as u64;
        if self.last.elapsed() >= PROGRESS_INTERVAL {
            self.last = Instant::now();
            let _ = self.out_tx.try_send(FileEvent::TransferProgress {
                transferred: self.done,
            });
        }
    }
}

struct Counted<'r, 'a, T> {
    inner: T,
    reporter: &'r mut Reporter<'a>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Counted<'_, '_, T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let this = &mut *self;
        let poll = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = poll {
            this.reporter.add(buf.filled().len() - before);
        }
        poll
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Counted<'_, '_, T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = &mut *self;
        let poll = Pin::new(&mut this.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(written)) = poll {
            this.reporter.add(written);
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct Store {
    target: S3Target,
    region: Region,
    credentials: Credentials,
    buckets: HashMap<String, Box<Bucket>>,
}

impl Store {
    fn new(target: S3Target) -> anyhow::Result<Self> {
        Ok(Self {
            region: target.region(),
            credentials: target.credentials()?,
            target,
            buckets: HashMap::new(),
        })
    }

    fn locate(&self, path: &str) -> anyhow::Result<Location> {
        locate(self.target.fixed_bucket(), path)
            .ok_or_else(|| anyhow::anyhow!("open a bucket first"))
    }

    fn bucket(&mut self, name: &str) -> anyhow::Result<&Bucket> {
        if !self.buckets.contains_key(name) {
            let mut bucket = Bucket::new(name, self.region.clone(), self.credentials.clone())?;
            if self.target.path_style {
                bucket = bucket.with_path_style();
            }
            self.buckets.insert(name.to_string(), bucket);
        }
        Ok(&self.buckets[name])
    }

    fn transfer_bucket(&mut self, name: &str) -> anyhow::Result<Box<Bucket>> {
        let mut bucket = Box::new(self.bucket(name)?.clone());
        bucket.set_request_timeout(None);
        Ok(bucket)
    }

    async fn list_buckets(&self) -> anyhow::Result<Vec<FileEntry>> {
        let response = Bucket::list_buckets(self.region.clone(), self.credentials.clone())
            .await
            .map_err(describe)?;
        Ok(response
            .buckets
            .bucket
            .iter()
            .map(|info| {
                entry(
                    &info.name,
                    format!("/{}", info.name),
                    true,
                    0,
                    parse_timestamp(&info.creation_date),
                )
            })
            .collect())
    }

    async fn read_dir(&mut self, path: &str) -> anyhow::Result<(String, Vec<FileEntry>)> {
        let dir = normalize_dir(path);
        let Some(location) = locate(self.target.fixed_bucket(), &dir) else {
            let mut entries = self.list_buckets().await?;
            crate::explorer::sort_entries(&mut entries);
            return Ok((dir, entries));
        };
        let prefix = location.prefix();
        let bucket = self.bucket(&location.bucket)?;
        let mut entries = Vec::new();
        let mut token = None;
        loop {
            let (page, _) = bucket
                .list_page(prefix.clone(), Some("/".to_string()), token, None, None)
                .await
                .map_err(describe)?;
            for common in page.common_prefixes.unwrap_or_default() {
                let Some(name) = common.prefix.strip_prefix(&prefix) else {
                    continue;
                };
                let name = name.trim_end_matches('/');
                if !name.is_empty() {
                    entries.push(entry(name, join_remote(&dir, name), true, 0, None));
                }
            }
            for object in page.contents {
                let Some(name) = object.key.strip_prefix(&prefix) else {
                    continue;
                };
                if name.is_empty() || name.contains('/') {
                    continue;
                }
                entries.push(entry(
                    name,
                    join_remote(&dir, name),
                    false,
                    object.size,
                    parse_timestamp(&object.last_modified),
                ));
            }
            token = page.next_continuation_token.filter(|_| page.is_truncated);
            if token.is_none() {
                break;
            }
        }
        if location.key.is_empty() || !entries.is_empty() || self.dir_exists(&location).await? {
            crate::explorer::sort_entries(&mut entries);
            Ok((dir, entries))
        } else {
            anyhow::bail!("no such folder")
        }
    }

    async fn object_size(&mut self, location: &Location) -> anyhow::Result<Option<u64>> {
        if location.key.is_empty() {
            return Ok(None);
        }
        let bucket = self.bucket(&location.bucket)?;
        match bucket.head_object(&location.key).await {
            Ok((head, _)) => Ok(Some(
                head.content_length
                    .and_then(|len| u64::try_from(len).ok())
                    .unwrap_or(0),
            )),
            Err(err) if is_not_found(&err) => Ok(None),
            Err(err) => Err(describe(err)),
        }
    }

    async fn dir_exists(&mut self, location: &Location) -> anyhow::Result<bool> {
        let prefix = location.prefix();
        let bucket = self.bucket(&location.bucket)?;
        let (page, _) = bucket
            .list_page(prefix, None, None, None, Some(1))
            .await
            .map_err(describe)?;
        Ok(!page.contents.is_empty())
    }

    async fn exists(&mut self, location: &Location) -> anyhow::Result<bool> {
        Ok(self.object_size(location).await?.is_some() || self.dir_exists(location).await?)
    }

    async fn keys_under(&mut self, location: &Location) -> anyhow::Result<Vec<(String, u64)>> {
        let prefix = location.prefix();
        let bucket = self.bucket(&location.bucket)?;
        let pages = bucket.list(prefix, None).await.map_err(describe)?;
        Ok(pages
            .into_iter()
            .flat_map(|page| page.contents)
            .map(|object| (object.key, object.size))
            .collect())
    }

    async fn put_empty(&mut self, location: &Location, key: &str) -> anyhow::Result<()> {
        let bucket = self.bucket(&location.bucket)?;
        bucket.put_object(key, &[]).await.map_err(describe)?;
        Ok(())
    }

    async fn delete(&mut self, bucket: &str, key: &str) -> anyhow::Result<()> {
        let bucket = self.bucket(bucket)?;
        bucket.delete_object(key).await.map_err(describe)?;
        Ok(())
    }

    async fn copy(&mut self, bucket: &str, from: &str, to: &str) -> anyhow::Result<()> {
        let bucket = self.bucket(bucket)?;
        bucket
            .copy_object_internal(encode_copy_source(from), to)
            .await
            .map_err(describe)?;
        Ok(())
    }

    async fn remove_dir(&mut self, location: &Location) -> anyhow::Result<()> {
        if location.key.is_empty() {
            anyhow::bail!("deleting a whole bucket isn't supported here");
        }
        let keys = self.keys_under(location).await?;
        for (key, _) in &keys {
            self.delete(&location.bucket, key).await?;
        }
        Ok(())
    }

    async fn rename(&mut self, from: &str, to: &str) -> anyhow::Result<()> {
        let from = self.locate(from)?;
        let to = self.locate(to)?;
        if from.key.is_empty() || to.key.is_empty() {
            anyhow::bail!("buckets can't be renamed");
        }
        if from.bucket != to.bucket {
            anyhow::bail!("moving between buckets isn't supported");
        }
        if from == to {
            return Ok(());
        }
        if self.exists(&to).await? {
            let name = to.key.rsplit('/').next().unwrap_or(&to.key);
            anyhow::bail!(
                "\"{}\" already exists there",
                crate::explorer::display_name(name)
            );
        }
        if self.object_size(&from).await?.is_some() {
            self.copy(&from.bucket, &from.key, &to.key).await?;
            return self.delete(&from.bucket, &from.key).await;
        }
        let old_prefix = from.prefix();
        let new_prefix = to.prefix();
        let keys = self.keys_under(&from).await?;
        if keys.is_empty() {
            anyhow::bail!("nothing to move");
        }
        for (key, _) in &keys {
            let rest = &key[old_prefix.len()..];
            self.copy(&from.bucket, key, &format!("{new_prefix}{rest}"))
                .await?;
        }
        for (key, _) in &keys {
            self.delete(&from.bucket, key).await?;
        }
        Ok(())
    }

    async fn upload_file(
        &mut self,
        local: &Path,
        location: &Location,
        reporter: &mut Reporter<'_>,
    ) -> anyhow::Result<()> {
        let file = tokio::fs::File::open(local).await?;
        let bucket = self.transfer_bucket(&location.bucket)?;
        let mut reader = Counted {
            inner: file,
            reporter,
        };
        bucket
            .put_object_stream(&mut reader, &location.key)
            .await
            .map_err(describe)?;
        Ok(())
    }

    async fn download_file(
        &mut self,
        location: &Location,
        local: &Path,
        reporter: &mut Reporter<'_>,
    ) -> anyhow::Result<()> {
        let file = create_new(local).await.map_err(|err| {
            if err.kind() == io::ErrorKind::AlreadyExists {
                anyhow::anyhow!(
                    "{} already exists, so nothing was written over it",
                    local.display()
                )
            } else {
                anyhow::anyhow!("couldn't create {}: {err}", local.display())
            }
        })?;
        let bucket = self.transfer_bucket(&location.bucket)?;
        let mut writer = Counted {
            inner: file,
            reporter,
        };
        let result = async {
            bucket
                .get_object_to_writer(&location.key, &mut writer)
                .await
                .map_err(describe)?;
            writer.flush().await?;
            anyhow::Ok(())
        }
        .await;
        if result.is_err() {
            drop(writer);
            let _ = tokio::fs::remove_file(local).await;
        }
        result
    }
}

pub fn spawn(target: S3Target) -> RemoteClient {
    let (out_tx, out_rx) = async_channel::unbounded::<FileEvent>();
    let (cmd_tx, cmd_rx) = async_channel::unbounded::<RemoteCommand>();

    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = out_tx.send_blocking(FileEvent::Closed(Some(e.to_string())));
                return;
            }
        };
        let result = runtime.block_on(run(target, out_tx.clone(), cmd_rx));
        let _ = out_tx.send_blocking(FileEvent::Closed(result.err().map(|e| e.to_string())));
    });

    RemoteClient {
        events: out_rx,
        commands: cmd_tx,
    }
}

pub fn check(target: S3Target) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let mut store = Store::new(target).map_err(|e| e.to_string())?;
        match store.target.fixed_bucket().map(str::to_string) {
            Some(bucket) => {
                store
                    .bucket(&bucket)
                    .map_err(|e| e.to_string())?
                    .list_page(String::new(), Some("/".to_string()), None, None, Some(1))
                    .await
                    .map_err(|e| describe(e).to_string())?;
                Ok(format!("Opened bucket {bucket}"))
            }
            None => {
                let buckets = store.list_buckets().await.map_err(|e| e.to_string())?;
                Ok(match buckets.len() {
                    1 => "Signed in, 1 bucket visible".to_string(),
                    n => format!("Signed in, {n} buckets visible"),
                })
            }
        }
    })
}

async fn run(
    target: S3Target,
    out_tx: async_channel::Sender<FileEvent>,
    cmd_rx: async_channel::Receiver<RemoteCommand>,
) -> anyhow::Result<()> {
    let mut store = Store::new(target)?;
    let (dir, entries) = store.read_dir("/").await?;
    let mut current_dir = dir.clone();
    let _ = out_tx.send(FileEvent::Listing { path: dir, entries }).await;

    while let Ok(cmd) = cmd_rx.recv().await {
        execute(&mut store, cmd, &mut current_dir, &out_tx).await;
    }
    Ok(())
}

async fn list_and_send(
    store: &mut Store,
    current_dir: &mut String,
    path: String,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    match store.read_dir(&path).await {
        Ok((dir, entries)) => {
            *current_dir = dir.clone();
            let _ = out_tx.send(FileEvent::Listing { path: dir, entries }).await;
        }
        Err(err) => send_error(out_tx, format!("Couldn't list {path}: {err}")).await,
    }
}

async fn refresh(
    store: &mut Store,
    current_dir: &mut String,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    let dir = current_dir.clone();
    list_and_send(store, current_dir, dir, out_tx).await;
}

async fn execute(
    store: &mut Store,
    cmd: RemoteCommand,
    current_dir: &mut String,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    match cmd {
        RemoteCommand::List { path } => {
            list_and_send(store, current_dir, path, out_tx).await;
        }
        RemoteCommand::CreateDir { name } => {
            let result = async {
                let location = store.locate(current_dir)?;
                let key = format!("{}/", location.child(&name));
                store.put_empty(&location, &key).await
            }
            .await;
            if let Err(err) = result {
                send_error(out_tx, format!("Couldn't create folder: {err}")).await;
            }
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::CreateFile { name } => {
            let result = async {
                let dir = store.locate(current_dir)?;
                let location = Location {
                    key: dir.child(&name),
                    bucket: dir.bucket.clone(),
                };
                if store.exists(&location).await? {
                    anyhow::bail!(
                        "\"{}\" already exists",
                        crate::explorer::display_name(&name)
                    );
                }
                store.put_empty(&location, &location.key).await
            }
            .await;
            if let Err(err) = result {
                send_error(out_tx, format!("Couldn't create file: {err}")).await;
            }
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::Rename { from, to } => {
            if let Err(err) = store.rename(&from, &to).await {
                send_error(out_tx, format!("Couldn't rename: {err}")).await;
            }
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::Move { from, to } => match store.rename(&from, &to).await {
            Ok(()) => refresh(store, current_dir, out_tx).await,
            Err(err) => send_error(out_tx, format!("Couldn't move: {err}")).await,
        },
        RemoteCommand::RemoveFile { path } => {
            let result = async {
                let location = store.locate(&path)?;
                store.delete(&location.bucket, &location.key).await
            }
            .await;
            if let Err(err) = result {
                send_error(out_tx, format!("Couldn't delete file: {err}")).await;
            }
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::RemoveDir { path } => {
            let result = async {
                let location = store.locate(&path)?;
                store.remove_dir(&location).await
            }
            .await;
            if let Err(err) = result {
                send_error(out_tx, format!("Couldn't delete folder: {err}")).await;
            }
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::Upload { local, remote } => {
            do_upload(store, &local, &remote, out_tx).await;
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::Download {
            remote,
            local,
            open_when_done,
        } => {
            if do_download(store, &remote, &local, out_tx).await
                && open_when_done
                && let Err(err) = open::that_detached(&local)
            {
                send_error(out_tx, format!("Couldn't open {}: {err}", local.display())).await;
            }
        }
        RemoteCommand::Read { remote } => {
            let result = do_read(store, &remote, out_tx).await;
            let _ = out_tx.send(FileEvent::FileLoaded { remote, result }).await;
        }
        RemoteCommand::Write { remote, bytes, ack } => {
            do_write(store, &remote, bytes, &ack, out_tx).await;
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::UploadDir { local, remote } => {
            do_upload_dir(store, &local, &remote, out_tx).await;
            refresh(store, current_dir, out_tx).await;
        }
        RemoteCommand::DownloadDir { remote, local } => {
            do_download_dir(store, &remote, &local, out_tx).await;
        }
    }
}

async fn do_upload(
    store: &mut Store,
    local: &Path,
    remote: &str,
    out_tx: &async_channel::Sender<FileEvent>,
) -> bool {
    let total = match tokio::fs::metadata(local).await {
        Ok(metadata) => metadata.len(),
        Err(err) => {
            send_error(out_tx, format!("Couldn't read {}: {err}", local.display())).await;
            return false;
        }
    };
    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(local, remote),
            total: Some(total),
        })
        .await;
    let result = async {
        let location = store.locate(remote)?;
        store
            .upload_file(local, &location, &mut Reporter::new(out_tx))
            .await
    }
    .await;
    finish_transfer(out_tx, result, false).await
}

async fn do_download(
    store: &mut Store,
    remote: &str,
    local: &Path,
    out_tx: &async_channel::Sender<FileEvent>,
) -> bool {
    let location = match store.locate(remote) {
        Ok(location) => location,
        Err(err) => {
            send_error(out_tx, format!("Couldn't download {remote}: {err}")).await;
            return false;
        }
    };
    let total = store.object_size(&location).await.ok().flatten();
    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(local, remote),
            total,
        })
        .await;
    let result = store
        .download_file(&location, local, &mut Reporter::new(out_tx))
        .await;
    finish_transfer(out_tx, result, true).await
}

async fn do_read(
    store: &mut Store,
    remote: &str,
    out_tx: &async_channel::Sender<FileEvent>,
) -> Result<Vec<u8>, String> {
    let result = async {
        let location = store.locate(remote)?;
        let total = store
            .object_size(&location)
            .await?
            .ok_or_else(|| anyhow::anyhow!("not found"))?;
        if total > MAX_READ {
            anyhow::bail!(
                "it is {}, too large to open here",
                crate::explorer::format_size(total)
            );
        }
        let _ = out_tx
            .send(FileEvent::TransferStarted {
                label: transfer_label(Path::new(remote), remote),
                total: Some(total),
            })
            .await;
        let bucket = store.transfer_bucket(&location.bucket)?;
        let response = bucket.get_object(&location.key).await.map_err(describe);
        let _ = out_tx
            .send(FileEvent::TransferFinished {
                error: None,
                local_changed: false,
            })
            .await;
        Ok(response?.bytes().to_vec())
    }
    .await;
    result.map_err(|err| format!("Couldn't read {remote}: {err}"))
}

async fn do_write(
    store: &mut Store,
    remote: &str,
    bytes: Vec<u8>,
    ack: &async_channel::Sender<Option<String>>,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(Path::new(remote), remote),
            total: Some(bytes.len() as u64),
        })
        .await;
    let result = async {
        let location = store.locate(remote)?;
        let bucket = store.transfer_bucket(&location.bucket)?;
        bucket
            .put_object(&location.key, &bytes)
            .await
            .map_err(describe)?;
        anyhow::Ok(())
    }
    .await;
    let error = result.err().map(|err| err.to_string());
    let _ = out_tx
        .send(FileEvent::TransferFinished {
            error: error.clone(),
            local_changed: false,
        })
        .await;
    let _ = ack.send(error).await;
}

async fn do_upload_dir(
    store: &mut Store,
    local: &Path,
    remote: &str,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    let (dirs, files) = match plan_upload(local, remote).await {
        Ok(plan) => plan,
        Err(err) => {
            send_error(out_tx, format!("Couldn't read {}: {err}", local.display())).await;
            return;
        }
    };
    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(local, remote),
            total: Some(files.iter().map(|file| file.size).sum()),
        })
        .await;

    let result = async {
        let mut reporter = Reporter::new(out_tx);
        for file in &files {
            let location = store.locate(&file.destination)?;
            store
                .upload_file(&file.source, &location, &mut reporter)
                .await?;
        }
        for dir in empty_dirs(&dirs, files.iter().map(|file| file.destination.as_str())) {
            let location = store.locate(dir)?;
            store.put_empty(&location, &location.prefix()).await?;
        }
        anyhow::Ok(())
    }
    .await;
    finish_transfer(out_tx, result, false).await;
}

fn empty_dirs<'a>(
    dirs: &'a [String],
    files: impl Iterator<Item = &'a str> + Clone,
) -> impl Iterator<Item = &'a String> {
    dirs.iter().filter(move |dir| {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        !files.clone().any(|file| file.starts_with(&prefix))
            && !dirs.iter().any(|other| other.starts_with(&prefix))
    })
}

fn local_destination(root: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for segment in relative.split('/').filter(|s| !s.is_empty()) {
        if segment == "." || segment == ".." {
            return None;
        }
        path.push(crate::explorer::safe_local_name(segment));
    }
    Some(path)
}

async fn do_download_dir(
    store: &mut Store,
    remote: &str,
    local: &Path,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    let plan = async {
        let location = store.locate(remote)?;
        let prefix = location.prefix();
        let keys = store.keys_under(&location).await?;
        let mut dirs = vec![local.to_path_buf()];
        let mut files = Vec::new();
        for (key, size) in keys {
            let relative = &key[prefix.len()..];
            let Some(destination) = local_destination(local, relative) else {
                continue;
            };
            if relative.ends_with('/') {
                dirs.push(destination);
            } else {
                if let Some(parent) = destination.parent() {
                    dirs.push(parent.to_path_buf());
                }
                files.push((key, destination, size));
            }
        }
        anyhow::Ok((location.bucket, dirs, files))
    }
    .await;
    let (bucket, dirs, files) = match plan {
        Ok(plan) => plan,
        Err(err) => {
            send_error(out_tx, format!("Couldn't read {remote}: {err}")).await;
            return;
        }
    };

    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(local, remote),
            total: Some(files.iter().map(|(_, _, size)| size).sum()),
        })
        .await;

    let result = async {
        tokio::task::spawn_blocking(move || dirs.iter().try_for_each(std::fs::create_dir_all))
            .await??;
        let mut reporter = Reporter::new(out_tx);
        for (key, destination, _) in &files {
            let location = Location {
                bucket: bucket.clone(),
                key: key.clone(),
            };
            store
                .download_file(&location, destination, &mut reporter)
                .await?;
        }
        anyhow::Ok(())
    }
    .await;
    finish_transfer(out_tx, result, true).await;
}

#[cfg(test)]
#[path = "../../../tests/explorer/backends/s3.rs"]
mod tests;
