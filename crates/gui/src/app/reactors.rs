//! Who reacted to a message: the pictures in its reaction chips, the card a
//! chip shows under the pointer, and the list of everybody.
//!
//! The card holds the people of the one emoji it was raised from. The list is
//! opened from the message's menu, which is how the keyboard reaches it.
//!
//! The list is on the confirmation surface, so the root's keyboard rules
//! (Escape, the focus trap) hold for it as they do for a deletion.

use super::*;
use crate::components::{Avatar, parts};
use crate::theme::Metrics;
use gpui::{AnyView, SharedString};
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};

/// Pictures in one chip. Everybody else is a number.
const FACES: usize = 3;
/// People the card under the pointer names before it says how many are left.
const CARD_ROWS: usize = 8;
/// Rows of the full list in sight. The half says that there are more.
const LIST_ROWS: f32 = 8.5;
/// Pictures asked for when the full list opens.
const LIST_PICTURES: usize = 60;

/// Open from one message's menu.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = message, no_json)]
pub struct ShowReactors {
    pub jid: SharedString,
    pub id: SharedString,
}

/// One small picture in a chip.
pub struct ReactionFace {
    pub jid: String,
    /// Its key in the avatar cache.
    pub picture: Option<String>,
}

/// One person, as the card and the list draw them.
struct Person {
    face: ReactionFace,
    name: String,
}

/// The most used first, ties broken by emoji so the order is stable between
/// frames rather than following the hash map.
pub(crate) fn by_count(reactions: HashMap<String, Vec<String>>) -> Vec<(String, Vec<String>)> {
    let mut sorted: Vec<_> = reactions.into_iter().collect();
    sorted.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    sorted
}

/// Ourselves first, then whoever reacted last.
fn in_order<'a>(senders: &'a [String], own: &[String]) -> Vec<&'a str> {
    let (mut ordered, others): (Vec<&str>, Vec<&str>) = senders
        .iter()
        .rev()
        .map(String::as_str)
        .partition(|jid| own.iter().any(|own| own == jid));
    ordered.extend(others);
    ordered
}

/// The people who gave this one emoji, and nobody who gave another.
fn who_gave<'a>(message: &'a ChatMessage, emoji: &str, own: &[String]) -> Vec<&'a str> {
    message
        .reactions
        .get(emoji)
        .map(|senders| in_order(senders, own))
        .unwrap_or_default()
}

