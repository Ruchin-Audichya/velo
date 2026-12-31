//! WhatsApp's text formatting, offered while text is selected.

use std::ops::Range;

use gpui::{
    App, Context, EntityInputHandler as _, InteractiveElement as _, IntoElement, KeyBinding,
    ParentElement as _, Styled as _, actions, deferred, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon};

use super::InputAreaView;
use crate::components::ProductIcon;
use crate::theme::Metrics;

actions!(
    format,
    [
        Bold,
        Italic,
        Strike,
        InlineCode,
        NumberedList,
        BulletedList,
        Quote
    ]
);

macro_rules! key {
    ($keys:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $keys)
        } else {
            concat!("ctrl-", $keys)
        }
    };
}

pub(super) fn init_bindings(cx: &mut App) {
    const IN: Option<&str> = Some("MessageComposer");
    // Some keyboards report the shifted character instead of the digit.
    cx.bind_keys([
        KeyBinding::new(key!("b"), Bold, IN),
        KeyBinding::new(key!("i"), Italic, IN),
        KeyBinding::new(key!("shift-x"), Strike, IN),
        KeyBinding::new(key!("shift-i"), InlineCode, Some("MessageComposer > Input")),
        KeyBinding::new(key!("shift-7"), NumberedList, IN),
        KeyBinding::new(key!("&"), NumberedList, IN),
        KeyBinding::new(key!("shift-8"), BulletedList, IN),
        KeyBinding::new(key!("*"), BulletedList, IN),
        KeyBinding::new(key!("shift-."), Quote, IN),
        KeyBinding::new(key!(">"), Quote, IN),
    ]);
}

#[derive(Clone, Copy)]
pub(super) enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Numbered,
    Bulleted,
    Quote,
}

type Edit = (Range<usize>, String);

