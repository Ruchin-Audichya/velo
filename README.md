<p align="center">
  <a href="https://github.com/Ruchin-Audichya/velo/releases/latest"><img src="assets/readme/20-hero.svg" width="100%" alt="Velo 2.0, the Twelve Grapes release. Twelve green grapes in a ring like the hours of a clock, the one at twelve a chat bubble, and golden hands that make the V of Velo."></a>
</p>

<h1 align="center">WhatsApp for your desktop, without the browser inside.</h1>

<p align="center">
  A real native app, written in Rust. Free and open source.<br>
  Your search index stays on your computer.
</p>

<p align="center">
  <a href="#install"><img alt="Download for Windows" height="38" src="https://img.shields.io/badge/Windows-Download-1fb866?style=for-the-badge&labelColor=0a1f1a"></a>
  <a href="#install"><img alt="Download for macOS" height="38" src="https://img.shields.io/badge/macOS-Download-1fb866?style=for-the-badge&labelColor=0a1f1a"></a>
  <a href="#install"><img alt="Download for Linux" height="38" src="https://img.shields.io/badge/Linux-Download-1fb866?style=for-the-badge&labelColor=0a1f1a"></a>
</p>

<p align="center">
  <a href="https://github.com/Ruchin-Audichya/velo/releases/latest"><img alt="Latest stable release" src="https://img.shields.io/github/v/release/Ruchin-Audichya/velo?color=149664"></a>
  <a href="https://github.com/Ruchin-Audichya/velo/actions/workflows/ci.yml"><img alt="Main branch checks" src="https://github.com/Ruchin-Audichya/velo/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/Ruchin-Audichya/velo/stargazers"><img alt="GitHub stars" src="https://img.shields.io/github/stars/Ruchin-Audichya/velo?color=e3a531"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-149664"></a>
</p>

<p align="center">
  <a href="#new-in-20"><b>New in 2.0</b></a> ·
  <a href="#what-you-can-do">Features</a> ·
  <a href="#install">Install</a> ·
  <a href="#privacy-and-limitations">Privacy</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="#community">Contribute</a> ·
  <a href="https://discord.gg/BaYD2g4WCP">Discord</a>
</p>

