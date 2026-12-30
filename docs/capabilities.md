# What Velo can do, honestly

**1.6.0 verification record.** See the release page for published packages. The remaining sections record prior checks and do not certify a new installer. Lab features are experimental and can change with WhatsApp's network. Four marks:

- ✅ **Done and tested.** Automated tests cover it, or it was tried in the running app.
- 🟡 **Done, needs a real-world check.** It's built and compiles cleanly, but it depends on hardware, an account or a platform that the tests can't reach.
- 🔒 **Limited by WhatsApp.** The protocol doesn't allow it, or doesn't allow it from a linked device.
- ⬜ **Not done yet.**

## 1.6.0 development checks

| Area | Implemented locally | Still to verify or unavailable |
|-|-|-|
| Motion and themes | Liquid Glass uses a solid window background with bordered, tinted chat surfaces. Mirror Glass retains desktop composition where supported. Clicking a theme or wallpaper saves that choice immediately. Ordinary themes can have a window material behind them (`window_material` and `see_through` in `theme.json`): the theme's tint over it is as thin as the palette's contrast allows. | The default Windows Prism build samples the scene under Clear composers and popovers. Other platforms use tinting. Mica, Mica Alt and Acrylic need Windows 11 22H2; Glass and Frosted also work on Windows 10, macOS and KDE Plasma on Wayland, of which only Windows 11 has been run. High contrast and frame pacing still need device checks. |
| Wallpapers | Appearance includes 38 offline options, including landscapes and abstract designs with lightweight previews, and four hand-drawn doodles in three sizes, tinted by the theme. | Verify cropping on ultrawide and portrait displays. Verify the doodles on macOS and Linux. |
| Copy | Use the document card or hover over a message. Windows can offer files and captions together after download. | The receiving app chooses supported clipboard formats. |
| Text | Independent message sizing from 90% to 150%. Synthetic Windows review included Hindi, Portuguese and Japanese. | Arabic and Hebrew order and wrapping are tested on Windows, macOS and Linux since 1.7.2. |
| Groups | Searchable directory, Back and Escape. Admin actions include add by number, remove, promote and demote with confirmation and a fresh role check. | Group settings support posting and editing permissions, copying or resetting invites, reviewing join requests and leaving. These operations still need a controlled live group. |
| Transfers | Meters count local upload preparation and streamed document downloads. Speed and ETA require enough samples and a known total for ETA. Failed saves can be retried. | Large native document uploads count encrypted bytes read by HTTP. This is not server acknowledgement. Buffered uploads remain indeterminate on the network. No live transfer validation yet. Cancelling an export can leave an underlying fetch in progress. |
| Linux | Branded tray artwork and background notification dispatch. | Linux compilation, desktop integration, notification actions and delivery while a window is open need verification. |

## 1.5.2 release • remaining installed-app checks

| Feature | State | Scope and remaining checks |
|-|-|-|
| Document picker, file drop and paste | 🟡 | Desktop file clipboard items bypass text insertion. Plain text paths stay text. Web file paste uses the document listener and depends on browser support. Check OS clipboard formats and mixed batches on each platform. |
| Attachment review | 🟡 | Preview supported images, inspect names and sizes, remove items or add one caption to the first remaining file. Offline confirmation keeps the selection. Check keyboard focus and both themes in the installer. |
| Per-file progress | 🟡 | Up to three active attempts. Rings show measured bytes when available and activity otherwise. Cancellation is possible before message submission. Retry confirmed failures individually. Check uncertain sends on the phone first. No persistent queue. |
| Limits | 🟡 | Desktop documents including APKs up to 2 GiB each. Above 64 MiB the app holds the selected file open and needs temporary disk space for staging and encryption. Web and buffered files share a 64 MiB selection budget. The window accepts up to 128 pending items and 128 MiB of buffered source data across batches. Large downloads still use the existing memory-backed path. Copies and decoded images can use additional memory. |
| Message menu and pins | 🟡 | Reactions, bulk actions, stars and timed message pins. Verify phone sync, expiry and group permissions on linked devices. Labs chat pins remain local. |
| Desktop navigation | 🟡 | Escape can close a chat. Check restored window bounds on multiple monitors. |
| Theme gallery | 🟡 | Local favourites and up to five distinct recent themes. Check persistence after an installed restart. |
| Hindi and Portuguese | 🟡 | Expanded Labs and attachment translations. Review clipping, input and fallback on devices. |
| Browser audio | 🟡 | The lifecycle test uses synthetic input. Physical microphone permissions and fallback still need hardware checks. |

## Contacts and devices

| Feature | State | Notes |
|-|-|-|
| Names synced from the phone | ✅ | From history sync and push names |
| Phone number for a privacy-ID (`@lid`) contact | 🟡 | Shown in Contact info once WhatsApp has shared the mapping with this account. Otherwise WhatsApp hides it from linked devices 🔒 |
| Search contacts by name or number | ✅ | New chat / Share contact picker |
| Message a number without saving it | ✅ | New chat → type the number |
| Contact info: media strip, counts, docs | ✅ | Newest four photos and videos, open full screen |

## Chat experience

