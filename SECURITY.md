# Security

## Reporting a vulnerability

Please don't open a public issue for a security problem. Use GitHub's
**[private vulnerability reporting](https://github.com/Ruchin-Audichya/velo/security/advisories/new)**
for this repository instead. Include what you found, how to reproduce it, and
what an attacker could do with it. You'll get a reply as soon as possible, and
credit in the release notes if you'd like it.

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
- **Logs** leave out phone numbers and your home folder path.

## Network

Velo talks to WhatsApp's servers, to WhatsApp's media servers, and to
`api.github.com` / `github.com` for the update check. The update check sends
nothing about you, and an update is only installed if it comes from this
repository's releases and matches its published SHA-256 checksum. A sticker
pack added from a link is fetched from the link you paste.

## Unofficial client

Velo isn't affiliated with WhatsApp or Meta. Using an unofficial client may
lead WhatsApp to restrict an account, and no setting in Velo changes that.
