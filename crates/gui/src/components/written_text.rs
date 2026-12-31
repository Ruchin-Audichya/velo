//! What a message says, beside what its bubble shows of it.
//!
//! A bubble shortens addresses, and leaves one out where a preview stands for
//! it. Whoever copies the text gets what was written.

use std::ops::Range;
use std::sync::Arc;

use gpui::SharedString;

/// One place where the two differ, as ranges of both.
#[derive(Clone, Debug, PartialEq)]
struct Edit {
    written: Range<usize>,
    /// Empty where nothing is shown for it.
    shown: Range<usize>,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub(crate) struct WrittenText {
    text: SharedString,
    edits: Arc<[Edit]>,
}

impl WrittenText {
    /// `text`, all of it shown.
    pub(crate) fn whole(text: SharedString) -> Self {
        Self {
            text,
            edits: Arc::default(),
        }
    }

    /// `text` with other words shown at some places, which are in order and
    /// apart, and what is shown then.
    pub(crate) fn with(text: SharedString, places: &[(Range<usize>, String)]) -> (Self, String) {
        let mut shown = String::with_capacity(text.len());
        let mut edits = Vec::with_capacity(places.len());
        let mut at = 0;
        for (written, instead) in places {
            shown.push_str(&text[at..written.start]);
            let start = shown.len();
            shown.push_str(instead);
            edits.push(Edit {
                written: written.clone(),
                shown: start..shown.len(),
            });
            at = written.end;
        }
        shown.push_str(&text[at..]);
        let edits = edits.into();
        (Self { text, edits }, shown)
    }

    pub(crate) fn text(&self) -> &SharedString {
        &self.text
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.edits.is_empty()
    }

    /// Where a range of the written text is shown. A place that is shown
    /// differently is shown as one.
    pub(crate) fn shown(&self, range: &Range<usize>) -> Range<usize> {
        self.shown_at(range.start, false)..self.shown_at(range.end, true)
    }

    fn shown_at(&self, at: usize, end: bool) -> usize {
        let mut from = (0, 0);
        for edit in self.edits.iter() {
            if at <= edit.written.start {
                break;
            }
            if at < edit.written.end {
                return if end {
                    edit.shown.end
                } else {
                    edit.shown.start
                };
            }
            from = (edit.written.end, edit.shown.end);
        }
        from.1 + (at - from.0)
    }

    /// What was written where `selected` of the shown text, which is `len`
    /// long, stands. An address touched at all comes whole, and one that is
    /// not shown comes with the whole text.
    pub(crate) fn behind(&self, selected: &Range<usize>, len: usize) -> &str {
        if *selected == (0..len) {
            return &self.text;
        }
        let mut start = (0, 0);
        let mut end = (0, 0);
        let mut from = None;
        let mut to = None;
        for edit in self.edits.iter() {
            let (shown, written) = (&edit.shown, &edit.written);
            if shown.end <= selected.start {
                start = (shown.end, written.end);
            } else if shown.start < selected.start {
                from = Some(written.start);
            }
            if shown.end <= selected.end && shown.start < selected.end {
                end = (shown.end, written.end);
            } else if shown.start < selected.end {
                to = Some(written.end);
            }
        }
        let from = from.unwrap_or(start.1 + (selected.start - start.0));
        let to = to.unwrap_or(end.1 + (selected.end - end.0));
        self.text.get(from..to).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_copies_what_was_written() {
        let text = "See https://lakeside.example/map?s=8 and https://mina.example/a/b now";
        let one = text.find("https://lake").unwrap();
        let two = text.find("https://mina").unwrap();
        let places = [
            (
                one..text.find(" and").unwrap(),
                "lakeside.example/map…".to_owned(),
            ),
            (
                two..text.find(" now").unwrap(),
                "mina.example/a/…".to_owned(),
            ),
        ];
        let (written, shown) = WrittenText::with(text.into(), &places);
        assert_eq!(shown, "See lakeside.example/map… and mina.example/a/… now");
        let copied = |part: &str| {
            let at = shown.find(part).unwrap();
            written.behind(&(at..at + part.len()), shown.len())
        };
        assert_eq!(copied(&shown), text);
        assert_eq!(copied("See "), "See ");
        assert_eq!(copied("now"), "now");
        assert_eq!(copied(" and "), " and ");
        assert_eq!(copied("side"), "https://lakeside.example/map?s=8");
        assert_eq!(
            copied("lakeside.example/map…"),
            "https://lakeside.example/map?s=8"
        );
        assert_eq!(copied("ee lake"), "ee https://lakeside.example/map?s=8");
        assert_eq!(copied("a/… no"), "https://mina.example/a/b no");
    }

    #[test]
    fn an_address_that_is_not_shown_comes_with_the_whole_text() {
        for (text, shown_as) in [
            ("https://mina.example/a Shall we?", "Shall we?"),
            ("Shall we?\nhttps://mina.example/a", "Shall we?"),
        ] {
            let at = text.find(shown_as).unwrap();
            let gone = if at == 0 {
                shown_as.len()..text.len()
            } else {
                0..at
            };
            let (written, shown) = WrittenText::with(text.into(), &[(gone, String::new())]);
            assert_eq!(shown, shown_as);
            assert_eq!(written.behind(&(0..shown.len()), shown.len()), text);
            assert_eq!(written.behind(&(0..5), shown.len()), "Shall");
            assert_eq!(written.behind(&(6..9), shown.len()), "we?");
            assert_eq!(written.shown(&(at..at + 5)), 0..5);
        }
    }
}
