//! "Message info": who a message this account sent was delivered to and seen
//! by, and when.
//!
//! A panel that slides in from the right, over the conversation. In a group
//! it counts who has seen the message and lists people under three tabs; in a
//! direct chat it is a short timeline. It keeps up while it is open: a
//! receipt for the message on show asks for the list again.
//!
//! On the confirmation surface, so the root's keyboard rules (Escape, the
//! focus trap) hold for it as they do for a deletion; the two never show
//! together.

use std::collections::HashSet;

use super::*;
use crate::components::parts;
use crate::theme::Metrics;
use chrono::{DateTime, Utc};
use gpui::SharedString;
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use velo_core::{Chat, GroupRoster, MessageInfo, MessageStatus, SystemNotice};

/// Open from one message's menu.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = message, no_json)]
pub struct ShowMessageInfo {
    pub jid: gpui::SharedString,
    pub id: gpui::SharedString,
}

/// Which people a group's panel is listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Seen,
    Delivered,
    Waiting,
}

pub(super) struct MessageInfoPanel {
    jid: String,
    message_id: String,
    is_group: bool,
    preview: String,
    sent_at: DateTime<Utc>,
    /// What it was sent from, when that is known and to be shown.
    device: Option<velo_core::SenderDevice>,
    /// The tab the reader chose. Until they do, the panel opens on the first
    /// one with anybody in it.
    tab: Option<Tab>,
    refresh_queued: bool,
    answer: Option<Result<MessageInfo, String>>,
}

/// A receipt is announced before the store has written it down, so the list
/// is asked for a moment later, and once more for a store that was busy.
const REFRESH_AFTER: [std::time::Duration; 2] = [
    std::time::Duration::from_millis(400),
    std::time::Duration::from_millis(1600),
];

impl WhatsAppApp {
    pub(super) fn open_message_info(
        &mut self,
        jid: &str,
        message_id: &str,
        cx: &mut Context<Self>,
    ) {
        if self.delete_confirmation.is_some()
            || self.chat_confirmation.is_some()
            || self.forward_picker.is_some()
        {
            return;
        }
        let Some(chat) = self.find_chat(jid) else {
            return;
        };
        let Some(message) = chat.messages.iter().find(|m| m.id == message_id) else {
            return;
        };
        if !message.is_from_me {
            return;
        }
        self.message_info = Some(MessageInfoPanel {
            jid: jid.to_owned(),
            message_id: message_id.to_owned(),
            is_group: chat.is_group,
            preview: message.preview_text().chars().take(240).collect(),
            sent_at: message.timestamp,
            device: crate::labs::sender_device_shown(message),
            tab: None,
            refresh_queued: false,
            answer: None,
        });
        self.poll_votes = None;
        // Who is still waiting is the roster less everyone who answered.
        self.request_group_members(jid);
        self.ask_message_info(cx);
        cx.notify();
    }

