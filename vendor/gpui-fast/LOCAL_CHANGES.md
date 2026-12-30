# Velo changes to gpui-fast

Based on Longbridge's Apache-2.0 release 0.1.25 from crates.io, SHA-256
`3e92d16cd2805572bc5085c93439be1d418f01ef1b328a596a3e495d04a785ed`.
The root lockfile governs the build. The original license is in LICENSE.

## Right-to-left text

Upstream now wraps bidirectional text in reading order. Velo also shapes
each wrapped row with its own direction markers so neutral characters at
a row edge keep their context. Use only one wrapping pass per paragraph.

- src/text_system/bidi.rs wraps a paragraph in reading order, shapes each row
  in the paragraph's direction and joins the rows into one line. After
  removing the direction markers, it rebuilds the ShapedGlyphs order metadata.
- src/text_system/line_layout.rs calls it for text that holds such letters,
  keeps glyphs in visual order whatever order the shaper answered in, and
  answers caret positions in reading order. Other text takes upstream's path.
- src/text_system/line.rs finds the style of a glyph that comes after a later
  one, and starts a wrapped underline or background where an aligned row starts.
- src/elements/text.rs and src/fast/ remember the alignment, so a click on
  right-aligned text finds the character under the pointer.

## Sliding one part of the window out while another slides in

- src/fast/glide.rs moves what is already painted: a `Glide` draws its content
  away from its resting place, beside a `Still` of what the last frame drew
  there. Nothing is built, laid out or painted again for it.
- src/fast/rounded_clip.rs has the scope as a `ClipOperation`, and
  src/fast/rounded_clip_scene.rs applies the move where it already puts the
  finished scene together. Paint operations keep the resting places.
- src/scene.rs and src/fast/composition.rs carry the glides along on replay.
- `Window::drop_image` waits with an image that a still may show.

## Right-to-left windows

- src/fast/mirror.rs has `set_right_to_left`. While it is on, src/fast/taffy.rs
  gives Taffy its right-to-left direction and swaps left and right insets,
  margins, padding and borders. src/style.rs, src/fast/rounded_clip.rs, img.rs,
  list.rs and uniform_list.rs swap the same edges and corners when they paint,
  src/fast/text_style.rs starts text nobody aligned at the right, and svg.rs
  turns icons that point sideways. `left_to_right` leaves one element as it is.
  Boxes that scroll sideways stay left to right. The flag is part of the layout
  fingerprint, so changing it lays out every kept node again.

## List placement

- src/elements/list.rs has `ListState::placed_items`, the rows in the viewport
  with the places the last layout gave them, also while the list rests at its
  end. The sender's picture beside a run of messages is placed by it.

vendor/gpui-fast-windows places each DirectWrite run where DirectWrite says.
When upgrading, run the tests in bidi.rs and Velo's right-to-left tests on
Windows, macOS and Linux.

## Wheel scrolling

- src/fast/wheel_turn.rs has `WheelHandler`, a global that is asked what a
  turn of the wheel does, and `ScrollTarget`, the list or element under the
  pointer, which can be moved in later frames. src/elements/div.rs and
  src/elements/list.rs offer a turn in lines to it before they move by it.
  Steps reuse the platform's ListWheelScroll path. Page and pixel events
  continue through GPUI unchanged. The spring is Velo's own.
