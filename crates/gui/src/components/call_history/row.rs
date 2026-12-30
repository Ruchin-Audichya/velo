//! One entry of the call list: a call, or the calls joined into one.
//!
//! Closed, how long they talked stands level with the name and an arrow for
//! each call under it. Open, every call has a line of its own there. An arrow
//! is one element in both, which is why everything in here is placed by hand:
//! it has to know where it comes from and where it is going.

use chrono::{Local, TimeZone as _};
use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::tooltip::Tooltip;
use gpui_component::{ActiveTheme as _, Icon, IconName};
use velo_core::CallHistoryEntry;

use super::joined::{
    Entry, Headline, Outcome, Tone, arrow, describe, earlier, headline, talked, talked_in_all,
};
use super::slide::{closed_ink, open_ink};
use super::{CallHistory, Row};
use crate::components::{Avatar, ProductIcon, parts};
use crate::i18n::Language;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// The oldest arrow of a closed entry that has more calls than arrows.
const FADED: f32 = 0.35;

/// Where things are in an entry. All of it follows from the row's height and
/// the size of the text; how wide the list is does not matter to any of it.
struct Places {
    metrics: Metrics,
    /// The left edge of the name.
    left: Pixels,
    /// From the right edge of the entry to that of the arrows and lengths.
    right: Pixels,
    /// The top of the name, and of the line under it.
    first: Pixels,
    second: Pixels,
}

impl Places {
    fn new(metrics: Metrics) -> Self {
        let line = metrics.call_line();
        let first = (metrics.call_row_height() - line * 2.) / 2. + metrics.hairline();
        Self {
            metrics,
            left: metrics.call_row_padding() + metrics.avatar_row() + metrics.call_name_gap(),
            right: metrics.call_row_padding() + metrics.call_button() + metrics.space_lg()
                - metrics.hairline(),
            first,
            second: first + line,
        }
    }

    /// The top of an arrow on the line that starts at `top`.
    fn arrow_top(&self, top: Pixels) -> Pixels {
        top + (self.metrics.call_line() - self.metrics.call_arrow_height()) / 2.
    }

    /// From the right edge of the entry to that of the arrow with `newer`
    /// ones after it, while closed.
    fn arrow_right(&self, newer: usize) -> Pixels {
        self.right + (self.metrics.call_arrow_width() + self.metrics.space_xs()) * newer as f32
    }

    /// What `arrows` of them take up.
    fn arrows(&self, arrows: usize) -> Pixels {
        self.arrow_right(arrows) - self.right - self.metrics.space_xs()
    }

    /// The name with its chevron ends this far before what is beside it.
    fn clear(&self) -> Pixels {
        self.metrics.space_lg()
    }

    fn chevron(&self) -> Pixels {
        self.metrics.space_sm() + self.metrics.hairline() + self.metrics.icon_small()
    }

    /// The height with `lines` calls open, the first of them `lower` or not.
    fn open_height(&self, lines: f32, lower: bool) -> Pixels {
        let more = (lines - 2.).max(0.) + if lower { 1. } else { 0. };
        self.metrics.call_row_height() + self.metrics.call_line() * more
    }
}

