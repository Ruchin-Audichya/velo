//! The Calls screen: every call this account has a record of, newest first,
//! grouped by day, the way the phone shows them.
//!
//! Calls back and forth with one person are one entry, which opens into its
//! calls; [`joined`] says which belong together and [`row`] draws one. The
//! bookkeeping a call record carries (whether it came from a sync, the raw
//! outcome) stays out of sight: it is how the list was built, not something
//! the reader acts on.

mod joined;
mod row;
mod slide;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::theme::liquid_glass::LiquidSurface as _;
use chrono::{Datelike as _, Local, TimeZone as _};
use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use velo_core::CallHistoryEntry;

use crate::app::WhatsAppApp;
use crate::components::controls::{filter_tab, tab_row};
use crate::components::{ProductIcon, parts};
use crate::theme::ActiveProductTheme as _;
use joined::{Entry, Outcome};
use slide::Slide;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Missed,
}

/// How many entries are drawn to begin with, and with each "Show more".
const PAGE: usize = 100;
const OPENING: Duration = Duration::from_millis(300);
const CLOSING: Duration = Duration::from_millis(220);

/// How far an entry is open, and how far "earlier" is within it.
#[derive(Clone, Copy, Default)]
struct Fold {
    open: Slide,
    earlier: Slide,
}

/// One call, with what the window knows about who it was with.
pub(crate) struct Row {
    call: CallHistoryEntry,
    name: String,
    /// The chat to call back, when the call names one.
    jid: Option<String>,
    avatar_key: Option<String>,
}

pub struct CallHistory {
    owner: WeakEntity<WhatsAppApp>,
    calls: Vec<Row>,
    /// `calls` as they are shown: those that belong together as one.
    entries: Vec<Entry>,
    filter: Filter,
    loading: bool,
    error: Option<String>,
    visible: usize,
    /// What is remembered of an entry goes by its key.
    selected: Option<String>,
    folds: HashMap<String, Fold>,
    focus: HashMap<String, FocusHandle>,
    /// The entries drawn last, each with its place among the list's children.
    drawn: Vec<(String, usize)>,
    scroll: ScrollHandle,
    /// How wide an entry is, once the list has been laid out.
    width: Pixels,
}

impl CallHistory {
    pub fn new(owner: WeakEntity<WhatsAppApp>) -> Self {
        Self {
            owner,
            calls: Vec::new(),
            entries: Vec::new(),
            filter: Filter::All,
            loading: false,
            error: None,
            visible: PAGE,
            selected: None,
            folds: HashMap::new(),
            focus: HashMap::new(),
            drawn: Vec::new(),
            scroll: ScrollHandle::new(),
            width: Pixels::ZERO,
        }
    }

    fn load(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let request = self
            .owner
            .read_with(cx, |app, _| app.call_history_request(refresh))
            .ok()
            .flatten();
        self.start(request, cx);
    }

