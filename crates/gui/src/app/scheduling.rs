//! Scheduled messages, from the window's side: choosing when, and seeing and
//! cancelling what is waiting in a chat.
//!
//! The daemon keeps the list and sends at the time, window open or not; this
//! side asks it to add, cancel or list, and draws its answer.

use super::*;
use crate::theme::Metrics;
use chrono::{Datelike as _, Local, TimeZone as _, Timelike as _};
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};

/// The time picker, while a message is being scheduled.
pub(super) struct SchedulePicker {
    jid: String,
    text: String,
    date: Entity<InputState>,
    time: Entity<InputState>,
    repeat: Option<velo_ipc::Repeat>,
}

/// The scheduled messages of the chat on screen, while their list is open.
pub(super) struct ScheduledList {
    jid: String,
}

/// The quick choices, worked out from now.
fn presets(now: chrono::DateTime<Local>) -> Vec<(&'static str, chrono::DateTime<Local>)> {
    let at = |day: chrono::NaiveDate, hour: u32| {
        Local
            .from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap_or_default())
            .earliest()
    };
    let mut out = vec![("In 1 hour", now + chrono::TimeDelta::hours(1))];
    let today = now.date_naive();
    if now.hour() < 20
        && let Some(evening) = at(today, 20)
    {
        out.push(("Tonight, 8 PM", evening));
    }
    if let Some(morning) = today.succ_opt().and_then(|day| at(day, 9)) {
        out.push(("Tomorrow, 9 AM", morning));
    }
    // Monday morning, a week's start, when today is not already Monday.
    let to_monday = (7 - now.weekday().num_days_from_monday()) % 7;
    if to_monday > 1
        && let Some(monday) = today
            .checked_add_days(chrono::Days::new(u64::from(to_monday)))
            .and_then(|day| at(day, 9))
    {
        out.push(("Monday, 9 AM", monday));
    }
    out
}

/// "Tue 25 Nov, 9:00 AM": how a time is named back to the person.
pub(crate) fn when_label(at_ms: i64) -> String {
    Local
        .timestamp_millis_opt(at_ms)
        .single()
        .map(|at| at.format("%a %-d %b, %-I:%M %p").to_string())
        .unwrap_or_default()
}

/// A typed date (YYYY-MM-DD) and time (HH:MM, 24-hour or with am/pm).
fn parse_custom(date: &str, time: &str) -> Option<chrono::DateTime<Local>> {
    let day = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time = time.trim().to_ascii_lowercase();
    let clock = ["%H:%M", "%I:%M %p", "%I:%M%p", "%I %p", "%I%p"]
        .iter()
        .find_map(|format| chrono::NaiveTime::parse_from_str(&time, format).ok())?;
    Local.from_local_datetime(&day.and_time(clock)).earliest()
}