fn mix(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn width_of(text: &str, size: Pixels, weight: FontWeight, window: &Window) -> Pixels {
    let mut style = window.text_style();
    style.font_weight = weight;
    style.font_features = parts::tabular();
    let text = text.replace(['\n', '\r'], " ");
    let run = style.to_run(text.len());
    window
        .text_system()
        .layout_line(&text, size, &[run], None)
        .width
        .ceil()
}

fn clock(call: &CallHistoryEntry) -> String {
    call.started_ms
        .and_then(|ms| Local.timestamp_millis_opt(ms).single())
        .map_or_else(String::new, |time| time.format("%H:%M").to_string())
}

/// The text before the time on a line: how long, or what came of it where the
/// arrow alone does not say.
fn beside_time(call: &CallHistoryEntry) -> Option<(String, bool)> {
    match Outcome::of(call) {
        Outcome::Talked => talked(call).map(|s| (Language::current().call_length(s), true)),
        Outcome::Missed | Outcome::NoAnswer => None,
        other => other.label().map(|label| (label.to_string(), false)),
    }
}

/// A line in words: what it was, when, and how long.
fn line_in_words(call: &CallHistoryEntry) -> String {
    let mut words = crate::tr!(call_at, describe(call), clock(call));
    if let Some(seconds) = talked(call) {
        words.push_str(", ");
        words.push_str(&Language::current().call_length_spoken(seconds));
    }
    words
}

/// The whole entry in words. `calls` newest first.
fn entry_in_words(name: &str, calls: &[&CallHistoryEntry]) -> String {
    if let [only] = calls {
        return format!("{name}, {}", line_in_words(only));
    }
    let mut parts: Vec<String> = calls
        .iter()
        .rev()
        .map(|call| crate::tr!(call_at, Outcome::of(call).said(), clock(call)))
        .collect();
    let seconds = talked_in_all(calls.iter().copied());
    if seconds > 0 {
        parts.push(crate::tr!(
            calls_in_all,
            Language::current().call_length_spoken(seconds)
        ));
    }
    let count = Language::current().call_count(calls.len());
    format!("{name}, {count}: {}", parts.join(", "))
}

impl CallHistory {
    /// `shown` are the calls of `entry` that the filter lets through, newest
    /// first.
    pub(super) fn render_entry(
        &self,
        entry: &Entry,
        shown: &[usize],
        picture: Option<String>,
        now: wacore::time::Instant,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let metrics = cx.product().metrics;
        let places = Places::new(metrics);
        let calls: Vec<&CallHistoryEntry> = shown.iter().map(|at| &self.calls[*at].call).collect();
        let newest = calls[0];
        let row = &self.calls[shown[0]];
        let key = entry.key.as_str();
        let group: SharedString = format!("call-entry-{key}").into();
        let muted = cx.theme().muted_foreground;
        let missed = Outcome::of(newest) == Outcome::Missed;

        let joined = calls.len() > 1;
        let fold = self.folds.get(key).copied().unwrap_or_default();
        let is_open = joined && fold.open.is_open();
        let open = if joined { fold.open.at(now) } else { 0. };
        let behind = earlier(calls.len());
        let unfolded = if behind > 0 { fold.earlier.at(now) } else { 0. };
        let (closed_ink, open_ink) = (closed_ink(open), open_ink(open));

        // ---- closed: level with the name ---------------------------------
        let label = match headline(&calls) {
            Headline::Length(seconds) => Language::current().call_length(seconds),
            Headline::Result(outcome) => outcome.label().unwrap_or_default().to_string(),
        };
        let label_width = if label.is_empty() {
            Pixels::ZERO
        } else {
            width_of(&label, metrics.text_call(), FontWeight::NORMAL, window)
        };
        let name_right = places.right + label_width + places.clear();

        // ---- open: how many lines, and where the first one is -------------
        let lower = open > 0. && self.lines_go_lower(row, &calls, &places, name_right, window);
        let top = if lower { places.second } else { places.first };
        // "4 earlier" is a line until the calls it stands for take its place.
        let before_tail = if behind > 0 {
            mix(1., behind as f32, unfolded)
        } else {
            0.
        };
        let tail = calls.len() - behind;
        let height = mix(
            metrics.call_row_height().into(),
            places.open_height(before_tail + tail as f32, lower).into(),
            open,
        );
        let line_top = |line: f32| top + metrics.call_line() * line;

        let mut lines: Vec<AnyElement> = Vec::new();
        let mut arrows: Vec<AnyElement> = Vec::new();
        for (at, call) in calls.iter().rev().enumerate() {
            let newer = calls.len() - 1 - at;
            let in_tail = at >= behind;
            if !in_tail && (open == 0. || unfolded == 0.) {
                continue;
            }
            let (line, ink) = if in_tail {
                (before_tail + (at - behind) as f32, open_ink)
            } else {
                (at as f32, open_ink * unfolded)
            };
            if open > 0. {
                lines.push(self.render_line(call, newest, line_top(line), ink, &places, cx));
            }
            // The earlier ones have no arrow in the closed entry to come from.
            let (right, arrow_top, ink) = if in_tail {
                let from = places.arrow_top(places.second);
                let to = places.arrow_top(line_top(line));
                let faded = behind > 0 && at == behind;
                (
                    mix(places.arrow_right(newer).into(), places.right.into(), open),
                    mix(from.into(), to.into(), open),
                    if faded { mix(FADED, 1., open) } else { 1. },
                )
            } else {
                (
                    places.right.into(),
                    places.arrow_top(line_top(line)).into(),
                    ink,
                )
            };
            let (icon, tone) = arrow(call);
            let words = SharedString::from(describe(call));
            let selector = format!("call-arrow-{}", call.id);
            arrows.push(
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .absolute()
                    .right(px(right))
                    .top(px(arrow_top))
                    .w(metrics.call_arrow_width())
                    .h(metrics.call_arrow_height())
                    .opacity(ink)
                    // Open, the whole line says it.
                    .when(open == 0., |el| {
                        el.tooltip(move |window, cx| Tooltip::new(words.clone()).build(window, cx))
                    })
                    .child(
                        Icon::from(icon)
                            .w(metrics.call_arrow_width())
                            .h(metrics.call_arrow_height())
                            .text_color(match tone {
                                Tone::Talked => cx.theme().primary,
                                Tone::Quiet => muted,
                                Tone::Missed => cx.theme().danger,
                            }),
                    )
                    .into_any_element(),
            );
        }

        let time = clock(newest);
        let count = Language::current().call_count(calls.len());
        let under_closed = if behind > 0 {
            format!("{time}, {count}")
        } else {
            time
        };
        let under = |text: String, ink: f32, right: Pixels| {
            div()
                .absolute()
                .left(places.left)
                .right(right)
                .top(places.second)
                .h(metrics.call_line())
                .line_height(metrics.call_line())
                .truncate()
                .text_size(metrics.text_call())
                .font_features(parts::tabular())
                .text_color(muted)
                .opacity(ink)
                .child(text)
        };

        let handle = self.focus.get(key);
        let ringed = handle.is_some_and(|handle| handle.is_focused(window))
            && window.last_input_was_keyboard();
        let selected = self.selected.as_deref() == Some(key);
        let hover = crate::theme::material::hovered_row(cx);
        let identity = row.jid.clone().unwrap_or_else(|| row.call.id.clone());
        let selector = group.to_string();
        let click_key = entry.key.clone();
        let press_key = entry.key.clone();

        div()
            .id(group.clone())
            .debug_selector(move || selector)
            .group(group.clone())
            .when_some(handle, |el, handle| el.track_focus(handle))
            .role(Role::ListItem)
            .aria_label(entry_in_words(&row.name, &calls))
            .aria_selected(selected)
            .when(joined, |el| el.aria_expanded(is_open))
            .relative()
            // Never squeezed: a long history in a column that fits its
            // children shrank every row below its own height, and they drew
            // over one another.
            .flex_shrink_0()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            .rounded(metrics.call_row_radius())
            .cursor_pointer()
            .map(|el| {
                if selected {
                    el.bg(crate::theme::material::selected_row(cx))
                } else {
                    el.hover(move |style| style.bg(hover))
                }
            })
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.selected = Some(click_key.clone());
                if joined {
                    view.set_open(&click_key, !is_open, event.is_keyboard(), cx);
                }
                cx.notify();
            }))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "up" => view.focus_beside(&press_key, false, window, cx),
                    "down" => view.focus_beside(&press_key, true, window, cx),
                    // Open is where the chevron points, which turns with the
                    // window.
                    way @ ("left" | "right") if joined => {
                        let open = (way == "right") != gpui::right_to_left();
                        view.set_open(&press_key, open, true, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .absolute()
                    .left(metrics.call_row_padding())
                    .top((metrics.call_row_height() - metrics.avatar_row()) / 2.)
                    .child(
                        Avatar::new(identity, &row.name, metrics.avatar_row())
                            .group(row.call.group)
                            .picture(picture, None),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(places.left)
                    .right(name_right)
                    .top(places.first)
                    .h(metrics.call_line())
                    .flex()
                    .items_center()
                    .gap(metrics.space_sm() + metrics.hairline())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(metrics.text_call_name())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if missed {
                                cx.theme().danger
                            } else {
                                cx.theme().foreground
                            })
                            .child(row.name.clone()),
                    )
                    .when(joined, |el| {
                        el.child(
                            Icon::new(if is_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .flex_shrink_0()
                            .size(metrics.icon_small())
                            .text_color(muted),
                        )
                    }),
            )
            .when(closed_ink > 0., |el| {
                el.child(under(
                    under_closed,
                    closed_ink,
                    places.right + places.arrows(tail) + places.clear(),
                ))
                .child(
                    div()
                        .absolute()
                        .right(places.right)
                        .top(places.first)
                        .h(metrics.call_line())
                        .line_height(metrics.call_line())
                        .whitespace_nowrap()
                        .text_size(metrics.text_call())
                        .font_features(parts::tabular())
                        .text_color(if missed { cx.theme().danger } else { muted })
                        .opacity(closed_ink)
                        .child(label),
                )
            })
            .when(open > 0., |el| {
                el.child(under(count, open_ink, places.right))
            })
            .children(lines)
            .children(arrows)
            .when(behind > 0 && open > 0. && unfolded < 1., |el| {
                el.child(self.render_earlier(
                    key,
                    behind,
                    top,
                    open_ink * (1. - unfolded),
                    &places,
                    cx,
                ))
            })
            .child(self.render_call_button(key, row, newest.video == Some(true), &group, cx))
            .when(ringed, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(metrics.call_row_radius())
                        .border_2()
                        .border_color(cx.theme().primary),
                )
            })
            .into_any_element()
    }

    /// Whether the name, as wide as it is in the closed entry, leaves no room
    /// beside it for the widest line. Every call counts, shown or not, so that
    /// "earlier" never moves the lines that are there already.
    fn lines_go_lower(
        &self,
        row: &Row,
        calls: &[&CallHistoryEntry],
        places: &Places,
        name_right: Pixels,
        window: &Window,
    ) -> bool {
        // Not laid out yet.
        if self.width <= Pixels::ZERO {
            return false;
        }
        let metrics = places.metrics;
        let normal = FontWeight::NORMAL;
        let widest = calls.iter().fold(Pixels::ZERO, |widest, call| {
            let mut line = metrics.call_arrow_width()
                + metrics.space_md()
                + width_of(&clock(call), metrics.text_call(), normal, window);
            let text = beside_time(call);
            let marked = is_video(call) != is_video(calls[0]);
            if text.is_some() || marked {
                line += metrics.space_md();
            }
            if let Some((text, _)) = &text {
                line += width_of(text, metrics.text_call(), normal, window);
            }
            if marked {
                line += metrics.icon_small();
            }
            if text.is_some() && marked {
                line += metrics.space_sm();
            }
            widest.max(line)
        });
        let room = self.width - places.left - name_right - places.chevron();
        let name = width_of(
            &row.name,
            metrics.text_call_name(),
            FontWeight::SEMIBOLD,
            window,
        )
        .min(room);
        places.left + name + places.chevron() + places.clear() > self.width - places.right - widest
    }

    /// One call of an open entry. Its arrow is drawn by the entry, over the
    /// space that is left for it here.
    fn render_line(
        &self,
        call: &CallHistoryEntry,
        newest: &CallHistoryEntry,
        top: Pixels,
        ink: f32,
        places: &Places,
        cx: &App,
    ) -> AnyElement {
        let metrics = places.metrics;
        let muted = cx.theme().muted_foreground;
        let words = SharedString::from(describe(call));
        let mark = (is_video(call) != is_video(newest)).then(|| {
            Icon::from(if is_video(call) {
                ProductIcon::Video
            } else {
                ProductIcon::Phone
            })
            .flex_shrink_0()
            .size(metrics.icon_small())
            .text_color(muted)
        });
        let text = beside_time(call).map(|(text, length)| {
            div()
                .text_color(if length { cx.theme().foreground } else { muted })
                .child(text)
        });
        div()
            .id(SharedString::from(format!("call-line-{}", call.id)))
            .role(Role::Label)
            .aria_label(line_in_words(call))
            .tooltip(move |window, cx| Tooltip::new(words.clone()).build(window, cx))
            .absolute()
            .right(places.right)
            .top(top)
            .h(metrics.call_line())
            .line_height(metrics.call_line())
            .flex()
            .items_center()
            .gap(metrics.space_md())
            .whitespace_nowrap()
            .text_size(metrics.text_call())
            .font_features(parts::tabular())
            .opacity(ink)
            .when(mark.is_some() || text.is_some(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_sm())
                        .children(mark)
                        .children(text),
                )
            })
            .child(div().text_color(muted).child(clock(call)))
            .child(div().flex_shrink_0().w(metrics.call_arrow_width()))
            .into_any_element()
    }

    fn render_earlier(
        &self,
        key: &str,
        count: usize,
        top: Pixels,
        ink: f32,
        places: &Places,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let metrics = places.metrics;
        let key = key.to_string();
        let selector = format!("call-earlier-{key}");
        Button::new(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .custom(ButtonCustomVariant::new(cx).foreground(cx.theme().foreground))
            .accessibility_label(crate::tr!(calls_show_earlier, count))
            .absolute()
            .right(places.right)
            .top(top)
            .h(metrics.call_line())
            .px_0()
            .opacity(ink)
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics.space_sm())
                    .child(
                        Icon::new(IconName::ChevronUp)
                            .size(metrics.icon_small())
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .text_size(metrics.text_call())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr!(calls_earlier, count)),
                    ),
            )
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                // The button goes away, and the keyboard would be nowhere.
                if event.is_keyboard()
                    && let Some(handle) = view.focus.get(&key).cloned()
                {
                    window.focus(&handle, cx);
                }
                view.show_earlier(&key, event.is_keyboard(), cx);
            }))
    }

    /// The way to call back, or for a group only what kind of call it was.
    fn render_call_button(
        &self,
        key: &str,
        row: &Row,
        video: bool,
        group: &SharedString,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let metrics = cx.product().metrics;
        let size = metrics.call_button();
        let glyph = |ink: Hsla| {
            Icon::from(if video {
                ProductIcon::Video
            } else {
                ProductIcon::Phone
            })
            .size(metrics.scaled(16.))
            .text_color(ink)
        };
        let place = div()
            .absolute()
            .right(metrics.call_row_padding())
            .top((metrics.call_row_height() - size) / 2.)
            .size(size)
            .flex()
            .items_center()
            .justify_center();
        let Some(jid) = row.jid.clone().filter(|_| !row.call.group) else {
            return place.child(glyph(cx.theme().muted_foreground));
        };
        let owner = self.owner.clone();
        let label = if video {
            crate::tr!(call_back_video, row.name)
        } else {
            crate::tr!(call_back_voice, row.name)
        };
        let accent = cx.theme().primary;
        let selector = format!("call-back-{key}");
        place
            .child(
                div()
                    .absolute()
                    .inset((size - metrics.call_button_disc()) / 2.)
                    .rounded_full()
                    .bg(cx.theme().secondary)
                    .group_hover(group.clone(), move |style| style.bg(accent)),
            )
            .child(
                Button::new(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .custom(ButtonCustomVariant::new(cx))
                    .size(size)
                    .px_0()
                    .rounded_full()
                    .cursor_pointer()
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .group_hover(group.clone(), |style| style.opacity(0.))
                                    .child(glyph(cx.theme().foreground)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .opacity(0.)
                                    .group_hover(group.clone(), |style| style.opacity(1.))
                                    .child(glyph(cx.theme().primary_foreground)),
                            ),
                    )
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let jid = jid.clone();
                        let _ = owner.update(cx, |app, cx| app.start_call(jid, video, cx));
                    }),
            )
    }
}

