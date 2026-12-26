<p align="center">
  <img src="assets/velo-logo-256.png" width="120" alt="Velo logo: a white speech bubble with a V, on a green tile">
</p>

<h1 align="center">Velo</h1>

<p align="center">
  <b>WhatsApp for your desktop, built with Rust and GPUI.</b><br>
  An unofficial native client for Windows, Linux and Apple Silicon Macs.<br>
  <a href="#install">Install</a> · <a href="#whats-new-in-173">What’s new</a> · <a href="#everything-velo-does">Features</a> · <a href="docs/building.md">Build from source</a> · <a href="https://discord.gg/BaYD2g4WCP">Discord</a>
</p>

<p align="center">
  <a href="https://github.com/Ruchin-Audichya/velo/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Ruchin-Audichya/velo?label=release&color=25D366"></a>
  <a href="https://github.com/Ruchin-Audichya/velo/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/Ruchin-Audichya/velo/total?color=7C5CFF"></a>
  <img alt="Windows, Linux and macOS" src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-3B82F6">
  <img alt="Written in Rust" src="https://img.shields.io/badge/made%20with-Rust-DEA584">
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-0EA5E9"></a>
  <a href="https://github.com/Ruchin-Audichya/velo/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/Ruchin-Audichya/velo?style=flat&color=F59E0B"></a>
  <a href="https://discord.gg/BaYD2g4WCP"><img alt="Join the Velo Discord" src="https://img.shields.io/badge/Discord-join%20the%20chat-5865F2?logo=discord&logoColor=white"></a>
</p>

<p align="center">
  <a href="https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/Velo-Setup-1.7.3-x64.exe"><b>⬇ Windows</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/velo_1.7.3_amd64.deb"><b>⬇ Ubuntu / Debian</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/velo-1.7.3-1.x86_64.rpm"><b>⬇ Fedora</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/Velo-1.7.3-macos-arm64.dmg"><b>⬇ Mac (Apple Silicon)</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Ruchin-Audichya/velo/releases/latest">All downloads</a>
  <br><sub>Free and open source · Windows 10 &amp; 11 · Ubuntu 22.04+, Debian 12+, Fedora · macOS 12+ on Apple Silicon</sub>
</p>

---

## What's new in 1.7.3

**See who, say it, and make it yours.** Speak instead of typing, see who reacted, voted and read, and give Velo a look of your own.

| | What you get |
| --- | --- |
| **Voice typing** | Speak and your words turn into text on your own computer. Nothing is sent anywhere. |
| **Albums, links and places** | Photos sent together sit in one grid, links show a preview, and locations show as a card. |
| **See who** | Who reacted, who voted in a poll, who has seen your message, and a face beside each person in a group. |
| **A new look, if you want it** | Doodle wallpapers, see-through windows in any theme, and your computer's own accent colour. |
| **Tidier chats** | Messages sent in a row read as one group, and replies quote clearly. Double-click beside a message to reply. |
| **Fixes** | Velo starts on Windows PCs without the Visual C++ runtime, group calls stop ringing when they end, and group ticks turn blue only when everyone has read. |

