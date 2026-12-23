//! Velo: laying out lines that hold right-to-left text.
//!
//! Upstream shapes a whole paragraph and then cuts the result into rows from
//! left to right. That is the reading order of English. For Arabic the left
//! end is where the paragraph *stops*, so its last words came first. Here
//! the text is cut into rows as it is read, and each row is shaped alone.
//! The rows are then joined into one line whose boundaries fall between them,
//! which is what everything that paints or measures a wrapped line expects.

use super::{FontRun, LineLayout, LineWrapper, ShapedGlyph, ShapedRun, WrapBoundary};
use crate::{Pixels, px};
use smallvec::SmallVec;
use std::ops::Range;

/// Marks that settle a paragraph's direction without drawing anything.
const RIGHT_TO_LEFT_MARK: &str = "\u{200F}";
const LEFT_TO_RIGHT_MARK: &str = "\u{200E}";

fn is_right_to_left(c: char) -> bool {
    matches!(c,
        '\u{0590}'..='\u{08FF}'
        | '\u{200F}' | '\u{202B}' | '\u{202E}' | '\u{2067}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}'
        | '\u{10800}'..='\u{10FFF}'
        | '\u{1E800}'..='\u{1EFFF}')
}

/// Whether any of `text` is written from right to left.
pub(crate) fn contains_right_to_left(text: &str) -> bool {
    // Every such character starts with a byte from 0xD6 up, which most text
    // never holds.
    text.bytes().any(|byte| byte >= 0xD6) && text.chars().any(is_right_to_left)
}

/// Whether a paragraph reads from right to left, which its first letter
/// decides. Digits, punctuation and emoji take either direction.
pub fn reads_right_to_left(text: &str) -> bool {
    text.chars().find_map(direction).unwrap_or(false)
}

/// Whether a letter reads from right to left. `None` for what has no
/// direction of its own.
fn direction(c: char) -> Option<bool> {
    match c {
        '\u{200F}' => Some(true),
        '\u{200E}' => Some(false),
        c if c.is_alphabetic() => Some(is_right_to_left(c)),
        _ => None,
    }
}

/// Put a line's glyphs in the order they are seen, left to right.
///
/// Some shapers answer in reading order, and everything that walks a line
/// expects the next glyph to be to the right.
pub(crate) fn sort_visually(layout: &mut LineLayout) {
    let glyphs = || layout.runs.iter().flat_map(|run| run.glyphs.iter());
    if glyphs()
        .zip(glyphs().skip(1))
        .all(|(a, b)| a.position.x <= b.position.x)
    {
        return;
    }
    let mut glyphs: Vec<_> = std::mem::take(&mut layout.runs)
        .into_iter()
        .flat_map(|run| {
            run.glyphs
                .into_iter()
                .map(move |glyph| (run.font_id, glyph))
        })
        .collect();
    glyphs.sort_by(|(_, a), (_, b)| f32::from(a.position.x).total_cmp(&f32::from(b.position.x)));
    for (font_id, glyph) in glyphs {
        match layout.runs.last_mut() {
            Some(run) if run.font_id == font_id => run.glyphs.push(glyph),
            _ => layout.runs.push(ShapedRun {
                font_id,
                glyphs: vec![glyph],
            }),
        }
    }
}

/// One shaped unit of text: where it starts in the text, and the room it has.
#[derive(Clone, Copy, Debug)]
struct Cluster {
    index: usize,
    left: Pixels,
    right: Pixels,
}

/// The clusters of a visually ordered line, from left to right.
fn clusters(layout: &LineLayout) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    for glyph in layout.runs.iter().flat_map(|run| &run.glyphs) {
        let x = glyph.position.x;
        match clusters.last_mut() {
            Some(last) if last.index == glyph.index => {}
            last => {
                if let Some(last) = last {
                    last.right = x;
                }
                clusters.push(Cluster {
                    index: glyph.index,
                    left: x,
                    right: layout.width.max(x),
                });
            }
        }
    }
    clusters
}

/// Whether a line was laid out with anything running right to left.
pub(crate) fn has_descending_indices(layout: &LineLayout) -> bool {
    let indices = || {
        layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.index))
    };
    indices().zip(indices().skip(1)).any(|(a, b)| b < a)
}

