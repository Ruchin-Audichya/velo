# Security

## Reporting a vulnerability

Keep vulnerability details private. If GitHub offers **Report a vulnerability** on the
[Security page](https://github.com/Ruchin-Audichya/velo/security), use it. Otherwise,
ask the maintainer for a private reporting channel in [Discussions](https://github.com/Ruchin-Audichya/velo/discussions)
without describing the issue. Share only synthetic reproduction data. Never attach a
session database, QR code, invite link, message export or access token.

## What Velo keeps, and where

- **Your WhatsApp session** (keys, device identity) and **your message
  history** are in one local SQLite database: `%LOCALAPPDATA%\velo` on
  Windows, `~/.local/share/velo` on Linux and macOS. They never leave your
  computer except to talk to WhatsApp, end-to-end encrypted, as a linked
  device.
- **Velo Labs settings, reminders, quick replies, scheduled messages and
  sticker packs** are plain files in the same folder.
- **View deleted content** (Velo Labs) keeps, on this computer only, what
  others delete for everyone while it is on. Turning it off hides it again;
  `velo-cli messages purge` wipes it for good.
- **The hidden-chats PIN** is stored as a salted hash, never in clear.
- **Hidden chats are hidden, not encrypted.** Hiding keeps a chat out of the
  list on this computer; it doesn't encrypt anything.
- **Logs** can contain identifying details. Review and redact them before sharing.

## Network

Velo talks to WhatsApp's servers, to WhatsApp's media servers, and to
`api.github.com` / `github.com` for the update check. The update check sends
nothing about you, and an update is only installed if it comes from this
repository's releases and matches its published SHA-256 checksum. A sticker
pack added from a link is fetched from the link you paste. An outgoing
link preview can also contact the destination site. Disable previews in
Settings → Privacy to avoid that request. Voice typing needs an initial
model download. Treat a published checksum as an integrity check, not
proof of publisher identity.

To check that a download was published by this repository, use the
[GitHub CLI](https://cli.github.com/):
`gh attestation verify FILE --repo Ruchin-Audichya/velo`. Releases up to 2.0.0
have no attestation. Velo's own updater doesn't check it.

## Unofficial client

Velo isn't affiliated with WhatsApp or Meta. Using an unofficial client may
lead WhatsApp to restrict an account, and no setting in Velo changes that.