    pub fn start(
        &mut self,
        request: Option<tokio::sync::oneshot::Receiver<Result<Vec<CallHistoryEntry>, String>>>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let Some(request) = request else {
            self.error = Some(crate::tr!(CallsNeedAccount).into());
            cx.notify();
            return;
        };
        self.loading = true;
        self.error = None;
        let owner = self.owner.clone();
        cx.spawn(async move |view, cx| {
            let operation = async {
                request
                    .await
                    .map_err(|_| crate::tr!(CallsConnectionEnded).to_string())?
            };
            let response = futures_lite::future::race(operation, async {
                crate::platform::clock::sleep(std::time::Duration::from_secs(60)).await;
                Err(crate::tr!(CallsTimedOut).into())
            })
            .await;
            let _ = view.update(cx, |view, cx| {
                view.loading = false;
                match response {
                    Ok(calls) => {
                        let rows = owner
                            .read_with(cx, |app, _| rows_for(app, calls))
                            .unwrap_or_default();
                        view.show(rows, cx);
                        // Ask for the pictures of the people in it, as the
                        // chat list does for its visible rows.
                        let jids: Vec<String> = view
                            .calls
                            .iter()
                            .filter_map(|row| row.jid.clone())
                            .take(60)
                            .collect();
                        let _ = owner.update(cx, |app, _| app.demand_avatars_for(&jids));
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Show `rows`, newest first. What was open, selected or focused stays
    /// so where it is still there.
    pub(crate) fn show(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        self.entries = joined::join(rows.iter().map(|row| &row.call), |ms| {
            Some(Local.timestamp_millis_opt(ms).single()?.date_naive())
        });
        self.calls = rows;
        let keys: HashSet<&str> = self.entries.iter().map(|e| e.key.as_str()).collect();
        self.folds.retain(|key, _| keys.contains(key.as_str()));
        self.focus.retain(|key, _| keys.contains(key.as_str()));
        if self
            .selected
            .as_deref()
            .is_some_and(|key| !keys.contains(key))
        {
            self.selected = None;
        }
        for key in keys {
            if !self.focus.contains_key(key) {
                self.focus
                    .insert(key.into(), cx.focus_handle().tab_stop(true));
            }
        }
        cx.notify();
    }

    /// The entries the filter lets through, each with its calls that do.
    ///
    /// Missed keeps the entries of the whole list and drops the other calls
    /// from them, so the same calls stand together under both filters and an
    /// entry that is open under one is open under the other.
    fn filtered(&self) -> Vec<(&Entry, Vec<usize>)> {
        self.entries
            .iter()
            .map(|entry| {
                let calls = entry.calls.iter().copied().filter(|at| match self.filter {
                    Filter::All => true,
                    Filter::Missed => Outcome::of(&self.calls[*at].call) == Outcome::Missed,
                });
                (entry, calls.collect::<Vec<_>>())
            })
            .filter(|(_, calls)| !calls.is_empty())
            .collect()
    }

    /// `None` where nothing is to move: by keyboard, or with less motion.
    fn span(base: Duration, at_once: bool, cx: &App) -> Option<Duration> {
        (!at_once && !cx.reduce_motion() && crate::motion::continuous(crate::motion::level()))
            .then(|| crate::motion::duration(base))
    }

    fn set_open(&mut self, key: &str, open: bool, at_once: bool, cx: &mut Context<Self>) {
        let span = Self::span(if open { OPENING } else { CLOSING }, at_once, cx);
        let now = wacore::time::Instant::now();
        let fold = self.folds.entry(key.into()).or_default();
        if open && fold.open.at(now) == 0. {
            // Closing it forgot what "earlier" had shown.
            fold.earlier = Slide::default();
        }
        if fold.open.is_open() != open {
            fold.open.go(open, span, now);
        }
        cx.notify();
    }

    fn show_earlier(&mut self, key: &str, at_once: bool, cx: &mut Context<Self>) {
        let span = Self::span(OPENING, at_once, cx);
        let fold = self.folds.entry(key.into()).or_default();
        fold.earlier.go(true, span, wacore::time::Instant::now());
        cx.notify();
    }

    /// Put the keyboard on the entry after the one at `key`, or before it.
    fn focus_beside(&self, key: &str, after: bool, window: &mut Window, cx: &mut App) {
        let Some(at) = self.drawn.iter().position(|(drawn, _)| drawn == key) else {
            return;
        };
        let next = if after {
            Some(at + 1)
        } else {
            at.checked_sub(1)
        };
        if let Some((key, child)) = next.and_then(|next| self.drawn.get(next))
            && let Some(handle) = self.focus.get(key)
        {
            window.focus(handle, cx);
            self.scroll.scroll_to_item(*child);
        }
    }

    /// Everything open, and the entry at `earlier` with all of its calls.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn review_open(&mut self, earlier: &str, cx: &mut Context<Self>) {
        let keys: Vec<_> = self.entries.iter().map(|e| e.key.clone()).collect();
        for key in keys {
            self.set_open(&key, true, true, cx);
        }
        self.show_earlier(earlier, true, cx);
    }

    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn review_select(&mut self, key: &str) {
        self.selected = Some(key.into());
    }
}

/// `calls` with what `app` knows about the people in them.
pub(crate) fn rows_for(app: &WhatsAppApp, calls: Vec<CallHistoryEntry>) -> Vec<Row> {
    calls.into_iter().map(|call| row_for(app, call)).collect()
}

fn row_for(app: &WhatsAppApp, call: CallHistoryEntry) -> Row {
    let jid = call.chat_jid.clone();
    let chat = jid.as_deref().and_then(|jid| app.chat_named(jid));
    let name = chat
        .map(|chat| chat.name.clone())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            jid.as_deref()
                .and_then(|jid| jid.split_once('@'))
                .filter(|(_, server)| *server == "s.whatsapp.net")
                .map(|(phone, _)| format!("+{phone}"))
        })
        .unwrap_or_else(|| {
            if call.group {
                crate::tr!(GroupCall).into()
            } else {
                crate::tr!(UnknownContact).into()
            }
        });
    let avatar_key = chat.and_then(|chat| chat.avatar_cache_key.clone());
    Row {
        call,
        name,
        jid,
        avatar_key,
    }
}

/// The day heading a call sits under: Today, Yesterday, the weekday within
/// a week, else the date.
fn day_label(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    match (today - day).num_days() {
        0 => crate::tr!(Today).into(),
        1 => crate::tr!(Yesterday).into(),
        2..=6 => crate::utils::weekday(day.weekday(), false).to_owned(),
        _ => crate::utils::long_date(day),
    }
}

impl Render for CallHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = cx.product().metrics;
        // The app's own, so the list is as wide here as on every other screen.
        let layout = self.owner.upgrade().map_or_else(
            || {
                crate::responsive::ResponsiveLayout::new(
                    window.viewport_size(),
                    Default::default(),
                    metrics,
                )
            },
            |app| app.read(cx).responsive_layout(window, cx),
        );
        let today = velo_core::clock::now_utc()
            .with_timezone(&Local)
            .date_naive();
        let now = wacore::time::Instant::now();
        let entries = self.filtered();
        let count = entries.len();
        // Each row's picture as it is now, not as it was when the history
        // loaded: pictures arrive after the list does, and a key captured at
        // load time left every row a silhouette for good.
        let owner = self.owner.upgrade();
        let picture_of = |row: &Row| -> Option<String> {
            owner
                .as_ref()
                .and_then(|app| {
                    row.jid
                        .as_deref()
                        .and_then(|jid| app.read(cx).chat_named(jid))
                        .and_then(|chat| chat.avatar_cache_key.clone())
                })
                .or_else(|| row.avatar_key.clone())
        };

        let mut list: Vec<AnyElement> = Vec::new();
        let mut drawn = Vec::new();
        let mut last_day = None;
        for (entry, shown) in entries.into_iter().take(self.visible) {
            let row = &self.calls[shown[0]];
            let day = row
                .call
                .started_ms
                .and_then(|ms| Local.timestamp_millis_opt(ms).single())
                .map(|time| time.date_naive());
            if day != last_day {
                last_day = day;
                list.push(
                    div()
                        .flex_shrink_0()
                        .px(metrics.call_row_padding())
                        .pt(metrics.space_lg())
                        .pb(metrics.space_xs())
                        .text_size(metrics.text_small())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child(day.map_or_else(
                            || crate::tr!(EarlierWord).into(),
                            |d| day_label(d, today),
                        ))
                        .into_any_element(),
                );
            }
            drawn.push((entry.key.clone(), list.len()));
            list.push(self.render_entry(entry, &shown, picture_of(row), now, window, cx));
        }
        if self
            .folds
            .values()
            .any(|fold| fold.open.moving(now) || fold.earlier.moving(now))
        {
            window.request_animation_frame();
        }
        // Whether a name leaves room for the calls beside it depends on how
        // wide the list is, which only its layout knows.
        let width = self.width;
        let view = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, window, _| {
                let measured = bounds.size.width;
                if (measured - width).abs() > px(0.5) {
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.width = measured;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .w_full()
        .h(Pixels::ZERO);

        let filter_chip = |filter: Filter, label: &'static str, cx: &mut Context<Self>| {
            filter_tab(label, label, self.filter == filter, cx).on_click(cx.listener(
                move |view, _, _, cx| {
                    view.filter = filter;
                    view.visible = PAGE;
                    view.scroll.set_offset(Point::default());
                    cx.notify();
                },
            ))
        };

        let list_pane = div()
            .debug_selector(|| "calls-list".into())
            .w(layout.sidebar_width())
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .h(metrics.sidebar_header_height())
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(metrics.space_xl())
                    .child(
                        div()
                            .text_size(metrics.text_title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr!(LabsCalls)),
                    )
                    .child(
                        Button::new("calls-sync")
                            .ghost()
                            .small()
                            .icon(ProductIcon::RotateCw)
                            .tooltip(crate::tr!(FetchCallHistory))
                            .disabled(self.loading)
                            .on_click(cx.listener(|view, _, _, cx| view.load(true, cx))),
                    ),
            )
            .child(
                tab_row(metrics)
                    .px(metrics.space_lg())
                    .pb(metrics.space_md())
                    .child(filter_chip(Filter::All, crate::tr!(All), cx))
                    .child(filter_chip(Filter::Missed, crate::tr!(MissedCalls), cx)),
            )
            .children(self.error.clone().map(|error| {
                div()
                    .px(metrics.space_xl())
                    .text_size(metrics.text_secondary())
                    .text_color(cx.theme().danger)
                    .child(error)
            }))
            .when(self.loading && count == 0, |view| {
                view.child(
                    div()
                        .px(metrics.space_xl())
                        .text_size(metrics.text_secondary())
                        .text_color(parts::subtle(cx))
                        .child(crate::tr!(LoadingCalls)),
                )
            })
            .when(
                count == 0 && !self.loading && self.error.is_none(),
                |view| {
                    view.child(
                        div()
                            .px(metrics.space_xl())
                            .pt(metrics.space_lg())
                            .text_size(metrics.text_secondary())
                            .text_color(parts::subtle(cx))
                            .child(if self.filter == Filter::All {
                                crate::tr!(NoCallsYet)
                            } else {
                                crate::tr!(NoMissedCalls)
                            }),
                    )
                },
            )
            .child(div().flex_shrink_0().px(metrics.space_md()).child(measure))
            .child(
                div()
                    .id("call-history-list")
                    .role(Role::List)
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(metrics.space_md())
                    .pb(metrics.space_lg())
                    .flex()
                    .flex_col()
                    .children(list)
                    .when(count > self.visible, |list| {
                        list.child(
                            div().p(metrics.space_lg()).child(
                                Button::new("calls-more")
                                    .label(crate::tr!(ShowMore))
                                    .ghost()
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.visible += PAGE;
                                        cx.notify();
                                    })),
                            ),
                        )
                    }),
            );

