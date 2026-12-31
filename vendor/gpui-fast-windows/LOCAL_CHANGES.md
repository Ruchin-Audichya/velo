# Velo changes to gpui-fast-windows

Based on Longbridge's Apache-2.0 release 0.1.25 from crates.io, SHA-256
`d8c143909bd85d2f78eaec5af72e6cfa4426cd04c3e94bb581c134129336a775`.
The root lockfile governs the build. The original license is in LICENSE.

The `prism` feature forwards to [gpui-fast-d3d11](../gpui-fast-d3d11/LOCAL_CHANGES.md).
The platform crate re-exports its registration API for existing callers.

Windows file copy uses a window owner and CF_HDROP for ExternalPaths. The
file_list tests use DragQueryFileW on synthetic paths in memory. Recheck
Explorer paste and combined text and file formats when upgrading GPUI.

A copied picture also goes out as CF_DIB (src/clipboard_dib.rs), because Paint,
Word and others paste a bitmap and never look for PNG or JFIF.

DirectWrite in 0.1.25 already positions bidi runs from their baseline
origins. Velo keeps the native implementation and uses its `text_system()`
entry point in tests.

src/emoji_fallback.rs draws the emoji that Segoe UI Emoji lacks from a Noto
Color Emoji the app adds with `add_fonts`. src/direct_write.rs asks it for the
fallback whenever fonts are added, and measures and draws that font's PNG
glyphs through it, because DirectWrite sees no outline in them. The windows
crate needs Win32_Graphics_Direct2D_Common for the type of a PNG's size.

`fast/text_format_cache.rs` installs that fallback when a font has no
explicit fallback chain. Adding fonts resets the format cache.
`direct_write.rs` enables bitmap glyph detection and uses the PNG path
both for raster bounds and for the pixels.
