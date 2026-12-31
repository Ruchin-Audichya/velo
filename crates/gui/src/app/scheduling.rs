//! Scheduled messages, from the window's side: choosing when, and seeing and
//! cancelling what is waiting in a chat.
//!
//! The daemon keeps the list and sends at the time, window open or not; this
//! side asks it to add, cancel or list, and draws its answer.

use super::*;
use crate::components::parts;
use crate::theme::Metrics;
use chrono::{Datelike as _, Local, TimeZone as _, Timelike as _};
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;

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
    let mut out = vec![(crate::tr!(InOneHour), now + chrono::TimeDelta::hours(1))];
    let today = now.date_naive();
    if now.hour() < 20
        && let Some(evening) = at(today, 20)
    {
        out.push((crate::tr!(TonightEight), evening));
    }
    if let Some(morning) = today.succ_opt().and_then(|day| at(day, 9)) {
        out.push((crate::tr!(TomorrowNine), morning));
    }
    // Monday morning, a week's start, when today is not already Monday.
    let to_monday = (7 - now.weekday().num_days_from_monday()) % 7;
    if to_monday > 1
        && let Some(monday) = today
            .checked_add_days(chrono::Days::new(u64::from(to_monday)))
            .and_then(|day| at(day, 9))
    {
        out.push((crate::tr!(MondayNine), monday));
    }
    out
}

/// "Tue 25 Nov, 9:00 AM": how a time is named back to the person.
pub(crate) fn when_label(at_ms: i64) -> String {
    Local
        .timestamp_millis_opt(at_ms)
        .single()
        .map(|at| crate::utils::when(&at))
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
        let tomorrow = velo_core::clock::now_utc()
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
        let Some(picker) = self.schedule_picker.as_ref() else {
            return;
        };
        if at <= velo_core::clock::now_utc().with_timezone(&Local) {
            self.notify_user(crate::tr!(ChooseFutureTime), notices::Tone::Problem, cx);
            return;
        }
        if self.selected_chat.as_ref() != Some(&picker.jid) {
            return;
        }
        let repeating = picker.repeat.is_some();
        if crate::labs::current().scheduling_confirmed(repeating) {
            self.submit_schedule(at, window, cx);
            return;
        }
        let date = picker.date.clone();
        let repeat = picker.repeat;
        let prompt = super::labs_confirm::Prompt::Schedule {
            when: when_label(at.timestamp_millis()),
            repeating,
        };
        self.ask_labs(
            prompt,
            move |app, window, cx| {
                // Only submit the picker the user reviewed.
                if app.schedule_picker.as_ref().is_some_and(|picker| {
                    picker.date == date
                        && picker.repeat == repeat
                        && app.selected_chat.as_ref() == Some(&picker.jid)
                }) {
                    let saved = crate::labs::update(|labs| labs.confirm_scheduling(repeating));
                    if let Err(error) = saved {
                        let message = crate::tr!(labs_not_saved, error);
                        app.notify_user(message, notices::Tone::Problem, cx);
                    }
                    app.submit_schedule(at, window, cx);
                }
            },
            cx,
        );
    }

    fn submit_schedule(
        &mut self,
        at: chrono::DateTime<Local>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if at <= velo_core::clock::now_utc().with_timezone(&Local) {
            self.notify_user(crate::tr!(ChooseFutureTime), notices::Tone::Problem, cx);
            return;
        }
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let Some(picker) = self.schedule_picker.take() else {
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
                        crate::tr!(scheduled_for, when_label(at_ms)),
                        notices::Tone::Info,
                        cx,
                    );
                }
                Ok(Err(error)) => {
                    app.notify_user(crate::tr!(not_scheduled, error), notices::Tone::Problem, cx)
                }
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
            None => self.notify_user(crate::tr!(DateTimeFormatHint), notices::Tone::Problem, cx),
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

fn card(id: &'static str, cx: &App) -> gpui::Stateful<gpui::Div> {
    parts::dialog_card(cx)
        .id(id)
        .max_h_full()
        .overflow_y_scroll()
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
        .child(parts::dialog_title(text, cx))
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
    parts::dialog_cover("schedule-modal", focus, cx)
        .debug_selector(|| "schedule-picker".into())
        .child(crate::motion::rise_in(
            card("schedule-card", cx)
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
                    presets(velo_core::clock::now_utc().with_timezone(&Local))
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
                                .child(crate::tr!(RepeatWord)),
                        )
                        .children(
                            [
                                (None, crate::tr!(RepeatOnce)),
                                (Some(velo_ipc::Repeat::Daily), crate::tr!(RepeatDaily)),
                                (Some(velo_ipc::Repeat::Weekly), crate::tr!(RepeatWeekly)),
                                (Some(velo_ipc::Repeat::Monthly), crate::tr!(RepeatMonthly)),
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
                        .child(crate::tr!(PickDateTime)),
                )
                .child(
                    div()
                        .flex()
                        .gap(metrics.space_md())
                        .child(
                            div()
                                .flex_1()
                                .child(crate::components::text_field(&picker.date)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(crate::components::text_field(&picker.time)),
                        ),
                )
                .child(
                    parts::dialog_actions(cx)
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
                                .label(crate::tr!(ScheduleWord))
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
    parts::dialog_cover("scheduled-modal", focus, cx)
        .debug_selector(|| "scheduled-list".into())
        .child(crate::motion::rise_in(
            card("scheduled-card", cx)
                .child(title(crate::tr!(LabsScheduled), metrics, cx))
                .when(empty, |el| {
                    el.child(div().text_color(muted).child(crate::tr!(NothingScheduled)))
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
                                .label(crate::tr!(Cancel))
                                .ghost()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    let id = id.clone();
                                    app.update(cx, |app, cx| app.cancel_scheduled(id, cx));
                                }),
                        )
                }))
                .child(
                    parts::dialog_actions(cx).child(
                        Button::new("scheduled-done")
                            .label(crate::tr!(CropDone))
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
                .child(if count == 1 {
                    crate::tr!(scheduled_one, when_label(next_at_ms))
                } else {
                    crate::tr!(scheduled_many, count, when_label(next_at_ms))
                }),
        )
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(primary)
                .child(crate::tr!(PaletteView)),
        )
        .on_click(move |_, _, cx| {
            app.update(cx, |app, cx| app.open_scheduled_list(cx));
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn cancelling_a_schedule_keeps_the_picker_and_draft(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(clock);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.open_schedule_picker("draft".into(), window, cx);
                for repeat in [None, Some(velo_ipc::Repeat::Weekly)] {
                    app.schedule_picker.as_mut().unwrap().repeat = repeat;
                    let now = velo_core::clock::now_utc().with_timezone(&Local);
                    app.schedule_at(now + chrono::Duration::hours(1), window, cx);
                    assert!(app.labs_confirmation.is_some());
                    app.close_overlay(window, cx);
                    assert!(app.labs_confirmation.is_none());
                    let picker = app.schedule_picker.as_ref().unwrap();
                    assert_eq!(picker.text, "draft");
                    assert_eq!(picker.repeat, repeat);
                }
            });
        });
    }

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
        let now = velo_core::clock::now_utc().with_timezone(&Local);
        for (_, at) in presets(now) {
            assert!(at > now);
        }
    }
}