/// The length of the list marker that starts `line`.
fn list_marker(line: &str) -> usize {
    if line.starts_with("- ") || line.starts_with("* ") {
        return 2;
    }
    match line.split_once(". ") {
        Some((n, _)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => n.len() + 2,
        _ => 0,
    }
}

/// What applying `format` changes: it comes off when every selected line
/// already has it, and goes on otherwise. A line holds one kind of list.
/// Only markers are touched, so mention tokens stay whole.
fn edits(text: &str, selection: Range<usize>, format: Format) -> Vec<Edit> {
    let by_line = matches!(format, Format::Numbered | Format::Bulleted | Format::Quote);
    let mut lines = Vec::new();
    let mut next = 0;
    for line in text.split_inclusive('\n') {
        let at = next;
        next += line.len();
        let chosen = if selection.is_empty() {
            // Lists and quotes also work on the line holding the caret.
            let caret = selection.start;
            by_line && at <= caret && (caret < next || !line.ends_with('\n'))
        } else {
            next > selection.start && at < selection.end
        };
        if chosen {
            lines.push((at, line.trim_end_matches('\n')));
        }
    }
    // Where a list marker would start, and how long the one there is.
    let parts = |at: usize, line: &str| {
        let quote = if line.starts_with("> ") { 2 } else { 0 };
        (at + quote, quote, list_marker(&line[quote..]))
    };
    match format {
        Format::Quote => {
            let off = lines.iter().all(|(_, line)| line.starts_with("> "));
            lines
                .iter()
                .filter_map(|&(at, line)| match (off, line.starts_with("> ")) {
                    (true, _) => Some((at..at + 2, String::new())),
                    (false, false) => Some((at..at, "> ".into())),
                    _ => None,
                })
                .collect()
        }
        Format::Numbered | Format::Bulleted => {
            let numbered = matches!(format, Format::Numbered);
            let off = lines.iter().all(|&(at, line)| {
                let (from, _, len) = parts(at, line);
                len > 0 && text.as_bytes()[from].is_ascii_digit() == numbered
            });
            lines
                .iter()
                .enumerate()
                .map(|(index, &(at, line))| {
                    let (from, _, len) = parts(at, line);
                    let marker = match (off, numbered) {
                        (true, _) => String::new(),
                        (false, true) => format!("{}. ", index + 1),
                        (false, false) => "- ".into(),
                    };
                    (from..from + len, marker)
                })
                .collect()
        }
        _ => {
            let marker = match format {
                Format::Bold => '*',
                Format::Italic => '_',
                Format::Strike => '~',
                _ => '`',
            };
            let is_marker = |c: char| "*_~`".contains(c);
            // For each line: the words, and the markers hugging them.
            let found: Vec<_> = lines
                .iter()
                .filter_map(|&(at, line)| {
                    let end = at + line.len();
                    let (from, _, len) = parts(at, line);
                    let body = from + len;
                    let start = selection.start.clamp(body, end);
                    let part = &text[start..selection.end.clamp(start, end)];
                    let trimmed = part.trim_start();
                    let first = start + part.len() - trimmed.len();
                    let words = trimmed
                        .trim_end()
                        .trim_start_matches(is_marker)
                        .trim_end_matches(is_marker);
                    let open = first + trimmed.len() - trimmed.trim_start_matches(is_marker).len();
                    if words.is_empty() {
                        return None;
                    }
                    let close = open + words.len();
                    let outer = body + text[body..open].trim_end_matches(is_marker).len();
                    let after = end - text[close..end].trim_start_matches(is_marker).len();
                    let has =
                        text[outer..open].contains(marker) && text[close..after].contains(marker);
                    Some((outer..open, close..after, has))
                })
                .collect();
            let off = found.iter().all(|(_, _, has)| *has);
            let mut changes = Vec::new();
            for (before, after, has) in found {
                if off {
                    // Every copy goes, so doubled markers are cleared too.
                    for range in [before, after] {
                        for (i, _) in text[range.clone()].match_indices(marker) {
                            let at = range.start + i;
                            changes.push((at..at + 1, String::new()));
                        }
                    }
                } else if !has {
                    changes.push((before.end..before.end, marker.to_string()));
                    changes.push((after.start..after.start, marker.to_string()));
                }
            }
            changes
        }
    }
}

/// Where the offset `at` lands once `edits` are made. `after` says whether
/// text inserted right at it goes before it.
fn moved(edits: &[Edit], at: usize, after: bool) -> usize {
    let mut moved = at as isize;
    for (range, new) in edits {
        if range.end <= at && (range.start < at || after) {
            moved += new.len() as isize - range.len() as isize;
        } else if range.start < at && at < range.end {
            moved += new.len() as isize - (at - range.start) as isize;
        }
    }
    moved.max(0) as usize
}

/// What a new line after a list item or quote needs, given the text up to
/// the caret: the range to replace and what goes there.
fn continuation(before: &str) -> Option<(Range<usize>, String)> {
    let above = before.strip_suffix('\n')?;
    let start = above.rfind('\n').map_or(0, |at| at + 1);
    let line = &above[start..];
    let (marker, next) = if let Some(marker) = ["- ", "* ", "> "]
        .into_iter()
        .find(|marker| line.starts_with(marker))
    {
        (marker.len(), marker.to_owned())
    } else {
        let (digits, _) = line.split_once(". ")?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let number: u32 = digits.parse().ok()?;
        (digits.len() + 2, format!("{}. ", number.checked_add(1)?))
    };
    Some(if line.len() == marker {
        // A new line on an empty item ends the list.
        (start..before.len(), String::new())
    } else {
        (before.len()..before.len(), next)
    })
}

/// New numbers for the list items that follow the line holding `caret`,
/// counting on from that line's own.
fn renumbering(text: &str, caret: usize) -> Vec<Edit> {
    let start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
    let mut number = None;
    let mut at = start;
    let mut changes = Vec::new();
    for line in text[start..].split_inclusive('\n') {
        let Some((digits, _)) = line.split_once(". ") else {
            break;
        };
        let Ok(found) = digits.parse::<u32>() else {
            break;
        };
        match number {
            None => number = Some(found),
            Some(last) => {
                let next = u32::saturating_add(last, 1);
                if found != next {
                    changes.push((at..at + digits.len(), next.to_string()));
                }
                number = Some(next);
            }
        }
        at += line.len();
    }
    changes
}

impl InputAreaView {
    /// Called once the field has put in its new line.
    pub(super) fn continue_list(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.edit_pending || self.dictating() {
            return;
        }
        self.input.update(cx, |field, cx| {
            let text = field.text().to_string();
            let caret = field.selected_range().end;
            let Some((range, insert)) = continuation(&text[..caret]) else {
                return;
            };
            let units = |to: usize| text[..to].encode_utf16().count();
            let range = units(range.start)..units(range.end);
            field.replace_text_in_range(Some(range), &insert, window, cx);

            // Items below a new one move up a number.
            let text = field.text().to_string();
            let caret = field.selected_range().end;
            let changes = renumbering(&text, caret);
            if changes.is_empty() {
                return;
            }
            for (range, new) in changes.iter().rev() {
                let units = |to: usize| text[..to].encode_utf16().count();
                let range = units(range.start)..units(range.end);
                field.replace_text_in_range(Some(range), new, window, cx);
            }
            field.set_selected_range(caret..caret, cx);
        });
    }

    pub(super) fn apply_format(
        &mut self,
        format: Format,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let by_line = matches!(format, Format::Numbered | Format::Bulleted | Format::Quote);
        // With nothing selected the other keys keep their other meaning,
        // if they have one.
        if self.edit_pending
            || self.dictating()
            || (!by_line && self.input.read(cx).selected_range().is_empty())
        {
            cx.propagate();
            return;
        }
        self.input.update(cx, |field, cx| {
            let text = field.text().to_string();
            let selection = field.selected_range();
            let changes = edits(&text, selection.clone(), format);
            // Last first, so the earlier offsets stay true.
            for (range, new) in changes.iter().rev() {
                let units = |to: usize| text[..to].encode_utf16().count();
                let range = units(range.start)..units(range.end);
                field.replace_text_in_range(Some(range), new, window, cx);
            }
            // Words stay selected, so the same key takes the format off. A
            // list leaves the caret at the end, ready for Shift+Enter.
            let end = moved(&changes, selection.end, by_line);
            let start = if by_line {
                end
            } else {
                moved(&changes, selection.start, true)
            };
            field.set_selected_range(start..end, cx);
        });
        window.focus(&self.focus_handle(cx), cx);
    }

    pub(super) fn render_format_bar(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.input.read(cx).selected_range().is_empty() {
            return None;
        }
        let ctrl = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        use Format as F;
        use ProductIcon as I;
        let buttons = [
            ("format-bold", I::FormatBold, crate::tr!(Bold), "B", F::Bold),
            (
                "format-italic",
                I::FormatItalic,
                crate::tr!(Italic),
                "I",
                F::Italic,
            ),
            (
                "format-strike",
                I::FormatStrike,
                crate::tr!(Strikethrough),
                "Shift+X",
                F::Strike,
            ),
            (
                "format-code",
                I::FormatCode,
                crate::tr!(Monospace),
                "Shift+I",
                F::Code,
            ),
            (
                "format-numbered",
                I::FormatNumbered,
                crate::tr!(NumberedList),
                "Shift+7",
                F::Numbered,
            ),
            (
                "format-bulleted",
                I::FormatBulleted,
                crate::tr!(BulletedList),
                "Shift+8",
                F::Bulleted,
            ),
            (
                "format-quote",
                I::FormatQuote,
                crate::tr!(Quote),
                "Shift+.",
                F::Quote,
            ),
        ];
        let bubble = div()
            .flex()
            .gap(metrics.space_xs())
            .p(metrics.space_xs())
            .rounded_full()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_md()
            .occlude()
            .children(buttons.map(|(id, icon, name, keys, format)| {
                Button::new(id)
                    .ghost()
                    .rounded_full()
                    .icon(Icon::new(icon))
                    .tooltip(format!("{name} ({ctrl}+{keys})"))
                    .accessibility_label(name)
                    .debug_selector(move || id.into())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.apply_format(format, window, cx);
                    }))
            }));
        // Floats above the composer, only as wide as its buttons.
        Some(deferred(
            div()
                .absolute()
                .bottom_full()
                .left(metrics.space_lg())
                .pb(metrics.space_sm())
                .child(bubble),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, selection: Range<usize>, format: Format) -> String {
        let mut out = text.to_owned();
        for (range, new) in edits(text, selection, format).iter().rev() {
            out.replace_range(range.clone(), new);
        }
        out
    }

    #[test]
    fn a_second_press_takes_a_format_off() {
        use Format::*;
        assert_eq!(apply("hi there ", 2..9, Bold), "hi *there* ");
        assert_eq!(apply("hi *there* ", 4..9, Bold), "hi there ");
        assert_eq!(apply("**a**", 0..5, Bold), "a");
        assert_eq!(apply("*_a_*", 2..3, Italic), "*a*");
        assert_eq!(apply("a\nb", 0..3, Italic), "_a_\n_b_");
        assert_eq!(apply("1. a", 4..4, Numbered), "a");
        assert_eq!(apply("> a", 0..3, Quote), "a");
    }

    #[test]
    fn one_list_replaces_the_other() {
        use Format::*;
        assert_eq!(apply("a\nb", 0..3, Numbered), "1. a\n2. b");
        assert_eq!(apply("1. a\n2. b", 0..9, Bulleted), "- a\n- b");
        assert_eq!(apply("- a", 0..3, Numbered), "1. a");
        assert_eq!(apply("one\ntwo", 5..6, Quote), "one\n> two");
    }

    #[test]
    fn a_new_line_carries_the_list_on_and_an_empty_item_ends_it() {
        assert_eq!(continuation("9. a\n"), Some((5..5, "10. ".into())));
        assert_eq!(continuation("x\n- a\n"), Some((6..6, "- ".into())));
        assert_eq!(continuation("- a\n- \n"), Some((4..7, String::new())));
        assert_eq!(continuation("hello\n"), None);
    }

    #[test]
    fn items_below_a_new_one_are_renumbered() {
        let text = "1. a\n2. \n2. b\n3. c\nend";
        let mut out = text.to_owned();
        for (range, new) in renumbering(text, 8).iter().rev() {
            out.replace_range(range.clone(), new);
        }
        assert_eq!(out, "1. a\n2. \n3. b\n4. c\nend");
    }
}
