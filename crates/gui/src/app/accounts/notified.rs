//! Notifications of the accounts this window is not showing.
//!
//! The daemon hands their messages over, because only a window can draw a
//! card. What somebody does on the card goes out through the connection that
//! follows the account's chat list, so nothing has to be switched for it.

use velo_core::{CallState, ChatMessage, MediaType};
use velo_ipc::ChatAction;

use super::*;
use crate::app::calls_ctl::alerts::{self, AlertKey, Ring};

/// A chat a notification was shown for.
pub(super) struct Notified {
    /// The last message announced, which an answer reads up to.
    newest: String,
    /// What was reacted with from here, by message. The list that is followed
    /// carries no reactions.
    reactions: HashMap<String, String>,
    /// What was answered from here, and whether it is known not to have gone
    /// out.
    sent: Vec<(String, bool)>,
}

/// A call to an account that is not shown.
pub(super) struct Ringing {
    key: AlertKey,
    /// Dropped to stop the ringing here, while the caller goes on.
    ring: Option<Ring>,
}

/// What a card calls a chat of an account that is not shown.
fn place(account: AccountId, jid: &str) -> String {
    format!("{}/{jid}", account.get())
}

impl WhatsAppApp {
    /// The account and the address behind what a card calls a chat, when it is
    /// not one of the shown account's.
    pub(in crate::app) fn elsewhere<'a>(&self, chat: &'a str) -> Option<(AccountId, &'a str)> {
        let (account, jid) = chat.split_once('/')?;
        let account = AccountId::new(account.parse().ok()?).ok()?;
        Some((account, jid))
    }

    /// The chat a card is about, whosever it is.
    pub(in crate::app) fn notified_chat(&self, chat: &str) -> Option<&Chat> {
        let Some((account, jid)) = self.elsewhere(chat) else {
            return self.find_chat(chat).map(Arc::as_ref);
        };
        let chats = &self.accounts.others.get(&account)?.chats;
        chats.iter().map(Arc::as_ref).find(|chat| chat.jid == jid)
    }

    /// Announce a message to `account`, which this window is not showing.
    pub(in crate::app) fn notify_elsewhere(
        &mut self,
        account: AccountId,
        jid: &str,
        title: String,
        mut message: ChatMessage,
        cx: &mut Context<Self>,
    ) {
        if crate::labs::current().silences_chat_now(jid) {
            return;
        }
        // The window may have moved to that account while this was on its way.
        let chat = if account == self.account_selection.active {
            jid.to_owned()
        } else {
            place(account, jid)
        };
        if self.elsewhere(&chat).is_some() {
            let kept = self
                .accounts
                .notified
                .entry(chat.clone())
                .or_insert_with(|| Notified {
                    newest: String::new(),
                    reactions: HashMap::new(),
                    sent: Vec::new(),
                });
            kept.newest.clone_from(&message.id);
            match self.notified_picture(&chat) {
                Some(key) => self.warm_picture(&key, Some((account, jid.to_owned())), cx),
                None => self.ask_for_picture(account, jid),
            }
        }
        let picture = message.media.as_ref().and_then(|media| {
            let drawn = matches!(media.media_type, MediaType::Image | MediaType::Video);
            let key = media
                .preview_cache_key
                .as_ref()
                .or(media.cache_key.as_ref());
            key.filter(|_| drawn && !media.view_once).cloned()
        });
        let cache = self.media_cache();
        cx.spawn(async move |_, cx| {
            if let (Some(key), Some(cache)) = (picture, cache) {
                let read = cx.background_spawn(async move { cache.read(&key).ok() });
                if let (Some(bytes), Some(media)) = (read.await, message.media.as_mut()) {
                    media.data = bytes;
                }
            }
            cx.update(|cx| announce(chat, title, &message, cx));
        })
        .detach();
    }

    /// The other account's chat a click on Windows' own notification means.
    pub(in crate::app) fn place_elsewhere(&self, tag: &str) -> Option<String> {
        let mut places = self.accounts.notified.keys();
        places.find(|place| notification_tag(place) == tag).cloned()
    }

    /// Show the account of `chat` with the chat open.
    pub(in crate::app) fn open_elsewhere(
        &mut self,
        chat: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((account, jid)) = self.elsewhere(chat) else {
            return;
        };
        if account == self.account_selection.active {
            self.open_system_notification(&notification_tag(jid), window, cx);
            return;
        }
        self.accounts.opening = Some((account, jid.to_owned()));
        self.request_account(account, window, cx);
    }

    /// The connection `chat`'s account is followed over, if that account can
    /// send now.
    pub(in crate::app) fn session_elsewhere(
        &self,
        chat: &str,
    ) -> Option<crate::session::SessionHandle> {
        let (account, _) = self.elsewhere(chat)?;
        self.sending_session(Some(account))
    }

    pub(in crate::app) fn reply_elsewhere(&mut self, chat: &str, text: &str) -> bool {
        let Some((_, jid)) = self.elsewhere(chat) else {
            return false;
        };
        let through = self
            .accounts
            .notified
            .get(chat)
            .map(|kept| kept.newest.clone());
        let Some(session) = self.session_elsewhere(chat) else {
            return false;
        };
        session.send_message(
            jid,
            text,
            Self::next_local_id("local"),
            None,
            velo_core::OutgoingMentions::default(),
            None,
        );
        if crate::labs::current().receipts_after_reply() {
            session.mark_chat_read_aloud(jid, through);
        } else {
            session.mark_chat_read(jid, through);
        }
        if let Some(kept) = self.accounts.notified.get_mut(chat) {
            kept.sent.push((text.to_owned(), false));
        }
        true
    }

    /// The daemon does not say which message it was, only to whom.
    pub(super) fn reply_elsewhere_failed(&mut self, account: AccountId, jid: &str) {
        let kept = self.accounts.notified.get_mut(&place(account, jid));
        let mut sent = kept.into_iter().flat_map(|kept| kept.sent.iter_mut().rev());
        if let Some((_, failed)) = sent.find(|(_, failed)| !failed) {
            *failed = true;
        }
    }

    pub(in crate::app) fn failed_replies_elsewhere(&self, chat: &str, text: &str) -> usize {
        self.accounts.notified.get(chat).map_or(0, |kept| {
            let failed = |(sent, failed): &&(String, bool)| *failed && sent == text;
            kept.sent.iter().filter(failed).count()
        })
    }

    pub(in crate::app) fn reaction_elsewhere(&self, chat: &str, message: &str) -> Option<String> {
        let given = self.accounts.notified.get(chat)?.reactions.get(message)?;
        Some(given.clone()).filter(|emoji| !emoji.is_empty())
    }

    fn keep_reaction_elsewhere(&mut self, chat: &str, message: &str, emoji: &str) {
        if let Some(kept) = self.accounts.notified.get_mut(chat) {
            kept.reactions.insert(message.to_owned(), emoji.to_owned());
        }
    }

    pub(in crate::app) fn react_elsewhere(
        &mut self,
        chat: String,
        message: String,
        emoji: &str,
        cx: &mut Context<Self>,
    ) {
        let given = self.reaction_elsewhere(&chat, &message).unwrap_or_default();
        let send = if given == emoji { "" } else { emoji };
        let answer = match (self.elsewhere(&chat), self.session_elsewhere(&chat)) {
            (Some((_, jid)), Some(session)) => session.send_reaction(jid, &message, send),
            _ => return,
        };
        self.keep_reaction_elsewhere(&chat, &message, send);
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            if !matches!(answer.await, Ok(Ok(()))) {
                let _ = app.update(cx, |app, _| {
                    app.keep_reaction_elsewhere(&chat, &message, &given);
                });
            }
        })
        .detach();
    }

    /// Mute the chat, or whatever else a card offers to do with it.
    pub(in crate::app) fn act_elsewhere(
        &mut self,
        chat: &str,
        action: ChatAction,
        cx: &mut Context<Self>,
    ) {
        let answer = match (self.elsewhere(chat), self.session_elsewhere(chat)) {
            (Some((_, jid)), Some(session)) => session.chat_action(jid.to_owned(), action),
            _ => {
                self.notify_user(crate::tr!(NotConnectedYet), notices::Tone::Problem, cx);
                return;
            }
        };
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let failure = match answer.await {
                Ok(Ok(())) => return,
                Ok(Err(failure)) => failure,
                Err(_) => crate::tr!(LostBeforeAnswer).to_owned(),
            };
            let _ = app.update(cx, |app, cx| {
                app.notify_user(failure, notices::Tone::Problem, cx);
            });
        })
        .detach();
    }
}

