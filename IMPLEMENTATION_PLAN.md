# Velo 1.5.0: implementation plan and status

The working checklist for the 1.5.0 revision. Every requirement of the
1.5.0 brief is listed here with its real state. Statuses:

- ✅ done and tested (unit tests, or tried in the running app)
- 🟡 done, needs a real-world check (hardware, a linked account, or a platform the tests can't reach)
- 🔒 limited by the WhatsApp protocol or the platform, with the closest alternative noted
- ⬜ not done in 1.5.0

The user-facing summary is [docs/capabilities.md](docs/capabilities.md).

## Architecture notes (from the audit)

- One WhatsApp session per account, in the daemon (`velod`). The window (`velo`) and `velo-cli` are front ends over a line protocol (`crates/ipc`).
- Settings that only the window acts on (Velo Labs, reminders, quick replies, playback speed) live in `labs.json` in the persistent data folder (`velo_ipc::data_dir()`). Those the daemon must act on while the window is closed (scheduled messages) live in daemon-owned files beside it.
- Themes are presets plus `theme.json` (`crates/gui/src/theme`). Motion goes through `crates/gui/src/motion.rs` and respects the Off / Minimal / Balanced / Expressive setting.
- No Electron, no embedded browser, no new heavy dependencies in this pass.

## Status by section

| § | Requirement | Status | Notes |
|-|-|-|-|
| 1 | Theme gallery with live previews | ✅ | Cards preview sidebar, list and both bubbles; Dark / Light / All filter; also in the command palette |
| 1 | 24 built-in themes incl. Velo Original (default), AMOLED Black/Crimson, One Dark Pro, Dracula, Catppuccin Mocha/Latte, Nord, Gruvbox, Rosé Pine, GitHub Dark/Light, Monokai, Solarized Dark/Light, Midnight Blue, Discord-inspired | ✅ | Independently adapted palettes; every one passes the contrast tests (7:1 text, 4.5:1 accents) |
| 1 | Follow system light/dark, scheduled day/night | ⬜ | |
| 1 | Theme import/export, favourites, recents | ⬜ | `theme.json` is already hand-editable |
| 1 | Typography, bubble radius, wallpaper blur, per-chat wallpaper, emoji styles | ⬜ | Text size, density, 16 wallpapers, accents exist |
| 2 | Labs: module dashboard (Ghost mode, Deleted messages, Focus, Organise, Privacy vault, Messaging+, Automation, Calls, Plugins), search, master switch, reset, experimental notice, sidebar button | ✅ | Audio Studio and Sticker Studio not yet modules |
| 2 | Animated flask | ✅ | Bubbles only while Labs is visible and on |
| 3 | Hide read receipts, hide typing | ✅ | |
| 3 | Temporary Ghost mode (30 min, 1 h, until off) | ✅ | Restores on expiry |
| 3 | Hide online status, freeze last seen | ✅ | Velo only: it shows you online while focused unless these are on; the phone still announces you |
| 3 | View deleted messages and statuses | ✅ | Store test; only deletions arriving while on, for content Velo received |
| 3 | Last seen / online privacy for the whole account | 🔒 | Account settings, changed on the phone |
| 3 | Blue ticks on reply | ✅ | |
| 4 | Hidden chats | ✅ | |
| 4 | PIN for the hidden-chats list | ✅ | Salted SHA-256, never stored in clear |
| 4 | OS authentication, auto-lock, encrypted local data | ⬜ | Hiding is not encryption, and the UI says so |
| 5 | Scheduler: custom time, many per chat, cancel, survives restarts, no duplicates | ✅ | |
| 5 | Recurring (daily, weekly, monthly) | ✅ | Unit tested; re-armed after each send |
| 5 | Sent / failed history, retry | ⬜ | |
| 5 | Auto-reply | ⬜ | The bundled `autoreply` plugin covers keyword replies |
| 5 | Quick replies (`/shortcut` expansion) | ✅ | Space or Send expands; suggestions above the box; managed in Labs |
| 5 | Remind me | 🟡 | 15 min / 1 h / tomorrow morning / evening; desktop notification; list with Open and Dismiss |
| 5 | Inline translation | ⬜ | Would need an external service or a large local model |
| 5 | Send delay with Undo, confirmations, bookmarks | ⬜ | |
| 6 | Voice changer (8 presets + Original) | ✅ | DSP unit tested (pitch, length, no clipping); preview-before-send ⬜ |
| 6 | Mic fallback, device choice | 🟡 | Fixed at the cause in 1.5.0 |
| 6 | Pause/resume recording, trimming, noise suppression | ⬜ | |
| 6 | Speeds 1×–2.5×, remembered | ✅ | |
| 6 | Transcription | ⬜ | Needs a speech model; not shipped |
| 7 | Media hub: previews, no Status, categories, date groups, three sizes | ✅ | Tried in the app |
| 7 | Multi-select, batch export, PiP player, codec transcoding | ⬜ | |
| 8 | Download/upload manager, 2 GB streaming uploads | ⬜ | Existing limits unchanged |
| 9 | Sticker Studio (crop, text, video stickers) | ⬜ | Sticker Hub imports packs; images become stickers |
| 10 | Status publishing | ⬜ | Viewer exists |
| 11 | Group toolkit | ⬜ | Member list exists |
| 12 | Command palette | ✅ | Ctrl+Shift+P (Ctrl+K stays search); chats, settings, themes, Focus, Ghost |
| 12 | Pop-out windows, PiP, split view, global shortcuts | ⬜ | |
| 13 | Personal filter, local pins | ✅ | |
| 13 | Custom folders, favourites, drag to reorder | ⬜ | |
| 14 | Storage dashboard, backups, history transfer | ⬜ | Storage pane shows usage and clears cache |
| 15 | Focus mode, quiet hours | ✅ | |
| 15 | Contact exceptions (Allow during Focus) | ✅ | |
| 15 | Quick replies in notifications | ⬜ | |
| 16 | Link reader | ⬜ | Links open in the system browser |
| 17 | Updater (Windows, Linux) with checksums | ✅ | macOS ⬜ |
| 18–19 | Design and motion polish | 🟡 | Ongoing; motion setting respected |
| 20 | Performance benchmarks | ⬜ | Not re-measured for 1.5.0; old numbers are labelled as such |
| 21 | Windows, Linux, Apple Silicon builds | 🟡 | macOS built and started in CI; not notarised |
| 22 | README redesign, CHANGELOG, SECURITY | 🟡 | |