/// Clusters in reading order, each with whether it runs right to left.
fn reading_order(layout: &LineLayout) -> Vec<(Cluster, bool)> {
    let mut clusters = clusters(layout);
    clusters.sort_by_key(|cluster| cluster.index);
    let mut out: Vec<(Cluster, bool)> = Vec::with_capacity(clusters.len());
    for (ix, cluster) in clusters.iter().enumerate() {
        // A neighbour that touches this one tells the direction; across the
        // seam between two directions nothing touches in reading order.
        let touches = |a: Pixels, b: Pixels| (a - b).abs() < px(0.01);
        let next = clusters.get(ix + 1);
        let previous = ix.checked_sub(1).map(|ix| &clusters[ix]);
        let right_to_left = next.is_some_and(|next| touches(next.right, cluster.left))
            || (!next.is_some_and(|next| touches(next.left, cluster.right))
                && previous.is_some_and(|previous| touches(previous.left, cluster.right)));
        out.push((*cluster, right_to_left));
    }
    out
}

/// Where the caret stands before the character at `index`: against the
/// character that was read last, on the side reading left it.
pub(crate) fn caret_x(layout: &LineLayout, index: usize) -> Pixels {
    let order = reading_order(layout);
    let read = order.partition_point(|(cluster, _)| cluster.index < index);
    match read.checked_sub(1) {
        Some(last) => match order[last] {
            (cluster, true) => cluster.left,
            (cluster, false) => cluster.right,
        },
        None => match order.first() {
            Some((cluster, true)) => cluster.right,
            Some((cluster, false)) => cluster.left,
            None => Pixels::ZERO,
        },
    }
}

/// The caret position closest to `x`.
pub(crate) fn closest_index(layout: &LineLayout, x: Pixels) -> usize {
    let order = reading_order(layout);
    let distance = |cluster: &Cluster| {
        if x < cluster.left {
            cluster.left - x
        } else if x > cluster.right {
            x - cluster.right
        } else {
            Pixels::ZERO
        }
    };
    let Some((ix, (cluster, right_to_left))) =
        order.iter().enumerate().min_by(|(_, (a, _)), (_, (b, _))| {
            f32::from(distance(a)).total_cmp(&f32::from(distance(b)))
        })
    else {
        return 0;
    };
    let left_half = x < (cluster.left + cluster.right) / 2.;
    if left_half == *right_to_left {
        order.get(ix + 1).map_or(layout.len, |(next, _)| next.index)
    } else {
        cluster.index
    }
}

fn runs_within(runs: &[FontRun], range: Range<usize>) -> SmallVec<[FontRun; 4]> {
    let mut start = 0;
    let mut out = SmallVec::new();
    for run in runs {
        let end = start + run.len;
        let len = end.min(range.end).saturating_sub(start.max(range.start));
        if len > 0 {
            out.push(FontRun {
                len,
                font_id: run.font_id,
            });
        }
        start = end;
    }
    out
}

/// Shape one row the way it stands in its paragraph.
///
/// A row that happens to begin with an English word would otherwise be laid
/// out as English, with the Arabic after it on the wrong side. Punctuation at
/// either end takes its place from the letters around it, one of which may be
/// on the next row: the slashes of an address broken after `https://`.
fn shape_row(
    text: &str,
    runs: &[FontRun],
    range: Range<usize>,
    right_to_left: bool,
    shape: &dyn Fn(&str, &[FontRun]) -> LineLayout,
) -> LineLayout {
    let row = &text[range.clone()];
    let mark = |right_to_left: bool| {
        if right_to_left {
            RIGHT_TO_LEFT_MARK
        } else {
            LEFT_TO_RIGHT_MARK
        }
    };
    let mut before = String::new();
    let mut after = "";
    if row.starts_with(|c| direction(c).is_none())
        && let Some(previous) = text[..range.start].chars().rev().find_map(direction)
    {
        before.push_str(mark(previous));
    }
    if row.ends_with(|c| direction(c).is_none())
        && let Some(next) = text[range.end..].chars().find_map(direction)
    {
        after = mark(next);
    }
    if reads_right_to_left(&format!("{before}{row}{after}")) != right_to_left {
        before.insert_str(0, mark(right_to_left));
    }
    let mut runs = runs_within(runs, range);
    if let Some(first) = runs.first_mut() {
        first.len += before.len();
    }
    if let Some(last) = runs.last_mut() {
        last.len += after.len();
    }
    if runs.is_empty() || (before.is_empty() && after.is_empty()) {
        let mut layout = shape(row, &runs);
        sort_visually(&mut layout);
        return layout;
    }
    let mut layout = shape(&format!("{before}{row}{after}"), &runs);
    sort_visually(&mut layout);
    // Take the marks back out, with whatever room a font without them gave.
    let drawn = before.len()..before.len() + row.len();
    let glyphs: Vec<(bool, Pixels)> = layout
        .runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|glyph| (drawn.contains(&glyph.index), glyph.position.x))
        .collect();
    let gaps: SmallVec<[(Pixels, Pixels); 2]> = glyphs
        .iter()
        .filter(|(kept, _)| !kept)
        // One that has no room stands where its neighbour does, whose room
        // must not be taken for its own.
        .filter(|(_, x)| !glyphs.contains(&(true, *x)))
        .map(|&(_, x)| {
            let right = glyphs
                .iter()
                .map(|&(_, right)| right)
                .find(|right| *right > x)
                .unwrap_or(layout.width.max(x));
            (x, right - x)
        })
        .collect();
    for run in &mut layout.runs {
        run.glyphs.retain_mut(|glyph| {
            if !drawn.contains(&glyph.index) {
                return false;
            }
            glyph.index -= drawn.start;
            let at = glyph.position.x;
            for (x, width) in &gaps {
                if at > *x {
                    glyph.position.x -= *width;
                }
            }
            true
        });
    }
    layout.runs.retain(|run| !run.glyphs.is_empty());
    for (_, width) in &gaps {
        layout.width -= *width;
    }
    layout.len = row.len();
    layout
}

