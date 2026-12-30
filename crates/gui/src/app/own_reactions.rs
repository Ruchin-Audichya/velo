//! The reader's own reactions: drawn at once, and taken back if they did not
//! go out.

use gpui::Context;
use log::warn;
use velo_core::{ChatMessage, MediaContent, is_sticker_reaction};

use super::{WhatsAppApp, notices};
use crate::session::{Failure, StickerSource};

/// A reaction this window asked for and has no answer to yet.
pub(super) struct PendingReaction {
    /// Which request this is; an older one's answer is not this one's.
    turn: u64,
    /// What was asked for. Empty takes the reaction back.
    emoji: String,
    /// What everybody else still sees, to go back to on a refusal.
    confirmed: String,
    /// Whether that came from the daemon since the last request.
    reported: bool,
}

/// The emoji any of these addresses reacted with, or nothing.
fn given_by(message: &ChatMessage, people: &[String]) -> String {
    message
        .reactions
        .iter()
        .find(|(_, senders)| senders.iter().any(|sender| people.contains(sender)))
        .map(|(emoji, _)| emoji.clone())
        .unwrap_or_default()
}

/// Make `emoji` the one reaction of whoever answers to `people`. Removed
/// under every address first: one made on the phone can stand under the other.
fn put_reaction(
    message: &mut ChatMessage,
    emoji: &str,
    sticker: Option<MediaContent>,
    people: &[String],
) {
    for person in people {
        message.add_reaction(String::new(), person.clone());
    }
    if let Some(first) = people.first()
        && !emoji.is_empty()
    {
        message.add_reaction_with(emoji.to_owned(), sticker, first.clone());
    }
}

/// What to send for a tap on `tapped`: nothing, which takes it back, when it
/// is the reaction already given.
pub(super) fn after_tap<'a>(given: &str, tapped: &'a str) -> &'a str {
    if given == tapped { "" } else { tapped }
}

impl WhatsAppApp {
    /// What this account reacted with, as drawn. Empty for nothing.
    pub(crate) fn own_reaction(&self, message: &ChatMessage) -> String {
        given_by(message, &self.own_addresses())
    }

    fn draw_own_reaction(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        emoji: &str,
        cx: &mut gpui::App,
    ) {
        let own = self.own_addresses();
        let sticker = self.reaction_stickers.named(emoji);
        let Some(message) = self
            .find_chat_mut(chat_jid)
            .and_then(|chat| chat.messages.iter_mut().find(|m| m.id == message_id))
        else {
            return;
        };
        if given_by(message, &own) != emoji {
            put_reaction(message, emoji, sticker, &own);
            self.invalidate_message_cache(chat_jid, cx);
        }
    }

    /// Give `message_id` this reaction, or take ours back with an empty one.
    ///
    /// With a `sticker`, `emoji` is its key. Drawn before the daemon answers.
    /// Of several in a row only the last one's answer counts, and a refusal
    /// goes back to the last reaction that did go out rather than to the one
    /// drawn in between.
    pub(super) fn send_own_reaction(
        &mut self,
        chat_jid: String,
        message_id: String,
        emoji: String,
        sticker: Option<StickerSource>,
        cx: &mut Context<Self>,
    ) {
        let Some((drawn, stickers)) = self
            .find_chat(&chat_jid)
            .and_then(|chat| chat.messages.iter().find(|m| m.id == message_id))
            .map(|message| {
                (
                    self.own_reaction(message),
                    message.reaction_stickers.clone(),
                )
            })
        else {
            return;
        };
        // A refusal may have to draw one of these again.
        for (key, picture) in &stickers {
            self.reaction_stickers.remember(key, picture);
        }
        // The account connection, not the control plane: a reaction touches
        // the account, and the daemon refuses account requests anywhere else.
        let Some(answer) = self.client.as_ref().map(|session| match sticker {
            Some(sticker) => session.send_sticker_reaction(
                &chat_jid,
                &message_id,
                sticker,
                &Self::next_local_id("reaction"),
            ),
            None => session.send_reaction(&chat_jid, &message_id, &emoji),
        }) else {
            return;
        };
        let turn = self.expect_reaction(&chat_jid, &message_id, &emoji, drawn);
        self.draw_own_reaction(&chat_jid, &message_id, &emoji, cx);
        cx.spawn(async move |entity, cx| {
            let result = answer.await.unwrap_or_else(|_| {
                Err(Failure::worth_retrying("the daemon went away".to_string()))
            });
            let _ = entity.update(cx, |app, cx| {
                app.finish_own_reaction((chat_jid, message_id), turn, &emoji, result, cx);
            });
        })
        .detach();
    }