/// Everybody with what they gave, emoji by emoji as the chips stand.
fn everyone(message: &ChatMessage, own: &[String]) -> Vec<(String, SharedString)> {
    by_count(message.reactions.clone())
        .into_iter()
        .flat_map(|(emoji, senders)| {
            let emoji = SharedString::from(emoji);
            in_order(&senders, own)
                .into_iter()
                .map(|jid| (jid.to_owned(), emoji.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

impl WhatsAppApp {
    /// This account as a reaction names it: without the device.
    fn own_addresses(&self) -> Vec<String> {
        [self.account_lid.as_deref(), self.account_jid.as_deref()]
            .into_iter()
            .flatten()
            .filter_map(|own| own.parse::<Jid>().ok())
            .map(|own| own.to_non_ad().to_string())
            .collect()
    }

    /// The chat that holds a sender's picture. Ours is the one with our own
    /// number, whichever of its two addresses it is filed under.
    fn reactor_chat(&self, jid: &str, own: &[String]) -> Option<&Arc<Chat>> {
        if own.iter().any(|own| own == jid) {
            own.iter().find_map(|own| self.find_chat(own))
        } else {
            self.find_chat(jid)
        }
    }

    fn reaction_face(&self, jid: &str, own: &[String]) -> ReactionFace {
        ReactionFace {
            jid: jid.to_owned(),
            picture: self
                .reactor_chat(jid, own)
                .and_then(|chat| chat.avatar_cache_key.clone()),
        }
    }

    /// The pictures beside each emoji of a message. None in a channel, which
    /// says how many reacted and not who.
    pub(crate) fn reaction_faces(
        &self,
        chat_jid: &str,
        message: &ChatMessage,
    ) -> HashMap<String, Vec<ReactionFace>> {
        if message.reactions.is_empty() || chat_jid.ends_with("@newsletter") {
            return HashMap::new();
        }
        let own = self.own_addresses();
        message
            .reactions
            .iter()
            .map(|(emoji, senders)| {
                let faces = in_order(senders, &own)
                    .into_iter()
                    .take(FACES)
                    .map(|jid| self.reaction_face(jid, &own))
                    .collect();
                (emoji.clone(), faces)
            })
            .collect()
    }

    /// Who of these the timeline has not asked a picture for yet.
    pub(crate) fn unasked_reactors(
        &self,
        faces: &HashMap<String, Vec<ReactionFace>>,
    ) -> Vec<String> {
        if faces.is_empty() {
            return Vec::new();
        }
        let (epoch, asked) = &self.asked_reactors;
        let current = *epoch == self.avatar_manager.demand_epoch();
        faces
            .values()
            .flatten()
            .filter(|face| !current || !asked.contains(&face.jid))
            .map(|face| face.jid.clone())
            .collect()
    }

    /// Ask for these people's pictures the way a chat row asks for its own,
    /// once each until the avatar cache says that something changed.
    pub(crate) fn demand_reactor_avatars(&mut self, jids: Vec<String>) {
        let epoch = self.avatar_manager.demand_epoch();
        if self.asked_reactors.0 != epoch {
            self.asked_reactors = (epoch, HashSet::new());
        }
        let own = self.own_addresses();
        let mut chats = Vec::new();
        for jid in jids {
            if self.asked_reactors.1.contains(&jid) {
                continue;
            }
            chats.extend(self.reactor_chat(&jid, &own).map(|chat| chat.jid.clone()));
            self.asked_reactors.1.insert(jid);
        }
        self.demand_avatars_for(&chats);
    }

    fn reactor(&self, chat_jid: &str, jid: &str, own: &[String]) -> Person {
        let member = || {
            self.group_members(chat_jid)?
                .members
                .iter()
                .find(|member| member.jid == jid)
                .and_then(|member| member.name.clone().or_else(|| member.phone.clone()))
        };
        Person {
            face: self.reaction_face(jid, own),
            name: self
                .reaction_sender_label(jid)
                .or_else(member)
                .or_else(|| velo_core::format_phone_jid(jid))
                .unwrap_or_else(|| crate::tr!(UnknownContact).to_string()),
        }
    }

    fn reacted_message(&self, chat_jid: &str, id: &str) -> Option<&ChatMessage> {
        self.find_chat(chat_jid)?
            .messages
            .iter()
            .find(|message| message.id == id)
    }

    pub(super) fn open_reactors(&mut self, show: &ShowReactors, cx: &mut Context<Self>) {
        if self.delete_confirmation.is_some()
            || self.chat_confirmation.is_some()
            || self.forward_picker.is_some()
        {
            return;
        }
        let Some(message) = self.reacted_message(&show.jid, &show.id) else {
            return;
        };
        let people = everyone(message, &self.own_addresses())
            .into_iter()
            .take(LIST_PICTURES)
            .map(|(jid, _)| jid)
            .collect();
        self.demand_reactor_avatars(people);
        self.reactors = Some(show.clone());
        cx.notify();
    }

    /// Close the list, if it is up. For Escape and the close button.
    pub(super) fn close_reactors(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.reactors.take().is_some();
        if open {
            cx.notify();
        }
        open
    }
}

fn row_height(metrics: Metrics) -> gpui::Pixels {
    metrics.avatar_inline() + metrics.space_md()
}

fn render_person(person: Person, metrics: Metrics) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .w_full()
        .h(row_height(metrics))
        .child(
            Avatar::new(person.face.jid, &person.name, metrics.avatar_inline())
                .picture(person.face.picture, None),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(metrics.text_secondary())
                .child(person.name),
        )
}

/// The card a reaction chip shows under the pointer.
pub(crate) struct ReactorsCard {
    app: Entity<WhatsAppApp>,
    chat_jid: SharedString,
    message_id: SharedString,
    emoji: SharedString,
}

impl ReactorsCard {
    pub(crate) fn build(
        app: Entity<WhatsAppApp>,
        chat_jid: SharedString,
        message_id: SharedString,
        emoji: SharedString,
        cx: &mut App,
    ) -> AnyView {
        app.update(cx, |app, _| {
            let own = app.own_addresses();
            let people = app
                .reacted_message(&chat_jid, &message_id)
                .map(|message| who_gave(message, &emoji, &own))
                .unwrap_or_default()
                .into_iter()
                .take(CARD_ROWS)
                .map(str::to_owned)
                .collect();
            app.demand_reactor_avatars(people);
        });
        cx.new(|cx| {
            // A picture that arrives, or a reaction taken back, shows while
            // the card is up.
            cx.observe(&app, |_, _, cx| cx.notify()).detach();
            Self {
                app,
                chat_jid,
                message_id,
                emoji,
            }
        })
        .into()
    }
}

impl Render for ReactorsCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = cx.product().metrics;
        let app = self.app.read(cx);
        let own = app.own_addresses();
        let people = app
            .reacted_message(&self.chat_jid, &self.message_id)
            .map(|message| who_gave(message, &self.emoji, &own))
            .unwrap_or_default();
        // Half the window at most: it opens above or below the pointer,
        // whichever has the room.
        let room = window.viewport_size().height * 0.5 / row_height(metrics);
        let shown = CARD_ROWS.min(room as usize).max(1);
        let left = people.len().saturating_sub(shown);
        let rows: Vec<Person> = people
            .into_iter()
            .take(shown)
            .map(|jid| app.reactor(&self.chat_jid, jid, &own))
            .collect();
        // Clear of the chips, so the one beside it stays in sight.
        div()
            .py(metrics.reaction_height())
            .when(!rows.is_empty(), |el| {
                el.child(
                    div()
                        .w(metrics.details_width() * 0.75)
                        .px(metrics.space_md())
                        .py(metrics.space_xs())
                        .rounded(metrics.radius_lg())
                        .bg(cx.theme().popover.alpha(1.0))
                        .border_1()
                        .border_color(cx.theme().border)
                        .shadow_md()
                        .font_family(cx.theme().font_family.clone())
                        .text_color(cx.theme().popover_foreground)
                        .children(
                            rows.into_iter()
                                .map(|person| render_person(person, metrics)),
                        )
                        .when(left > 0, |el| {
                            el.child(
                                parts::meta()
                                    .py(metrics.space_xs())
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(crate::tr!(more_people, left)),
                            )
                        }),
                )
            })
    }
}

/// Everybody who reacted and with what, over the conversation.
pub(super) fn render_reactors(
    shown: &ShowReactors,
    state: &WhatsAppApp,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let people = state
        .reacted_message(&shown.jid, &shown.id)
        .map(|message| everyone(message, &state.own_addresses()))
        .unwrap_or_default();
    let count = people.len();
    let chat_jid = shown.jid.clone();
    let close = app.clone();
    let dismiss = app.clone();
    div()
        .id("reactors-modal")
        .debug_selector(|| "reactors-modal".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(metrics.space_xxl())
        .bg(parts::scrim(cx).opacity(0.55))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            dismiss.update(cx, |app, cx| {
                app.close_reactors(cx);
            });
        })
        .child(
            div()
                .w_full()
                .max_w(metrics.details_width() * 1.25)
                .max_h_full()
                .p(metrics.space_xl())
                .rounded(metrics.radius_lg())
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(metrics.space_md())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(metrics.space_md())
                                .child(
                                    div()
                                        .text_size(metrics.text_heading())
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(crate::tr!(Reactions)),
                                )
                                .child(
                                    parts::meta()
                                        .text_size(metrics.text_secondary())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(count.to_string()),
                                ),
                        )
                        .child(
                            Button::new("reactors-close")
                                .ghost()
                                .icon(gpui_component::IconName::Close)
                                .tooltip(crate::tr!(Close))
                                .accessibility_label(crate::tr!(Close))
                                .tab_stop(true)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    close.update(cx, |app, cx| {
                                        app.close_reactors(cx);
                                    });
                                }),
                        ),
                )
                .child(
                    // Only the rows on screen are built: a message holds up
                    // to five hundred people.
                    gpui::uniform_list("reactors-rows", count, move |range, _, cx| {
                        let state = app.read(cx);
                        let own = state.own_addresses();
                        range
                            .filter_map(|index| {
                                let (jid, emoji) = people.get(index)?;
                                let person = state.reactor(&chat_jid, jid, &own);
                                Some(
                                    render_person(person, metrics).child(
                                        div()
                                            .flex_shrink_0()
                                            .max_w(metrics.touch_target() * 2.0)
                                            .truncate()
                                            .pr(metrics.space_md())
                                            .child(crate::components::emoji_symbol(
                                                emoji,
                                                metrics.reaction_emoji(),
                                            )),
                                    ),
                                )
                            })
                            .collect()
                    })
                    .w_full()
                    .min_h_0()
                    .h(row_height(metrics) * LIST_ROWS.min(count as f32)),
                ),
        )
        .focus_trap("reactors-trap", focus)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "own@lid";

    fn reacted() -> ChatMessage {
        let mut message = velo_core::fixtures::message("m", "a@lid", "hi");
        for (sender, emoji) in [
            ("a@lid", "👍"),
            (OWN, "👍"),
            ("b@lid", "❤️"),
            ("c@lid", "👍"),
        ] {
            message.add_reaction(emoji.into(), sender.into());
        }
        message
    }

    #[test]
    fn the_card_holds_the_people_of_one_emoji_only() {
        let own = [OWN.to_owned()];
        let message = reacted();
        // Ourselves first, then the latest.
        assert_eq!(who_gave(&message, "👍", &own), [OWN, "c@lid", "a@lid"]);
        assert_eq!(who_gave(&message, "❤️", &own), ["b@lid"]);
        assert!(who_gave(&message, "🎉", &own).is_empty());
    }

    #[test]
    fn the_list_holds_everybody_with_what_they_gave() {
        let people = everyone(&reacted(), &[OWN.to_owned()]);
        let people: Vec<(&str, &str)> = people
            .iter()
            .map(|(jid, emoji)| (jid.as_str(), emoji.as_ref()))
            .collect();
        assert_eq!(
            people,
            [
                (OWN, "👍"),
                ("c@lid", "👍"),
                ("a@lid", "👍"),
                ("b@lid", "❤️")
            ]
        );
    }

    #[gpui::test]
    fn a_picture_is_asked_for_once_and_a_channel_shows_none(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, _| {
            let message = reacted();
            let faces = app.reaction_faces("1@g.us", &message);
            assert_eq!(faces["👍"].len(), 3);
            let unasked = app.unasked_reactors(&faces);
            assert_eq!(unasked.len(), 4);
            app.demand_reactor_avatars(unasked);
            assert!(app.unasked_reactors(&faces).is_empty());
            assert!(app.reaction_faces("1@newsletter", &message).is_empty());
        });
    }
}