        // The rest of the window, as WhatsApp keeps it: what calling here
        // offers, rather than a list stretched across a wide screen.
        let hero = crate::components::parts::hero_icon(
            Icon::from(ProductIcon::Phone),
            metrics.avatar_call() * 1.2,
            metrics.avatar_call() * 0.5,
            cx.theme().primary,
            cx,
        );
        let side = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(crate::theme::material::ground(
                crate::theme::material::Area::Page,
                cx,
                cx.theme().background,
            ))
            .child(crate::motion::rise_in(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(metrics.space_lg())
                    .p(metrics.space_xxl())
                    .rounded(metrics.radius_xl())
                    .glass_card(cx.theme().secondary, cx)
                    .max_w(metrics.call_card_width())
                    .text_center()
                    .child(hero)
                    .child(
                        div()
                            .text_size(metrics.text_heading())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(crate::tr!(VoiceAndVideoCalling)),
                    )
                    .child(
                        div()
                            .text_size(metrics.text_secondary())
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::tr!(CallingHint)),
                    ),
                "calls-side",
                metrics.space_lg(),
            ));
        self.drawn = drawn;
        crate::components::window_frame::back_lists(div(), layout, cx)
            .size_full()
            .flex()
            .child(list_pane)
            // A phone has the width for the list alone.
            .when(!layout.is_mobile(), |el| {
                el.child(crate::components::window_frame::page_window(layout, cx).child(side))
            })
    }
}

#[cfg(test)]
mod tests;