> **Velo is an unofficial linked device.** WhatsApp and Meta do not endorse it, and using a third-party client can put your account at risk. [Read this first](#privacy-and-limitations).

## New in 2.0

**The Twelve Grapes release.** In Spain and much of Latin America, people eat twelve grapes at midnight as the year turns. This one is for good luck and good love ahead. 🍇

<p align="center">
  <a href="https://github.com/Ruchin-Audichya/velo/releases/latest"><img src="assets/readme/20-film.webp" width="300" alt="A short film of Velo 2.0. A voice message is written out as text, then settings, languages, stickers, the message menu and snow, and twelve grapes light up like a clock."></a>
</p>

<table>
  <tr>
    <td width="50%"><img src="assets/readme/20-voice.webp" width="100%" alt="Read a voice message. Written out on your own computer, never sent away."></td>
    <td width="50%"><img src="assets/readme/20-settings.webp" width="100%" alt="Settings you can search. Every switch has a place."></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/20-emoji.webp" width="100%" alt="Emoji, GIFs and stickers in one panel, with a search by mood."></td>
    <td width="50%"><img src="assets/readme/20-arabic.webp" width="100%" alt="Ten languages. Arabic reads from the right."></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/20-menu.webp" width="100%" alt="A better message menu, with reactions on top."></td>
    <td width="50%"><img src="assets/readme/20-snow.webp" width="100%" alt="It snows until 5 January and every December. One switch turns it off."></td>
  </tr>
</table>

**Also new**

- One item that cannot be saved no longer stops new messages from being saved and sent.
- Calls keep their sound on a weak connection, and Velo says so when the sound has trouble.
- Video calls show a bigger picture. Click your own to swap the two.
- On Windows and Linux, Velo can download a new version by itself if you turn that on. It installs only when you say so.

Arabic was finished by a native speaker. The other six new languages are drafts: the main screens are translated, rarer texts are still in English, and each one needs a native speaker. [Correct a sentence](docs/localization.md), no programming needed.

**In Velo Labs, off until you turn them on:** several accounts, sticker reactions, replies to announcements and to a status, blocking, earlier votes in polls, message cards inside Velo, and Windows notifications you can answer. Few real accounts have used these yet, so please [tell us how they go](https://github.com/Ruchin-Audichya/velo/issues/new/choose).

[Full changelog](CHANGELOG.md)

<sub>The pictures show the real app with made-up chats.</sub>

## What you can do

| | |
| --- | --- |
| <img src="assets/readme/chat.svg" width="26" alt=""> **Chat** | Reply with a double-click, react with any emoji, mention people, edit, pin and star. Forward several messages to up to five chats. |
| <img src="assets/readme/search.svg" width="26" alt=""> **Find** | Press Ctrl+K to search chats and messages. The index is on your computer. |
| <img src="assets/readme/photo.svg" width="26" alt=""> **Share** | Crop, turn and caption pictures before they go. Files show their first page, photos sent together become an album, and videos open large. |
| <img src="assets/readme/mic.svg" width="26" alt=""> **Speak** | Record voice notes, read the ones you get as text, or dictate your own. Speech is turned into text on your computer. [How it works](docs/voice-typing.md) |
| <img src="assets/readme/call.svg" width="26" alt=""> **Call** | Voice and video calls, in beta. |
| <img src="assets/readme/poll.svg" width="26" alt=""> **Plan** | Create polls and vote, set reminders, and schedule messages while Velo is running. |
| <img src="assets/readme/theme.svg" width="26" alt=""> **Make it yours** | 29 themes, doodle wallpapers, four chimes, text size and reduced motion. In ten languages, with Arabic read from the right. |
| <img src="assets/readme/labs.svg" width="26" alt=""> **Experiment** | Velo Labs holds features that are off until you want them, such as Ghost mode, hidden chats and quiet hours. |

[See what works on each platform](docs/capabilities.md) · [Everything added since 1.2](docs/features.md)

## Install

Get Velo from the **[latest release](https://github.com/Ruchin-Audichya/velo/releases/latest)** and compare the file's SHA-256 with the `SHA256SUMS.txt` beside it.

| Your computer | The file to take |
| --- | --- |
| Windows 10 and 11 · x64 | `Velo-Setup-…-x64.exe`, or `Velo-…-x64-portable.zip` to run it without installing |
| Ubuntu 22.04 / 24.04, Debian 12 · x86-64 | `velo_…_amd64.deb` |
| Fedora · x86-64 | `velo-….x86_64.rpm` |
| Arch Linux · x86-64 | `velo-…-x86_64.pkg.tar.zst` |
| Any other Linux · x86-64 | `velo-…-linux-x86_64.tar.gz` |
| macOS 12 and later · Apple Silicon | `Velo-…-macos-arm64.dmg` |

**First launch.** Install or extract the package and open Velo. On your phone, open WhatsApp → Linked devices → Link a device. Scan the QR code on your own computer and allow time for history to sync.

**Upgrading.** On Windows and Linux, Velo looks for a new version once a day and installs it when you click **Update**. In Settings → Updates you can let it download by itself, or stop it from looking. On Mac, replace Velo.app in Applications. For portable builds, quit Velo from the tray and replace the whole package together. The window and background service must match.

Windows downloads are unsigned. Mac builds are signed ad hoc and lack notarization. Follow your device’s software policy. [Troubleshooting and permissions](docs/desktop-support.md)

<details>
<summary>Linux commands, package managers and removal</summary>

```bash
# Ubuntu 22.04 / 24.04 or Debian 12, from the download directory
sudo apt install ./velo_*_amd64.deb

# Fedora
sudo dnf install ./velo-*.x86_64.rpm

# Arch Linux
sudo pacman -U ./velo-*-x86_64.pkg.tar.zst
```

For the tarball, extract the archive and run `./velo` from its directory. Run `./install-desktop.sh` to add a desktop entry.

The [Scoop bucket](https://github.com/Ruchin-Audichya/scoop-velo) and [Homebrew tap](https://github.com/Ruchin-Audichya/homebrew-velo) can lag GitHub releases. Check the manifest version before installing. [WinGet validation](https://github.com/microsoft/winget-pkgs/pull/483644) is pending.

To uninstall, use Windows Settings → Apps, move Velo.app to the Trash, or remove the Linux package with your distribution’s package manager. Unlink the computer on your phone separately.

</details>

## Everyday shortcuts

| Action | Shortcut |
| --- | --- |
| Find a chat or message | Ctrl+K |
| Open the command palette | Ctrl+Shift+P |
| Start a chat | Ctrl+N |
| Move between chats | Alt+↑ / Alt+↓ |
| Toggle the sidebar | Ctrl+B |
| Reply to a message | Double-click beside it |

All of them are in Settings → Keyboard shortcuts.

## Performance

**226 MB for Velo. 757 MB for WhatsApp Desktop. Same laptop: mine.** I built Velo because my chat app was eating my memory, so I measured both.

| Private memory on Windows, all processes | |
| --- | ---: |
| WhatsApp Desktop, in the background | 757 MB |
| Velo 1.8.1, in the background after an hour and a half | **226 MB** |
| Velo 1.8.0, window just opened | **168 MB** |

Even after an hour and a half, that is under a third of WhatsApp Desktop. These figures are for 1.8. Velo 2.0 has not been measured this way yet.

Median of ten samples each, 29 December 2026. Everyday use, not a controlled test, so yours will vary. Voice typing was not in use: its model loads while you speak and leaves memory when you stop. [How I measured it, the limits and more tests](docs/benchmarks.md)

## Privacy and limitations

- **Review before sending.** Check the selected chats before forwarding. Send only to people who expect your messages and respect requests to stop.
- **Protect your device.** The background service stores your linked session and chat history on this computer. Review linked devices on your phone and unlink computers you no longer use.
- **Choose how previews work.** When you type a link, Velo may contact that site to generate a preview. Turn this off in Settings → Privacy & security. For received links, larger preview pictures come from WhatsApp’s media servers.
- **Speech stays local.** Voice typing and reading voice messages work on your computer. The first use asks before it downloads a model. Update checks contact GitHub.
- **No tracking.** Velo sends no statistics. The problem report in Settings is off by default and stays on your computer until you share it yourself.

### Known limitations

- Version 2.0 was tested with automated tests and made-up chats, not on a real WhatsApp account.
- New replies under a community announcement do not notify you yet. Replies that an older version left out may not come back.
- You can watch and save a status, but not post one.
- Linked-device history can be incomplete, including older poll votes. Check your phone before assuming a message has been lost.
- Calls are in beta. Camera quality and audio routing depend on OS permissions, devices and the negotiated connection.
- Recent stickers and GIFs depend on media loaded in this window. Velo does not import your phone’s sticker library.

## How it works

**velo** draws the interface with [GPUI](https://github.com/zed-industries/zed). **velod** owns the linked session, handles WhatsApp traffic through [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) and indexes local history using SQLite FTS5. Closing the window can leave the daemon running for notifications and calls. **velo-cli** uses the same local protocol.

[Architecture](docs/architecture.md) · [CLI and MCP](docs/cli.md) · [Plugin ABI](docs/plugin-abi.md) · [Web client](docs/web.md)

## Build from source

Read the [platform prerequisites](docs/building.md) first. Native builds use Rust 1.100.0.

```sh
git clone https://github.com/Ruchin-Audichya/velo.git
cd velo
cargo build --release --locked --bin velo --bin velod --bin velo-cli
```

Run `target/release/velo` or `target\release\velo.exe` with the daemon beside it. To contribute, start a branch from the latest `main`. See [CONTRIBUTING.md](CONTRIBUTING.md) for formatting, tests and review.

## Community

Contributors can [set up Velo MCP](docs/developer-mcp.md) to replay a failed download with fake chats or check message widths without signing into WhatsApp.

**What takes too many clicks in your daily chats?** [Tell us in Discussions](https://github.com/Ruchin-Audichya/velo/discussions) or [report a bug](https://github.com/Ruchin-Audichya/velo/issues/new/choose) with your version, platform and steps using fictional data. Keep QR codes, phone numbers and real messages private. For security issues, follow [SECURITY.md](SECURITY.md).

If Velo is useful to you, [star the repository](https://github.com/Ruchin-Audichya/velo) or help with a keyboard shortcut, a translation or a reproducible test. We’re working toward **1,000 stars**.

![Stars still active at the December 27 snapshot, grouped by the UTC date they were added](assets/readme/stars.svg)

The chart groups current [GitHub stargazers](https://github.com/Ruchin-Audichya/velo/stargazers) by the date they starred Velo. It excludes withdrawn stars. The badge at the top shows the current total.

### Contributors

Thanks to [@wachi35676](https://github.com/wachi35676) for much of 1.8 and 2.0: several accounts, file previews, smooth scrolling, poll results, private replies and calls that keep their sound. [Yug Dabgar](https://github.com/yugdabgar21) brought multi-chat forwarding, update progress and Velo Wrapped. [Rupesh](https://github.com/ok-rupesh) made double-click replies and media controls part of everyday chat. [@EggFine](https://github.com/EggFine) moved Velo to GPUI Kit 1.2.0, and [@MYSTYX7](https://github.com/MYSTYX7) found why some first syncs got stuck.

<details>
<summary>More contributions and project history</summary>

![Thanks for building Velo with us](assets/readme/contributors.svg)

<table>
  <tr>
    <td><a href="https://github.com/yugdabgar21"><img src="https://avatars.githubusercontent.com/u/170228956?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of Yug Dabgar"></a></td>
    <td><strong><a href="https://github.com/yugdabgar21">Yug Dabgar</a></strong> contributed clearer message ticks in every theme, group mentions with @all, invite links, Escape-key conversation navigation and window size, position, and maximized-state persistence. <a href="https://github.com/Ruchin-Audichya/velo/pull/10">PR #10</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/11">PR #11</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/22">PR #22</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/29">PR #29</a> · <a href="https://github.com/Ruchin-Audichya/velo/pull/35">PR #35</a></td>
  </tr>
  <tr>
    <td><a href="https://github.com/onecboyina"><img src="https://avatars.githubusercontent.com/u/93427316?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of @onecboyina"></a></td>
    <td><strong><a href="https://github.com/onecboyina">@onecboyina</a></strong> reported Ubuntu notification and tray issues and suggested message pinning and tray shortcuts.</td>
  </tr>
  <tr>
    <td><a href="https://github.com/ok-rupesh"><img src="https://avatars.githubusercontent.com/u/121383558?v=4&amp;s=112" width="56" height="56" alt="GitHub profile photo of Rupesh (@ok-rupesh)"></a></td>
    <td><strong><a href="https://github.com/ok-rupesh">Rupesh (@ok-rupesh)</a></strong> contributed Arch Linux <code>.pkg.tar.zst</code> packaging, <code>PKGBUILD</code>, in-app <code>pacman</code> updates, and CI verification. <a href="https://github.com/Ruchin-Audichya/velo/pull/23">PR #23</a></td>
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

</details>

## Support Velo

If Velo helps you stay in touch, you can sponsor the work behind it. Sponsorships help fund time spent fixing sync issues, improving accessibility and testing updates on Windows, macOS and Linux. **Velo stays free and open source for everyone.**

<a href="https://buymeacoffee.com/ruchinaudik"><img src="assets/readme/buy-me-a-coffee.svg" height="48" alt="Buy me a coffee"></a>

You can give once or every month. You can also **[say thanks on Just a Thanks](https://justathanks.com/roozinoddy)** with a card or any UPI app, [pay by UPI directly](https://ruchin-audichya.github.io/velo/#support) or, to sponsor Velo another way, [message Ruchin on X](https://x.com/itsRuchin) with “Support Velo”. Please keep payment details out of public issues and comments.

## Credits

Velo grew from **[oxidezap/client](https://github.com/oxidezap/client)** by João Lucas de Oliveira Lopes and contributors, and stands on **[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust)**, **[GPUI](https://github.com/zed-industries/zed)** and **[gpui-kit](https://github.com/longbridge/gpui-kit)**. Velo adds the redesign, the logo, the features above and the installers. The window is drawn with [GPUI Fast](https://github.com/longbridge/gpui-fast). Velo uses the [MIT license](LICENSE). Dependencies have their own [third-party notices](THIRD-PARTY-NOTICES.txt).

---

<p align="center">
  <img src="assets/velo-logo-256.png" width="40" alt=""><br>
  Made with Rust, caffeine and mild frustration by <a href="https://github.com/Ruchin-Audichya">Ruchin Audichya</a> and <a href="https://github.com/Ruchin-Audichya/velo/graphs/contributors">contributors</a>.<br>
  MIT License · Not affiliated with WhatsApp or Meta.
</p>
