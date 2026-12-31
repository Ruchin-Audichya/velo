# Velo 2.0: where it stands

Working file for "Twelve Grapes" (called "The Engine Update" until 31 December). Velo goes from 1.8.1 straight to 2.0. Nothing here is released. Last changed 30 December 2026.

## Done

| Part | Commit |
| --- | --- |
| Settings with search, About and support | 6c4a5ff |
| Calls prepared for 1.8.2 | 400b0d5 |
| Room for a person's own messages during a sync (#143) | 3785bc1 |
| Voice messages as text, sticker maker, one picker | 8fc51cd |
| Chimes, macOS menu bar logo, opt-in problem report | 47ad142 |
| Right-to-left window, language of the computer | 1d017a1 |
| Own drawings and What's New | 2f7953b |
| Seven languages, Hindi's main screens | d447eb0 |
| One refused write no longer stops the rest (#143) | f31ae06 |
| Reasons for messages and calls that did not go out | 4d7d4ba |
| Readme, changelog, licence notices | 44ecf17 |
| whatsapp-rust 0.9.0 and the migration ledger | f8fd532 |
| Connecting mark in eight steps | bf51d38 |

## Issues and pull requests

| Number | State | What was done |
| --- | --- | --- |
| #157 keyboard shortcuts page | Fixed | A page in Settings |
| #136 macOS menu bar logo | Fixed, not seen on a Mac | Logo with grey, colour and badge |
| #143 cannot send | Partly addressed | Two causes removed, each with a test. The reporter still had it on 1.8.1 and has to confirm |
| #38 messages do not sync | Needs information | Saving is sturdier. The reporter gave no steps |
| #44 list of improvements | Partly addressed | Emoji, GIF and sticker panel. Open, in the reporter's order: translation, keeping a status longer, reposting |
| #139 list of improvements | Partly addressed | Panel, sticker maker, message menu, cleaner surfaces. Tabs for chats are not planned |
| #118 long drafts | Reproduced and measured | Resizing is fast. Typing in a very long draft costs about 15 ms a letter. Missing fonts make it slower, and that is upstream |
| #112 testing | Open | Waits for people who test |
| #146, #153 to #156 | Left to contributors | Starter issues |
| #152 languages | Partly addressed | Drafts. Each needs a native speaker |
| #133, #134, #142, #148, #149 | Merged | Joined in #151 |
| #150 support link | Merged | |

## Dependencies

| | In 1.8.1 | In 2.0 | Newest seen | Decision |
| --- | --- | --- | --- | --- |
| GPUI Fast | 0.1.13 | 0.1.25 | 0.1.25 | Keep. Velo's patches for lists, right-to-left text and Windows drawing are written for it. Official GPUI (0.3.0) would be a port, not an update, and one program cannot use both |
| GPUI Kit (EggFine's "Eggyolk") | revision b90316b4 | 1.2.0 | 1.2.0 | Taken, in #135 by EggFine |
| whatsapp-rust | 0.7.0 (aab35eb) | 0.9.0 | main, 449 commits later | A tagged version, not main. Fixes for reconnecting, syncing and sending |
| diesel | 2.3 | 2.4.1 | 2.4.1 | Taken |

Velo carries patches in `vendor/` for GPUI Fast, its Windows and D3D11 parts and `phonenumber`. They stay: wheel and list behaviour, right-to-left layout, Prism.

Run `python3 packaging/generate-notices.py` after a change to `Cargo.lock`.

### Two migrations changed their version

Velo and whatsapp-rust keep their tables in one file, and diesel keeps one ledger for both. Velo 1.8.1 had `2026-12-13-000000` and `2026-12-14-000000`. So does the library since 0.9. `velo_chat_store::free_library_versions` renames Velo's in an existing ledger before the library opens the file. The test `velo_and_the_library_share_no_migration_version` fails if it happens again.

## Performance

Linux with software graphics only, 1.8.1 against 2.0: the same time to start, 71% less processor time on the connecting screen, 64% less with a chat open and nothing happening, and 22 to 24 MiB more memory in the window. Numbers and reasons are in [benchmarks](benchmarks.md#velo-20-and-181-on-linux). Windows needs a run on a real computer before anything is claimed for it.

## Platforms

| | Built | Automated tests | Opened | On a real computer with an account |
| --- | --- | --- | --- | --- |
| Linux x86_64 | Yes | Yes | Yes, software graphics, made-up chats | No |
| Windows x86_64 | On GitHub | On GitHub | Package check on GitHub | No |
| macOS Apple silicon | On GitHub | On GitHub | Package check on GitHub | No |

## Not done, not proven

- Nothing in 2.0 has been tried on a real WhatsApp account. First to check: linking, sending, receiving, a large first sync, voice and video calls, several accounts.
- whatsapp-rust 0.9 can offer post-quantum keys to WhatsApp. That path has only the library's own tests behind it.
- Reading voice messages has not been run with the real model and real speech.
- All languages except English and Portuguese need a native speaker. Rarer sentences still show in English.
- The window's memory was seen to grow over an hour in 1.8. The cause is still not known.
- No picture is offered in "HD" for calls, because it has not been measured.
- Going back from 2.0 to 1.8.1 has not been tested.
- The Mac app has only an ad hoc signature, and Windows Setup has no certificate.

## Builds

Packages of bf51d38 on GitHub: [Windows](https://github.com/Ruchin-Audichya/velo/actions/runs/52687497243), [macOS](https://github.com/Ruchin-Audichya/velo/actions/runs/52687518210), [Linux](https://github.com/Ruchin-Audichya/velo/actions/runs/52687520812). They are for testing. A release is built again from its own commit.

## Before a release

1. All checks and packages green on the release commit.
2. A real account on Windows for a day, on a copy of the data folder.
3. Ruchin says yes to publishing 2.0.