| Feature | State | Notes |
|-|-|-|
| Attach menu (Document, Photos & videos, Camera, Audio, Contact, Poll, New sticker) | ✅ | Tried in the app |
| Photo editing: rotate, crop, Standard / HD | ✅ | Unit tested; HD keeps up to 4096 px |
| Camera photo | 🟡 | Uses the Settings camera preview; needs a webcam to try |
| Polls (create, vote, change or take back a vote, see who voted) | 🟡 | Creating uses WhatsApp's own poll message; tried up to the composer. Votes are kept and counted; earlier ones are asked for from the phone, which is not tried yet; unit tested |
| Contact cards | 🟡 | vCard with `waid`; unit tested |
| Scheduled messages | 🟡 | Sent by the background service; survives restarts; no duplicates (removed once accepted) |
| Recurring scheduled messages | ✅ | Daily, weekly, monthly; unit tested |
| Message sounds on Linux and macOS | 🟡 | 1.5.1: Velo's own chime, volume and on/off in Settings; respects GNOME Do Not Disturb and the per-app Sound switch. Needs a check on real hardware |
| Incoming calls ring on Linux and macOS | 🟡 | 1.5.1: same ringtone path as Windows. Needs a check on real hardware |
| Start at sign-in on Windows | 🟡 | Starts the background service, or the window as well when chosen. Off when Task Manager switched it off, and repaired when Velo was moved; unit tested, needs a real sign-in |
| Start at sign-in on Linux | 🟡 | 1.5.1: an autostart entry for the background service. macOS ⬜ |
| Personal / Unread / Groups / Archived filters | ✅ | Favourites (synced) not yet ⬜ |
| Text selection inside a message | ✅ | Existing rich-text selection |
| Message and reaction animations, motion levels | ✅ | Off / Minimal / Balanced / Expressive |
| Full chat-bubble redesign | ⬜ | Polished in places; no full redesign in 1.5 |
| Loading skeletons | ⬜ | |

## Media

| Feature | State | Notes |
|-|-|-|
| Media hub (all chats): photos, videos, stickers | ✅ | Files → Media; search by chat |
| Documents across all chats, by name | ✅ | Files → Files, from the search index |
| Fullscreen viewer, zoom, keyboard navigation | ✅ | Existing viewer |
| Videos and GIFs in the fullscreen viewer | ✅ | Seek, volume, full screen; Space or K plays, arrows seek, M mutes, Page Up and Page Down change item |
| Save to Downloads, Save as, open, show in folder | ✅ | |
| Batch selection and download | ⬜ | |
| Native previews for DOCX / XLSX / PPTX | ⬜ | Opens in the system app instead |

## Voice

| Feature | State | Notes |
|-|-|-|
| "Microphone could not be opened" / "Could not prepare that audio" | 🟡 | Fixed at the cause: a default device Windows won't activate. Velo now tries your chosen device, then the default, then every other one. Needs the failing setup to confirm |
| Choose microphone and speakers | ✅ | Settings → Audio & video also applies to voice notes. During a call, hover over the microphone or click either arrow to switch microphone or speaker. Live hardware verification pending. |
| Waveform, duration, 1× / 1.5× / 2× | ✅ | |
| Pause and resume while recording | ✅ | |
| Voice typing in the message box, offline | 🟡 | One download, about 560 MB, the first time. 19 languages by name, others by detection. Needs a processor with AVX2 on Intel and AMD. Not in the browser. Tried with recorded speech; real microphones on Windows and macOS pending |
| Voice-note transcription (Whisper, offline) | ⬜ | Needs an optional model download and a speech engine; not in 1.5 |

## Language

| Feature | State | Notes |
|-|-|-|
| Hindi interface | ✅ | Everyday strings translated; the rest fall back to English |
| Devanagari rendering and input | 🟡 | Uses the system's Devanagari font |
| Translating messages | ⬜ | |

## Velo Labs

| Feature | State | Notes |
|-|-|-|
| Master switch, per-feature switches, reset | ✅ | All off by default |
| Ghost mode: no read receipts | ✅ | The unread count still clears on every device; reading on the phone still sends them |
| Ghost mode: no typing indicator | ✅ | |
| Freeze last seen, hide online | ✅ | From Velo: it never comes online, so it never moves last seen. The phone still shows you online when you use it |
| Blue ticks once you reply | ✅ | |
| View deleted messages and statuses | ✅ | Only deletions that arrive while it is on, for content Velo had received; your own deletions still wipe |
| Allow chats through Focus | ✅ | |
| Hide call buttons | ✅ | |
| Sender's device beside the time | 🟡 | Android, Apple or a computer, from the shape of the message ID. Not official: an unknown shape shows nothing |
| New in 1.8.1: several accounts, earlier poll votes, sticker reactions, replies to announcements, status replies and likes, blocking, Velo's own Windows notifications | 🟡 | Each has its own switch. Tested with made-up chats, not on a real account |
| Focus mode, quiet hours | ✅ | Unit tested; badges still count |
| Unlimited pins (local) | ✅ | Only this computer sees them |
| Hidden chats | ✅ | Shown again from Labs |
| PIN for the hidden-chats list | ✅ | Salted hash; hiding is still not encryption |
| Auto-reply | ⬜ | The `autoreply` example plugin does this today |
| Anti-view-once, hide forwarded label | ⬜ | Not offered |
| Theme gallery | ✅ | 29 themes, see Appearance |

## Platforms

| Feature | State | Notes |
|-|-|-|
| Windows installer, portable, in-app updates | ✅ | |
| Linux .deb / .rpm / Arch .pkg.tar.zst / tarball, in-app updates | ✅ | Verified on Ubuntu 22.04 / 24.04, Debian 12, Fedora, and Arch Linux (`archlinux:latest`, run `50640718156`); release `.pkg.tar.zst` ships after `1.7.0` |
| macOS Apple Silicon .app / .dmg | 🟡 | Native arm64, ad-hoc signed, started in CI. Not notarised: right-click → Open the first time |
| macOS in-app updates | ⬜ | |

## Calls

| Feature | State | Notes |
|-|-|-|
| Incoming / outgoing screens, round buttons | ✅ | |
| Microphone, speaker, ringtone choice | ✅ | |
| Ringtone stutter | ✅ | Fixed in 1.3 |
| Group video | ⬜ | Drawn but not reachable |
