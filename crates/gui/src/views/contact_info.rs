//! Contact info / Group info: what clicking a chat's name opens.
//!
//! The same column on the right that Shared files uses, because it is the
//! same kind of thing — a look at the conversation from outside it — and the
//! two are mutually exclusive: one link at the bottom of this panel is the
//! way into the other.

mod group;

use crate::theme::liquid_glass::LiquidSurface as _;
use std::sync::Arc;

use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _};
use velo_core::{Chat, GroupMember, GroupRoster, MediaType, ParticipantChange};

use crate::app::WhatsAppApp;
use crate::components::controls::search_field_on_page;
use crate::components::{Avatar, ProductIcon};
use crate::theme::Metrics;

/// What a person's address says about them, in words.
///
/// A phone-number JID is shown as the number; a privacy-ID (`@lid`) JID
/// carries no number at all — WhatsApp hides it from linked devices when
/// the person is not a saved contact — and saying so beats printing an
/// opaque id that looks like a phone number and is not one.
pub(crate) fn describe_address(jid: &str) -> (Option<String>, &'static str) {
    let (user, server) = jid.split_once('@').unwrap_or((jid, ""));
    let user = user.split([':', '.']).next().unwrap_or(user);
    match server {
        "s.whatsapp.net" | "c.us" if user.chars().all(|c| c.is_ascii_digit()) => {
            (Some(format_number(user)), crate::tr!(PhoneWord))
        }
        "lid" => (None, crate::tr!(NumberHidden)),
        "g.us" => (None, crate::tr!(Group)),
        "newsletter" => (None, crate::tr!(Channel)),
        _ => (None, ""),
    }
}

/// `919812345678` → `+91 98123 45678`; anything it cannot place gets `+`
/// and the digits.
fn format_number(digits: &str) -> String {
    if let Some(rest) = digits.strip_prefix("91")
        && rest.len() == 10
    {
        return format!("+91 {} {}", &rest[..5], &rest[5..]);
    }
    if let Some(rest) = digits.strip_prefix('1')
        && rest.len() == 10
    {
        return format!("+1 {} {} {}", &rest[..3], &rest[3..6], &rest[6..]);
    }
    format!("+{digits}")
}

#[derive(Default)]
struct Counts {
    photos: usize,
    videos: usize,
    docs: usize,
    links: usize,
}

impl Counts {
    fn summary(&self) -> String {
        [
            (self.photos, "photo"),
            (self.videos, "video"),
            (self.docs, "doc"),
            (self.links, "link"),
        ]
        .map(|(count, noun)| format!("{count} {noun}{}", if count == 1 { "" } else { "s" }))
        .join(" · ")
    }
}

fn counts(chat: &Chat) -> Counts {
    let mut counts = Counts::default();
    for message in chat.messages.iter().filter(|m| !m.revoked) {
        match message.media.as_ref().map(|m| &m.media_type) {
            Some(MediaType::Image) => counts.photos += 1,
            Some(MediaType::Video) => counts.videos += 1,
            Some(MediaType::Document) => counts.docs += 1,
            _ => {}
        }
        if message.content.contains("http://") || message.content.contains("https://") {
            counts.links += 1;
        }
    }
    counts
}

fn mute_line(chat: &Chat) -> String {
    match chat.muted_until {
        Some(until) if until == chrono::DateTime::<chrono::Utc>::MAX_UTC => {
            crate::tr!(Muted).into()
        }
        Some(until) if until > velo_core::clock::now_utc() => crate::tr!(
            muted_until,
            crate::utils::when(&until.with_timezone(&chrono::Local))
        ),
        _ => crate::tr!(OnWord).into(),
    }
}

/// Match only displayed names and publicly addressed numbers. A LID is never
/// a phone number. Return offsets so drawing a screenful takes a screenful of
/// avatars rather than building widgets for a whole community.
fn member_order(roster: &GroupRoster, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    let by_number = !digits.is_empty()
        && query
            .chars()
            .all(|c| c.is_ascii_digit() || "+-() ".contains(c));
    let mut indices = roster
        .members
        .iter()
        .enumerate()
        .filter_map(|(ix, member)| {
            let matches = query.is_empty()
                || member_label(member).to_lowercase().contains(&query)
                || (by_number
                    && member_number(member)
                        .is_some_and(|number| number.replace(' ', "").contains(&digits)));
            matches.then_some(ix)
        })
        .collect::<Vec<_>>();
    indices.sort_by_key(|&ix| {
        let person = &roster.members[ix];
        (
            person.is_self,
            person.name.is_none(),
            person.name.as_deref(),
        )
    });
    indices
}