impl WhatsAppApp {
    /// Choose when to send what is in the composer.
    pub(super) fn open_schedule_picker(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        let tomorrow = wacore::time::now_utc()
            .with_timezone(&Local)
            .date_naive()
            .succ_opt()
            .unwrap_or_default();
        let date = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD")
                .default_value(tomorrow.format("%Y-%m-%d").to_string())
        });
        let time = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("9:00 am")
                .default_value("9:00 am")
        });
        self.schedule_picker = Some(SchedulePicker {
            jid,
            text,
            date,
            time,
            repeat: None,
        });
        cx.notify();
    }

    pub(super) fn close_schedule_picker(&mut self, cx: &mut Context<Self>) -> bool {
        if self.schedule_picker.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    fn schedule_at(
        &mut self,
        at: chrono::DateTime<Local>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.schedule_picker.take() else {
            return;
        };
        if at <= wacore::time::now_utc().with_timezone(&Local) {
            self.notify_user("Choose a time in the future.", notices::Tone::Problem, cx);
            self.schedule_picker = Some(picker);
            return;
        }
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let at_ms = at.timestamp_millis();
        let answer =
            client.schedule_message(&picker.jid, picker.text.clone(), at_ms, picker.repeat);
        // The text leaves the composer now: it is the daemon's to send.
        // The click's own window: asking for it by handle here fails, since
        // it is the window being updated, and the text used to stay put.
        if let Some(input) = self.input_area.clone() {
            input.update(cx, |view, cx| view.clear_text(window, cx));
        }
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let answer = answer.await;
            let _ = entity.update(cx, |app, cx| match answer {
                Ok(Ok(items)) => {
                    app.scheduled = items;
                    app.notify_user(
                        format!("Scheduled for {}.", when_label(at_ms)),
                        notices::Tone::Info,
                        cx,
                    );
                }
                Ok(Err(error)) => app.notify_user(
                    format!("The message couldn't be scheduled: {error}"),
                    notices::Tone::Problem,
                    cx,
                ),
                Err(_) => {}
            });
        })
        .detach();
        cx.notify();
    }

    fn schedule_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.schedule_picker.as_ref() else {
            return;
        };
        let date = picker.date.read(cx).value().to_string();
        let time = picker.time.read(cx).value().to_string();
        match parse_custom(&date, &time) {
            Some(at) => self.schedule_at(at, window, cx),
            None => self.notify_user(
                "Write the date as 2026-12-31 and the time as 9:00 am or 21:00.",
                notices::Tone::Problem,
                cx,
            ),
        }
    }

    /// Ask the daemon what is waiting, for the strip above the composer.
    pub(super) fn refresh_scheduled(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let answer = client.list_scheduled();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            if let Ok(Ok(items)) = answer.await {
                let _ = entity.update(cx, |app, cx| {
                    app.scheduled = items;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn cancel_scheduled(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let answer = client.cancel_scheduled(id);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            if let Ok(Ok(items)) = answer.await {
                let _ = entity.update(cx, |app, cx| {
                    app.scheduled = items;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The scheduled messages for the chat on screen.
    /// Every scheduled message, soonest first.
    pub(crate) fn all_scheduled(&self) -> &[velo_ipc::ScheduledMessage] {
        &self.scheduled
    }

    /// How many messages are waiting, in every chat.
    pub(crate) fn scheduled_count(&self) -> usize {
        self.scheduled.len()
    }

    pub(crate) fn scheduled_here(&self) -> Vec<velo_ipc::ScheduledMessage> {
        let Some(jid) = self.selected_chat.as_deref() else {
            return Vec::new();
        };
        self.scheduled
            .iter()
            .filter(|item| item.jid == jid)
            .cloned()
            .collect()
    }

    pub(super) fn open_scheduled_list(&mut self, cx: &mut Context<Self>) {
        if let Some(jid) = self.selected_chat.clone() {
            self.scheduled_list = Some(ScheduledList { jid });
            self.refresh_scheduled(cx);
            cx.notify();
        }
    }

    pub(super) fn close_scheduled_list(&mut self, cx: &mut Context<Self>) -> bool {
        if self.scheduled_list.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }
}

fn card(id: &'static str, metrics: Metrics, cx: &App) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w_full()
        .max_w(metrics.bubble_max_width())
        .max_h_full()
        .overflow_y_scroll()
        .p(metrics.space_xxl())
        .rounded(metrics.radius_xl())
        .bg(cx.theme().background)
        .flex()
        .flex_col()
        .gap(metrics.space_lg())
}

fn scrim(
    id: &'static str,
    focus: &FocusHandle,
    metrics: Metrics,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(metrics.space_xxl())
        .bg(crate::components::parts::scrim(cx).opacity(0.92))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn title(text: &'static str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .child(
            gpui_component::Icon::new(crate::components::ProductIcon::CalendarClock)
                .size(metrics.scaled(22.))
                .text_color(cx.theme().primary),
        )
        .child(
            div()
                .text_size(metrics.text_title())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(text),
        )
}

pub(super) fn render_schedule_picker(
    picker: &SchedulePicker,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let muted = cx.theme().muted_foreground;
    let hover = cx.theme().secondary;
    let preview: String = picker.text.chars().take(140).collect();
    let cancel = app.clone();
    let custom = app.clone();
    scrim("schedule-modal", focus, metrics, cx)
        .debug_selector(|| "schedule-picker".into())
        .child(crate::motion::rise_in(
            card("schedule-card", metrics, cx)
                .child(title(crate::tr!(ScheduleMessage), metrics, cx))
                .child(
                    div()
                        .p(metrics.space_md())
                        .rounded(metrics.radius_lg())
                        .bg(cx.theme().secondary)
                        .text_size(metrics.text_body())
                        .child(preview),
                )
                .children(
                    presets(wacore::time::now_utc().with_timezone(&Local))
                        .into_iter()
                        .enumerate()
                        .map(|(index, (label, at))| {
                            let app = app.clone();
                            div()
                                .id(("schedule-preset", index))
                                .flex()
                                .justify_between()
                                .items_center()
                                .px(metrics.space_lg())
                                .py(metrics.space_md())
                                .rounded(metrics.radius_lg())
                                .cursor_pointer()
                                .hover(move |style| style.bg(hover))
                                .child(div().text_size(metrics.text_body()).child(label))
                                .child(
                                    div()
                                        .text_size(metrics.text_small())
                                        .text_color(muted)
                                        .child(when_label(at.timestamp_millis())),
                                )
                                .on_click(move |_, window, cx| {
                                    app.update(cx, |app, cx| app.schedule_at(at, window, cx));
                                })
                        }),
                )
                .child({
                    let current = picker.repeat;
                    let primary = cx.theme().primary;
                    let border = cx.theme().border;
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_sm())
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .text_color(muted)
                                .child("Repeat"),
                        )
                        .children(
                            [
                                (None, "Once"),
                                (Some(velo_ipc::Repeat::Daily), "Daily"),
                                (Some(velo_ipc::Repeat::Weekly), "Weekly"),
                                (Some(velo_ipc::Repeat::Monthly), "Monthly"),
                            ]
                            .into_iter()
                            .map(|(repeat, label)| {
                                let app = app.clone();
                                let on = current == repeat;
                                div()
                                    .id(gpui::SharedString::from(format!("repeat-{label}")))
                                    .px(metrics.space_md())
                                    .py(metrics.space_xxs())
                                    .rounded_full()
                                    .cursor_pointer()
                                    .text_size(metrics.text_small())
                                    .border_1()
                                    .border_color(if on { primary } else { border })
                                    .when(on, |el| el.bg(primary.opacity(0.14)).text_color(primary))
                                    .child(label)
                                    .on_click(move |_, _, cx| {
                                        app.update(cx, |app, cx| {
                                            if let Some(picker) = app.schedule_picker.as_mut() {
                                                picker.repeat = repeat;
                                            }
                                            cx.notify();
                                        });
                                    })
                            }),
                        )
                })
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child("Or pick a date and time"),
                )
                .child(
                    div()
                        .flex()
                        .gap(metrics.space_md())
                        .child(div().flex_1().child(Input::new(&picker.date)))
                        .child(div().flex_1().child(Input::new(&picker.time))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(metrics.space_lg())
                        .child(
                            Button::new("schedule-cancel")
                                .label(crate::tr!(Cancel))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    cancel.update(cx, |app, cx| {
                                        app.close_schedule_picker(cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("schedule-confirm")
                                .label("Schedule")
                                .primary()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    custom.update(cx, |app, cx| app.schedule_custom(window, cx));
                                }),
                        ),
                ),
            "schedule-rise",
            metrics.scaled(12.),
        ))
        .focus_trap("schedule-trap", focus)
}

pub(super) fn render_scheduled_list(
    list: &ScheduledList,
    items: &[velo_ipc::ScheduledMessage],
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let muted = cx.theme().muted_foreground;
    let close = app.clone();
    let here: Vec<velo_ipc::ScheduledMessage> = items
        .iter()
        .filter(|item| item.jid == list.jid)
        .cloned()
        .collect();
    let empty = here.is_empty();
    scrim("scheduled-modal", focus, metrics, cx)
        .debug_selector(|| "scheduled-list".into())
        .child(crate::motion::rise_in(
            card("scheduled-card", metrics, cx)
                .child(title("Scheduled messages", metrics, cx))
                .when(empty, |el| {
                    el.child(
                        div()
                            .text_color(muted)
                            .child("Nothing is scheduled in this chat."),
                    )
                })
                .children(here.into_iter().map(|item| {
                    let app = app.clone();
                    let id = item.id.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_lg())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(metrics.text_small())
                                        .text_color(cx.theme().primary)
                                        .child(when_label(item.at_ms)),
                                )
                                .child(
                                    crate::components::parts::one_line()
                                        .text_size(metrics.text_body())
                                        .child(item.text.clone()),
                                ),
                        )
                        .child(
                            Button::new(gpui::SharedString::from(format!("unschedule-{id}")))
                                .label("Cancel")
                                .ghost()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    let id = id.clone();
                                    app.update(cx, |app, cx| app.cancel_scheduled(id, cx));
                                }),
                        )
                }))
                .child(
                    div().flex().justify_end().child(
                        Button::new("scheduled-done")
                            .label("Done")
                            .disabled(false)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                close.update(cx, |app, cx| {
                                    app.close_scheduled_list(cx);
                                });
                            }),
                    ),
                ),
            "scheduled-rise",
            metrics.scaled(12.),
        ))
        .focus_trap("scheduled-trap", focus)
}