    /// Note a request, and which one it is.
    fn expect_reaction(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        emoji: &str,
        drawn: String,
    ) -> u64 {
        self.reaction_turn += 1;
        let turn = self.reaction_turn;
        let pending = self
            .pending_reactions
            .entry((chat_jid.to_owned(), message_id.to_owned()))
            .or_insert_with(|| PendingReaction {
                turn,
                emoji: String::new(),
                confirmed: drawn,
                reported: false,
            });
        pending.turn = turn;
        pending.reported = false;
        emoji.clone_into(&mut pending.emoji);
        turn
    }

    fn finish_own_reaction(
        &mut self,
        key: (String, String),
        turn: u64,
        emoji: &str,
        result: Result<(), Failure>,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.pending_reactions.get_mut(&key) else {
            return;
        };
        let latest = pending.turn == turn;
        match result {
            Ok(()) if latest => {
                let sent = std::mem::take(&mut pending.confirmed);
                // A sticker that had to be made to fit went out as another
                // picture than the one drawn ahead of it.
                let remade = pending.reported && is_sticker_reaction(emoji) && sent != emoji;
                self.pending_reactions.remove(&key);
                if remade && is_sticker_reaction(&sent) {
                    self.draw_own_reaction(&key.0, &key.1, &sent, cx);
                }
            }
            Ok(()) => emoji.clone_into(&mut pending.confirmed),
            // An earlier one that did not go out was already replaced.
            Err(_) if !latest => {}
            Err(error) => {
                warn!("a reaction was not sent: {}", error.detail);
                let confirmed = std::mem::take(&mut pending.confirmed);
                self.pending_reactions.remove(&key);
                self.draw_own_reaction(&key.0, &key.1, &confirmed, cx);
                self.notify_user(crate::tr!(ReactionNotSent), notices::Tone::Problem, cx);
            }
        }
        cx.notify();
    }

    /// Our own reaction as the daemon reports it, from here or the phone.
    pub(super) fn own_reaction_received(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        emoji: &str,
        cx: &mut gpui::App,
    ) {
        if let Some(pending) = self
            .pending_reactions
            .get_mut(&(chat_jid.to_owned(), message_id.to_owned()))
        {
            // A newer tap is on its way; this is what it would go back to.
            emoji.clone_into(&mut pending.confirmed);
            pending.reported = true;
            return;
        }
        self.draw_own_reaction(chat_jid, message_id, emoji, cx);
    }

