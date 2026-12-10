use std::path::Path;
use std::time::Instant;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::explorer::backends::sftp::{
    CHUNK_SIZE, MAX_READ, PlannedFile, Progress, TRANSFER_BUFFER, create_new, finish_transfer,
    plan_upload, send_error, transfer_label,
};
use crate::explorer::{FileEvent, RemoteCommand, join_remote};

use super::connection::{Connection, open, read_data, reconnect, write_data};
use super::{FtpTarget, HEALTH_INTERVAL, IDLE_PROBE_AFTER, KEEPALIVE_AFTER};

pub(super) async fn run(
    target: FtpTarget,
    out_tx: async_channel::Sender<FileEvent>,
    cmd_rx: async_channel::Receiver<RemoteCommand>,
) -> anyhow::Result<()> {
    let mut connection = open(&target).await?;
    let mut current_dir = connection.pwd().await.unwrap_or_else(|_| "/".to_string());
    refresh(&mut connection, &mut current_dir, &out_tx).await;

    let mut health = tokio::time::interval(HEALTH_INTERVAL);
    health.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_used = Instant::now();

    loop {
        let cmd = tokio::select! {
            cmd = cmd_rx.recv() => match cmd {
                Ok(cmd) => cmd,
                Err(_) => break,
            },
            _ = health.tick() => {
                if connection.control.is_closed().await {
                    connection = reconnect(&target, &mut current_dir, &out_tx, &cmd_rx).await?;
                    last_used = Instant::now();
                } else if last_used.elapsed() >= KEEPALIVE_AFTER {
                    let _ = connection.answers().await;
                    last_used = Instant::now();
                }
                continue;
            }
        };

        if connection.control.is_closed().await
            || (last_used.elapsed() >= IDLE_PROBE_AFTER && !connection.answers().await)
        {
            connection = reconnect(&target, &mut current_dir, &out_tx, &cmd_rx).await?;
        }

        execute(&mut connection, cmd, &mut current_dir, &out_tx).await;
        last_used = Instant::now();
    }

    connection.close().await;
    Ok(())
}

pub(super) async fn list_and_send(
    connection: &mut Connection,
    current_dir: &mut String,
    path: String,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    match connection.read_dir(&path).await {
        Ok((dir, entries)) => {
            *current_dir = dir.clone();
            let _ = out_tx.send(FileEvent::Listing { path: dir, entries }).await;
        }
        Err(err) => send_error(out_tx, format!("Couldn't list {path}: {err}")).await,
    }
}

pub(super) async fn refresh(
    connection: &mut Connection,
    current_dir: &mut String,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    let dir = current_dir.clone();
    list_and_send(connection, current_dir, dir, out_tx).await;
}