Much of this comes from people who sent a pull request: [@wachi35676](https://github.com/wachi35676), [@ok-rupesh](https://github.com/ok-rupesh) and [@yugdabgar21](https://github.com/yugdabgar21). Thank you! [Yours could be next](#contribute-to-velo-).

**Already using Velo?** Windows and Linux offer the update inside the app, and you choose when to install it. On a Mac, replace Velo in Applications using the new disk image. You stay signed in, and **What's new** is always in Advanced settings.

[Release notes and downloads](https://github.com/Ruchin-Audichya/velo/releases/tag/v1.7.3) · [Full changelog](CHANGELOG.md)

## Highlights

<table>
<tr>
<td width="50%" valign="top">

<img src="assets/readme/labs.svg" width="36" align="left" alt="">

**Velo Labs, one click from the sidebar**<br>
A searchable dashboard of experiments you switch on yourself: **hide online**, **freeze last seen**, no blue ticks (or only once you reply), no "typing…", **read messages and view statuses others deleted**, Focus mode with exceptions, hidden chats behind a PIN, unlimited pins and more.

</td>
<td width="50%" valign="top">

<img src="assets/readme/theme.svg" width="36" align="left" alt="">

**29 themes and a command palette**<br>
A live-preview gallery with Velo Original, AMOLED Black, Dracula, Catppuccin, Nord, Gruvbox, Rosé Pine, GitHub, Solarized and more, every one checked for readable contrast. **Ctrl+Shift+P** jumps to any chat, setting, theme or mode.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/mic.svg" width="36" align="left" alt="">

**Voice notes, rebuilt**<br>
Recording and playback now find a microphone and speakers that work. Add a **voice effect** (Robot, Deep, Chipmunk, Echo and more) and listen at up to **2.5×**, remembered.

</td>
<td valign="top">

<img src="assets/readme/schedule.svg" width="36" align="left" alt="">

**Get more done**<br>
**Recurring** scheduled messages, **quick replies** (`/busy` + space), **Remind me** on any message, a **media hub** across every chat, and forwards that land instantly.

</td>
</tr>
</table>

Plus **हिन्दी**, a native **Mac app** for Apple Silicon, and phone numbers in contact info. The full list is in the [changelog](CHANGELOG.md).

> **Velo Labs is experimental.** Its switches change how Velo behaves on WhatsApp's network and may stop working at any time. They only affect Velo, not your phone, and every one is off until you turn it on.

## Why Velo?

**WhatsApp Web** lives in a browser tab, somewhere between tab #14 and tab #31, one accidental Ctrl+W away from vanishing. **WhatsApp Desktop** is that same web page in an app costume: slow to open, hungry for memory, and fond of logging you out.

Velo is a **real desktop app**. It links to your phone exactly like WhatsApp Web, with a QR code, and then it simply works: it opens in a blink, stays light, and keeps delivering messages and calls from the tray when the window is closed.

| | Official WhatsApp app | **Velo** |
|-|-|-|
| What it is | WhatsApp Web inside a browser engine | A native app: Rust, drawn on the GPU |
| Memory when idle | ~1,053 MB across 8 processes | **~136 MB across 2 processes** |
| Opens in | not measured | **~0.2 s** |
| Download | Microsoft Store only | **~55 MB, no admin needed** |
| Linux | no app | **.deb, .rpm, Arch and portable** |
| Hindi interface | yes | **yes** |
| Hide online, freeze last seen, view deleted messages | no | **yes, in Velo Labs** |
| 29 themes and a command palette | no | **yes** |
| Schedule messages | no | **yes** |
| Photo preview before downloading | no | **yes** |

<sub>Memory measured with Task Manager on the same laptop and account, both apps idle on the chat list (Intel i5-11300H, Windows 11). These figures come from earlier versions, and the opening time from 1.0.0. Your numbers will vary.</sub>

## Everything Velo does

<table>
<tr>
<td width="50%" valign="top">

<img src="assets/readme/chat.svg" width="36" align="left" alt="">

**All your conversations**<br>
Chats, groups, communities (organised like WhatsApp, with Announcements under each), channels and Status, synced from your phone. Reply, react, edit, forward, and delete for you or for everyone.

</td>
<td width="50%" valign="top">

<img src="assets/readme/attach.svg" width="36" align="left" alt="">

**A full attach menu**<br>
Document, Photos & videos, Camera, Audio, Contact, Poll and New sticker, in WhatsApp's own colours. Drag files in or paste from the clipboard too. Photos sent together show as one album.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/photo.svg" width="36" align="left" alt="">

**Edit photos before sending**<br>
Rotate, crop to Square, 4:5 or 16:9, add a caption, and send in **Standard or HD**. GIFs and short videos loop, and any image becomes a sticker.

</td>
<td valign="top">

<img src="assets/readme/schedule.svg" width="36" align="left" alt="">

**Scheduled messages**<br>
Write now and pick *In 1 hour*, *Tonight*, *Tomorrow* or any time. Velo sends it on schedule, even with the window closed, and shows what's waiting in each chat.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/poll.svg" width="36" align="left" alt="">

**Polls and contact cards**<br>
Ask a question with up to 12 options, single or multiple choice, vote on polls you receive, and see who voted for what. Share any contact as a card the other person can message or save.

</td>
<td valign="top">

<img src="assets/readme/sticker.svg" width="36" align="left" alt="">

**Sticker Hub**<br>
60 original stickers built in (Hinglish, English and memes), plus your own: add packs from `.wastickers` or `.zip` files, pictures, or a link. Emoji, Stickers and GIFs tabs with search.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/call.svg" width="36" align="left" alt="">

**Voice and video calls**<br>
Ring with clean, original ringtones, answer with round Accept and Decline buttons, switch microphone and speaker mid-call, and pick one-click HD camera presets. Calls are in beta, so please report what you find.

</td>
<td valign="top">

<img src="assets/readme/search.svg" width="36" align="left" alt="">

**Search everything**<br>
Search across every chat at once (Ctrl+K), search inside one chat, and **find any file by name** across all your conversations, even ones you haven't opened.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/download.svg" width="36" align="left" alt="">

**Media done right**<br>
Preview photos and videos **before** downloading them, save to Downloads in one click, or *Save as…* anywhere. Old cached files clear themselves.

</td>
<td valign="top">

<img src="assets/readme/volume.svg" width="36" align="left" alt="">

**Never miss a message**<br>
Native notifications with the Velo logo (click one to open the chat), an unread badge on the taskbar, a tray icon, start at sign-in, and Message info showing who read what, and when.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/theme.svg" width="36" align="left" alt="">

**Make it yours**<br>
29 themes with live previews, your own accent colour, 38 chat wallpapers, adjustable text size, a compact or expanded sidebar (Ctrl+B), and animations from Off to Expressive.

</td>
<td valign="top">

<img src="assets/readme/update.svg" width="36" align="left" alt="">

**Updates itself**<br>
When a new version is out, an **Update** button appears in the sidebar. Velo downloads it from this page, checks its checksum and installs it. You stay signed in.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/plugin.svg" width="36" align="left" alt="">

**For power users**<br>
Keyboard-first (Ctrl+Shift+P command palette, Ctrl+N new chat, Alt+↑↓ between chats), a command-line client `velo-cli`, sandboxed WebAssembly plugins, and an MCP server for AI assistants ([setup](docs/cli.md)).

</td>
<td valign="top">

<img src="assets/readme/lock.svg" width="36" align="left" alt="">

**Private by design**<br>
End-to-end encrypted, exactly like WhatsApp Web. Your chats are stored only on your computer, logs leave out personal data, and your messages go nowhere except to WhatsApp. When you type a link, Velo opens that site for its title and picture, and you can turn that off in Settings > Privacy.

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/labs.svg" width="36" align="left" alt="">

**Velo Labs**<br>
Experiments you switch on yourself, one click away in the sidebar: **Ghost mode** (no blue ticks, no "typing…", **hide online**, **freeze last seen**), **view deleted messages and statuses**, **Focus mode** and **quiet hours** with exceptions, unlimited **pinned chats**, **hidden chats** behind a PIN, and **hide call buttons**. All off until you turn them on, and all marked experimental.

</td>
<td valign="top">

<img src="assets/readme/language.svg" width="36" align="left" alt="">

**English, हिन्दी, Português**<br>
Switch the whole interface in *Settings → Appearance*. Hinglish chats, Devanagari search and typing all just work. More languages are welcome ([how](docs/localization.md)).

</td>
</tr>
<tr>
<td valign="top">

<img src="assets/readme/photo.svg" width="36" align="left" alt="">

**Media hub**<br>
Every photo, video and sticker from all your chats in one grid, newest first, searchable by chat. Contact info shows each person's latest media and, where WhatsApp has shared it, their phone number.

</td>
<td valign="top">

<img src="assets/readme/mic.svg" width="36" align="left" alt="">

**Voice notes that just work**<br>
Record and play on whatever microphone and speakers actually work, your choice in Settings first. Rather not type? **Voice typing** turns your speech into text on your own computer. Eight voice effects, and speeds from 1× to 2.5×.

</td>
</tr>
</table>

## Install

### Windows

1. Download **[Velo-Setup-1.7.3-x64.exe](https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/Velo-Setup-1.7.3-x64.exe)** and run it. It installs just for you, with no administrator prompt.
2. Open Velo, then on your phone go to **WhatsApp → Settings → Linked devices → Link a device** and scan the QR code.

That's it: your chats appear and you're in. Prefer no installer? Use the **portable zip** from the [release page](https://github.com/Ruchin-Audichya/velo/releases/latest) and run `velo.exe`.

Or install and update with **[Scoop](https://github.com/Ruchin-Audichya/scoop-velo)**:

```powershell
scoop bucket add velo https://github.com/Ruchin-Audichya/scoop-velo
scoop install velo
```

> **About the Windows warning.** Velo isn't code-signed yet (certificates cost money, and Velo is free), so SmartScreen may show a notice the first time, and PCs with **Smart App Control** turned on won't run it. Every release lists SHA-256 checksums so you can verify your download.

### Linux

Tested on **Ubuntu 22.04 and 24.04, Debian 12, Fedora and Arch Linux**, with in-app updates, notification sounds, ringing calls and start at sign-in. Arch Linux packaging (`.pkg.tar.zst` and `PKGBUILD`) and in-app `pacman` updates are checked on `archlinux:latest` for every release. A few Windows-only extras (the notification self-check) are listed in [docs/capabilities.md](docs/capabilities.md).

```bash
# Ubuntu, Debian, Linux Mint, Pop!_OS
wget https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/velo_1.7.3_amd64.deb
sudo apt install ./velo_1.7.3_amd64.deb
```

```bash
# Fedora
sudo dnf install https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/velo-1.7.3-1.x86_64.rpm
```

```bash
# Arch Linux, as an ordinary user with sudo access
sudo pacman -S --needed base-devel git
git clone https://github.com/Ruchin-Audichya/velo.git
cd velo
cd packaging/linux/arch && makepkg -si
# Or install the release package:
# sudo pacman -U velo-1.7.3-1-x86_64.pkg.tar.zst
# Remove the application, keeping your profile
# sudo pacman -R velo
```

Then open **Velo** from your app menu and scan the QR code. On another distribution, extract `velo-1.7.3-linux-x86_64.tar.gz` and run `./velo` (`./install-desktop.sh` adds it to your menu).

### Mac (Apple Silicon)

Download **[Velo-1.7.3-macos-arm64.dmg](https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.3/Velo-1.7.3-macos-arm64.dmg)**, open it and drag **Velo** to Applications. It's built natively for M1 and later, with no Rosetta.

Or install and upgrade with **[Homebrew](https://github.com/Ruchin-Audichya/homebrew-velo)**:

```bash
brew install --cask Ruchin-Audichya/velo/velo
```

> Velo isn't notarised by Apple yet, so macOS may block it the first time. Open **System Settings → Privacy & Security**, choose **Open Anyway** and confirm. After that it opens normally.

### Updating and removing

Velo tells you when an update is out: click **Update** in the sidebar. To remove it, use *Settings → Apps* on Windows, or `sudo apt remove velo` / `sudo dnf remove velo` / `sudo pacman -R velo` on Linux. Your chats are kept on your computer (`%LOCALAPPDATA%\velo` or `~/.local/share/velo`) until you delete that folder.

What changed in each version is in the **[release notes](https://github.com/Ruchin-Audichya/velo/releases)**.

## Is it safe?

- **Your messages stay end-to-end encrypted.** Velo is a *linked device*, exactly like WhatsApp Web, and your phone stays in charge.
- **Your data stays on your computer.** Your messages go nowhere except to WhatsApp itself. Velo makes three other requests: the update check, which reads this project's public release page and sends nothing about you; link previews, which open a site when you type a link to it; and the voice typing model, which is downloaded once, only if you turn voice typing on. Your voice never leaves your computer. Links you receive are never opened for a preview, and you can turn previews off in Settings > Privacy.
- **Open source, start to finish.** Everything in the installer is built from this repository by a public script.
- **The honest part:** Velo is *unofficial*. WhatsApp's terms don't love third-party clients, so there is a small but real chance WhatsApp restricts an account that uses one. Use it at your own risk.

## How it works

```mermaid
flowchart LR
    phone["📱 Your phone<br/>(WhatsApp)"] <-- "end-to-end encrypted" --> service
    subgraph pc["Your computer"]
        service["velod<br/>background service<br/>holds the session"]
        window["velo<br/>the window"]
        cli["velo-cli<br/>command line, MCP"]
        store[("chats, stored<br/>only here")]
        service --- store
        window <-- "local pipe" --> service
        cli <-- "local pipe" --> service
    end
```

The **background service** owns your one WhatsApp session, so messages, calls and scheduled sends keep working when the window is closed. The **window** and the **command line** are just views onto it. Under the hood:

- **[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust)** speaks the WhatsApp protocol.
- **[GPUI](https://github.com/zed-industries/zed)**, the GPU framework behind the Zed editor, draws everything, with components from **[gpui-kit](https://github.com/longbridge/gpui-kit)**.
- **SQLite** stores your history, with full-text search.

The reasoning behind the less obvious decisions is in [docs/architecture.md](docs/architecture.md) and [docs/gotchas.md](docs/gotchas.md).

## Contribute to Velo 💚

**Our next milestone is 1,000 stars.** If Velo makes your day easier, [star it](https://github.com/Ruchin-Audichya/velo/stargazers): it's how other people find it.

**Velo is built in the open, and you can make it better this week.** Every feature above started as one person's idea. Yours could be next, and you don't need to be a Rust expert to help.

### Five ways in, from easiest to deepest

| | How | Time |
|-|-|-|
| ⭐ | **Star the repository** and tell a friend who's tired of WhatsApp Desktop | 1 minute |
| 🐛 | **[Report a bug](https://github.com/Ruchin-Audichya/velo/issues/new?template=bug_report.yml)**: what you did, what you expected, what happened | 5 minutes |
| 💡 | **[Share an idea](https://github.com/Ruchin-Audichya/velo/discussions/categories/ideas)**, or 👍 one you'd use | 5 minutes |
| 🌍 | **Translate Velo** into your language ([how](docs/localization.md)) | an evening |
| 🛠️ | **Write code**: a fix, a feature, a sticker pack or a plugin | a weekend |

### Your first pull request in four steps

1. **Pick something.** Browse [`good first issue`](https://github.com/Ruchin-Audichya/velo/labels/good%20first%20issue) and [`help wanted`](https://github.com/Ruchin-Audichya/velo/labels/help%20wanted), or the ideas below. Comment on the issue so nobody else starts the same thing.
2. **Fork and build.** Click **Fork** at the top of this page, then:
   ```bash
   git clone https://github.com/<your-name>/velo
   cd velo
   cargo build --release
   ./target/release/velo
   ```
   Rust installs itself at the right version (it's pinned in `rust-toolchain.toml`). On Windows you also need the MSVC build tools; on Linux, the packages listed in [docs/building.md](docs/building.md).
3. **Make your change** and check it the way CI will:
   ```bash
   cargo fmt --all && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features
   ```
4. **Open a pull request.** Say what it changes and why, add a screenshot for anything visible (blur private chats), and you're done. You'll get a friendly review, and once it's merged your name joins the contributors below.

### Ideas waiting for someone like you

| Idea | Where to start |
|-|-|
| **Pop-out chat windows** | `crates/gui/src/app/` |
| **Split view**: two chats side by side | `crates/gui/src/views/` |
| **Voice-note transcription**, on your computer | `crates/audio` |
| **Animated GIFs and stickers** in the chat (they show their first frame today) | `crates/gui/src/components/message_bubble/` |
| **Mac notarisation and in-app updates on Mac** | [packaging/macos](packaging/macos) |
| **More languages** | [docs/localization.md](docs/localization.md) |
| **Plugins**: auto-replies, reminders, bots | [examples/template](examples/template), [docs/plugin-abi.md](docs/plugin-abi.md) |

**Plugins are the gentlest way in.** They're small WebAssembly modules that run inside Velo, each asking for exactly the permissions it needs. Copy `examples/template`, build it with `cargo xtask plugin build examples/<name>`, and you've extended Velo without touching its core.

The full guide, with the house rules that keep the code tidy, is in **[CONTRIBUTING.md](CONTRIBUTING.md)**. Questions? Ask in [Discussions](https://github.com/Ruchin-Audichya/velo/discussions). There are no silly ones.

### Contributors

![Thanks for building Velo with us](assets/readme/contributors.svg)

<table>
  <tr>
    <td><a href="https://github.com/yugdabgar21"><img src="https://avatars.githubusercontent.com/u/170228956?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of Yug Dabgar"></a></td>
    <td><strong><a href="https://github.com/yugdabgar21">Yug Dabgar</a></strong> contributed clearer message ticks in every theme, group mentions with @all, invite links, Escape-key conversation navigation window size, position, and maximized-state persistence, and download progress for updates. <a href="https://github.com/Ruchin-Audichya/velo/pull/10">PR #10</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/11">PR #11</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/22">PR #22</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/29">PR #29</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/35">PR #35</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/40">PR #40</a></td>
  </tr>
  <tr>
    <td><a href="https://github.com/wachi35676"><img src="https://avatars.githubusercontent.com/u/76695420?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of @wachi35676"></a></td>
    <td><strong><a href="https://github.com/wachi35676">Muhammad Wasif Ali Wasif (@wachi35676)</a></strong> contributed ten changes to 1.7.3: doodle wallpapers, see-through windows, the system accent colour, who reacted, poll votes, pictures of people in groups, message grouping, clearer reply quotes, honest group ticks, and the sender's device in Labs. <a href="https://github.com/Ruchin-Audichya/velo/pulls?q=is%3Apr+author%3Awachi35676">Pull requests</a></td>
  </tr>
  <tr>
    <td><a href="https://github.com/onecboyina"><img src="https://avatars.githubusercontent.com/u/93427316?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of @onecboyina"></a></td>
    <td><strong><a href="https://github.com/onecboyina">@onecboyina</a></strong> reported Ubuntu notification and tray issues and suggested message pinning and tray shortcuts.</td>
  </tr>
  <tr>
    <td><a href="https://github.com/ok-rupesh"><img src="https://avatars.githubusercontent.com/u/121383558?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of Rupesh (@ok-rupesh)"></a></td>
    <td><strong><a href="https://github.com/ok-rupesh">Rupesh (@ok-rupesh)</a></strong> contributed Arch Linux <code>.pkg.tar.zst</code> packaging, <code>PKGBUILD</code>, in-app <code>pacman</code> updates, and CI verification, plus double-click reply, auto-download and compact stickers. <a href="https://github.com/Ruchin-Audichya/velo/pull/23">PR #23</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/51">PR #51</a></td>
  </tr>
  <tr>
    <td><a href="https://github.com/Zureor"><img src="https://github.com/Zureor.png?size=112" width="56" height="56" alt="GitHub profile photo of @Zureor"></a></td>
    <td><strong><a href="https://github.com/Zureor">@Zureor</a></strong> contributed system light and dark matching, with a theme for each. <a href="https://github.com/Ruchin-Audichya/velo/pull/30">PR #30</a></td>
  </tr>
  <tr>
    <td><a href="https://github.com/SVz"><img src="https://github.com/SVz.png?size=112" width="56" height="56" alt="GitHub profile photo of @SVz"></a></td>
    <td><strong><a href="https://github.com/SVz">@SVz</a></strong> found and fixed the macOS menu-bar clicks. <a href="https://github.com/Ruchin-Audichya/velo/issues/27">Issue #27</a></td>
  </tr>
</table>

<a href="https://github.com/Ruchin-Audichya/velo/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=Ruchin-Audichya/velo" alt="Everyone who has contributed to Velo">
</a>

## FAQ

**Is this made by WhatsApp or Meta?**
No. Velo is an independent project and isn't affiliated with, endorsed by or sponsored by WhatsApp LLC or Meta Platforms, Inc. "WhatsApp" is their trademark, used only to say what Velo connects to.

**Does my phone need to stay online?**
No. Like WhatsApp Web, Velo keeps working when your phone is off, for up to about two weeks.

**Can I use it on more than one computer?**
Yes. Each computer is its own linked device, up to WhatsApp's limit of four.

**What about Mac?**
Yes, on Apple Silicon (M1 and later): see [Install → Mac](#mac-apple-silicon). It isn't notarised yet and doesn't update itself yet; [help is welcome](#contribute-to-velo-).

**Why "Velo"?**
It's short for *velocity*. Also, all the good names were taken by companies with lawyers.

**I found a bug.**
Of course you did. Please [open an issue](https://github.com/Ruchin-Audichya/velo/issues/new/choose) and say what you did, what you expected and what happened. If you'd rather just talk it through, come to the [Velo Discord](https://discord.gg/BaYD2g4WCP).

## Credits

Velo grew from **[oxidezap/client](https://github.com/oxidezap/client)** by João Lucas de Oliveira Lopes and contributors, and stands on **[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust)**, **[GPUI](https://github.com/zed-industries/zed)** and **[gpui-kit](https://github.com/longbridge/gpui-kit)**. Velo adds the redesign, the logo, the features above, the installers and a great deal of polish. Everything is MIT-licensed; the licences of all 700-odd libraries inside are in [`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt).

---

<p align="center">
  <img src="assets/velo-logo-256.png" width="40" alt=""><br>
  Made with Rust, caffeine and mild frustration by <a href="https://github.com/Ruchin-Audichya">Ruchin Audichya</a> and <a href="https://github.com/Ruchin-Audichya/velo/graphs/contributors">contributors</a>.<br>
  MIT License · Not affiliated with WhatsApp or Meta.
</p>