/// The line above the composer while this chat has messages waiting.
pub(crate) fn render_scheduled_strip(
    count: usize,
    next_at_ms: i64,
    app: Entity<WhatsAppApp>,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let primary = cx.theme().primary;
    div()
        .id("scheduled-strip")
        .debug_selector(|| "scheduled-strip".into())
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .px(metrics.space_xl())
        .py(metrics.space_sm())
        .bg(primary.opacity(0.08))
        .border_t_1()
        .border_color(cx.theme().border)
        .cursor_pointer()
        .hover(move |style| style.bg(primary.opacity(0.14)))
        .child(
            gpui_component::Icon::new(crate::components::ProductIcon::CalendarClock)
                .size(metrics.icon_small())
                .text_color(primary),
        )
        .child(
            div()
                .flex_1()
                .text_size(metrics.text_small())
                .child(format!(
                    "{count} scheduled message{} · next {}",
                    if count == 1 { "" } else { "s" },
                    when_label(next_at_ms)
                )),
        )
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(primary)
                .child("View"),
        )
        .on_click(move |_, _, cx| {
            app.update(cx, |app, cx| app.open_scheduled_list(cx));
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_time_is_read_in_either_clock() {
        let morning = parse_custom("2030-01-02", "9:30 am").unwrap();
        assert_eq!((morning.hour(), morning.minute()), (9, 30));
        let evening = parse_custom("2030-01-02", "21:05").unwrap();
        assert_eq!((evening.hour(), evening.minute()), (21, 5));
        assert!(parse_custom("tomorrow", "9").is_none());
    }

    #[test]
    fn every_preset_is_in_the_future() {
        let now = wacore::time::now_utc().with_timezone(&Local);
        for (_, at) in presets(now) {
            assert!(at > now);
        }
    }
}