/// Where the row starting at `start` ends, going by the widths the clusters
/// had in the unbroken paragraph.
fn row_end(
    text: &str,
    order: &[Cluster],
    breaks: &[usize],
    start: usize,
    wrap_width: Pixels,
) -> usize {
    let first = order.partition_point(|cluster| cluster.index < start);
    let mut width = Pixels::ZERO;
    for cluster in &order[first..] {
        width += cluster.right - cluster.left;
        // A space that ends a row hangs over it.
        if width <= wrap_width || text[cluster.index..].starts_with(char::is_whitespace) {
            continue;
        }
        let candidate = breaks.partition_point(|index| *index <= cluster.index);
        return match candidate.checked_sub(1).map(|ix| breaks[ix]) {
            Some(index) if index > start => index,
            // One word wider than the row is cut where the row ends.
            _ => order
                .get(first + 1)
                .map_or(text.len(), |second| cluster.index.max(second.index)),
        };
    }
    text.len()
}

/// Wrap a paragraph that holds right-to-left text.
///
/// Answers `None` when it fits on one row.
pub(crate) fn wrap(
    text: &str,
    runs: &[FontRun],
    unwrapped: &LineLayout,
    wrap_width: Pixels,
    max_lines: Option<usize>,
    shape: &dyn Fn(&str, &[FontRun]) -> LineLayout,
) -> Option<(LineLayout, SmallVec<[WrapBoundary; 1]>)> {
    if unwrapped.width <= wrap_width || max_lines == Some(1) {
        return None;
    }
    let right_to_left = reads_right_to_left(text);
    let mut order = clusters(unwrapped);
    order.sort_by_key(|cluster| cluster.index);
    let breaks: Vec<usize> = LineWrapper::break_indices(text)
        .filter(|index| {
            order
                .binary_search_by_key(index, |cluster| cluster.index)
                .is_ok()
        })
        .collect();

    let mut joined = LineLayout {
        font_size: unwrapped.font_size,
        width: Pixels::ZERO,
        ascent: unwrapped.ascent,
        descent: unwrapped.descent,
        runs: Vec::new(),
        len: unwrapped.len,
    };
    let mut boundaries = SmallVec::new();
    let mut rows = 0;
    let mut start = 0;
    while start < text.len() {
        let last_row = max_lines.is_some_and(|max_lines| rows + 1 >= max_lines);
        let mut end = if last_row {
            text.len()
        } else {
            row_end(text, &order, &breaks, start, wrap_width)
        };
        let row = loop {
            let shown = start + text[start..end].trim_end().len();
            let row = shape_row(text, runs, start..shown, right_to_left, shape);
            // Letters join differently at a new end, so a row can come out
            // wider than its parts were.
            if last_row || row.width <= wrap_width + px(0.5) {
                break row;
            }
            let earlier = breaks.partition_point(|index| *index < end);
            match earlier.checked_sub(1).map(|ix| breaks[ix]) {
                Some(index) if index > start => end = index,
                _ => break row,
            }
        };
        if !row.runs.is_empty() {
            if rows > 0 {
                boundaries.push(WrapBoundary {
                    run_ix: joined.runs.len(),
                    glyph_ix: 0,
                });
            }
            rows += 1;
            let left = joined.width;
            joined.width += row.width;
            joined.runs.extend(row.runs.into_iter().map(|run| {
                ShapedRun {
                    font_id: run.font_id,
                    glyphs: run
                        .glyphs
                        .into_iter()
                        .map(|mut glyph: ShapedGlyph| {
                            glyph.index += start;
                            glyph.position.x += left;
                            glyph
                        })
                        .collect(),
                }
            }));
        }
        start = end;
    }
    Some((joined, boundaries))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontId, GlyphId, point};

    /// Ten pixels a character, Hebrew runs mirrored, and the answer in
    /// reading order as some shapers give it.
    fn shape(text: &str, runs: &[FontRun]) -> LineLayout {
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        let base = reads_right_to_left(text);
        let chars: Vec<(usize, char)> = text
            .char_indices()
            .filter(|(_, c)| !matches!(c, '\u{200F}' | '\u{200E}'))
            .collect();
        let mut words: Vec<Vec<(usize, char)>> = Vec::new();
        for item in chars {
            match words.last_mut() {
                Some(word) if (item.1 == ' ') == (word[0].1 == ' ') => word.push(item),
                _ => words.push(vec![item]),
            }
        }
        if base {
            words.reverse();
        }
        let mut glyphs = Vec::new();
        for mut word in words {
            if is_right_to_left(word[0].1) {
                word.reverse();
            }
            for (index, _) in word {
                glyphs.push(ShapedGlyph {
                    id: GlyphId(0),
                    position: point(px(glyphs.len() as f32 * 10.), Pixels::ZERO),
                    index,
                    is_emoji: false,
                });
            }
        }
        let width = px(glyphs.len() as f32 * 10.);
        glyphs.sort_by_key(|glyph| glyph.index);
        LineLayout {
            width,
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs,
            }],
            len: text.len(),
            ..Default::default()
        }
    }

    fn rows(text: &str, width: f32, max_lines: Option<usize>) -> Vec<String> {
        let runs = [FontRun {
            len: text.len(),
            font_id: FontId(0),
        }];
        let mut unwrapped = shape(text, &runs);
        sort_visually(&mut unwrapped);
        let Some((line, boundaries)) = wrap(text, &runs, &unwrapped, px(width), max_lines, &shape)
        else {
            return vec![text.into()];
        };
        assert!(!line.runs.iter().any(|run| run.glyphs.is_empty()));
        let mut rows = vec![String::new()];
        let mut last = px(-1.);
        for (run_ix, run) in line.runs.iter().enumerate() {
            for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                assert!(glyph.position.x > last, "glyphs run left to right");
                last = glyph.position.x;
                if boundaries.contains(&WrapBoundary { run_ix, glyph_ix }) {
                    rows.push(String::new());
                }
                rows.last_mut()
                    .unwrap()
                    .push(text[glyph.index..].chars().next().unwrap());
            }
        }
        rows
    }

    #[test]
    fn a_paragraph_starts_on_its_first_row() {
        // Read right to left: abg dhv zht, with each row mirrored.
        assert_eq!(rows("אבג דהו זחט", 70., None), ["והד גבא", "טחז"]);
        assert_eq!(rows("אבג דהו זחט", 30., None), ["גבא", "והד", "טחז"]);
        assert_eq!(rows("אבג דהו", 70., None), ["אבג דהו"]);
    }

    #[test]
    fn a_row_keeps_the_direction_of_its_paragraph() {
        // The second row begins in English and still belongs to a Hebrew
        // paragraph, so the Hebrew after it goes on the left.
        assert_eq!(rows("אבג דהו abc זחט", 70., None), ["והד גבא", "טחז abc"]);
        assert_eq!(rows("abc def אבג xyz", 70., None), ["abc def", "גבא xyz"]);
    }

    #[test]
    fn a_long_word_is_cut_and_the_last_allowed_row_takes_the_rest() {
        assert_eq!(rows("אבגדהו", 30., None), ["גבא", "והד"]);
        assert_eq!(rows("אבג דהו זחט", 30., Some(2)), ["גבא", "טחז והד"]);
    }

    #[test]
    fn the_first_letter_decides_the_direction() {
        for text in ["مرحبا", "12 مرحبا hello", "👋 שלום", "\u{200F}hello"] {
            assert!(reads_right_to_left(text), "{text}");
        }
        for text in ["hello مرحبا", "123", "", "नमस्ते مرحبا"] {
            assert!(!reads_right_to_left(text), "{text}");
        }
        assert!(contains_right_to_left("hello مرحبا"));
        assert!(!contains_right_to_left("héllo नमस्ते 👋 “quote”"));
    }

    #[test]
    fn the_caret_follows_reading_order() {
        let text = "אבג";
        let runs = [FontRun {
            len: text.len(),
            font_id: FontId(0),
        }];
        let mut layout = shape(text, &runs);
        sort_visually(&mut layout);
        assert!(has_descending_indices(&layout));
        assert_eq!(caret_x(&layout, 0), px(30.));
        assert_eq!(caret_x(&layout, 2), px(20.));
        assert_eq!(caret_x(&layout, text.len()), px(0.));
        assert_eq!(closest_index(&layout, px(29.)), 0);
        assert_eq!(closest_index(&layout, px(21.)), 2);
        assert_eq!(closest_index(&layout, px(-5.)), text.len());
    }
}