/// Calls to the accounts this window is not showing. They ring here, and are
/// answered after switching to their account.
impl WhatsAppApp {
    pub(super) fn follow_calls_elsewhere(
        &mut self,
        account: AccountId,
        calls: &CallState,
        cx: &mut Context<Self>,
    ) {
        let call = calls.incoming().filter(|call| !call.is_offline);
        let known = self.accounts.ringing.get(&account);
        if known.map(|known| known.key.call_id.as_str()) == call.map(|call| call.call_id.as_str()) {
            return;
        }
        if let Some(over) = self.accounts.ringing.remove(&account) {
            crate::own_notification::over(&over.key.call_id, cx);
            cx.dismiss_system_notification(&over.key.tag()).detach();
        }
        let Some(call) = call else { return };
        let key = AlertKey {
            account,
            call_id: call.call_id.to_string(),
        };
        let mut call = call.clone();
        let chat = place(account, &call.caller_jid);
        let known = self.notified_chat(&chat).map(|chat| chat.name.clone());
        let replies = known.is_some();
        if let Some(name) = known {
            call.caller_name = name;
        }
        let whose = self.account_name_of(account);
        let shown = crate::own_notification::ring(
            crate::own_notification::Call {
                id: key.call_id.clone(),
                chat: chat.clone(),
                name: crate::utils::capped_name(&call.caller_name),
                account: Some(whose.clone()),
                video: call.is_video,
                shown: false,
                answerable: true,
                replies,
            },
            cx,
        );
        if shown {
            match self.notified_picture(&chat) {
                Some(key) => {
                    let owner = Some((account, call.caller_jid.clone()));
                    self.warm_picture(&key, owner, cx);
                }
                None => self.ask_for_picture(account, &call.caller_jid),
            }
            self.picture_caller(&key.call_id, &chat, cx);
        } else {
            alerts::post(&key, &call, Some(&whose), cx);
        }
        let session = self.accounts.others.get(&account);
        let ring = session
            .and_then(|other| other.session.as_ref())
            .filter(|_| crate::platform::notifications::call_alert::supported())
            .map(|session| Ring::start(key.clone(), session, cx));
        self.accounts.ringing.insert(account, Ringing { key, ring });
    }

