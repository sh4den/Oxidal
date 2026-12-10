<p align="center">
  <a href="https://github.com/sh4den/Oxidal/releases/latest" target="_blank">
    <img src="https://img.shields.io/badge/Download%20Latest-Oxidal-e43717?style=for-the-badge&logo=github" alt="Download Oxidal" style="margin-bottom: 20px;"/>
  </a>
</p>

<p align="center">
  <img src="https://github.com/user-attachments/assets/3efd572a-183d-4fbb-b855-e32749f27640" alt="Logo" width="300">
</p>

<div align="center">
  <h1>Oxidal</h1>
  <p><b>Oxidal</b>: every session in one window. SSH, SFTP, FTP, telnet, serial and local shells in a single native app.</p>
  <p>
    <img src="https://img.shields.io/badge/Built%20with-Rust-e43717?style=flat-square&logo=rust&logoColor=white" alt="Built with Rust"/>
    <img src="https://img.shields.io/badge/Windows%20%7C%20macOS%20%7C%20Linux-informational?style=flat-square" alt="Platforms"/>
    <img src="https://img.shields.io/badge/status-early%20days-yellow?style=flat-square" alt="Status"/>
  </p>
</div>

<hr/>

## Why Oxidal?

MobaXterm nailed the idea of one window for every remote session, but it only runs on Windows and you cannot read a line of its source. Oxidal takes the same layout and rebuilds it as an open, native app that behaves the same on Windows, macOS and Linux.

Your sessions live in a plain JSON file you can read, diff and back up yourself. Passwords go to your operating system's credential vault, not to that file. There is no Electron runtime underneath, just a Rust binary drawing through the GPU.

## Screenshots
<table width="100%">
  <tr>
    <td align="center" width="50%" valign="top">
      <img width="960" height="522" src="https://github.com/user-attachments/assets/c4483678-4f32-4e09-86b2-ef6a7b4a83ec" />
    </td>
    <td align="center" width="50%" valign="top">
      <img width="960" height="522" src="https://github.com/user-attachments/assets/a9227d35-c436-428f-83b2-87f82f9813cb" />
    </td>
  </tr>
  <tr>
    <td align="center" width="50%" valign="top">
      <img width="960" height="522" src="https://github.com/user-attachments/assets/8aa1760d-1d60-48b5-9f2d-d8c1a732f625" />
    </td>
    <td align="center" width="50%" valign="top">
      <img width="960" height="522" src="https://github.com/user-attachments/assets/97aa4887-5e3d-4413-bd6f-e98704f54b56" />
    </td>
  </tr>
</table>

## Features

| Feature | What it does |
|---|---|
| **Tabbed sessions** | SSH, SFTP, FTP, S3, telnet, serial and local shells open side by side in one window, organized into folders in the sidebar. |
| **SSH with a file browser attached** | Opening an SSH session docks an SFTP panel next to the terminal, the way MobaXterm does it. Each side runs over its own connection, so a slow file transfer never blocks your shell. Resizable, with size, modified date and permissions columns, an editable path bar, and per-session dotfile visibility. Double clicking a remote file downloads it to a private folder and opens it with whatever your OS uses for that extension, except for the file types the OS would execute rather than display — those you download and open deliberately. |
| **A real terminal emulator** | Built directly on `vte` rather than shelling out to one. Handles 256 color and truecolor, scroll regions, line and character insert or delete, and the alternate screen buffer, so vim, htop and less all behave. |
| **Live remote monitoring** | SSH sessions get a status strip with CPU, memory, network and disk usage, sampled over the same connection. Hovering the disk segment breaks it down per filesystem. |
| **A session dialog that helps** | Session kinds as tiles across the top, a Test Connection button that actually authenticates, a private key picker that finds the keys in your `~/.ssh`, and a dropdown of the serial ports currently plugged in, with the device names next to them. |
| **SFTP as a two sided file manager** | An SFTP session opens your own machine on the left and the server on the right, in a resizable split. Drag a file or folder from either side onto the other to transfer it, or select something and use the arrow buttons. Folders go across whole, recursively, under a single progress bar. Both sides browse, rename, delete and create folders the same way. |
| **FTP and FTPS** | FTP sessions open in the same two sided file manager. Explicit TLS is the default and is required, not attempted: a server that can't do `AUTH TLS` is refused rather than quietly used in the clear. Implicit TLS on port 990 and plain FTP are there when you need them. Passive mode by default, active mode on request, SOCKS5 proxies for the data connections too, and anonymous login when you leave the username empty. A certificate your system doesn't trust, such as a self-signed one, gets a prompt with its fingerprint, and once trusted it is remembered for that host and port. |
| **S3 and compatible storage** | S3 sessions open in the same two sided file manager, against AWS or any S3-compatible service such as MinIO, Cloudflare R2 or Wasabi. Leave the endpoint empty for AWS, or enter the service's URL and switch to path-style addressing if it needs it. Pin the session to one bucket or leave the bucket empty to browse every bucket the keys can see. Prefixes show up as folders, large uploads go up in parts, and renaming or moving a folder copies every object under it. The secret key lives in your system credential store. |
| **Serial console** | Pick a detected port from the list, any baud rate, defaulting to 115200. |
| **Telnet** | A real NVT rather than a raw socket: it negotiates options, reports the window size as you resize the pane and the terminal type as `xterm-256color`, and echoes locally when the far end will not, which is what network gear and other bare telnet daemons need to feel like a terminal. |
| **Keys or passwords** | Point an SSH or SFTP session at a private key and it gets tried first, with password auth as the fallback. Encrypted keys are handled too: pick a key and a passphrase field appears, stored in the same credential vault as your passwords. Connections send keepalives, so an idle shell or file browser stays up. |
| **Make it yours** | Light and dark themes, a searchable picker over every font your system has, and a window opacity slider if you like your terminal glassy. |
| **Small in memory** | Every terminal cell is packed into 12 bytes, so screen buffers stay cheap even with a stack of tabs open. |