/// Their number, whether the address spells it or the daemon knew it.
fn member_number(member: &GroupMember) -> Option<String> {
    describe_address(&member.jid)
        .0
        .or_else(|| member.phone.clone())
}

fn member_label(member: &GroupMember) -> String {
    if member.is_self {
        crate::tr!(You).into()
    } else {
        member
            .name
            .clone()
            .or_else(|| member_number(member))
            .unwrap_or_else(|| crate::tr!(UnknownGroupMember).into())
    }
}

pub(crate) fn change_label(change: ParticipantChange) -> &'static str {
    match change {
        ParticipantChange::Add => crate::tr!(AddGroupMember),
        ParticipantChange::Remove => crate::tr!(RemoveGroupMember),
        ParticipantChange::Promote => crate::tr!(PromoteGroupMember),
        ParticipantChange::Demote => crate::tr!(DemoteGroupMember),
    }
}

fn add_candidate(roster: &GroupRoster, query: &str) -> Option<String> {
    let digits = query.trim().strip_prefix('+')?;
    let participant = format!("{digits}@s.whatsapp.net");
    roster
        .permits_change(roster.admin_actor()?, &participant, ParticipantChange::Add)
        .then_some(participant)
}

fn member_menu(
    entity: Entity<WhatsAppApp>,
    group: String,
    member: &GroupMember,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    let target = member.jid.clone();
    let role = if member.is_admin {
        ParticipantChange::Demote
    } else {
        ParticipantChange::Promote
    };
    let mut label = member_label(member);
    if let Some(number) = describe_address(&target).0
        && label != number
    {
        label = format!("{label} ({number})");
    }
    crate::components::parts::icon_button(
        SharedString::from(format!("manage-member-{target}")),
        Icon::new(IconName::EllipsisVertical),
        format!("{} · {label}", crate::tr!(ManageGroupMember)),
        metrics.rail_target(),
    )
    .tab_stop(true)
    .cursor_pointer()
    .dropdown_menu(move |menu, _, _| {
        let item = |change| {
            let app = entity.clone();
            let group = group.clone();
            let target = target.clone();
            let label = label.clone();
            PopupMenuItem::new(change_label(change)).on_click(move |_, _, cx| {
                app.update(cx, |app, cx| {
                    app.begin_member_change(&group, &target, &label, change, cx)
                })
            })
        };
        menu.item(item(role))
            .separator()
            .item(item(ParticipantChange::Remove))
    })
}

#[derive(Clone, Copy, PartialEq)]
enum DirectoryAccess {
    ReadOnly,
    Cached,
    Busy,
    Admin,
}