    /// Ask the daemon for the receipts of the message on show.
    fn ask_message_info(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.message_info.as_mut() else {
            return;
        };
        let (jid, id) = (panel.jid.clone(), panel.message_id.clone());
        let Some(client) = self.client.as_ref() else {
            panel
                .answer
                .get_or_insert_with(|| Err("not connected to Velo's background service".into()));
            return;
        };
        let answer = client.message_info(jid.clone(), id.clone());
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer
                .await
                .unwrap_or_else(|_| Err("the answer never arrived".to_string()));
            let _ = entity.update(cx, |app, cx| {
                if let Some(panel) = app.message_info.as_mut()
                    && panel.jid == jid
                    && panel.message_id == id
                {
                    // A refresh that failed leaves the list already on show.
                    if result.is_ok() || !matches!(panel.answer, Some(Ok(_))) {
                        panel.answer = Some(result);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Receipts arrived for these messages: if one of them is on show, ask
    /// for its list again. A burst of receipts is one question.
    pub(super) fn refresh_message_info_for(
        &mut self,
        message_ids: &[String],
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.message_info.as_mut() else {
            return;
        };
        if panel.refresh_queued || !message_ids.contains(&panel.message_id) {
            return;
        }
        panel.refresh_queued = true;
        let id = panel.message_id.clone();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            for delay in REFRESH_AFTER {
                cx.background_executor().timer(delay).await;
                let _ = entity.update(cx, |app, cx| {
                    if let Some(panel) = app.message_info.as_mut()
                        && panel.message_id == id
                    {
                        panel.refresh_queued = false;
                        app.ask_message_info(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn show_message_info_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if let Some(panel) = self.message_info.as_mut() {
            panel.tab = Some(tab);
            cx.notify();
        }
    }

    /// Fill the panel in without a daemon, for the synthetic review window.
    #[cfg(test)]
    pub(super) fn review_message_info_answer(&mut self, info: MessageInfo) {
        if let Some(panel) = self.message_info.as_mut() {
            panel.answer = Some(Ok(info));
        }
    }

    /// Close the panel, if it is up. For Escape and the close button.
    pub(super) fn close_message_info(&mut self, cx: &mut Context<Self>) -> bool {
        if self.message_info.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }
}

/// One line of a group's list.
#[derive(Clone, Debug, PartialEq)]
struct Person {
    jid: String,
    name: String,
    at: Option<DateTime<Utc>>,
    played_at: Option<DateTime<Utc>>,
}

/// Everyone a group message went to, by how far it got with them.
#[derive(Debug, Default, PartialEq)]
struct People {
    seen: Vec<Person>,
    delivered: Vec<Person>,
    /// `None` until the group's members are known: nobody can be said to be
    /// waiting before that, and there is no "of how many".
    waiting: Option<Vec<Person>>,
}

impl People {
    fn sort(info: &MessageInfo, roster: Option<&GroupRoster>, later: &HashSet<&str>) -> Self {
        // An empty roster is a group this account left, not an empty group.
        let members = roster
            .map(|roster| roster.members.as_slice())
            .filter(|members| !members.is_empty());
        let mut people = Self::default();
        for recipient in &info.recipients {
            let known = || {
                members?
                    .iter()
                    .find(|member| recipient.is_known_as(&member.jid))
                    .and_then(|member| member.name.clone().or_else(|| member.phone.clone()))
            };
            let mut person = Person {
                jid: recipient.jid.clone(),
                name: recipient
                    .name
                    .clone()
                    .or_else(known)
                    .or_else(|| velo_core::format_phone_jid(&recipient.jid))
                    .unwrap_or_else(|| crate::tr!(UnknownContact).to_string()),
                at: recipient.read_time(),
                played_at: recipient.played_at,
            };
            if recipient.has_read() {
                people.seen.push(person);
            } else if recipient.delivered_at.is_some() {
                person.at = recipient.delivered_at;
                people.delivered.push(person);
            }
        }
        // The latest first, so somebody opening it now appears at the top.
        people.seen.sort_by_key(|p| std::cmp::Reverse(p.at));
        people.delivered.sort_by_key(|p| std::cmp::Reverse(p.at));

        people.waiting = members.map(|members| {
            let answered: HashSet<&str> = info
                .recipients
                .iter()
                .flat_map(|r| std::iter::once(&r.jid).chain(&r.aliases))
                .map(String::as_str)
                .collect();
            let mut waiting: Vec<Person> = members
                .iter()
                .filter(|m| {
                    !m.is_self
                        && !answered.contains(m.jid.as_str())
                        && !later.contains(m.jid.as_str())
                })
                .map(|m| Person {
                    jid: m.jid.clone(),
                    name: m
                        .name
                        .clone()
                        .or_else(|| m.phone.clone())
                        .or_else(|| velo_core::format_phone_jid(&m.jid))
                        .unwrap_or_else(|| crate::tr!(UnknownContact).to_string()),
                    at: None,
                    played_at: None,
                })
                .collect();
            waiting.sort_by_key(|p| p.name.to_lowercase());
            waiting
        });
        people
    }

    fn of(&self, tab: Tab) -> &[Person] {
        match tab {
            Tab::Seen => &self.seen,
            Tab::Delivered => &self.delivered,
            Tab::Waiting => self.waiting.as_deref().unwrap_or_default(),
        }
    }

    fn tabs(&self) -> &'static [Tab] {
        if self.waiting.is_some() {
            &[Tab::Seen, Tab::Delivered, Tab::Waiting]
        } else {
            &[Tab::Seen, Tab::Delivered]
        }
    }

    /// Where the panel opens: the furthest the message got with anybody.
    fn first_tab(&self) -> Tab {
        self.tabs()
            .iter()
            .copied()
            .find(|&tab| !self.of(tab).is_empty())
            .unwrap_or(Tab::Seen)
    }

    fn total(&self) -> Option<usize> {
        let waiting = self.waiting.as_ref()?;
        Some(self.seen.len() + self.delivered.len() + waiting.len())
    }
}

/// Who was added to the group after `sent_at`, by every address the notice
/// gave. The message was never sent to them, so they are not waiting for it.
fn joined_after(chat: &Chat, sent_at: DateTime<Utc>) -> HashSet<&str> {
    chat.messages
        .iter()
        .filter(|message| message.timestamp > sent_at)
        .filter_map(|message| match &message.system {
            Some(SystemNotice::GroupMembership(change))
                if change.action == velo_core::MembershipAction::Add =>
            {
                Some(&change.participants)
            }
            _ => None,
        })
        .flatten()
        .flat_map(|p| {
            [
                Some(&p.jid),
                p.phone_jid.as_ref(),
                p.lid.as_ref(),
                p.canonical_jid.as_ref(),
            ]
        })
        .flatten()
        .map(String::as_str)
        .collect()
}

fn when(at: DateTime<Utc>) -> String {
    crate::utils::format_status_time(&at)
}

fn note(text: impl Into<SharedString>, metrics: Metrics, cx: &App) -> gpui::Div {
    div()
        .text_size(metrics.text_small())
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// A poll first shows how it stands, and opens who voted.
fn render_poll_line(
    panel: &MessageInfoPanel,
    state: &WhatsAppApp,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> Option<Button> {
    use crate::components::poll_row::{PollInks, render_small_bars, shares, voted_text};
    let poll = state.poll_shown(&panel.jid, &panel.message_id)?;
    let more = state.earlier_votes_missing(&panel.jid, &panel.message_id);
    let voted =
        voted_text(poll.votes.len(), more).unwrap_or_else(|| crate::tr!(NoVotesYet).to_string());
    let app = app.clone();
    let (jid, id) = (panel.jid.clone(), panel.message_id.clone());
    Some(
        Button::new("message-info-poll")
            .custom(PollInks::on_bubble(false, cx).button(cx))
            .bg(PollInks::on_bubble(false, cx).row)
            .debug_selector(|| "message-info-poll".into())
            .flex_shrink_0()
            .w_full()
            .h(metrics.scaled(54.))
            .p_0()
            .rounded(metrics.radius_md())
            .cursor_pointer()
            .accessibility_label(format!(
                "{}: {}, {voted}",
                crate::tr!(PollVotesTitle),
                poll.question
            ))
            .on_click(move |event, window, cx| {
                let by_key = event.is_keyboard();
                app.update(cx, |app, cx| {
                    app.open_poll_votes(&jid, &id, None, by_key, window, cx);
                });
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(metrics.space_lg())
                    .px(metrics.space_lg())
                    .child(render_small_bars(&shares(&poll), metrics.scaled(32.), cx))
                    .child(
                        parts::detail_stack()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(metrics.text_body())
                                    .child(poll.question.clone()),
                            )
                            .child(
                                div()
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(voted),
                            ),
                    )
                    .child(
                        gpui_component::Icon::new(gpui_component::IconName::ChevronRight)
                            .size(metrics.icon_small())
                            .text_color(cx.theme().muted_foreground),
                    ),
            ),
    )
}

/// The message itself, as the bubble it is in the conversation.
fn render_preview(
    panel: &MessageInfoPanel,
    status: MessageStatus,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let product = cx.product();
    let ground: gpui::Background = product.glass.as_ref().map_or_else(
        || product.hsla(product.palette.message_sent).into(),
        |glass| glass.bubble(true),
    );
    let bubble = div().flex().flex_shrink_0().justify_end().child(
        div()
            .max_w_full()
            .min_w_0()
            .px(metrics.bubble_padding_x())
            .py(metrics.bubble_padding_y())
            .rounded(metrics.radius_bubble())
            .rounded_br(metrics.radius_bubble_tail())
            .bg(ground)
            .flex()
            .flex_col()
            .gap(metrics.space_xxs())
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(metrics.text_body())
                    .line_clamp(4)
                    .child(panel.preview.clone()),
            )
            .child(
                parts::meta()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(metrics.space_xs())
                    .text_size(metrics.text_micro())
                    .text_color(product.hsla(product.ticks.sent.delivered))
                    .child(when(panel.sent_at))
                    .child(crate::components::bubble_status_ticks(
                        status,
                        metrics.icon_small(),
                        cx,
                    )),
            ),
    );
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(metrics.space_xs())
        .child(bubble)
        .children(panel.device.map(|device| {
            note(
                crate::components::message_bubble::sender_device_label(device),
                metrics,
                cx,
            )
            .text_right()
        }))
}

fn headline(text: impl Into<SharedString>, metrics: Metrics) -> gpui::Stateful<gpui::Div> {
    div()
        .id("message-info-headline")
        .debug_selector(|| "message-info-headline".into())
        .text_size(metrics.text_title())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text.into())
}

/// How far the message got, as one bar: seen, then delivered, then the rest.
fn render_bar(people: &People, total: usize, metrics: Metrics, cx: &App) -> gpui::Div {
    let share = |count: usize| count as f32 / total.max(1) as f32;
    let product = cx.product();
    let reached = people.seen.len() + people.delivered.len();
    let fill = |id: &'static str, share: f32, ink: gpui::Hsla| {
        crate::motion::glide(
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .rounded_full()
                .bg(ink),
            id,
            share,
            |el, share| el.w(gpui::relative(share.clamp(0., 1.))),
        )
    };
    div()
        .relative()
        .w_full()
        .h(metrics.space_sm())
        .flex_shrink_0()
        .rounded_full()
        .overflow_hidden()
        .bg(cx.theme().muted_foreground.opacity(0.16))
        .child(fill(
            "message-info-delivered-share",
            share(reached),
            cx.theme().muted_foreground.opacity(0.42),
        ))
        .child(fill(
            "message-info-seen-share",
            share(people.seen.len()),
            product.hsla(product.ticks.background.read),
        ))
}

/// The three counts, with a marker that slides to the one on show.
fn render_tabs(
    people: &People,
    current: Tab,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let tabs = people.tabs();
    let width = 1. / tabs.len() as f32;
    let index = tabs.iter().position(|&tab| tab == current).unwrap_or(0);
    div()
        .w_full()
        .flex_shrink_0()
        .p(metrics.space_xxs())
        .rounded(metrics.radius_md())
        .bg(cx.theme().muted_foreground.opacity(0.12))
        .child(
            div()
                .relative()
                .w_full()
                .flex()
                .child(crate::motion::glide(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .w(gpui::relative(width))
                        .rounded(metrics.radius_sm())
                        .bg(cx.theme().primary.opacity(0.20))
                        .border_1()
                        .border_color(cx.theme().primary.opacity(0.45)),
                    "message-info-tab-marker",
                    index as f32,
                    move |el, at| el.left(gpui::relative(at * width)),
                ))
                .children(tabs.iter().map(|&tab| {
                    let (id, label) = match tab {
                        Tab::Seen => ("message-info-seen", crate::tr!(SeenTab)),
                        Tab::Delivered => ("message-info-delivered", crate::tr!(Delivered)),
                        Tab::Waiting => ("message-info-waiting", crate::tr!(WaitingTab)),
                    };
                    let count = people.of(tab).len();
                    let choose = app.clone();
                    let ink = if tab == current {
                        cx.theme().foreground
                    } else {
                        cx.theme().muted_foreground
                    };
                    div()
                        .debug_selector(move || id.into())
                        .flex_1()
                        .min_w_0()
                        .child(
                            Button::new(id)
                                .ghost()
                                .w_full()
                                .h(metrics.icon_button())
                                .px(metrics.space_xs())
                                .tab_stop(true)
                                .cursor_pointer()
                                .accessibility_label(format!("{label}: {count}"))
                                .on_click(move |_, _, cx| {
                                    choose.update(cx, |app, cx| {
                                        app.show_message_info_tab(tab, cx);
                                    });
                                })
                                .child(
                                    parts::meta()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(metrics.text_small())
                                        .text_color(ink)
                                        .when(tab == current, |el| {
                                            el.font_weight(gpui::FontWeight::SEMIBOLD)
                                        })
                                        .child(format!("{label} {count}")),
                                ),
                        )
                })),
        )
}

fn render_person(
    person: &Person,
    tab: Tab,
    picture: Option<String>,
    media: Option<Arc<dyn crate::session::MediaCache>>,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let status = match tab {
        Tab::Seen => MessageStatus::Read,
        Tab::Delivered => MessageStatus::Delivered,
        Tab::Waiting => MessageStatus::Sent,
    };
    let line = match (person.at, person.played_at) {
        (Some(at), Some(played)) if played != at => {
            format!("{} · {}", when(at), crate::tr!(played_at, when(played)))
        }
        (Some(_), Some(played)) => crate::tr!(played_at, when(played)),
        (Some(at), None) => when(at),
        (None, _) => crate::tr!(WaitingHint).to_owned(),
    };
    div()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .w_full()
        .h(metrics.rail_target() + metrics.space_lg())
        .child(
            crate::components::Avatar::new(
                person.jid.clone(),
                &person.name,
                metrics.avatar_header(),
            )
            .picture(picture, media)
            .on(cx.theme().background),
        )
        .child(
            parts::detail_stack()
                .child(
                    div()
                        .truncate()
                        .text_size(metrics.text_body())
                        .child(person.name.clone()),
                )
                .child(
                    parts::meta()
                        .flex()
                        .items_center()
                        .gap(metrics.space_xs())
                        .text_size(metrics.text_meta())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::components::status_ticks(
                            status,
                            metrics.icon_small(),
                            cx.product().ticks.background,
                            cx,
                        ))
                        .child(div().min_w_0().truncate().child(line)),
                ),
        )
}

fn render_group(
    panel: &MessageInfoPanel,
    info: &MessageInfo,
    status: MessageStatus,
    state: &WhatsAppApp,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let later = state
        .find_chat(&panel.jid)
        .map(|chat| joined_after(chat, panel.sent_at))
        .unwrap_or_default();
    let people = People::sort(info, state.group_members(&panel.jid), &later);
    let current = panel
        .tab
        .filter(|tab| people.tabs().contains(tab))
        .unwrap_or_else(|| people.first_tab());
    let total = people.total();
    let seen = people.seen.len();
    // The ticks can know more than the list: a message read before this
    // computer was linked is blue and has no receipts here.
    let unlisted = seen == 0 && status.is_read();
    let title: SharedString = match total {
        _ if unlisted => crate::tr!(SeenTab).into(),
        _ if seen == 0 => crate::tr!(SeenByNobody).into(),
        Some(total) if seen == total => crate::tr!(SeenByEveryone).into(),
        Some(total) => crate::tr!(seen_by_of, seen.to_string(), total.to_string()).into(),
        None => crate::tr!(seen_by_count, seen.to_string()).into(),
    };
    let empty = match current {
        Tab::Seen if unlisted => crate::tr!(SeenBeforeVelo),
        Tab::Seen => crate::tr!(SeenByNobody),
        Tab::Delivered if seen > 0 => crate::tr!(NobodyOnlyDelivered),
        Tab::Delivered => crate::tr!(NothingDelivered),
        Tab::Waiting => crate::tr!(NobodyWaiting),
    };
    let rows = people.of(current).to_vec();
    let entity = app.clone();
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(metrics.space_lg())
        .child(headline(title, metrics))
        .children(
            total
                .filter(|&total| total > 0)
                .map(|total| render_bar(&people, total, metrics, cx)),
        )
        .child(render_tabs(&people, current, app, metrics, cx))
        .child(if rows.is_empty() {
            note(empty, metrics, cx)
                .py(metrics.space_xl())
                .text_center()
                .into_any_element()
        } else {
            // Only the rows on screen are built: a group can hold a thousand.
            gpui::uniform_list(
                match current {
                    Tab::Seen => "message-info-seen-rows",
                    Tab::Delivered => "message-info-delivered-rows",
                    Tab::Waiting => "message-info-waiting-rows",
                },
                rows.len(),
                move |range, _, cx| {
                    let in_sight = range.clone().filter_map(|index| rows.get(index));
                    people::ask_for_people(&entity, in_sight.map(|person| &person.jid), cx);
                    let state = entity.read(cx);
                    range
                        .filter_map(|index| {
                            let person = rows.get(index)?;
                            let picture = state.person_picture(&person.jid);
                            let media = state.media_cache();
                            Some(render_person(person, current, picture, media, metrics, cx))
                        })
                        .collect()
                },
            )
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        })
}

/// One recipient: a line per state, in the order they happen.
fn render_direct(
    panel: &MessageInfoPanel,
    info: &MessageInfo,
    status: MessageStatus,
    name: &str,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let them = info.recipients.first();
    let read = status.is_read() || them.is_some_and(|r| r.has_read());
    let delivered = read
        || status == MessageStatus::Delivered
        || them.is_some_and(|r| r.delivered_at.is_some());
    let title: SharedString = if read {
        crate::tr!(seen_by_person, name).into()
    } else if delivered {
        crate::tr!(DeliveredNotSeen).into()
    } else {
        crate::tr!(SentNotDelivered).into()
    };
    let mut steps = vec![
        (
            crate::tr!(MessageSent),
            MessageStatus::Sent,
            true,
            Some(panel.sent_at),
        ),
        (
            crate::tr!(Delivered),
            MessageStatus::Delivered,
            delivered,
            them.and_then(|r| r.delivered_time()),
        ),
        (
            crate::tr!(SeenTab),
            MessageStatus::Read,
            read,
            them.and_then(|r| r.read_time()),
        ),
    ];
    if let Some(at) = them.and_then(|r| r.played_at) {
        steps.push((crate::tr!(Played), MessageStatus::Played, true, Some(at)));
    }
    let last = steps.len() - 1;
    let line = cx.theme().muted_foreground.opacity(0.28);
    div()
        .flex()
        .flex_col()
        .gap(metrics.space_lg())
        .child(headline(title, metrics))
        .child(
            div()
                .flex()
                .flex_col()
                .children(steps.into_iter().enumerate().map(
                    |(index, (label, status, reached, at))| {
                        let detail = match at {
                            _ if !reached => crate::tr!(NotYet).to_owned(),
                            Some(at) => when(at),
                            None => crate::tr!(TimeNotRecorded).to_owned(),
                        };
                        div()
                            .flex()
                            .gap(metrics.space_lg())
                            .when(!reached, |el| el.opacity(0.55))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .child(
                                        div()
                                            .size(metrics.avatar_inline())
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded_full()
                                            .bg(cx.theme().muted_foreground.opacity(0.14))
                                            .child(crate::components::status_ticks(
                                                if reached {
                                                    status
                                                } else {
                                                    MessageStatus::Pending
                                                },
                                                metrics.icon_small(),
                                                cx.product().ticks.background,
                                                cx,
                                            )),
                                    )
                                    .when(index < last, |el| {
                                        el.child(
                                            div()
                                                .flex_1()
                                                .w(metrics.bar_thin())
                                                .min_h(metrics.space_xl())
                                                .bg(line),
                                        )
                                    }),
                            )
                            .child(
                                parts::detail_stack()
                                    .pb(metrics.space_lg())
                                    .child(
                                        div()
                                            .text_size(metrics.text_body())
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(label),
                                    )
                                    .child(
                                        parts::meta()
                                            .text_size(metrics.text_small())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(detail),
                                    ),
                            )
                    },
                )),
        )
        .when(delivered && !read, |el| {
            el.child(note(crate::tr!(ReadReceiptsHint), metrics, cx))
        })
}

pub(super) fn render_message_info(
    panel: &MessageInfoPanel,
    state: &WhatsAppApp,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let chat = state.find_chat(&panel.jid);
    let status = chat
        .and_then(|chat| chat.messages.iter().find(|m| m.id == panel.message_id))
        .map_or(MessageStatus::Sent, |message| message.status);
    let body = match &panel.answer {
        None => note(crate::tr!(Loading), metrics, cx),
        Some(Err(detail)) => note(crate::tr!(message_info_failed, detail), metrics, cx),
        Some(Ok(info)) if panel.is_group => {
            render_group(panel, info, status, state, &app, metrics, cx)
        }
        Some(Ok(info)) => {
            let name = chat.map_or("", |chat| chat.name.as_str());
            render_direct(panel, info, status, name, metrics, cx)
        }
    };
    let poll_line = render_poll_line(panel, state, &app, metrics, cx);
    let close = app.clone();
    let dismiss = app;
    let width = metrics.details_width() * 1.25;
    let drawer = div()
        .id("message-info-drawer")
        .debug_selector(|| "message-info-drawer".into())
        .w(width)
        .max_w_full()
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .border_l_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .shadow_lg()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .h(metrics.header_height())
                .px(metrics.space_xl())
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_size(metrics.text_heading())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(crate::tr!(MessageInfoTitle)),
                )
                .child(
                    Button::new("message-info-close")
                        .ghost()
                        .icon(gpui_component::IconName::Close)
                        .tooltip(crate::tr!(Close))
                        .accessibility_label(crate::tr!(Close))
                        .tab_stop(true)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            close.update(cx, |app, cx| {
                                app.close_message_info(cx);
                            });
                        }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(metrics.space_xl())
                .px(metrics.space_xl())
                .pt(metrics.space_xl())
                .map(|el| match poll_line {
                    Some(line) => el.child(line),
                    None => el.child(render_preview(panel, status, metrics, cx)),
                })
                .child(body),
        );
    div()
        .id("message-info-modal")
        .debug_selector(|| "message-info-modal".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .justify_end()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            dismiss.update(cx, |app, cx| {
                app.close_message_info(cx);
            });
        })
        .child(crate::motion::fade_in(
            div()
                .absolute()
                .inset_0()
                .bg(parts::scrim(cx).opacity(0.55)),
            "message-info-scrim",
        ))
        .child(crate::motion::slide_in_right(
            drawer,
            "message-info-in",
            width * 0.5,
        ))
        .focus_trap("message-info-trap", focus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use velo_core::{GroupMember, GroupMembership, NoticeParticipant, RecipientReceipt};

    fn at(secs: i64) -> DateTime<Utc> {
        velo_core::fixtures::at(secs)
    }

    fn recipient(jid: &str, delivered: Option<i64>, read: Option<i64>) -> RecipientReceipt {
        RecipientReceipt {
            jid: jid.into(),
            aliases: Vec::new(),
            name: Some(jid.into()),
            delivered_at: delivered.map(at),
            read_at: read.map(at),
            played_at: None,
        }
    }

    fn info(recipients: Vec<RecipientReceipt>) -> MessageInfo {
        MessageInfo {
            chat_jid: "1@g.us".into(),
            message_id: "m".into(),
            recipients,
        }
    }

    fn roster(jids: &[&str]) -> GroupRoster {
        GroupRoster {
            jid: "1@g.us".into(),
            members: jids
                .iter()
                .enumerate()
                .map(|(index, jid)| GroupMember {
                    jid: (*jid).into(),
                    name: Some((*jid).into()),
                    phone: None,
                    is_self: index == 0,
                    is_admin: false,
                })
                .collect(),
            posting_blocked: None,
            details: None,
            posting_known: true,
        }
    }

    fn names(people: &[Person]) -> Vec<&str> {
        people.iter().map(|p| p.jid.as_str()).collect()
    }

    #[test]
    fn everyone_lands_in_one_tab_with_the_latest_reader_first() {
        let info = info(vec![
            recipient("a@lid", Some(1), Some(10)),
            recipient("b@lid", Some(2), None),
            recipient("c@lid", None, Some(20)),
        ]);
        let roster = roster(&["me@lid", "a@lid", "b@lid", "c@lid", "d@lid"]);
        let people = People::sort(&info, Some(&roster), &HashSet::new());
        assert_eq!(names(&people.seen), ["c@lid", "a@lid"]);
        assert_eq!(names(&people.delivered), ["b@lid"]);
        assert_eq!(names(people.of(Tab::Waiting)), ["d@lid"]);
        assert_eq!(people.total(), Some(4), "this account is not a recipient");
        assert_eq!(people.first_tab(), Tab::Seen);
    }

    #[test]
    fn a_reader_listed_under_another_address_is_not_waiting() {
        let mut reader = recipient("a@lid", Some(1), Some(10));
        reader.name = None;
        reader.aliases = vec!["15550100@s.whatsapp.net".into()];
        let roster = roster(&["me@lid", "15550100@s.whatsapp.net"]);
        let people = People::sort(&info(vec![reader]), Some(&roster), &HashSet::new());
        assert!(people.of(Tab::Waiting).is_empty());
        assert_eq!(people.seen[0].name, "15550100@s.whatsapp.net");
    }

    #[test]
    fn without_members_nobody_is_called_waiting() {
        let info = info(vec![recipient("a@lid", Some(1), None)]);
        for roster in [None, Some(roster(&[]))] {
            let people = People::sort(&info, roster.as_ref(), &HashSet::new());
            assert_eq!(people.total(), None);
            assert_eq!(people.tabs(), [Tab::Seen, Tab::Delivered]);
            assert_eq!(people.first_tab(), Tab::Delivered);
        }
    }

    #[test]
    fn somebody_added_after_the_message_is_not_waiting_for_it() {
        let notice = |id: &str, jid: &str, secs| {
            let mut message = ChatMessage::new_incoming(id.into(), "1@g.us".into(), String::new());
            message.timestamp = at(secs);
            message.system = Some(SystemNotice::GroupMembership(Box::new(GroupMembership {
                action: velo_core::MembershipAction::Add,
                actor: None,
                participants: vec![NoticeParticipant {
                    jid: jid.into(),
                    phone_jid: None,
                    lid: None,
                    offered_name: None,
                    label: None,
                    is_self: false,
                    canonical_jid: None,
                }],
            })));
            message
        };
        let mut chat = Chat::new("1@g.us".into());
        chat.messages.push(notice("before", "a@lid", 1));
        chat.messages.push(notice("after", "b@lid", 9));
        let later = joined_after(&chat, at(5));
        let roster = roster(&["me@lid", "a@lid", "b@lid"]);
        let people = People::sort(&info(Vec::new()), Some(&roster), &later);
        assert_eq!(names(people.of(Tab::Waiting)), ["a@lid"]);
    }

    /// The whole panel, drawn: it opens over the conversation, the tabs
    /// answer a click, a late answer is taken, and Escape closes it.
    #[gpui::test]
    fn the_panel_opens_switches_tabs_and_closes(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut held = None;
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(|cx| {
                let mut app = WhatsAppApp::new(cx);
                app.app_state = AppState::Connected;
                app.destination = Destination::Chats;
                let mut chat = Chat::new("1@g.us".into());
                chat.is_group = true;
                let mut message = ChatMessage::new_outgoing("m".into(), "hello".into());
                message.status = MessageStatus::Read;
                chat.messages.push(message);
                app.chats.push(Arc::new(chat));
                app.group_rosters
                    .insert("1@g.us".into(), roster(&["me@lid", "a@lid", "b@lid"]));
                app
            });
            held = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = held.unwrap();
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat("1@g.us".into(), ChatOpen::ToCompose, window, cx);
                app.open_message_info("1@g.us", "m", cx);
                let panel = app.message_info.as_mut().expect("the panel opened");
                panel.answer = Some(Ok(info(vec![recipient("a@lid", Some(1), Some(2))])));
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawer = cx
            .debug_bounds("message-info-drawer")
            .expect("the drawer is drawn");
        assert!(drawer.size.height > gpui::px(700.), "as tall as the window");

        // Let the slide finish: its tabs are clicked where they come to rest.
        cx.executor().advance_clock(crate::motion::ARRIVE * 2);
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let waiting = cx.debug_bounds("message-info-waiting").expect("three tabs");
        cx.simulate_click(waiting.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                let panel = app.message_info.as_ref().expect("a tab does not close it");
                assert_eq!(panel.tab, Some(Tab::Waiting));
                // Only a receipt for the message on show asks again.
                app.refresh_message_info_for(&["other".into()], cx);
                assert!(!app.message_info.as_ref().unwrap().refresh_queued);
                app.refresh_message_info_for(&["m".into()], cx);
                assert!(app.message_info.as_ref().unwrap().refresh_queued);
                // A refresh that cannot be answered keeps the list on show.
                app.ask_message_info(cx);
                assert!(matches!(
                    app.message_info.as_ref().unwrap().answer,
                    Some(Ok(_))
                ));
            });
        });
        cx.update(|window, cx| app.update(cx, |app, cx| app.close_overlay(window, cx)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(app.read_with(&cx, |app, _| app.message_info.is_none()));
        assert!(cx.debug_bounds("message-info-modal").is_none());
    }
}