    /// Only the accounts in `followed` ring from here.
    pub(super) fn leave_calls_elsewhere(&mut self, followed: &[AccountId], cx: &mut Context<Self>) {
        let left: Vec<_> = self.accounts.ringing.keys().copied().collect();
        for account in left.into_iter().filter(|id| !followed.contains(id)) {
            self.follow_calls_elsewhere(account, &CallState::default(), cx);
        }
    }

    pub(in crate::app) fn hush_call_elsewhere(&mut self, id: &str, chat: &str) {
        let account = self.elsewhere(chat).map(|(account, _)| account);
        let ringing = account.and_then(|id| self.accounts.ringing.get_mut(&id));
        if let Some(ringing) = ringing.filter(|ringing| ringing.key.call_id == id) {
            ringing.ring = None;
        }
    }

    pub(in crate::app) fn refuse_call_elsewhere(&mut self, id: &str, chat: &str) {
        self.hush_call_elsewhere(id, chat);
        // Also while that account is reconnecting: the daemon has the call.
        let account = self.elsewhere(chat).map(|(account, _)| account);
        let other = account.and_then(|id| self.accounts.others.get(&id));
        if let Some(session) = other.and_then(|other| other.session.as_ref()) {
            session.decline_call(id);
        }
    }

    pub(in crate::app) fn come_to_call_elsewhere(
        &mut self,
        id: &str,
        chat: &str,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((account, _)) = self.elsewhere(chat) else {
            return;
        };
        self.accounts.answering = accept.then(|| (account, id.to_owned()));
        if account == self.account_selection.active {
            self.answer_after_switch(cx);
        } else {
            self.request_account(account, window, cx);
        }
    }