fn directory(
    roster: &GroupRoster,
    access: DirectoryAccess,
    input: &Entity<InputState>,
    entity: Entity<WhatsAppApp>,
    media: Option<Arc<dyn crate::session::MediaCache>>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let query = input.read(cx).value();
    let rows = member_order(roster, &query);
    let add = if access == DirectoryAccess::Admin {
        add_candidate(roster, &query)
    } else {
        None
    };
    let show_hint = access == DirectoryAccess::Admin && add.is_none() && query.is_empty();
    let show_empty = rows.is_empty() && add.is_none();
    let count = rows.len();
    let jid = roster.jid.clone();
    let back = entity.clone();
    let exit = entity.clone();
    div()
        .id("group-directory")
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .glass_pane(cx.theme().sidebar, cx)
        .text_color(cx.theme().foreground)
        .border_l_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(metrics.space_sm())
                .px(metrics.space_sm())
                .py(metrics.space_md())
                .child(
                    Button::new("group-directory-back")
                        .ghost()
                        .icon(IconName::ArrowLeft)
                        .label(crate::tr!(ChatHeaderGroupInfo))
                        .tab_stop(true)
                        .on_click(move |_, window, cx| {
                            back.update(cx, |app, cx| app.hide_members(window, cx))
                        }),
                )
                .child(div().flex_1())
                .child(
                    Button::new("group-directory-close")
                        .ghost()
                        .icon(IconName::Close)
                        .accessibility_label(crate::tr!(Close))
                        .tooltip(crate::tr!(Close))
                        .tab_stop(true)
                        .on_click(move |_, window, cx| {
                            exit.update(cx, |app, cx| {
                                app.hide_members(window, cx);
                                app.contact_info_open = false;
                            })
                        }),
                ),
        )
        .child(
            div()
                .px(metrics.space_lg())
                .child(search_field_on_page(input, cx)),
        )
        .child(
            div()
                .px(metrics.space_lg())
                .py(metrics.space_md())
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(crate::tr!(directory_total, count, roster.size())),
        )
        .when(access == DirectoryAccess::Cached, |el| {
            let refresh = entity.clone();
            el.child(
                div().px(metrics.space_lg()).pb(metrics.space_sm()).child(
                    Button::new("reload-member-roles")
                        .ghost()
                        .label(crate::tr!(ReloadMembers))
                        .tab_stop(true)
                        .on_click(move |_, _, cx| {
                            refresh.update(cx, |app, cx| app.refresh_members(cx))
                        }),
                ),
            )
        })
        .when(show_hint || access == DirectoryAccess::Busy, |el| {
            el.child(
                div()
                    .px(metrics.space_lg())
                    .pb(metrics.space_sm())
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(if show_hint {
                        crate::tr!(AddMemberHint)
                    } else {
                        crate::tr!(MembershipPending)
                    }),
            )
        })
        .when_some(add, |el, target| {
            let app = entity.clone();
            let group = jid.clone();
            let number = query.trim().to_string();
            el.child(
                div().px(metrics.space_lg()).pb(metrics.space_sm()).child(
                    Button::new("group-add-by-phone")
                        .label(crate::tr!(AddGroupMember))
                        .tab_stop(true)
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| {
                                app.begin_member_change(
                                    &group,
                                    &target,
                                    &number,
                                    ParticipantChange::Add,
                                    cx,
                                )
                            })
                        }),
                ),
            )
        })
        .when(show_empty, |el| {
            el.child(
                div()
                    .p(metrics.space_lg())
                    .text_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(NoMatches)),
            )
        })
        .when(count > 0, |el| {
            el.child(
                uniform_list("group-directory-rows", count, move |range, _, cx| {
                    let in_sight: Vec<String> = entity
                        .read(cx)
                        .group_members(&jid)
                        .map(|roster| {
                            range
                                .clone()
                                .filter_map(|index| roster.members.get(*rows.get(index)?))
                                .map(|member| member.jid.clone())
                                .collect()
                        })
                        .unwrap_or_default();
                    crate::app::people::ask_for_people(&entity, in_sight, cx);
                    let app = entity.read(cx);
                    let Some(roster) = app.group_members(&jid) else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|index| {
                            let member = roster.members.get(*rows.get(index)?)?;
                            let label = member_label(member);
                            // A nameless privacy ID cannot be distinguished safely.
                            let manageable = access == DirectoryAccess::Admin
                                && (member.name.as_ref().is_some_and(|s| !s.trim().is_empty())
                                    || member_number(member).is_some())
                                && !member.is_self
                                && roster
                                    .details
                                    .as_ref()
                                    .is_some_and(|d| !d.protected_members.contains(&member.jid));
                            let avatar_key = app.person_picture(&member.jid);
                            let person = member.jid.clone();
                            // The new-chat fallback knows only the address.
                            // Pass the visible label even for unnamed privacy IDs.
                            let person_name = Some(label.clone());
                            let dm = entity.clone();
                            let action = crate::tr!(message_person, label.clone());
                            Some(
                                div()
                                    .flex()
                                    .items_center()
                                    .h(metrics.rail_target() + metrics.space_md())
                                    .w_full()
                                    .px(metrics.space_sm())
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "group-member-{}",
                                            member.jid
                                        )))
                                        .ghost()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .flex()
                                        .items_center()
                                        .justify_start()
                                        .gap(metrics.space_md())
                                        .px(metrics.space_sm())
                                        .tab_stop(!member.is_self)
                                        .accessibility_label(if member.is_self {
                                            label.clone()
                                        } else {
                                            action.clone()
                                        })
                                        .when(!member.is_self, |button| {
                                            button.tooltip(action).cursor_pointer().on_click(
                                                move |_, window, cx| {
                                                    dm.update(cx, |app, cx| {
                                                        app.message_person(
                                                            person.clone(),
                                                            person_name.clone(),
                                                            window,
                                                            cx,
                                                        );
                                                    })
                                                },
                                            )
                                        })
                                        .child(
                                            Avatar::new(
                                                member.jid.clone(),
                                                &label,
                                                metrics.avatar_inline(),
                                            )
                                            .picture(avatar_key, media.clone())
                                            .on(cx.theme().sidebar),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(metrics.text_secondary())
                                                .child(label),
                                        )
                                        .when(
                                            member.is_admin,
                                            |row| {
                                                row.child(
                                                    div()
                                                        .rounded(metrics.radius_md())
                                                        .px(metrics.space_sm())
                                                        .py(metrics.space_xxs())
                                                        .bg(cx.theme().primary.opacity(0.12))
                                                        .text_color(cx.theme().foreground)
                                                        .text_size(metrics.text_small())
                                                        .child(crate::tr!(GroupAdmin)),
                                                )
                                            },
                                        ),
                                    )
                                    .when(manageable, |row| {
                                        row.child(member_menu(
                                            entity.clone(),
                                            jid.clone(),
                                            member,
                                            metrics,
                                        ))
                                    }),
                            )
                        })
                        .collect()
                })
                .flex_1()
                .min_h_0()
                .w_full(),
            )
        })
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    chat: &Chat,
    roster: Option<&GroupRoster>,
    member_search: Option<&Entity<InputState>>,
    group_panel: Option<&crate::app::group_actions::GroupPanel>,
    loading_members: bool,
    is_own_number: bool,
    connected: bool,
    known_phone: Option<String>,
    // None until WhatsApp has said, and for what cannot be blocked.
    blocked: Option<bool>,
    channel: Option<&velo_ipc::ChannelInfo>,
    // The newest photos and videos that are here, for the strip under the
    // counts: message id and its picture.
    strip: Vec<(String, ImageSource)>,
    entity: Entity<WhatsAppApp>,
    media: Option<Arc<dyn crate::session::MediaCache>>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    if let Some(panel) = group_panel.filter(|panel| panel.jid == chat.jid) {
        return group::render(
            panel,
            roster,
            loading_members,
            connected,
            entity,
            metrics,
            cx,
        )
        .into_any_element();
    }
    if let (Some(input), Some(roster)) = (member_search, roster) {
        let access = if !connected {
            DirectoryAccess::ReadOnly
        } else if loading_members {
            DirectoryAccess::Busy
        } else if roster.details.is_none()
            && roster.jid.ends_with("@g.us")
            && roster.posting_blocked.is_none()
        {
            DirectoryAccess::Cached
        } else if roster.admin_actor().is_some() {
            DirectoryAccess::Admin
        } else {
            DirectoryAccess::ReadOnly
        };
        return directory(roster, access, input, entity, media, metrics, cx).into_any_element();
    }
    let is_channel = chat.jid.ends_with("@newsletter");
    let can_call = connected && !chat.is_group && !is_channel;
    let name: SharedString = crate::app::chat_row::display_name(&chat.name, is_own_number).into();
    let (number, address_note) = describe_address(&chat.jid);
    // A privacy ID whose number this account has learned shows the number,
    // as WhatsApp's own apps do.
    let number = number.or_else(|| known_phone.as_deref().map(format_number));
    let counts = counts(chat);
    let close = entity.clone();
    let files = entity.clone();
    let search = entity.clone();
    let audio = entity.clone();
    let video = entity.clone();
    let audio_jid = chat.jid.clone();
    let video_jid = chat.jid.clone();
    let title = if chat.is_group {
        crate::tr!(ChatHeaderGroupInfo)
    } else if is_channel {
        crate::tr!(ChatHeaderChannelInfo)
    } else {
        crate::tr!(ChatHeaderContactInfo)
    };
    let subtitle: SharedString = if chat.is_group {
        match roster {
            Some(roster) => crate::tr!(group_member_total, roster.size()).into(),
            None => crate::tr!(Group).into(),
        }
    } else if is_channel {
        channel
            .map(|info| crate::tr!(channel_subscriber_total, info.subscriber_count))
            .unwrap_or_else(|| crate::tr!(Channel).to_string())
            .into()
    } else {
        number
            .clone()
            .unwrap_or_else(|| address_note.to_string())
            .into()
    };

    let section = |label: &'static str| {
        div()
            .pt(metrics.space_lg())
            .pb(metrics.space_xs())
            .text_size(metrics.text_small())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(label)
    };
    let fact = |label: &'static str, value: SharedString| {
        div()
            .flex()
            .justify_between()
            .gap(metrics.space_md())
            .py(metrics.space_xs())
            .text_size(metrics.text_secondary())
            .child(div().text_color(cx.theme().muted_foreground).child(label))
            .child(
                div()
                    .text_color(cx.theme().foreground)
                    .truncate()
                    .child(value),
            )
    };
    let action = |id: &'static str, icon: Icon, label: &'static str, enabled: bool| {
        Button::new(id)
            .outline()
            .icon(icon)
            .label(label)
            .small()
            .disabled(!enabled)
    };

    let open_members = entity.clone();
    let mute = entity.clone();
    let jid = chat.jid.clone();
    let block_jid = chat.jid.clone();
    let block = entity.clone();
    let muted = chat
        .muted_until
        .is_some_and(|until| until > velo_core::clock::now_utc());
    let mute_label = if muted {
        crate::tr!(ResumeNotifications)
    } else {
        crate::tr!(MuteForEightHours)
    };

    div()
        .id("contact-info")
        .w_full()
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(cx.theme().border)
        .glass_pane(cx.theme().sidebar, cx)
        .text_color(cx.theme().foreground)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(metrics.space_lg())
                .py(metrics.space_md())
                .border_b_1()
                .border_color(cx.theme().border)
                .child(div().text_size(metrics.text_heading()).child(title))
                .child(
                    Button::new("close-contact-info")
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(crate::tr!(Close))
                        .accessibility_label(crate::tr!(Close))
                        .tab_stop(true)
                        .on_click(move |_, _, cx| {
                            close.update(cx, |app, cx| {
                                app.contact_info_open = false;
                                cx.notify();
                            })
                        }),
                ),
        )
        .child(
            div()
                .id("contact-info-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(metrics.space_lg())
                .pb(metrics.space_xl())
                .flex()
                .flex_col()
                // Who: the picture large, the name, the number.
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(metrics.space_sm())
                        .pt(metrics.space_xl())
                        .child(
                            Avatar::new(chat.jid.clone(), &chat.name, metrics.avatar_call() * 1.5)
                                .group(chat.is_group)
                                .picture(chat.avatar_cache_key.clone(), media)
                                .on(cx.theme().sidebar),
                        )
                        .child(
                            div()
                                .text_size(metrics.text_title())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_center()
                                .child(name),
                        )
                        // Nothing to say is no line, not an empty one: it left
                        // a gap over the buttons.
                        .when(!subtitle.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(metrics.text_secondary())
                                    .text_color(cx.theme().muted_foreground)
                                    .text_center()
                                    .child(subtitle),
                            )
                        }),
                )
                // What to do: the three things people open this to do.
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .flex_wrap()
                        .gap(metrics.space_sm())
                        .pt(metrics.space_lg())
                        .when(!chat.is_group && !is_channel, |row| {
                            row.child(
                                action(
                                    "info-call",
                                    Icon::new(ProductIcon::Phone),
                                    crate::tr!(AttachAudio),
                                    can_call,
                                )
                                .on_click(move |_, _, cx| {
                                    audio.update(cx, |app, cx| {
                                        app.start_call(audio_jid.clone(), false, cx)
                                    })
                                }),
                            )
                            .child(
                                action(
                                    "info-video",
                                    Icon::new(ProductIcon::Video),
                                    crate::tr!(Video),
                                    can_call,
                                )
                                .on_click(move |_, _, cx| {
                                    video.update(cx, |app, cx| {
                                        app.start_call(video_jid.clone(), true, cx)
                                    })
                                }),
                            )
                        })
                        .child(
                            action(
                                "info-search",
                                Icon::new(IconName::Search),
                                crate::tr!(Search),
                                true,
                            )
                            .on_click(move |_, window, cx| {
                                search.update(cx, |app, cx| {
                                    app.contact_info_open = false;
                                    app.toggle_conversation_search(window, cx);
                                })
                            }),
                        ),
                )
                .when(is_channel, |el| {
                    let role = match roster {
                        Some(roster)
                            if roster.posting_known && roster.posting_blocked.is_none() =>
                        {
                            crate::tr!(ChannelAdminCanPost)
                        }
                        Some(roster)
                            if roster.posting_known
                                && roster.posting_blocked
                                    == Some(velo_core::PostingBlock::ChannelFollower) =>
                        {
                            crate::tr!(OnlyChannelAdminsCanPost)
                        }
                        _ => crate::tr!(ChannelRoleUnknown),
                    };
                    let unfollow = entity.clone();
                    let channel_jid = chat.jid.clone();
                    el.child(section(crate::tr!(Channel)))
                        .child(fact(crate::tr!(ChannelPosting), role.into()))
                        .when_some(channel, |el, info| {
                            el.child(fact(
                                crate::tr!(Channel),
                                crate::tr!(channel_subscriber_total, info.subscriber_count).into(),
                            ))
                            .when_some(
                                info.description
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|text| !text.is_empty()),
                                |el, text| {
                                    el.child(section(crate::tr!(ChannelDescription))).child(
                                        div()
                                            .w_full()
                                            .overflow_hidden()
                                            .flex_shrink_0()
                                            .text_size(metrics.text_secondary())
                                            .child(text.to_owned()),
                                    )
                                },
                            )
                        })
                        .child(
                            div().pt(metrics.space_lg()).child(
                                Button::new("channel-unfollow")
                                    .outline()
                                    .small()
                                    .label(crate::tr!(UnfollowChannel))
                                    .tab_stop(true)
                                    .disabled(!connected)
                                    .on_click(move |_, _, cx| {
                                        unfollow.update(cx, |app, cx| {
                                            app.unfollow_channel(channel_jid.clone(), cx)
                                        })
                                    }),
                            ),
                        )
                })
                .when(chat.is_group, |el| {
                    let available = roster.is_some();
                    let label = if available {
                        crate::tr!(BrowseMembers)
                    } else if loading_members {
                        crate::tr!(LoadingMembers)
                    } else {
                        crate::tr!(ReloadMembers)
                    };
                    el.child(
                        div().pt(metrics.space_lg()).child(
                            Button::new("group-members-open")
                                .outline()
                                .w_full()
                                .icon(ProductIcon::Users)
                                .label(label)
                                .tab_stop(true)
                                .disabled(!available && (loading_members || !connected))
                                .on_click(move |_, window, cx| {
                                    open_members.update(cx, |app, cx| {
                                        if available {
                                            app.show_members(window, cx)
                                        } else {
                                            app.refresh_members(cx)
                                        }
                                    })
                                }),
                        ),
                    )
                })
                .when_some(
                    roster.filter(|r| r.member_actor().is_some()),
                    |el, roster| {
                        let open = entity.clone();
                        let id = roster.jid.clone();
                        el.child(
                            div().pt(metrics.space_sm()).child(
                                Button::new("group-settings-open")
                                    .outline()
                                    .w_full()
                                    .icon(IconName::Settings)
                                    .label(crate::tr!(GroupSettings))
                                    .accessibility_label(crate::tr!(GroupSettings))
                                    .tab_stop(true)
                                    .disabled(!connected || loading_members)
                                    .on_click(move |_, _, cx| {
                                        open.update(cx, |app, cx| app.open_group_panel(&id, cx))
                                    }),
                            ),
                        )
                    },
                )
                .when_some(roster.and_then(|r| r.details.as_deref()), |el, details| {
                    let audience = |restricted| {
                        if restricted {
                            crate::tr!(GroupAdminsOnly)
                        } else {
                            crate::tr!(GroupAllMembers)
                        }
                    };
                    let description = details
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    el.child(section(crate::tr!(GroupPermissions)))
                        .child(fact(
                            crate::tr!(GroupSendMessages),
                            audience(details.announce_only).into(),
                        ))
                        .child(fact(
                            crate::tr!(GroupEditInfo),
                            audience(details.locked).into(),
                        ))
                        .when_some(description, |el, text| {
                            el.child(section(crate::tr!(GroupDescription))).child(
                                div()
                                    .w_full()
                                    .overflow_hidden()
                                    .flex_shrink_0()
                                    .text_size(metrics.text_secondary())
                                    .child(text.to_owned()),
                            )
                        })
                })
                .children(number.clone().map(|number| {
                    let copy = number.clone();
                    div().flex().justify_center().pt(metrics.space_sm()).child(
                        Button::new("info-copy-number")
                            .ghost()
                            .small()
                            .icon(IconName::Copy)
                            .label(crate::tr!(CopyNumber))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            }),
                    )
                }))
                // Shared: counts, and the way into the full list.
                .child(section(crate::tr!(MediaLinksDocs)))
                .child(
                    div()
                        .id("info-open-files")
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(metrics.radius_md())
                        .px(metrics.space_md())
                        .py(metrics.space_sm())
                        .glass_card(cx.theme().secondary, cx)
                        .cursor_pointer()
                        .hover(|row| row.bg(cx.theme().list_hover))
                        .on_click(move |_, _, cx| {
                            files.update(cx, |app, cx| {
                                app.contact_info_open = false;
                                app.shared_files_open = true;
                                cx.notify();
                            })
                        })
                        .child(
                            div()
                                .text_size(metrics.text_secondary())
                                .child(counts.summary()),
                        )
                        .child(
                            Icon::new(IconName::ChevronRight)
                                .size(metrics.icon_small())
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .when(!strip.is_empty(), |el| {
                    let tile = metrics.avatar_row() * 1.6;
                    el.child(
                        div()
                            .flex()
                            .gap(metrics.space_sm())
                            .pt(metrics.space_sm())
                            .children(strip.into_iter().enumerate().map(
                                |(index, (id, source))| {
                                    let open = entity.clone();
                                    crate::motion::stagger_in(
                                        div()
                                            .id(SharedString::from(format!("info-strip-{id}")))
                                            .size(tile)
                                            .flex_shrink_0()
                                            .cursor_pointer()
                                            .hover(|tile| tile.opacity(0.85))
                                            .child(
                                                img(source)
                                                    .size(tile)
                                                    .rounded(metrics.radius_lg())
                                                    .object_fit(ObjectFit::Cover),
                                            )
                                            .on_click(move |_, window, cx| {
                                                let id = id.clone();
                                                open.update(cx, |app, cx| {
                                                    app.open_media_viewer(&id, window, cx);
                                                });
                                            }),
                                        SharedString::from(format!("info-strip-in-{index}")),
                                        index,
                                        metrics.space_sm(),
                                    )
                                },
                            )),
                    )
                })
                .child(
                    div()
                        .pt(metrics.space_xxs())
                        .text_size(metrics.text_micro())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(CountsLoadedOnly)),
                )
                // About this conversation.
                .child(section(crate::tr!(ChatWord)))
                .child(fact(crate::tr!(Notifications), mute_line(chat).into()))
                .child(
                    div().py(metrics.space_sm()).child(
                        Button::new("info-mute")
                            .outline()
                            .w_full()
                            .label(mute_label)
                            .tab_stop(true)
                            .disabled(!connected)
                            .on_click(move |_, _, cx| {
                                mute.update(cx, |app, cx| {
                                    let duration = if muted {
                                        0
                                    } else {
                                        crate::app::chat_actions::MUTE_EIGHT_HOURS
                                    };
                                    app.run_chat_action(
                                        jid.clone(),
                                        velo_ipc::ChatAction::Mute(Some(duration)),
                                        cx,
                                    );
                                })
                            }),
                    ),
                )
                .child(fact(
                    crate::tr!(Pinned),
                    if chat.pinned_at.is_some() {
                        crate::tr!(YesWord)
                    } else {
                        crate::tr!(NoWord)
                    }
                    .into(),
                ))
                .child(fact(
                    crate::tr!(Archived),
                    if chat.archived {
                        crate::tr!(YesWord)
                    } else {
                        crate::tr!(NoWord)
                    }
                    .into(),
                ))
                .when_some(blocked, |el, blocked| {
                    let button = Button::new("info-block")
                        .w_full()
                        .label(if blocked {
                            crate::tr!(Unblock)
                        } else {
                            crate::tr!(Block)
                        })
                        .tab_stop(true)
                        .disabled(!connected)
                        .on_click(move |_, _, cx| {
                            block.update(cx, |app, cx| app.toggle_blocked(&block_jid, cx))
                        });
                    el.child(div().pt(metrics.space_md()).child(if blocked {
                        button.outline()
                    } else {
                        button.danger().outline()
                    }))
                })
                .child(
                    div()
                        .pt(metrics.space_xl())
                        .flex()
                        .gap(metrics.space_sm())
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            // Level with the first line, not with its top.
                            Icon::new(ProductIcon::Lock)
                                .size(metrics.icon_small())
                                .mt(metrics.scaled(3.))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(div().flex_1().min_w_0().child(crate::tr!(ChatIsEncrypted))),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Counts, GroupMember, GroupRoster, describe_address, member_order};

    #[test]
    fn one_shared_item_is_counted_in_the_singular() {
        let counts = Counts {
            photos: 1,
            docs: 1,
            links: 2,
            ..Default::default()
        };
        assert_eq!(counts.summary(), "1 photo · 0 videos · 1 doc · 2 links");
    }

    #[test]
    fn directory_searches_the_entire_roster_and_never_matches_an_opaque_id() {
        let mut members = (0..350)
            .map(|ix| GroupMember {
                jid: format!("fixture-{ix}@example.invalid"),
                name: Some(format!("Member {ix}")),
                phone: None,
                is_self: ix == 0,
                is_admin: ix == 349,
            })
            .collect::<Vec<_>>();
        members.push(GroupMember {
            jid: "777777777777@lid".into(),
            name: None,
            phone: None,
            is_self: false,
            is_admin: false,
        });
        members.push(GroupMember {
            jid: "12025550192@s.whatsapp.net".into(),
            name: Some("Sample".into()),
            phone: None,
            is_self: false,
            is_admin: false,
        });
        let roster = GroupRoster {
            jid: "review@g.us".into(),
            members,
            posting_blocked: None,
            details: None,
            posting_known: false,
        };
        let all = member_order(&roster, "   ");
        assert_eq!(all.len(), 352);
        assert_eq!(all.last(), Some(&0));
        assert_eq!(member_order(&roster, "  mEmBER 349 "), [349]);
        assert_eq!(member_order(&roster, "(202) 555-0192"), [351]);
        assert!(member_order(&roster, "777777777777").is_empty());
        assert!(member_order(&roster, "@lid").is_empty());
    }

    #[test]
    fn only_explicit_international_numbers_offer_a_new_member() {
        let roster = GroupRoster {
            jid: "review@g.us".into(),
            members: vec![GroupMember {
                jid: "1@lid".into(),
                name: None,
                phone: None,
                is_self: true,
                is_admin: true,
            }],
            posting_blocked: None,
            details: Some(Box::new(velo_core::GroupSummary {
                description: None,
                announce_only: false,
                locked: false,
                protected_members: vec![],
            })),
            posting_known: true,
        };
        for invalid in [
            "12025550123",
            "Name +12025550123",
            "+12025550123@lid",
            "+1-202-555-0123",
            "++12025550123",
        ] {
            assert_eq!(super::add_candidate(&roster, invalid), None);
        }
        assert_eq!(
            super::add_candidate(&roster, "+12025550123").as_deref(),
            Some("12025550123@s.whatsapp.net")
        );
    }

    #[test]
    fn addresses_read_as_what_they_are() {
        assert_eq!(
            describe_address("919812345678@s.whatsapp.net").0.as_deref(),
            Some("+91 98123 45678")
        );
        assert_eq!(
            describe_address("15551234567@s.whatsapp.net").0.as_deref(),
            Some("+1 555 123 4567")
        );
        assert_eq!(
            describe_address("447700900123:12@s.whatsapp.net")
                .0
                .as_deref(),
            Some("+447700900123")
        );
        let (number, note) = describe_address("221573218840689@lid");
        assert!(number.is_none(), "a privacy id is not a phone number");
        assert!(note.contains("hidden"));
    }
}