## Install

Installers for every platform are on the [releases page](https://github.com/sh4den/Oxidal/releases/latest). If you would rather let a package manager keep Oxidal up to date:

| Where | Command |
| --- | --- |
| macOS (Homebrew) | `brew install --cask sh4den/tap/oxidal` |
| Flatpak | `flatpak install flathub io.github.sh4den.Oxidal` |
| Snap | `sudo snap install oxidal --classic` |
| Arch Linux (AUR) | `yay -S oxidal-bin` |
| Fedora, RHEL 10 | download the `.rpm` from the releases page, then `sudo dnf install ./oxidal-*.rpm` |
| Nix | `nix run 'github:sh4den/Oxidal?dir=packaging/nix'` |

On Linux, installs owned by a package manager are left for it to update, so the in-app updater stays quiet there.

## Getting Started

### Requirements

Rust 1.100 or newer, which GPUI Kit requires. Oxidal pulls GPUI and its component library from crates.io through `gpui-kit`, so the first build compiles a large dependency tree and takes a while. Grab a coffee. If you are on Linux and the build complains about missing system libraries, Zed's [Linux dependency list](https://github.com/zed-industries/zed/blob/main/docs/src/development/linux.md) covers what GPUI needs; serial port support wants `libudev` and password storage wants the D-Bus development headers (`libdbus-1-dev` on Debian-likes) on top of that.

### Build and run

```sh
git clone https://github.com/sh4den/Oxidal.git
cd Oxidal
cargo run --release
```

The debug profile works too, but the terminal feels noticeably better on `--release`.

### Usage

1. Hit **New Session** in the sidebar and pick a kind from the tiles: SSH, SFTP, FTP, Telnet, Serial or Local. RDP is grayed out until it has a backend.
2. Fill in what that kind needs. Host, username and port for SSH, SFTP and FTP (plus the encryption and transfer mode for FTP), just a host and port for telnet, or a port and baud rate for serial. Local needs nothing. **Test Connection** tells you whether the details work before you save them.
3. Double click the session to connect, or use the connect button on its row. Single click just selects it.
4. SSH sessions open with the file browser on the left and the shell on the right. Drag the divider to taste.
5. SFTP and FTP sessions open as a two sided file manager: your home folder on the left, the server on the right. Drag between the sides to transfer, or pick an entry and use the arrows in the header.

Font, size, light or dark mode and window opacity live in the Settings tab.

## Configuration

Sessions and preferences are written as JSON under a per user config directory:

| Platform | Location |
| --- | --- |
| Windows | `%APPDATA%\Oxidal\` |
| macOS | `~/Library/Application Support/Oxidal/` |
| Linux | `~/.config/Oxidal/` |

`sessions.json` holds your saved connections, `folders.json` the sidebar folders, `settings.json` the appearance settings and `trusted_certificates.json` the FTPS certificates you chose to trust, by fingerprint. All plain text, so version them or sync them however you like. Passwords are deliberately absent from all three; see below.

## Security

Worth being straight with you about where this stands.

**Passwords go to your OS credential vault.** Windows Credential Manager, the macOS Keychain, or the Secret Service on Linux, keyed by the session's id, with private key passphrases stored beside them under their own entry. Neither is ever written to `sessions.json`, and deleting a session deletes both. Private keys themselves are read from the path you configure and never copied anywhere.

## Status

SSH, SFTP, FTP, telnet, serial and local shells all work. RDP shows up grayed out in the session dialog because the groundwork is there, but it has no backend behind it yet.

**Telnet is unencrypted**, credentials and all, which is the protocol and not something Oxidal can fix. Use it on a management network or a console server, and reach for SSH anywhere else.

**Plain FTP is unencrypted too.** Prefer FTPS, which is the default, or SFTP when the server offers it. The session dialog warns you when you pick "None".

This is early software. Expect rough edges.

## Contributing

Issues and pull requests are welcome. Bug reports with the escape sequences or the session kind that triggered them are especially useful, since terminal emulation has a long tail of edge cases and the fastest way to fix one is to reproduce it.

## Use of AI

AI tools were used for a few supporting tasks on this project:

* **Commit messages**, drafted from the diff and then reviewed before committing
* **Security audits**, as an extra pass over the code looking for vulnerabilities
* **Dependency version bumps**, including moving to new versions and adapting the code to API changes

## Acknowledgements

* [GPUI](https://github.com/zed-industries/zed) for the GPU accelerated UI framework
* [gpui-kit](https://github.com/longbridge/gpui-kit) for the widget set
* [russh](https://github.com/Eugeny/russh) and [russh-sftp](https://github.com/AspectUnk/russh-sftp) for SSH and SFTP
* [rustls](https://github.com/rustls/rustls) for FTPS
* [rust-s3](https://github.com/durch/rust-s3) for S3 and compatible object storage
* [vte](https://github.com/alacritty/vte) for the escape sequence parser
* [portable-pty](https://github.com/wez/wezterm) for local shells across platforms
* [serialport-rs](https://github.com/serialport/serialport-rs) for the serial backend
* [keyring-rs](https://github.com/open-source-cooperative/keyring-rs) for talking to the platform credential stores
* [Rust](https://www.rust-lang.org/), for making all of the above worth writing

---

<div align="center">
  <p>Built for people who don't want to run a whole browser for a terminal</p>
</div>
