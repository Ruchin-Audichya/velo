//! Pictures of people, whether or not this account has a chat with them.
//!
//! A chat row carries the picture of its own chat. Most members of a group
//! have no chat here, so theirs are kept beside the chats, by address. Every
//! place that draws a member asks for the ones it has on screen with
//! [`ask_for_people`] and draws what [`WhatsAppApp::person_picture`] answers.

use super::*;
use crate::session::avatar::ChatDemand;

/// How many people without a chat are remembered. The pictures themselves
/// are bounded by the avatar cache; this is one short key each.
const MAX_KEPT: usize = 2048;

#[derive(Default)]
pub(super) struct PeoplePictures {
    /// The avatar cache key of each person without a chat.
    kept: indexmap::IndexMap<String, String>,
    /// Who has been asked for, and the avatar epoch it was in: a row that is
    /// drawn again asks for nobody twice until something has changed.
    asked: (u64, HashSet<String>),
}

impl PeoplePictures {
    /// An empty key is WhatsApp saying that there is no picture.
    pub(super) fn keep(&mut self, person: &str, key: String) {
        self.kept.shift_remove(person);
        if key.is_empty() {
            return;
        }
        if self.kept.len() >= MAX_KEPT {
            self.kept.shift_remove_index(0);
        }
        self.kept.insert(person.to_owned(), key);
    }
}

/// A person, not the device they wrote from: a message that has just arrived
/// names both, and a picture belongs to the person.
fn person_address(jid: &str) -> String {
    jid.parse::<Jid>()
        .map_or_else(|_| jid.to_owned(), |jid| jid.to_non_ad().to_string())
}

/// Ask for the pictures of the people a list is drawing, once each.
pub(crate) fn ask_for_people<S: AsRef<str>>(
    app: &Entity<WhatsAppApp>,
    jids: impl IntoIterator<Item = S>,
    cx: &mut App,
) {
    let unasked = app.read(cx).unasked_people(jids);
    if unasked.is_empty() {
        return;
    }
    let app = app.clone();
    // Deferred until the list releases its read of the app.
    cx.defer(move |cx| {
        app.update(cx, |app, _| app.demand_people(unasked));
    });
}

impl WhatsAppApp {
    /// The chat that carries this person's picture. Ours is the one with our
    /// own number, whichever of its two addresses it is filed under.
    fn person_chat(&self, person: &str) -> Option<&Arc<Chat>> {
        self.find_chat(person).or_else(|| {
            self.is_own_number(person)
                .then(|| self.chats.iter().find(|chat| self.is_own_number(&chat.jid)))
                .flatten()
        })
    }

    /// This account as a person: the address whose chat carries a picture, or
    /// the first of the two.
    pub(crate) fn own_person(&self) -> Option<String> {
        let own = || {
            [self.account_lid.as_deref(), self.account_jid.as_deref()]
                .into_iter()
                .flatten()
                .map(person_address)
        };
        own()
            .find(|jid| self.find_chat(jid).is_some())
            .or_else(|| own().next())
    }

    /// Whose picture a voice note's bubble carries, in a group as well.
    /// Nobody's when it is not a voice note, or is no longer shown as one.
    pub(crate) fn voice_note_from(
        &self,
        chat_jid: &str,
        is_group: bool,
        message: &ChatMessage,
    ) -> Option<String> {
        message
            .media
            .as_ref()
            .filter(|media| media.is_voice_note && !crate::labs::hidden_by_delete(message))?;
        if message.is_from_me {
            // Not the message's own sender, which is "Me" until it is stored.
            self.own_person()
        } else if is_group {
            Some(message.sender.clone())
        } else {
            Some(chat_jid.to_owned())
        }
    }

    /// The avatar cache key of somebody's picture, when it is known.
    pub(crate) fn person_picture(&self, jid: &str) -> Option<String> {
        let person = person_address(jid);
        self.person_chat(&person)
            .and_then(|chat| chat.avatar_cache_key.clone())
            .or_else(|| self.people_pictures.kept.get(&person).cloned())
    }

