# Velo changes to gpui-fast-windows

Source is the Apache-2.0 crates.io release 0.1.13 from Longbridge, checksum
088654835f1408e1aaa79afcc316530461a14fa1c4e543d47b1881b6ced63f19.
The root lockfile governs the build. The original license is in LICENSE.

The optional prism feature adds a renderer-owned D3D11 scratch texture in
src/prism.rs. src/gpui_windows.rs exports the registration API. The normal
frame loop in src/fast/frame.rs splits quad batches at registered brushes,
copies the visible target region, binds pixel shader slot 14 only during that
draw and clears scratch after use. src/fast/rounded_clip_shader_build.rs
enables the extra shading in src/shaders.hlsl in both debug and release.
src/fast/composition.rs drops an unused import.

This prototype matches registered gradient values on the UI thread. Equal
brushes share the effect. Worker threads, tiles, graphics debugger capture,
allocation failures and requests above the 8 MiB scratch budget use ordinary
GPUI shading. Replace the registration table when GPUI provides a first-class
ordered backdrop primitive. Revalidate shader slot assignments, rounded clip
generation, target formats, device reset and replay before any upgrade.

Windows file copy uses a window owner and CF_HDROP for ExternalPaths. The
file_list tests use DragQueryFileW on synthetic paths in memory. Recheck
Explorer paste and combined text and file formats when upgrading GPUI.

src/direct_write.rs lays a right-to-left paragraph out in its own direction,
starts every glyph run at the baseline origin DirectWrite gives and lets
odd-level runs grow leftwards. Upstream adds advances up from the left, which
reverses Arabic. It needs `reads_right_to_left` from vendor/gpui-fast.

`direct_write_text_system` hands tests the real shaper without a window.
