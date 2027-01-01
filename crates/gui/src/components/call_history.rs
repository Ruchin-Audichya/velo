//! The Calls screen: every call this account has a record of, newest first,
//! grouped by day, the way the phone shows them.
//!
//! A row is the person, what happened, when, and a button to call back. The
//! bookkeeping a call record carries (whether it came from a sync, the raw
//! outcome) stays out of sight: it is how the list was built, not something
//! the reader acts on.

use crate::theme::liquid_glass::LiquidSurface as _;
use chrono::{Datelike as _, Local, TimeZone as _};
use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _};
use velo_core::{CallHistoryEntry, format_duration};

use crate::app::WhatsAppApp;
use crate::components::controls::{filter_tab, tab_row};
use crate::components::window_frame::{back_lists, page_window};
use crate::components::{Avatar, ProductIcon, parts};
use crate::theme::ActiveProductTheme as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Missed,
}

/// One call, with what the window knows about who it was with.
struct Row {
    call: CallHistoryEntry,
    name: String,
    /// The chat to call back, when the call names one.
    jid: Option<String>,
    avatar_key: Option<String>,
}

pub struct CallHistory {
    owner: WeakEntity<WhatsAppApp>,
    calls: Vec<Row>,
    filter: Filter,
    loading: bool,
    error: Option<String>,
    visible: usize,
}