    /// Which of these have not been asked for yet.
    pub(crate) fn unasked_people<S: AsRef<str>>(
        &self,
        jids: impl IntoIterator<Item = S>,
    ) -> Vec<String> {
        let (epoch, asked) = &self.people_pictures.asked;
        let current = *epoch == self.avatar_manager.demand_epoch();
        jids.into_iter()
            .map(|jid| person_address(jid.as_ref()))
            .filter(|person| !current || !asked.contains(person))
            .collect()
    }

    /// Ask for these people's pictures the way a chat row asks for its own.
    pub(crate) fn demand_people(&mut self, jids: Vec<String>) {
        let epoch = self.avatar_manager.demand_epoch();
        if self.people_pictures.asked.0 != epoch {
            self.people_pictures.asked = (epoch, HashSet::new());
        }
        let mut demands = Vec::new();
        for jid in jids {
            let person = person_address(&jid);
            if !self.people_pictures.asked.1.insert(person.clone()) {
                continue;
            }
            demands.push(match self.person_chat(&person) {
                Some(chat) => ChatDemand {
                    jid: chat.jid.clone(),
                    picture_id: chat.avatar_picture_id.clone(),
                    cache_key: chat
                        .avatar_cache_key
                        .clone()
                        .or_else(|| self.people_pictures.kept.get(&person).cloned()),
                },
                None => ChatDemand {
                    picture_id: None,
                    cache_key: self.people_pictures.kept.get(&person).cloned(),
                    jid: person,
                },
            });
        }
        if demands.is_empty() {
            return;
        }
        self.avatar_manager.demand_chats(&demands);
        if let Some(session) = &self.client {
            self.avatar_manager.flush_demands(session);
        }
    }

    /// A picture is in the cache, or an empty key: there is none.
    pub(super) fn avatar_ready(&mut self, jid: &str, key: String, cx: &mut Context<Self>) {
        self.last_avatar_window_fingerprint = None;
        self.avatar_manager.on_avatar_ready(jid, &key);
        // Room for whoever was turned away while too many were waiting. The
        // manager answers everybody else without asking again.
        self.people_pictures.asked.1.clear();
        if self.is_own_number(jid) {
            self.keep_own_picture(&key, cx);
        }
        if let Some(chat) = self.find_chat_mut(jid) {
            // An empty key means the placeholder is the right drawing, and
            // any cached bytes have to stop being pointed at.
            chat.ready_avatar(key);
            self.people_pictures.keep(jid, String::new());
            self.invalidate_chat_cache();
        } else {
            self.people_pictures.keep(jid, key);
        }
        self.show_mention_pictures(cx);
        cx.notify();
    }

