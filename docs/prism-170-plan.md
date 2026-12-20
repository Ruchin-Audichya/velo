# Velo 1.7.0 • Project Prism

## First minute

A returning user should see the current connection step, then their chats. Someone linking a phone should immediately know what to do and which code to scan. Both flows should use the same Velo mark, typography, and theme. Avoid fabricated sync percentages, delayed entry animations and an extra welcome click.

| Priority | Experience | Acceptance check |
|---|---|---|
| 1 | A branded startup card over a quiet theme gradient, with real loading, connecting and syncing states | Capture all three states in light and dark. Reduced motion keeps the active step identifiable. |
| 1 | A two-column phone linking card, numbered steps beside a framed QR, phone code beneath, expiry and returning-user access preserved | Stack on small screens. Keep the quiet zone white, never log credentials, verify on real devices only with permission. |
| 2 | Returning-user recovery with last successful sync, retry, offline history and a link to connection diagnostics | Show a delay message only after a measured wait. Never fabricate a timestamp or prompt to relink on a routine outage. |
| 2 | Optional quick setup after linking for language, theme, text size and notification privacy | Skip in one action. Preserve every setting on upgrade. |
| 2 | Unobtrusive release highlights accessible from Help | Avoid interrupting the first conversation or a call. |

## Everyday work

| Priority | Feature | Acceptance check |
|---|---|---|
| 1 | A continuous left sidebar with soft selection, consistent icon spacing and no boxed edges | Keep the resize target, unread counts, focus indicators and selected chat visible across themes and window sizes. |
| 1 | One-click photo download, opening the image itself into the viewer | Saving must not open the viewer. Opening must not export a file. No thumbnail exports. |
| 1 | Viewer actions for Copy image, Copy caption, Download and Save as, including keyboard shortcuts | Copy exact full-resolution image bytes and plain caption separately. The currently displayed item owns each action. |
| 1 | Text selection, direct Copy text on mixed messages and Copy link next to Open | Keep paragraph breaks, emoji, Hindi and RTL text. Keep editor shortcuts inside the editor. |
| 1 | Soft previews while photos and video posters await download, a file size when known and a retry action on failed viewer downloads | Blur only a preview. Save and copy the original. Do not duplicate a download when opening a photo during export. |
| 1 | Wheel zoom at the pointer, double-click between fitted size and 2×, drag to pan, 1× reset and controls up to 8× | Keep the pointer anchor fixed, clamp panning, reuse decoded pixels and reset on item change. |
| 1 | Immediate local name and number search while message history waits for typing to settle | Check Unicode, self chats, hidden chats and community context. Compare row creation before and after filtering on the same data. |
| 1 | A floating rounded composer, unified button shapes, smoother edges and distinct send and receive motion | Respect reduced motion, preserve the input target and keep historical and duplicate messages still. |
| 1 | Lagoon Fold, Orchid Silk, Alpine Dawn, Pacific Mist, Solar Bloom and Lunar Eclipse | Ship full-size backgrounds with matching small picker thumbnails. Test offline decoding and theme changes. |
| 2 | Optional thumbnail strip, actual-pixel view and a distraction-free mode | Bound decoded memory and hide controls on request. |
| 2 | File transfer shelf with retry, cancel, reveal in folder, speed and progress | Only show measured progress. Switching chats never redirects a download or writes an unrelated file. |
| 2 | Search chips for sender, date, links, files and unread, plus jump back to the previous scroll position | Show which history was searched and preserve the query during navigation. |
| 2 | Draft recovery per account and conversation, with paste-as-plain-text and undo before sending attachments | Private drafts stay local. Account switching never exposes another account’s draft. |
| 3 | Quoted reply navigation, saved-message collections and an optional compact reading layout | Recover the exact message after navigation and explain missing or deleted content. |
| 3 | Microphone level preview, speaker routing, mute shortcut and device-disconnect recovery | Verify with two physical devices, an active call and denied permissions. Never turn on a microphone without an explicit action. |
| 3 | Privacy controls for hiding notification previews and blurring the conversation when inactive | Restore focus and keyboard navigation on return. Never reveal content while locked. |

## Quality and release

Keep the existing Prism checkpoints for composition, automatic graphics quality, motion, performance and release validation. Measure launch and idle costs against the released build. Keep opaque and reduced-motion modes independent. Review narrow and high-DPI windows, keyboard-only use, mixed scripts, long captions and offline media. Test upgrades from both an idle and a running client on disposable GitHub runners. Preserve the existing profile and published packages. No 1.7.0 publication before approval.

This document describes planned behavior. Track implementation and evidence separately in the handoff.
