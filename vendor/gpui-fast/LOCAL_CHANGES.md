# Velo changes to gpui-fast

Source is the Apache-2.0 crates.io release 0.1.13 from Longbridge. The root
lockfile governs the build. The original license is in LICENSE.

Everything here is about right-to-left text (Arabic, Hebrew, Urdu, Persian):

- src/text_system/bidi.rs wraps a paragraph in reading order, shapes each row
  in the paragraph's direction and joins the rows into one line. Upstream cuts
  the shaped paragraph from left to right, which puts its last words first.
- src/text_system/line_layout.rs calls it for text that holds such letters,
  keeps glyphs in visual order whatever order the shaper answered in, and
  answers caret positions in reading order. Other text takes upstream's path.
- src/text_system/line.rs finds the style of a glyph that comes after a later
  one, and starts a wrapped underline or background where an aligned row starts.
- src/elements/text.rs and src/fast/ remember the alignment, so a click on
  right-aligned text finds the character under the pointer.

vendor/gpui-fast-windows places each DirectWrite run where DirectWrite says.
When upgrading, run the tests in bidi.rs and Velo's right-to-left tests on
Windows, macOS and Linux.