    /// A picture did not come. One worth another try is asked for again, by
    /// whoever still draws it, when its wait is over.
    pub(super) fn avatar_failed(&mut self, jid: &str, retryable: bool, cx: &mut Context<Self>) {
        let until = self.avatar_manager.on_avatar_failed(jid, retryable);
        self.last_avatar_window_fingerprint = None;
        if !retryable {
            return;
        }
        let duration = until.saturating_duration_since(wacore::time::Instant::now());
        let entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            crate::platform::sleep(duration).await;
            let _ = entity.update(cx, |app, cx| {
                app.avatar_manager.bump_demand_epoch();
                app.last_avatar_window_fingerprint = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Give the `@` list the pictures of the rows it has in sight.
    pub(super) fn show_mention_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.input_area.clone() else {
            return;
        };
        let people = input.read(cx).mentions_in_sight().to_vec();
        if people.is_empty() {
            return;
        }
        let pictures: HashMap<String, String> = people
            .iter()
            .filter_map(|jid| Some((jid.clone(), self.person_picture(jid)?)))
            .collect();
        let unasked = self.unasked_people(&people);
        self.demand_people(unasked);
        input.update(cx, |view, cx| view.set_mention_pictures(pictures, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMBER: &str = "15550000001@s.whatsapp.net";
    const DEVICE: &str = "15550000001:12@s.whatsapp.net";

    #[gpui::test]
    fn a_member_without_a_chat_has_a_picture(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            assert!(app.find_chat(MEMBER).is_none());
            app.avatar_ready(MEMBER, "a-member".into(), cx);
            assert_eq!(app.person_picture(MEMBER).as_deref(), Some("a-member"));
            assert_eq!(
                app.person_picture(DEVICE).as_deref(),
                Some("a-member"),
                "a live message names the device it came from"
            );

            // A chat with them takes over, and what it says is final.
            app.chats.push(Arc::new(Chat::new(MEMBER.into())));
            assert_eq!(app.person_picture(DEVICE).as_deref(), Some("a-member"));
            app.avatar_ready(MEMBER, "a-newer".into(), cx);
            assert_eq!(app.person_picture(DEVICE).as_deref(), Some("a-newer"));
            app.avatar_ready(MEMBER, String::new(), cx);
            assert_eq!(app.person_picture(DEVICE), None);
        });
    }

    #[gpui::test]
    fn a_member_is_asked_for_once_and_again_after_a_reconnect(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let ask = |app: &mut WhatsAppApp| {
                app.demand_people(vec![DEVICE.into(), MEMBER.into()]);
                app.avatar_manager.take_demands()
            };
            let asked = ask(app);
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].jid, MEMBER);
            assert!(ask(app).is_empty(), "already on its way");

            // What the daemon answers while WhatsApp is out of reach.
            app.avatar_failed(MEMBER, false, cx);
            assert!(ask(app).is_empty(), "a refusal is not hammered");
            app.avatar_manager.on_connected();
            assert_eq!(ask(app).len(), 1);

            // No picture settles it for this connection.
            app.avatar_ready(MEMBER, String::new(), cx);
            assert!(ask(app).is_empty());
            app.avatar_manager.on_connected();
            assert_eq!(ask(app).len(), 1, "they may have set one since");
        });
    }

    #[gpui::test]
    fn a_voice_note_shows_who_recorded_it(cx: &mut gpui::TestAppContext) {
        const OWN: &str = "15550000009:4@s.whatsapp.net";
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            app.account_jid = Some(OWN.into());
            let note = |mut message: ChatMessage| {
                message.media = Some(
                    velo_core::MediaContent::audio(
                        Default::default(),
                        "audio/ogg".into(),
                        Some(5),
                        None,
                    )
                    .with_voice_note(true),
                );
                message
            };
            let mine = note(ChatMessage::new_outgoing("A".into(), String::new()));
            let theirs = ChatMessage::new_incoming("B".into(), DEVICE.into(), String::new());
            assert_eq!(app.voice_note_from(MEMBER, false, &theirs), None);
            let theirs = note(theirs);

            let own = app.voice_note_from(MEMBER, false, &mine).unwrap();
            assert_eq!(own, "15550000009@s.whatsapp.net");
            assert_eq!(
                app.voice_note_from("1@g.us", true, &mine),
                Some(own.clone())
            );
            assert_eq!(app.person_picture(&own), None);
            app.avatar_ready(&own, "a-self".into(), cx);
            assert_eq!(app.person_picture(&own).as_deref(), Some("a-self"));

            assert_eq!(
                app.voice_note_from(MEMBER, false, &theirs).as_deref(),
                Some(MEMBER)
            );
            assert_eq!(
                app.voice_note_from("1@g.us", true, &theirs).as_deref(),
                Some(DEVICE),
                "a group shows its member, not itself"
            );
        });
    }

    #[test]
    fn people_without_a_chat_are_bounded() {
        let mut people = PeoplePictures::default();
        for n in 0..MAX_KEPT + 10 {
            people.keep(&format!("{n}@lid"), format!("a-{n}"));
        }
        assert_eq!(people.kept.len(), MAX_KEPT);
        assert!(!people.kept.contains_key("0@lid"));
        people.keep("50@lid", String::new());
        assert!(!people.kept.contains_key("50@lid"));
    }
}