impl CallHistory {
    pub fn new(owner: WeakEntity<WhatsAppApp>) -> Self {
        Self {
            owner,
            calls: Vec::new(),
            filter: Filter::All,
            loading: false,
            error: None,
            visible: 100,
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
                        view.calls = owner
                            .read_with(cx, |app, _| {
                                calls.into_iter().map(|call| row_for(app, call)).collect()
                            })
                            .unwrap_or_default();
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

/// A missed call the person did not answer — the one kind drawn in red.
fn missed(call: &CallHistoryEntry) -> bool {
    call.outcome.as_deref() == Some("missed") && call.from_me != Some(true)
}

/// What happened, in the words the phone uses.
fn describe(call: &CallHistoryEntry) -> String {
    let kind = if call.video == Some(true) {
        crate::tr!(Video)
    } else {
        crate::tr!(VoiceWord)
    };
    let outcome = match call.outcome.as_deref() {
        Some("connected") => None,
        Some("answered_elsewhere") => Some(crate::tr!(AnsweredElsewhere)),
        Some("missed") if call.from_me == Some(true) => Some(crate::tr!(NoAnswer)),
        Some("missed") => Some(crate::tr!(OutcomeMissed)),
        Some("declined") => Some(crate::tr!(OutcomeDeclined)),
        Some("cancelled") => Some(crate::tr!(OutcomeCancelled)),
        Some("unavailable") => Some(crate::tr!(OutcomeUnavailable)),
        Some("failed") => Some(crate::tr!(OutcomeFailed)),
        Some("abandoned") => Some(crate::tr!(OutcomeEnded)),
        _ => None,
    };
    let video = call.video == Some(true);
    let mut line = match (call.from_me, outcome) {
        (_, Some(outcome)) => format!("{kind} · {outcome}"),
        (Some(true), None) if video => crate::tr!(OutgoingVideo).to_owned(),
        (Some(true), None) => crate::tr!(OutgoingVoice).to_owned(),
        (_, None) if video => crate::tr!(IncomingVideo).to_owned(),
        (_, None) => crate::tr!(IncomingVoice).to_owned(),
    };
    if let Some(seconds) = call.duration_seconds.filter(|s| *s > 0) {
        line.push_str(&format!(" · {}", format_duration(seconds)));
    }
    line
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
        let rows: Vec<&Row> = self
            .calls
            .iter()
            .filter(|row| match self.filter {
                Filter::All => true,
                Filter::Missed => missed(&row.call),
            })
            .collect();
        let count = rows.len();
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
        let mut last_day = None;
        for (index, row) in rows.into_iter().take(self.visible).enumerate() {
            let local = row
                .call
                .started_ms
                .and_then(|ms| Local.timestamp_millis_opt(ms).single());
            let day = local.map(|time| time.date_naive());
            if day != last_day {
                last_day = day;
                list.push(
                    div()
                        .flex_shrink_0()
                        .px(metrics.space_lg())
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
            let time = local.map_or_else(String::new, |t| t.format("%H:%M").to_string());
            let is_missed = missed(&row.call);
            let outgoing = row.call.from_me == Some(true);
            let video = row.call.video == Some(true);
            let hover = crate::theme::material::hovered_row(cx);
            let call_back = row.jid.clone().filter(|_| !row.call.group).map(|jid| {
                let owner = self.owner.clone();
                Button::new(("call-back", index))
                    .ghost()
                    .small()
                    .icon(Icon::from(if video {
                        ProductIcon::Video
                    } else {
                        ProductIcon::Phone
                    }))
                    .tooltip(if video {
                        crate::tr!(VideoCall)
                    } else {
                        crate::tr!(VoiceCall)
                    })
                    .on_click(move |_, _, cx| {
                        let jid = jid.clone();
                        let _ = owner.update(cx, |app, cx| app.start_call(jid, video, cx));
                    })
            });
            let identity = row.jid.clone().unwrap_or_else(|| row.call.id.clone());
            list.push(
                div()
                    .id(("call-row", index))
                    // Never squeezed: a long history in a column that fits
                    // its children shrank every row below its own height,
                    // and they drew over one another.
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(metrics.space_lg())
                    .h(metrics.chat_row_height())
                    .px(metrics.space_lg())
                    .rounded(metrics.list_row_radius())
                    .hover(move |style| style.bg(hover))
                    .child(
                        Avatar::new(identity, &row.name, metrics.avatar_row())
                            .group(row.call.group)
                            .picture(picture_of(row), None),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(metrics.space_xxs())
                            .child(
                                div()
                                    .truncate()
                                    .text_size(metrics.text_body())
                                    .text_color(if is_missed {
                                        cx.theme().danger
                                    } else {
                                        cx.theme().foreground
                                    })
                                    .child(row.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(metrics.space_xs())
                                    .min_w_0()
                                    .text_size(metrics.text_secondary())
                                    .text_color(parts::subtle(cx))
                                    .child(
                                        Icon::new(if outgoing {
                                            IconName::ArrowUp
                                        } else {
                                            IconName::ArrowDown
                                        })
                                        .size(metrics.icon_small())
                                        .text_color(
                                            if is_missed {
                                                cx.theme().danger
                                            } else {
                                                cx.theme().primary
                                            },
                                        ),
                                    )
                                    .child(div().truncate().child(describe(&row.call))),
                            ),
                    )
                    .child(
                        div()
                            .text_size(metrics.text_meta())
                            .text_color(parts::subtle(cx))
                            .child(time),
                    )
                    .children(call_back)
                    .into_any_element(),
            );
        }

        let filter_chip = |filter: Filter, label: &'static str, cx: &mut Context<Self>| {
            filter_tab(label, label, self.filter == filter, cx).on_click(cx.listener(
                move |view, _, _, cx| {
                    view.filter = filter;
                    view.visible = 100;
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
            .child(
                div()
                    .id("call-history-list")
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
                                        view.visible += 100;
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
        back_lists(div(), layout, cx)
            .size_full()
            .flex()
            .child(list_pane)
            // A phone has the width for the list alone.
            .when(!layout.is_mobile(), |el| {
                el.child(page_window(layout, cx).child(side))
            })
    }
}

#[cfg(test)]
mod tests {
    // Named, not `super::*`: the glob brings gpui's own `test` macro along,
    // which shadows the standard one.
    use super::{CallHistoryEntry, day_label, describe, missed};

    fn call(from_me: bool, outcome: &str, seconds: Option<u32>) -> CallHistoryEntry {
        CallHistoryEntry {
            id: "c".into(),
            chat_jid: None,
            caller_jid: None,
            started_ms: None,
            from_me: Some(from_me),
            video: Some(false),
            group: false,
            duration_seconds: seconds,
            outcome: Some(outcome.into()),
            synced: true,
        }
    }

    #[test]
    fn a_call_reads_the_way_the_phone_says_it() {
        assert_eq!(
            describe(&call(true, "connected", Some(133))),
            "Outgoing voice · 2:13"
        );
        assert_eq!(describe(&call(false, "missed", None)), "Voice · missed");
        assert_eq!(
            describe(&call(true, "missed", Some(0))),
            "Voice · no answer"
        );
        assert!(missed(&call(false, "missed", None)));
        assert!(!missed(&call(true, "missed", None)));
    }

    #[test]
    fn days_are_named_like_the_phone_names_them() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 19).unwrap();
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(today.pred_opt().unwrap(), today), "Yesterday");
        let earlier = chrono::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
        assert_eq!(day_label(earlier, today), "2 October 2026");
    }
}