fn is_video(call: &CallHistoryEntry) -> bool {
    call.video == Some(true)
}

#[cfg(test)]
mod tests {
    use super::{Places, entry_in_words};
    use crate::theme::Metrics;
    use gpui::px;
    use velo_core::CallHistoryEntry;

    #[test]
    fn an_open_entry_grows_by_a_line_for_each_call_after_the_second() {
        let places = Places::new(Metrics::default());
        assert_eq!(places.right, px(65.));
        assert_eq!(places.left, px(71.));
        assert_eq!(places.first, px(17.));
        for (lines, height) in [(2., 76.), (3., 98.), (5., 142.), (8., 208.)] {
            assert_eq!(places.open_height(lines, false), px(height));
            assert_eq!(places.open_height(lines, true), px(height + 22.));
        }
    }

    #[test]
    fn an_entry_is_read_out_from_the_first_call_to_the_last() {
        let call = |from_me, outcome: &str, seconds| CallHistoryEntry {
            id: "c".into(),
            chat_jid: Some("kai".into()),
            caller_jid: None,
            started_ms: None,
            from_me: Some(from_me),
            video: None,
            group: false,
            duration_seconds: seconds,
            outcome: Some(outcome.into()),
            synced: true,
        };
        let calls = [
            call(true, "connected", Some(540)),
            call(true, "missed", None),
            call(false, "missed", None),
        ];
        let words = entry_in_words("Kai", &calls.iter().collect::<Vec<_>>());
        assert_eq!(
            words,
            "Kai, 3 calls: missed at , no answer at , talked at , 9 minutes in all"
        );
        assert_eq!(
            entry_in_words("Kai", &[&calls[0]]),
            "Kai, Outgoing voice call at , 9 minutes"
        );
    }
}
