# Desktop emoji and PDF checks

These checks apply to the development build after 1.7.0. Use a synthetic profile. Never use a private chat for screenshots or performance fixtures.

## Emoji

Open the composer picker and the **+** button in a message's reaction strip. Try these checks in both places.

- Search for `feeling low`, `khush`, `प्यार`, `saudade`, `भारत` and `woman dark skin tone`. Confirm that results include the relevant emotion, flag or sequence. Clear the input to return to the full list.
- Move down into results, use arrow keys and press Enter. Composer selection should insert one emoji without sending the draft. A reaction should target the original message. Escape should dismiss the picker. Repeat with an active IME composition.
- Pick two different emoji, repeat the first, and inspect Recent and Top. Rankings live in memory during the session. Scroll through Flags to the end. Inspect missing glyphs on older operating systems. Arch users can install `noto-fonts-emoji` for color glyphs.

## PDF

Use a multi-page PDF with a unique word on its last page, a scanned document, a corrupt attachment and a non-PDF attachment.

- Use Open on a received PDF before saving it. Confirm that the transfer can be cancelled, switching chats prevents an unexpected window, and reopening the cached file needs no second download.
- Open the same PDF from Downloads. Verify thumbnails, previous/next, keyboard paging, zoom, drag to pan, F11 and Escape. Search for the unique word and check the page number. Use Select text and copy a short selection. A scan without a text layer should not invent text.
- Save a copy and compare the bytes. Check that an existing file cannot be overwritten. Verify that the external viewer requires an explicit action and that a mismatched file extension cannot launch an executable through PDF preview.
- Check the failure state for corrupt and oversized input. Close the window during a search. Verify that the worker exits and that the chat remains usable. Repeat on Windows, Linux and macOS.

Run the GUI tests with `cargo test -p velo-gui --all-features`. On Windows, the existing ignored synthetic desktop fixture accepts `VELO_REVIEW_EMOJI` as a mood query for visual checks.