    /// Answer the call this window changed account for, once it is told of it.
    pub(in crate::app) fn answer_after_switch(&mut self, cx: &mut Context<Self>) {
        let shown = self.client.as_ref().map(Session::account);
        let Some((_, id)) = self
            .accounts
            .answering
            .take_if(|(account, _)| Some(*account) == shown)
        else {
            return;
        };
        let ringing = self.call_state(cx).incoming();
        if ringing.is_some_and(|call| call.call_id == id) {
            self.return_to_call(cx);
            self.accept_call(cx);
        }
    }

    /// Windows' own notification of such a call was clicked.
    pub(in crate::app) fn open_call_elsewhere(&mut self, tag: &str, cx: &mut Context<Self>) {
        let mut ringing = self.accounts.ringing.values();
        if let Some(call) = ringing.find(|call| call.key.tag() == tag) {
            let account = call.key.account;
            self.in_account_window(cx, move |app, window, cx| {
                app.request_account(account, window, cx);
            });
        }
    }
}

/// As Velo's own card, or as Windows' where it may not draw one.
fn announce(chat: String, title: String, message: &ChatMessage, cx: &mut gpui::App) {
    let jid = chat.rsplit('/').next().unwrap_or(&chat);
    let group = jid.ends_with("@g.us");
    let tag = notification_tag(&chat);
    let body = notification_body(message, group);
    let card = crate::own_notification::Message {
        chat,
        title: title.clone(),
        group,
        words: crate::app::notified::words(message),
    };
    if crate::own_notification::show(card, cx) {
        return;
    }
    crate::platform::notifications::play_message_chime(group);
    cx.show_system_notification(gpui::SystemNotification {
        tag: tag.into(),
        title: title.into(),
        body: body.into(),
        actions: Vec::new(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: &str = "1@g.us";

    /// Two accounts, the second with `chats`, and nothing asked of a daemon.
    fn list_sample_accounts(
        app: &mut WhatsAppApp,
        chats: Vec<Chat>,
        cx: &mut Context<WhatsAppApp>,
    ) {
        let other = OtherAccount {
            chats: chats.into_iter().map(Arc::new).collect(),
            follow: Some(Task::ready(())),
            ..Default::default()
        };
        app.account_selection.all = true;
        app.accounts.list = sample_accounts().accounts;
        app.accounts.others = HashMap::from([(AccountId::new(2).unwrap(), other)]);
        app.invalidate_chat_cache();
        cx.notify();
    }

    /// A call to another account rings here until that account says it is
    /// over, and pressing accept waits for the account to be the shown one.
    #[gpui::test]
    fn a_call_to_another_account_rings_until_it_is_over(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = crate::app::body::tests::connected_app_fixture(cx);
        app.update_in(&mut cx, |app, window, cx| {
            let work = AccountId::new(2).unwrap();
            let caller = "9@s.whatsapp.net";
            let chat = Chat::with_name(caller.into(), "Mira".into());
            list_sample_accounts(app, vec![chat], cx);
            let mut calls = CallState::default();
            calls.set_incoming(velo_core::IncomingCall {
                call_id: "one".into(),
                caller_name: "9".into(),
                caller_jid: caller.into(),
                is_video: true,
                is_offline: false,
                received_at: velo_core::clock::now_utc(),
            });
            app.follow_event(work, FromDaemon::Calls(Box::new(calls.clone())), cx);
            let ringing = |app: &WhatsAppApp| {
                let ringing = app.accounts.ringing.get(&work);
                ringing.map(|ringing| ringing.key.call_id.clone())
            };
            assert_eq!(ringing(app).as_deref(), Some("one"));
            // Never one of the shown account's.
            assert!(app.call_state(cx).incoming().is_none());

            // Hushed is not over: the same call must not ring a second time.
            app.hush_call("one", &place(work, caller), cx);
            app.follow_event(work, FromDaemon::Calls(Box::new(calls.clone())), cx);
            assert_eq!(ringing(app).as_deref(), Some("one"));

            app.come_to_call("one", &place(work, caller), true, window, cx);
            let waiting = (work, "one".to_owned());
            assert_eq!(app.accounts.answering, Some(waiting.clone()));
            app.answer_after_switch(cx);
            assert_eq!(app.accounts.answering, Some(waiting), "not there yet");

            calls.end_all();
            app.follow_event(work, FromDaemon::Calls(Box::new(calls)), cx);
            assert_eq!(ringing(app), None);
        });
    }

    /// The card names the account, and what is asked about it is answered
    /// from that account's list and never from the shown one's.
    #[gpui::test]
    fn a_card_of_another_account_keeps_to_that_account(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = crate::app::body::tests::connected_app_fixture(cx);
        app.update_in(&mut cx, |app, _, cx| {
            let work = AccountId::new(2).unwrap();
            let chat = |unread, picture: &str| {
                let mut chat = Chat::with_name(GROUP.into(), "Tea".into());
                chat.unread_count = unread;
                chat.avatar_cache_key = Some(picture.into());
                chat
            };
            list_sample_accounts(app, vec![chat(3, "work")], cx);
            app.chats = vec![Arc::new(chat(0, "own"))];
            // As if it was being read already: a test has no disk to wait for.
            let mut asked = app.accounts.pictures_asked.borrow_mut();
            asked.insert("work".into());
            drop(asked);
            let message = |id: &str| {
                ChatMessage::new_incoming(id.into(), "9@s.whatsapp.net".into(), "hi".into())
            };
            app.notify_elsewhere(work, GROUP, "Tea · Work".into(), message("m"), cx);

            let card = place(work, GROUP);
            assert!(app.notified_chat_is_unread(&card));
            assert!(!app.notified_chat_is_unread(GROUP));
            assert_eq!(app.notified_picture(&card).as_deref(), Some("work"));
            assert_eq!(
                app.place_elsewhere(&notification_tag(&card)).as_deref(),
                Some(card.as_str())
            );
            assert_eq!(app.place_elsewhere(&notification_tag(GROUP)), None);

            // That account has no connection here, so nothing goes out, least
            // of all through the shown account's.
            assert!(!app.reply_from_notification(&card, "tea", cx));
            app.react_from_notification(card.clone(), "m".into(), "👍", cx);
            assert_eq!(app.notified_reaction(&card, "m"), None);
            assert!(app.chats[0].messages.is_empty());
        });
    }

    #[gpui::test]
    fn an_answer_that_did_not_go_out_is_counted(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = crate::app::body::tests::connected_app_fixture(cx);
        app.update_in(&mut cx, |app, _, cx| {
            let work = AccountId::new(2).unwrap();
            list_sample_accounts(app, Vec::new(), cx);
            let card = place(work, GROUP);
            let sent = vec![("one".to_owned(), false), ("two".to_owned(), false)];
            app.accounts.notified.insert(
                card.clone(),
                Notified {
                    newest: "m".into(),
                    reactions: HashMap::new(),
                    sent,
                },
            );
            let failed = UiEvent::SendFailed {
                chat_jid: GROUP.into(),
                message_id: String::new(),
                reason: "offline".into(),
            };
            app.follow_event(work, FromDaemon::Session(Box::new(failed)), cx);
            assert_eq!(app.failed_replies(&card, "two"), 1);
            assert_eq!(app.failed_replies(&card, "one"), 0);
        });
    }

    /// A click shows the account the message was to, with the chat open.
    #[gpui::test]
    fn a_click_shows_the_other_account(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = crate::app::body::tests::connected_app_fixture(cx);
        app.update_in(&mut cx, |app, window, cx| {
            let work = AccountId::new(2).unwrap();
            let chat = Chat::with_name(GROUP.into(), "Tea".into());
            list_sample_accounts(app, vec![chat], cx);
            app.open_notified_chat(&place(work, GROUP), window, cx);
            assert_eq!(app.account_selection.active, work);
            assert_eq!(app.selected_chat.as_deref(), Some(GROUP));
        });
    }
}