pub(super) async fn execute(
    connection: &mut Connection,
    cmd: RemoteCommand,
    current_dir: &mut String,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    match cmd {
        RemoteCommand::List { path } => {
            list_and_send(connection, current_dir, path, out_tx).await;
        }
        RemoteCommand::CreateDir { name } => {
            let path = join_remote(current_dir, &name);
            if let Err(err) = connection.simple(format!("MKD {path}")).await {
                send_error(out_tx, format!("Couldn't create folder: {err}")).await;
            }
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::CreateFile { name } => {
            let path = join_remote(current_dir, &name);
            let result = async {
                if connection.exists(&path).await? {
                    anyhow::bail!(
                        "\"{}\" already exists",
                        crate::explorer::display_name(&name)
                    );
                }
                let data = connection.start_transfer(&format!("STOR {path}")).await?;
                connection.finish(data).await
            }
            .await;
            if let Err(err) = result {
                send_error(out_tx, format!("Couldn't create file: {err}")).await;
            }
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::Rename { from, to } => {
            if let Err(err) = connection.rename(&from, &to).await {
                send_error(out_tx, format!("Couldn't rename: {err}")).await;
            }
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::Move { from, to } => {
            match connection.exists(&to).await {
                Ok(true) => {
                    let name = to.rsplit('/').next().unwrap_or(&to);
                    send_error(
                        out_tx,
                        format!(
                            "Couldn't move: \"{}\" already exists there",
                            crate::explorer::display_name(name)
                        ),
                    )
                    .await;
                    return;
                }
                Ok(false) => {}
                Err(err) => {
                    send_error(out_tx, format!("Couldn't move: {err}")).await;
                    return;
                }
            }
            match connection.rename(&from, &to).await {
                Ok(()) => refresh(connection, current_dir, out_tx).await,
                Err(err) => send_error(out_tx, format!("Couldn't move: {err}")).await,
            }
        }
        RemoteCommand::RemoveFile { path } => {
            if let Err(err) = connection.simple(format!("DELE {path}")).await {
                send_error(out_tx, format!("Couldn't delete file: {err}")).await;
            }
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::RemoveDir { path } => {
            if let Err(err) = connection.simple(format!("RMD {path}")).await {
                send_error(out_tx, format!("Couldn't delete folder: {err}")).await;
            }
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::Upload { local, remote } => {
            do_upload(connection, &local, &remote, out_tx).await;
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::Download {
            remote,
            local,
            open_when_done,
        } => {
            if do_download(connection, &remote, &local, out_tx).await
                && open_when_done
                && let Err(err) = open::that_detached(&local)
            {
                send_error(out_tx, format!("Couldn't open {}: {err}", local.display())).await;
            }
        }
        RemoteCommand::Read { remote } => {
            let result = do_read(connection, &remote, out_tx).await;
            let _ = out_tx.send(FileEvent::FileLoaded { remote, result }).await;
        }
        RemoteCommand::Write { remote, bytes, ack } => {
            do_write(connection, &remote, &bytes, &ack, out_tx).await;
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::UploadDir { local, remote } => {
            do_upload_dir(connection, &local, &remote, out_tx).await;
            refresh(connection, current_dir, out_tx).await;
        }
        RemoteCommand::DownloadDir { remote, local } => {
            do_download_dir(connection, &remote, &local, out_tx).await;
        }
    }
}

pub(super) async fn copy_up(
    connection: &mut Connection,
    local: &Path,
    remote: &str,
    out_tx: &async_channel::Sender<FileEvent>,
    progress: &Progress,
) -> anyhow::Result<()> {
    let mut local_file = tokio::fs::File::open(local).await?;
    let mut data = connection.start_transfer(&format!("STOR {remote}")).await?;
    let mut buf = vec![0u8; TRANSFER_BUFFER];
    let copied = async {
        loop {
            let n = local_file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            write_data(&mut data.stream, &buf[..n]).await?;
            progress.advance(n as u64, out_tx).await;
        }
        anyhow::Ok(())
    }
    .await;
    if let Err(err) = copied {
        connection.abandon(data).await;
        return Err(err);
    }
    connection.finish(data).await
}

pub(super) async fn copy_down(
    connection: &mut Connection,
    remote: &str,
    local: &Path,
    out_tx: &async_channel::Sender<FileEvent>,
    progress: &Progress,
) -> anyhow::Result<()> {
    let mut local_file = create_new(local).await.map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            anyhow::anyhow!(
                "{} already exists, so nothing was written over it",
                local.display()
            )
        } else {
            anyhow::anyhow!("couldn't create {}: {err}", local.display())
        }
    })?;
    let mut data = match connection.start_transfer(&format!("RETR {remote}")).await {
        Ok(data) => data,
        Err(err) => {
            drop(local_file);
            let _ = tokio::fs::remove_file(local).await;
            return Err(err);
        }
    };
    let mut buf = vec![0u8; TRANSFER_BUFFER];
    let copied = async {
        loop {
            let n = read_data(&mut data.stream, &mut buf).await?;
            if n == 0 {
                break;
            }
            local_file.write_all(&buf[..n]).await?;
            progress.advance(n as u64, out_tx).await;
        }
        local_file.flush().await?;
        anyhow::Ok(())
    }
    .await;
    if let Err(err) = copied {
        connection.abandon(data).await;
        return Err(err);
    }
    connection.finish(data).await
}

pub(super) async fn do_upload(
    connection: &mut Connection,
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
    let result = copy_up(connection, local, remote, out_tx, &Progress::new()).await;
    finish_transfer(out_tx, result, false).await
}

pub(super) async fn do_download(
    connection: &mut Connection,
    remote: &str,
    local: &Path,
    out_tx: &async_channel::Sender<FileEvent>,
) -> bool {
    let total = connection.size(remote).await;
    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(local, remote),
            total,
        })
        .await;
    let result = copy_down(connection, remote, local, out_tx, &Progress::new()).await;
    finish_transfer(out_tx, result, true).await
}

pub(super) async fn do_read(
    connection: &mut Connection,
    remote: &str,
    out_tx: &async_channel::Sender<FileEvent>,
) -> Result<Vec<u8>, String> {
    let total = connection.size(remote).await;
    if let Some(total) = total
        && total > MAX_READ
    {
        return Err(format!(
            "{remote} is {}, too large to open here",
            crate::explorer::format_size(total)
        ));
    }

    let _ = out_tx
        .send(FileEvent::TransferStarted {
            label: transfer_label(Path::new(remote), remote),
            total,
        })
        .await;

    let result = async {
        let mut data = connection.start_transfer(&format!("RETR {remote}")).await?;
        let mut buf = Vec::with_capacity(total.unwrap_or(0) as usize);
        let mut chunk = vec![0u8; CHUNK_SIZE];
        let progress = Progress::new();
        let read = async {
            loop {
                let n = read_data(&mut data.stream, &mut chunk).await?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() as u64 > MAX_READ {
                    anyhow::bail!("the file is too large to open here");
                }
                progress.advance(n as u64, out_tx).await;
            }
            anyhow::Ok(())
        }
        .await;
        if let Err(err) = read {
            connection.abandon(data).await;
            return Err(err);
        }
        connection.finish(data).await?;
        anyhow::Ok(buf)
    }
    .await;

    let _ = out_tx
        .send(FileEvent::TransferFinished {
            error: None,
            local_changed: false,
        })
        .await;
    result.map_err(|err| format!("Couldn't read {remote}: {err}"))
}

pub(super) async fn do_write(
    connection: &mut Connection,
    remote: &str,
    bytes: &[u8],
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
        let mut data = connection.start_transfer(&format!("STOR {remote}")).await?;
        let progress = Progress::new();
        let written = async {
            for chunk in bytes.chunks(TRANSFER_BUFFER) {
                write_data(&mut data.stream, chunk).await?;
                progress.advance(chunk.len() as u64, out_tx).await;
            }
            anyhow::Ok(())
        }
        .await;
        if let Err(err) = written {
            connection.abandon(data).await;
            return Err(err);
        }
        connection.finish(data).await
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

pub(super) async fn plan_download(
    connection: &mut Connection,
    remote_root: &str,
    local_root: &Path,
) -> anyhow::Result<(
    Vec<std::path::PathBuf>,
    Vec<PlannedFile<String, std::path::PathBuf>>,
)> {
    let mut dirs = vec![local_root.to_path_buf()];
    let mut files = Vec::new();
    let mut pending = vec![(remote_root.to_string(), local_root.to_path_buf())];

    while let Some((remote_dir, local_dir)) = pending.pop() {
        let (_, entries) = connection.read_dir_unsorted(&remote_dir).await?;
        for entry in entries {
            let local_path = local_dir.join(crate::explorer::safe_local_name(&entry.name));
            if entry.is_dir {
                dirs.push(local_path.clone());
                pending.push((entry.path, local_path));
            } else if !entry.is_symlink {
                files.push(PlannedFile {
                    source: entry.path,
                    destination: local_path,
                    size: entry.size,
                });
            }
        }
    }

    Ok((dirs, files))
}

pub(super) async fn do_upload_dir(
    connection: &mut Connection,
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
        for dir in &dirs {
            let _ = connection.simple(format!("MKD {dir}")).await;
            if connection.control.broken {
                anyhow::bail!("The connection was lost");
            }
        }
        let progress = Progress::new();
        for file in &files {
            copy_up(
                connection,
                &file.source,
                &file.destination,
                out_tx,
                &progress,
            )
            .await?;
        }
        anyhow::Ok(())
    }
    .await;

    finish_transfer(out_tx, result, false).await;
}

pub(super) async fn do_download_dir(
    connection: &mut Connection,
    remote: &str,
    local: &Path,
    out_tx: &async_channel::Sender<FileEvent>,
) {
    let (dirs, files) = match plan_download(connection, remote, local).await {
        Ok(plan) => plan,
        Err(err) => {
            send_error(out_tx, format!("Couldn't read {remote}: {err}")).await;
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
        tokio::task::spawn_blocking(move || dirs.iter().try_for_each(std::fs::create_dir_all))
            .await??;
        let progress = Progress::new();
        for file in &files {
            copy_down(
                connection,
                &file.source,
                &file.destination,
                out_tx,
                &progress,
            )
            .await?;
        }
        anyhow::Ok(())
    }
    .await;

    finish_transfer(out_tx, result, true).await;
}