    /// Put the reactions still on their way back on a chat whose messages
    /// were just reloaded from a store that does not have them yet.
    pub(super) fn redraw_pending_reactions(&mut self, chat_jid: &str) {
        if self.pending_reactions.is_empty() {
            return;
        }
        let own = self.own_addresses();
        let Some(chat) = self.chats.iter_mut().find(|chat| chat.jid == chat_jid) else {
            return;
        };
        for ((jid, id), pending) in &mut self.pending_reactions {
            if jid != chat_jid {
                continue;
            }
            let Some(at) = chat.messages.iter().position(|m| m.id == *id) else {
                continue;
            };
            let stored = given_by(&chat.messages[at], &own);
            if stored == pending.emoji {
                continue;
            }
            pending.confirmed = stored;
            let chat = std::sync::Arc::make_mut(chat);
            let sticker = self.reaction_stickers.named(&pending.emoji);
            put_reaction(&mut chat.messages[at], &pending.emoji, sticker, &own);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Entity;
    use std::sync::Arc;

    const PEER: &str = "peer@example.invalid";
    const OWN_LID: &str = "999000000000001@lid";
    const OWN_PN: &str = "999000000001@s.whatsapp.net";

    fn app_with_a_message(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::VisualTestContext, Entity<WhatsAppApp>) {
        let (mut visual, app) = super::super::body::tests::connected_app_fixture(cx);
        visual.update(|_, cx| {
            app.update(cx, |app, _| {
                app.account_lid = Some("999000000000001:57@lid".into());
                app.account_jid = Some("999000000001:57@s.whatsapp.net".into());
                let chat = app.chats.iter_mut().find(|chat| chat.jid == PEER).unwrap();
                Arc::make_mut(chat).messages.push(ChatMessage::new_incoming(
                    "m".into(),
                    PEER.into(),
                    "Lunch?".into(),
                ));
            });
        });
        (visual, app)
    }

    fn drawn(app: &WhatsAppApp) -> String {
        app.own_reaction(&app.find_chat(PEER).unwrap().messages[0])
    }

    fn ask(app: &mut WhatsAppApp, emoji: &str, cx: &mut Context<WhatsAppApp>) -> u64 {
        let before = drawn(app);
        let turn = app.expect_reaction(PEER, "m", emoji, before);
        app.draw_own_reaction(PEER, "m", emoji, cx);
        turn
    }

    fn key() -> (String, String) {
        (PEER.into(), "m".into())
    }

    #[test]
    fn a_tap_gives_changes_or_takes_back() {
        assert_eq!(after_tap("", "👍"), "👍");
        assert_eq!(after_tap("🎉", "👍"), "👍");
        assert_eq!(after_tap("👍", "👍"), "");
    }

    fn refused() -> Result<(), Failure> {
        Err(Failure::worth_retrying("no".to_string()))
    }

    /// The account's address carries this device; a reaction's does not. One
    /// made on the phone, under the other address, is still ours to change.
    #[gpui::test]
    fn a_reaction_made_on_the_phone_is_replaced_not_joined(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = app_with_a_message(cx);
        visual.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.find_chat_mut(PEER)
                    .unwrap()
                    .add_reaction("m", "👍".into(), OWN_PN.into());
                assert_eq!(drawn(app), "👍");
                ask(app, "🎉", cx);
                let message = &app.find_chat(PEER).unwrap().messages[0];
                assert_eq!(message.reactions.len(), 1);
                assert_eq!(message.reactions["🎉"], [OWN_LID]);
            });
        });
    }

    #[gpui::test]
    fn a_refused_reaction_goes_back_to_the_last_one_sent(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = app_with_a_message(cx);
        visual.update(|_, cx| {
            app.update(cx, |app, cx| {
                let first = ask(app, "👍", cx);
                let second = ask(app, "🎉", cx);
                app.finish_own_reaction(key(), first, "👍", Ok(()), cx);
                assert_eq!(drawn(app), "🎉", "an older answer changes nothing drawn");
                app.finish_own_reaction(key(), second, "🎉", refused(), cx);
                assert_eq!(drawn(app), "👍");
                assert!(app.pending_reactions.is_empty());
            });
        });
    }

    #[gpui::test]
    fn an_older_refusal_leaves_the_newer_reaction_alone(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = app_with_a_message(cx);
        visual.update(|_, cx| {
            app.update(cx, |app, cx| {
                let first = ask(app, "👍", cx);
                let second = ask(app, "", cx);
                app.finish_own_reaction(key(), first, "👍", refused(), cx);
                assert_eq!(drawn(app), "");
                app.finish_own_reaction(key(), second, "", Ok(()), cx);
                assert_eq!(drawn(app), "");
                assert!(app.pending_reactions.is_empty());
            });
        });
    }

    /// A reload in between brings a store without the reaction on its way,
    /// and a report from the phone does not undo what was tapped since.
    #[gpui::test]
    fn a_reaction_on_its_way_survives_a_reload_and_a_report(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = app_with_a_message(cx);
        visual.update(|_, cx| {
            app.update(cx, |app, cx| {
                let turn = ask(app, "🎉", cx);
                app.find_chat_mut(PEER).unwrap().messages[0]
                    .reactions
                    .clear();
                app.redraw_pending_reactions(PEER);
                assert_eq!(drawn(app), "🎉");
                app.own_reaction_received(PEER, "m", "👍", cx);
                assert_eq!(drawn(app), "🎉");
                app.finish_own_reaction(key(), turn, "🎉", refused(), cx);
                assert_eq!(drawn(app), "👍");
            });
        });
    }
    /// Replacing a sticker and failing brings its picture back with it, and
    /// one that went out as another picture ends up drawn as that one.
    #[gpui::test]
    fn a_sticker_is_a_reaction_like_any_other(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = app_with_a_message(cx);
        let old = velo_core::sticker_reaction(&[1]);
        let new = velo_core::sticker_reaction(&[2]);
        let sent = velo_core::sticker_reaction(&[3]);
        let picture = MediaContent::sticker(Arc::new(vec![1]), "image/webp".into(), false, false);
        visual.update(|_, cx| {
            app.update(cx, |app, cx| {
                for key in [&old, &new, &sent] {
                    app.reaction_stickers.remember(key, &picture);
                }
                app.own_reaction_received(PEER, "m", &old, cx);
                let turn = ask(app, "👍", cx);
                assert!(
                    app.find_chat(PEER).unwrap().messages[0]
                        .reaction_stickers
                        .is_empty()
                );
                app.finish_own_reaction(key(), turn, "👍", refused(), cx);
                let message = &app.find_chat(PEER).unwrap().messages[0];
                assert_eq!(app.own_reaction(message), old);
                assert!(message.reaction_stickers.contains_key(&old));

                let turn = ask(app, &new, cx);
                app.own_reaction_received(PEER, "m", "", cx);
                app.own_reaction_received(PEER, "m", &sent, cx);
                assert_eq!(drawn(app), new);
                app.finish_own_reaction(key(), turn, &new, Ok(()), cx);
                assert_eq!(drawn(app), sent);
            });
        });
    }
}
