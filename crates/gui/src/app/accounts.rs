//! Several accounts in one window: which there are, which one is shown, and
//! adding, naming and removing them.
//!
//! The daemon keeps every account connected whether or not a window is looking
//! at it, so switching is only this window letting go of one account's
//! connection and opening another's. Nothing reconnects to WhatsApp, and
//! nothing an account was receiving stops arriving.
//!
//! What the window does hold about an account goes with it, through the same
//! `clear_account_view` a re-pairing uses: the two accounts may know the same
//! people, and a conversation left behind from one would look exactly like the
//! other's. The one thing kept is what somebody was in the middle of writing,
//! which exists nowhere else.

use gpui_component::input::{InputContent, InputEvent, InputState};
use velo_core::AccountId;
use velo_ipc::{AccountOverview, AccountStatus, AccountsSnapshot};

use super::*;

#[cfg(windows)]
mod notified;

/// Show the account at this place in the list, counting from zero.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = velo, no_json)]
pub struct ShowAccountAt(pub usize);

/// How many accounts have a number key of their own.
pub(crate) const ACCOUNT_KEYS: usize = 9;

/// Something about an account waiting for a yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AccountConfirmation {
    /// Leaving ends the call in progress, or drops something half sent.
    Switch {
        to: AccountId,
        /// Show that account's chats alone once there.
        alone: bool,
    },
    /// Adding shows the new account, which ends the call the same way.
    Add,
    Remove(AccountId),
}

/// One account as a list draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: AccountId,
    pub name: String,
    pub phone: Option<String>,
    pub unread: u32,
    /// The account this window is showing.
    pub shown: bool,
    pub paired: bool,
    pub connected: bool,
    /// The shown account's own, or the one another showed when last open.
    pub avatar_key: Option<String>,
}

#[derive(Default)]
pub(super) struct Accounts {
    list: Vec<AccountOverview>,
    /// Unsent text of the accounts this window has left, by chat.
    pub(super) drafts: HashMap<AccountId, HashMap<String, InputContent>>,
    /// Files waiting to be sent from them, by chat as well.
    waiting_files: HashMap<AccountId, HashMap<String, crate::components::WaitingFiles>>,
    /// The supervisor accepted removal but may still be draining the session.
    removing: HashSet<AccountId>,
    pub(super) confirming: Option<AccountConfirmation>,
    pub(crate) renaming: Option<(AccountId, Entity<InputState>)>,
    adding: bool,
    /// The other accounts' chat lists, while the list shows all of them.
    others: HashMap<AccountId, OtherAccount>,
    /// The chat a switch is on its way to.
    opening: Option<(AccountId, String, ChatOpen)>,
    /// An account asked for before the list naming it arrived.
    wanted: Option<AccountId>,
    /// A switch whose chats are already on screen, so its moment of
    /// connecting is not drawn as an empty window.
    pub(super) arriving: bool,
    /// Pictures being read from the media cache, or found not to be in it.
    pictures_asked: std::cell::RefCell<HashSet<String>>,
    /// The other accounts' chats a notification was shown for.
    #[cfg(windows)]
    notified: HashMap<String, notified::Notified>,
    /// Who is calling the other accounts.
    #[cfg(windows)]
    ringing: HashMap<AccountId, notified::Ringing>,
    /// The call a switch is on its way to answer.
    #[cfg(windows)]
    answering: Option<(AccountId, String)>,
}

/// An account whose chats are listed beside the shown one's.
#[derive(Default)]
struct OtherAccount {
    chats: Vec<Arc<Chat>>,
    /// Before the session, for the reason `reconnect` gives.
    follow: Option<Task<()>>,
    session: Option<Session>,
    /// Chats whose picture has been asked for on that session.
    asked: std::cell::RefCell<HashSet<String>>,
}

/// How long a dropped list waits before it is followed again.
const FOLLOW_AGAIN: std::time::Duration = std::time::Duration::from_secs(3);

impl WhatsAppApp {
    /// Every account on this computer, in the order they were added.
    ///
    /// The order never follows what is unread or what is shown: a tile that
    /// moves is one somebody clicks by mistake. Empty where the daemon has not
    /// said, which is also what a browser tab sees.
    pub fn account_rows(&self) -> Vec<AccountRow> {
        let shown = self.account_selection.active;
        let picture = self.account_summary().and_then(|own| own.avatar_key);
        self.accounts
            .list
            .iter()
            .map(|account| AccountRow {
                id: account.id,
                name: account
                    .display_name()
                    .unwrap_or_else(|| crate::tr!(NewAccount).to_string()),
                phone: account.phone(),
                unread: account.unread,
                shown: account.id == shown,
                paired: account.identity.is_some(),
                connected: account.connected,
                avatar_key: picture
                    .clone()
                    .filter(|_| account.id == shown)
                    .or_else(|| self.kept_picture(account.id)),
            })
            .collect()
    }

    /// The accounts worth drawing a switcher for: none until there is a
    /// choice to make.
    pub fn switchable_accounts(&self) -> Vec<AccountRow> {
        if self.accounts.list.len() > 1 {
            self.account_rows()
        } else {
            Vec::new()
        }
    }

    /// The name being typed for an account, if one is.
    pub fn renaming_account(&self) -> Option<(AccountId, &Entity<InputState>)> {
        self.accounts
            .renaming
            .as_ref()
            .map(|(id, input)| (*id, input))
    }

    pub fn adding_account(&self) -> bool {
        self.accounts.adding
    }

    /// The shown account's name, for a notification that has to say whose it
    /// is. `None` while there is only one paired account.
    pub(super) fn notification_account(&self) -> Option<String> {
        let paired = self
            .accounts
            .list
            .iter()
            .filter(|account| account.identity.is_some());
        (paired.count() > 1)
            .then(|| self.overview(self.account_selection.active))
            .flatten()
            .and_then(AccountOverview::display_name)
    }

    /// The picture `id` showed when it was last open here.
    pub(super) fn kept_picture(&self, id: AccountId) -> Option<String> {
        self.account_selection.pictures.get(&id.get()).cloned()
    }

    /// Ask for the account's own picture. Its "You" chat asks for the same
    /// one, but plenty of accounts have never written to themselves.
    pub(super) fn demand_own_picture(&self) {
        let own = self
            .account_jid
            .as_deref()
            .and_then(|jid| jid.parse::<Jid>().ok());
        if let Some(own) = own
            && !self.chats.iter().any(|chat| self.is_own_number(&chat.jid))
        {
            self.avatar_manager
                .demand_chat(&crate::session::avatar::ChatDemand {
                    // Without the device: a picture is the person's.
                    jid: format!("{}@{}", own.user_base(), own.server),
                    picture_id: None,
                    cache_key: self.kept_picture(self.account_selection.active),
                });
        }
    }

    /// Remember which picture is the shown account's; an empty key is none.
    pub(super) fn keep_own_picture(&mut self, key: &str, cx: &mut Context<Self>) {
        let pictures = &mut self.account_selection.pictures;
        let account = self.account_selection.active.get();
        let changed = if key.is_empty() {
            pictures.remove(&account).is_some()
        } else {
            pictures.insert(account, key.into()).as_deref() != Some(key)
        };
        if changed {
            self.save_account_selection(cx);
            cx.notify();
        }
    }

    fn overview(&self, id: AccountId) -> Option<&AccountOverview> {
        self.accounts.list.iter().find(|account| account.id == id)
    }

    fn account_name_of(&self, id: AccountId) -> String {
        self.overview(id)
            .and_then(AccountOverview::display_name)
            .unwrap_or_else(|| crate::tr!(NewAccount).to_string())
    }

    /// The daemon's account list changed.
    pub(super) fn adopt_accounts(&mut self, snapshot: AccountsSnapshot, cx: &mut Context<Self>) {
        self.accounts.list = snapshot.accounts;
        self.reconcile_removals(cx);
        let list = &self.accounts.list;
        let here = |id: AccountId| list.iter().any(|account| account.id == id);
        // A list caught in the middle of a reset is briefly short of the
        // account being reset, so only what is about a *missing* row is
        // dropped here, never a draft.
        if self
            .accounts
            .renaming
            .as_ref()
            .is_some_and(|(id, _)| !here(*id))
        {
            self.accounts.renaming = None;
        }
        if let Some(AccountConfirmation::Switch { to: id, .. } | AccountConfirmation::Remove(id)) =
            self.accounts.confirming
            && !here(id)
        {
            self.accounts.confirming = None;
            self.accounts.opening = None;
        }
        if let Some(id) = self.accounts.wanted.take() {
            self.in_account_window(cx, move |app, window, cx| {
                app.request_account(id, window, cx);
            });
        }
        self.leave_missing_account(cx);
        self.follow_other_accounts(cx);
        self.warm_account_pictures(cx);
        self.invalidate_chat_cache();
        cx.notify();
    }

    /// Whether every account's chats can be listed together here at all.
    pub fn can_show_all_accounts(&self) -> bool {
        Session::SUMMARIES && self.accounts.list.len() > 1
    }

    /// Whether the chat list holds every account's chats.
    pub fn showing_all_accounts(&self) -> bool {
        self.account_selection.all && self.can_show_all_accounts()
    }

    /// Whether the window is between two accounts with the next one's chats
    /// already in place.
    pub fn arriving(&self) -> bool {
        self.accounts.arriving
            && matches!(
                self.app_state,
                AppState::Loading | AppState::Connecting | AppState::Syncing
            )
    }

    /// List every account's chats together. The account shown stays the one a
    /// conversation is open in, until a chat of another is chosen.
    pub fn show_all_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_side_screens(window, cx);
        self.set_all_accounts(true, cx);
    }

    /// Show one account's chats alone.
    pub fn show_account(&mut self, id: AccountId, window: &mut Window, cx: &mut Context<Self>) {
        if id == self.account_selection.active {
            self.leave_side_screens(window, cx);
            self.set_all_accounts(false, cx);
            return;
        }
        self.go_to_account(id, true, window, cx);
    }

    fn leave_side_screens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings(cx);
        self.calls_open = false;
        self.files_open = false;
        self.set_destination(Destination::Chats, window, cx);
    }

    fn set_all_accounts(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.account_selection.all == all {
            return;
        }
        self.account_selection.all = all;
        self.save_account_selection(cx);
        self.follow_other_accounts(cx);
        self.invalidate_chat_cache();
        cx.notify();
    }

    /// Whether the other accounts are followed: while all are shown or
    /// something is forwarded, which any of them can send, and on Windows
    /// always, because their notifications are answered from here.
    fn follows_other_accounts(&self) -> bool {
        self.showing_all_accounts()
            || (self.can_show_all_accounts()
                && (cfg!(all(windows, not(test))) || self.forwards_messages()))
    }

    /// Keep one list open per other account while they are followed, and none
    /// otherwise.
    pub(super) fn follow_other_accounts(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<AccountId> = if self.follows_other_accounts() {
            self.accounts
                .list
                .iter()
                .filter(|account| {
                    account.identity.is_some() && account.id != self.account_selection.active
                })
                .map(|account| account.id)
                .collect()
        } else {
            Vec::new()
        };
        self.accounts.others.retain(|id, _| wanted.contains(id));
        #[cfg(windows)]
        self.leave_calls_elsewhere(&wanted, cx);
        for id in wanted {
            let other = self.accounts.others.entry(id).or_default();
            if other.follow.is_none() {
                other.follow = Some(Self::follow_account(id, cx));
            }
        }
    }

    fn follow_account(id: AccountId, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            loop {
                if let Ok((session, mut events)) = Session::attach_summaries(id, cx).await {
                    let kept = app.update(cx, |app, _| {
                        if let Some(other) = app.accounts.others.get_mut(&id) {
                            other.session = Some(session);
                            other.asked.borrow_mut().clear();
                        }
                    });
                    if kept.is_err() {
                        return;
                    }
                    while let Some(event) = events.recv().await {
                        if app
                            .update(cx, |app, cx| app.follow_event(id, event, cx))
                            .is_err()
                        {
                            return;
                        }
                    }
                    // The rows stay, a little stale, rather than blinking out
                    // while the daemon restarts.
                    let _ = app.update(cx, |app, _cx| {
                        if let Some(other) = app.accounts.others.get_mut(&id) {
                            other.session = None;
                        }
                        #[cfg(windows)]
                        app.follow_calls_elsewhere(id, &velo_core::CallState::default(), _cx);
                    });
                }
                crate::platform::sleep(FOLLOW_AGAIN).await;
            }
        })
    }

    pub(super) fn follow_event(
        &mut self,
        id: AccountId,
        event: FromDaemon,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        if let FromDaemon::Session(event) = &event {
            if let UiEvent::SendFailed { chat_jid, .. } = event.as_ref() {
                self.reply_elsewhere_failed(id, chat_jid);
            }
            return;
        }
        let Some(other) = self.accounts.others.get_mut(&id) else {
            return;
        };
        match event {
            FromDaemon::Summaries(chats) => {
                let mut held: HashMap<String, Arc<Chat>> = std::mem::take(&mut other.chats)
                    .into_iter()
                    .map(|chat| (chat.jid.clone(), chat))
                    .collect();
                other.chats = chats
                    .into_iter()
                    .map(|chat| match held.remove(&chat.jid) {
                        Some(mut kept) => {
                            Arc::make_mut(&mut kept).follow_summary(chat);
                            kept
                        }
                        None => Arc::new(chat),
                    })
                    .collect();
            }
            FromDaemon::Summary(chat) => {
                match other.chats.iter_mut().find(|held| held.jid == chat.jid) {
                    Some(held) => Arc::make_mut(held).follow_summary(*chat),
                    None => other.chats.push(Arc::new(*chat)),
                }
            }
            FromDaemon::SummaryGone(jid) => other.chats.retain(|chat| chat.jid != jid),
            #[cfg(windows)]
            FromDaemon::Calls(calls) => {
                self.follow_calls_elsewhere(id, &calls, cx);
                return;
            }
            _ => return,
        }
        if self.showing_all_accounts() {
            self.invalidate_chat_cache();
            cx.notify();
        } else if self.forwards_messages() {
            cx.notify();
        }
    }

    /// Every followed account's chats beside the shown one's, those with
    /// whose they are.
    pub(super) fn chats_everywhere(&self) -> impl Iterator<Item = (Option<AccountId>, &Arc<Chat>)> {
        let others = self.accounts.others.iter();
        let elsewhere = others.flat_map(|(id, other)| {
            let chats = other.chats.iter();
            chats.map(|chat| (Some(*id), chat))
        });
        self.chats.iter().map(|chat| (None, chat)).chain(elsewhere)
    }

    /// Whether a chat can be another account's here.
    pub(super) fn has_other_chats(&self) -> bool {
        !self.accounts.others.is_empty()
    }

    /// Whether `jid` is the number of the account it is a chat of.
    pub(super) fn is_own_number_in(&self, account: Option<AccountId>, jid: &str) -> bool {
        let Some(id) = account else {
            return self.is_own_number(jid);
        };
        self.overview(id)
            .and_then(|account| account.identity.as_ref())
            .is_some_and(|identity| {
                [&identity.jid, &identity.lid]
                    .into_iter()
                    .flatten()
                    .any(|own| same_person(own, jid))
            })
    }

    /// What `account` sends with, if it can send now.
    pub(super) fn sending_session(
        &self,
        account: Option<AccountId>,
    ) -> Option<crate::session::SessionHandle> {
        let session = match account {
            None => self.client.as_ref().filter(|_| self.is_connected()),
            Some(id) => {
                self.overview(id).filter(|account| account.connected)?;
                self.accounts.others.get(&id)?.session.as_ref()
            }
        };
        session.map(Session::handle)
    }

    /// The other accounts' chats that belong in `destination`, while all are
    /// shown.
    fn chats_elsewhere(
        &self,
        destination: Destination,
    ) -> impl Iterator<Item = (AccountId, &Chat)> {
        let labs = crate::labs::current();
        let shown = self.showing_all_accounts();
        let others = self.accounts.others.iter().filter(move |_| shown);
        others.flat_map(move |(id, other)| {
            let labs = labs.clone();
            other
                .chats
                .iter()
                .map(Arc::as_ref)
                .filter(move |chat| {
                    !chat.is_status && destination.matches(chat) && !labs.is_hidden(&chat.jid)
                })
                .map(|chat| (*id, chat))
        })
    }

    pub(super) fn unread_elsewhere(&self, destination: Destination) -> usize {
        if destination != Destination::Chats {
            return 0;
        }
        self.chats_elsewhere(destination)
            .filter(|(_, chat)| ChatFilter::Unread.matches(chat))
            .count()
    }

    /// Put the other accounts' chats among `rows`, and say whose each one is.
    pub(super) fn add_other_accounts(&self, rows: &mut Vec<ChatRow>, query: &str) {
        if !self.showing_all_accounts() {
            return;
        }
        let accounts = self.account_rows();
        let whose = |id: AccountId| {
            accounts
                .iter()
                .find(|account| account.id == id)
                .cloned()
                .map(Box::new)
        };
        for row in rows.iter_mut() {
            row.account = whose(self.account_selection.active);
        }
        for (id, chat) in self.chats_elsewhere(Destination::Chats) {
            let own = self.is_own_number_in(Some(id), &chat.jid);
            if self.chat_filter.matches(chat)
                && (query.is_empty() || chat_row::matches_query(chat, own, query))
            {
                let mut row = ChatRow::new(chat, None, None, own);
                row.account = whose(id);
                rows.push(row);
            }
        }
        // Ties by account and address, so equal rows never trade places.
        rows.sort_by(|a, b| {
            let account = |row: &ChatRow| row.account.as_ref().map(|account| account.id.get());
            b.pinned_at
                .cmp(&a.pinned_at)
                .then_with(|| b.timestamp.cmp(&a.timestamp))
                .then_with(|| account(a).cmp(&account(b)))
                .then_with(|| b.jid.cmp(&a.jid))
        });
    }

    /// The chat a row stands for, as its own account has it.
    pub(super) fn chat_of_row(&self, row: &ChatRow) -> Option<&Arc<Chat>> {
        match row.account.as_ref().filter(|account| !account.shown) {
            Some(account) => self
                .accounts
                .others
                .get(&account.id)?
                .chats
                .iter()
                .find(|chat| chat.jid == row.jid),
            None => self.find_chat(&row.jid),
        }
    }

    /// The sample accounts listed together, the second with `chats`, and
    /// nothing asked of a daemon.
    #[cfg(test)]
    pub(super) fn list_sample_accounts(&mut self, chats: Vec<Chat>, cx: &mut Context<Self>) {
        let other = OtherAccount {
            chats: chats.into_iter().map(Arc::new).collect(),
            follow: Some(Task::ready(())),
            ..Default::default()
        };
        self.account_selection.all = true;
        self.accounts.list = sample_accounts().accounts;
        self.accounts.others = HashMap::from([(AccountId::new(2).unwrap(), other)]);
        self.invalidate_chat_cache();
        cx.notify();
    }

    /// Open the chat a row stands for, in the account it belongs to.
    pub fn open_row(
        &mut self,
        row: &ChatRow,
        open: ChatOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match row.account.as_ref().filter(|account| !account.shown) {
            Some(account) => {
                self.accounts.opening = Some((account.id, row.jid.clone(), open));
                self.request_account(account.id, window, cx);
            }
            None => self.select_chat(row.jid.clone(), open, window, cx),
        }
    }

    /// Fetch the pictures of the other accounts' rows in view: from the media
    /// cache, or through their own account when it holds none.
    pub(super) fn demand_other_pictures(&self, rows: &[ChatRow], cx: &mut Context<Self>) {
        for row in rows.iter().filter(|row| row.is_elsewhere()) {
            let Some(account) = &row.account else {
                continue;
            };
            match &row.avatar_key {
                Some(key) => self.warm_picture(key, Some((account.id, row.jid.clone())), cx),
                None => self.ask_for_picture(account.id, &row.jid),
            }
        }
    }

    /// Have another account fetch one of its pictures, once per connection.
    fn ask_for_picture(&self, id: AccountId, jid: &str) {
        if let Some(other) = self.accounts.others.get(&id)
            && let Some(session) = &other.session
            && other.asked.borrow_mut().insert(jid.into())
        {
            session.ensure_avatars(vec![velo_core::AvatarDemand {
                jid: jid.into(),
                known_picture_id: None,
                cache_key: None,
                need_bytes: true,
                cache_miss: true,
            }]);
        }
    }

    /// The pictures at the foot of the rail, which no chat list asks for.
    fn warm_account_pictures(&self, cx: &mut Context<Self>) {
        for account in self.account_rows() {
            if let Some(key) = &account.avatar_key {
                self.warm_picture(key, None, cx);
            }
        }
    }

    /// Bring a cached picture into memory. One that has left the cache is
    /// fetched again by `owner`, where there is one to ask.
    fn warm_picture(&self, key: &str, owner: Option<(AccountId, String)>, cx: &mut Context<Self>) {
        const A_FETCH_IS_OVER_BY: std::time::Duration = std::time::Duration::from_secs(5);
        if crate::session::get_avatar_image(key).is_some()
            || !self.accounts.pictures_asked.borrow_mut().insert(key.into())
        {
            return;
        }
        let key = key.to_string();
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let mut held = crate::session::avatar::load_cached(key.clone()).await;
            if !held && let Some((id, jid)) = owner {
                let _ = app.update(cx, |app, _| app.ask_for_picture(id, &jid));
                crate::platform::sleep(A_FETCH_IS_OVER_BY).await;
                held = crate::session::avatar::load_cached(key.clone()).await;
            }
            if held {
                let _ = app.update(cx, |app, cx| {
                    // Asked again if memory lets go of it.
                    app.accounts.pictures_asked.borrow_mut().remove(&key);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Show another account when the one this window resumed no longer exists.
    ///
    /// Another window or the command line can remove it, and a file restored
    /// from a backup can name one that never was here. Retrying it would fail
    /// the same way forever. Waited on, because a reset takes the account out
    /// of the list for a moment on its way back in.
    pub(super) fn leave_missing_account(&mut self, cx: &mut Context<Self>) {
        const A_RESET_IS_OVER_BY: std::time::Duration = std::time::Duration::from_secs(3);
        if self.missing_account_successor().is_none() {
            return;
        }
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            crate::platform::sleep(A_RESET_IS_OVER_BY).await;
            let _ = app.update(cx, |app, cx| {
                if let Some(next) = app.missing_account_successor() {
                    app.in_account_window(cx, move |app, window, cx| {
                        if app.missing_account_successor() == Some(next) {
                            app.switch_account(next, window, cx);
                        }
                    });
                }
            });
        })
        .detach();
    }

    fn missing_account_successor(&self) -> Option<AccountId> {
        (matches!(self.app_state, AppState::Error(_))
            && self.overview(self.account_selection.active).is_none())
        .then(|| self.next_account(self.account_selection.active))
        .flatten()
    }

    /// Where to go when `leaving` is no longer an option: a paired account
    /// before an empty one.
    fn next_account(&self, leaving: AccountId) -> Option<AccountId> {
        let mut others = self
            .accounts
            .list
            .iter()
            .filter(|account| account.id != leaving);
        others
            .clone()
            .find(|account| account.identity.is_some())
            .or_else(|| others.next())
            .map(|account| account.id)
    }

    /// Run `act` with the window, from an event that only holds the app.
    pub(super) fn in_account_window(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(window) = self.account_window else {
            return;
        };
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = app.update(cx, |app, cx| act(app, window, cx));
            });
        })
        .detach();
    }

    /// Whether leaving this account would cut somebody off. A call still
    /// ringing is not one: it goes on ringing for the account it is to.
    fn leaving_ends_a_call(&self, cx: &App) -> bool {
        let calls = self.call_state(cx);
        calls.stage().is_some() && calls.incoming().is_none()
    }

    /// Whether something here would never arrive: files not handed over yet,
    /// messages still being forwarded, or a voice note still being spoken.
    fn leaving_drops_a_send(&self, cx: &App) -> bool {
        self.uploads.unfinished()
            || Arc::strong_count(&self.forwarding) > 1
            || self.recorder.read(cx).state() != RecordingState::Idle
    }

    fn leaving_costs_something(&self, cx: &App) -> bool {
        self.leaving_ends_a_call(cx) || self.leaving_drops_a_send(cx)
    }

    /// Show another account, asking first if that would end a call or drop
    /// something being sent.
    pub fn request_account(&mut self, id: AccountId, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to_account(id, false, window, cx);
    }

    /// The same for an account the daemon names, which a window that has only
    /// just opened may not have been told about yet.
    pub(super) fn focus_account(
        &mut self,
        id: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.accounts.list.is_empty() {
            self.accounts.wanted = Some(id);
        } else {
            self.request_account(id, window, cx);
        }
    }

    fn go_to_account(
        &mut self,
        to: AccountId,
        alone: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if to == self.account_selection.active || self.overview(to).is_none() {
            self.accounts.opening = None;
            return;
        }
        if self.leaving_costs_something(cx) {
            // The list stays as it is until there is a yes.
            self.confirm_about_account(AccountConfirmation::Switch { to, alone }, window, cx);
            return;
        }
        self.switch_account(to, window, cx);
        if alone {
            self.set_all_accounts(false, cx);
        }
    }

    fn confirm_about_account(
        &mut self,
        what: AccountConfirmation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_transient_surfaces(window, cx);
        self.accounts.confirming = Some(what);
        cx.notify();
    }

    pub(super) fn cancel_account_confirmation(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.accounts.confirming.take().is_some();
        if open {
            self.accounts.opening = None;
            #[cfg(windows)]
            {
                self.accounts.answering = None;
            }
            cx.notify();
        }
        open
    }

    pub(super) fn render_account_confirmation(
        &self,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (title, body, confirm) = confirmation_text(self, self.accounts.confirming?, cx);
        Some(chat_actions::render_confirmation(
            title,
            body,
            confirm,
            &self.message_delete_focus,
            cx.listener(|app, _, _, cx| {
                app.cancel_account_confirmation(cx);
            }),
            cx.listener(|app, _, window, cx| app.accept_account_confirmation(window, cx)),
            cx,
        ))
    }

    fn accept_account_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.accounts.confirming.take() {
            Some(AccountConfirmation::Switch { to, alone }) => {
                self.switch_account(to, window, cx);
                if alone {
                    self.set_all_accounts(false, cx);
                }
            }
            Some(AccountConfirmation::Add) => self.create_account(cx),
            Some(AccountConfirmation::Remove(id)) => self.remove_account(id, window, cx),
            None => {}
        }
        cx.notify();
    }

    /// Everything open over a conversation that names one of its chats.
    fn close_transient_surfaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_message_menu(window, cx);
        self.close_reaction_picker(window, cx);
        self.cancel_message_delete(cx);
        self.cancel_selection(cx);
        self.close_message_info(cx);
        self.close_command_palette(cx);
        self.close_poll_composer(cx);
        self.close_camera_capture(cx);
        self.close_sticker_maker(cx);
        self.close_sticker_hub(cx);
        self.forget_transcripts();
        self.close_schedule_picker(cx);
        self.close_scheduled_list(cx);
        self.cancel_chat_confirmation(cx);
        self.cancel_invite_prompt(cx);
        self.cancel_forward_picker(cx);
    }

    /// Let go of the shown account, keeping what was being written in it.
    fn leave_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let leaving = self.account_selection.active;
        if let Some(picture) = self.account_summary().and_then(|own| own.avatar_key) {
            self.account_selection
                .pictures
                .insert(leaving.get(), picture);
        }
        if self.leaving_ends_a_call(cx) {
            self.hang_up(cx);
        }
        self.close_transient_surfaces(window, cx);
        self.close_settings(cx);
        // Restores the text the edit replaced, which is this chat's draft.
        self.leave_message_edit(window, cx);
        if let Some(jid) = self.selected_chat.clone()
            && let Some(input) = self.input_area.clone()
        {
            let text = input.update(cx, |view, cx| view.swap_content("".into(), window, cx));
            if text.text().trim().is_empty() {
                self.drafts.remove(&jid);
            } else {
                self.drafts.insert(jid, text);
            }
            input.update(cx, |view, _| view.reset_typing());
        }
        // Said while the connection can still carry it: the other side would
        // otherwise read "typing…" until it timed out.
        if let Some(jid) = self.composing_chat.take()
            && let Some(client) = &self.client
        {
            client.send_paused(&jid);
        }
        let drafts = std::mem::take(&mut self.drafts);
        if !drafts.is_empty() {
            self.accounts.drafts.insert(leaving, drafts);
        }
        self.stash_waiting_reply();
        let waiting = std::mem::take(&mut self.waiting_files);
        if !waiting.is_empty() {
            self.accounts.waiting_files.insert(leaving, waiting);
        }
        // The task before the connection, for the reason `reconnect` gives.
        self.event_task.take();
        self.client.take();
        self.clear_account_view(window, cx);
        self.account_name = None;
        self.account_jid = None;
        self.account_lid = None;
    }

    /// Show `id` now. Asks nothing: see [`Self::request_account`].
    pub(super) fn switch_account(
        &mut self,
        id: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_account_inner(id, true, window, cx);
    }

    fn switch_account_inner(
        &mut self,
        id: AccountId,
        discard_unpaired: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let leaving = self.account_selection.active;
        if id == leaving {
            return;
        }
        // Somebody who opened "Add account" and thought better of it leaves
        // an empty slot behind, which would sit in the switcher for good.
        let abandoned = discard_unpaired
            && matches!(self.app_state, AppState::WaitingForPairing { .. })
            && self
                .overview(leaving)
                .is_some_and(|account| account.identity.is_none());
        // Rows for the account being left, until its own list arrives.
        let left = self.showing_all_accounts().then(|| {
            let mut chats = std::mem::take(&mut self.chats);
            chats.iter_mut().for_each(set_aside);
            chats
        });
        self.leave_account(window, cx);
        self.account_selection.active = id;
        self.account_selection.retained = None;
        self.save_account_selection(cx);
        self.drafts = self.accounts.drafts.remove(&id).unwrap_or_default();
        let waiting = self.accounts.waiting_files.remove(&id);
        self.return_waiting_files(waiting.unwrap_or_default(), cx);
        if abandoned && let Some(control) = self.control() {
            // Nobody is waiting on the answer: a slot that could not be
            // cleared is still there to be used by the next "Add account".
            drop(control.remove_account(leaving));
        }
        self.reconnect(true, cx);
        let arriving = self.accounts.others.remove(&id);
        if let Some(chats) = left {
            self.accounts.others.insert(
                leaving,
                OtherAccount {
                    chats,
                    ..Default::default()
                },
            );
        }
        self.follow_other_accounts(cx);
        self.warm_account_pictures(cx);
        // What the list already showed of this account is what it shows while
        // connecting; the account's own rows merge into these.
        if let Some(other) = arriving.filter(|other| !other.chats.is_empty()) {
            self.chats = other.chats;
            self.chats.sort_by(|a, b| chats::chat_list_order(a, b));
            self.accounts.arriving = true;
        }
        self.invalidate_chat_cache();
        if let Some((account, jid, open)) = self.accounts.opening.take()
            && account == id
        {
            if self.find_chat(&jid).is_some() {
                self.select_chat(jid, open, window, cx);
            } else {
                // Not in the list yet: it opens as soon as it is.
                self.open_system_notification(&notification_tag(&jid), window, cx);
            }
        }
    }

    /// Whether to offer one more account. A page's own daemon keeps the one it
    /// started with.
    pub fn may_add_account(&self) -> bool {
        !cfg!(target_family = "wasm")
            && !self.accounts.list.is_empty()
            && crate::labs::tries(crate::labs::Trial::Accounts)
    }

    /// Make room for one more account and show its pairing code.
    pub fn request_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.accounts.adding {
            return;
        }
        if self.leaving_costs_something(cx) {
            self.confirm_about_account(AccountConfirmation::Add, window, cx);
        } else {
            self.create_account(cx);
        }
    }

    fn create_account(&mut self, cx: &mut Context<Self>) {
        let shown = self.account_selection.active;
        // One that is already waiting to be paired is the new account.
        let waiting = self.accounts.list.iter().find(|account| {
            account.id != shown
                && account.identity.is_none()
                && account.status == AccountStatus::Running
        });
        if let Some(id) = waiting.map(|account| account.id) {
            self.in_account_window(cx, move |app, window, cx| {
                app.switch_account(id, window, cx)
            });
            return;
        }
        let Some(control) = self.control() else {
            self.notify_user(crate::tr!(AccountsUnavailable), notices::Tone::Problem, cx);
            return;
        };
        let answer = control.create_account();
        self.accounts.adding = true;
        cx.notify();
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let answer = answer.await;
            let _ = app.update(cx, |app, cx| {
                app.accounts.adding = false;
                match answer {
                    // Somebody who went elsewhere while this was on its way
                    // is not dragged back to it; it is in the list.
                    Ok(Ok(id)) if app.account_selection.active == shown => {
                        app.in_account_window(cx, move |app, window, cx| {
                            app.switch_account(id, window, cx);
                        });
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => app.notify_user(
                        crate::tr!(account_not_added, error),
                        notices::Tone::Problem,
                        cx,
                    ),
                    Err(_) => {
                        app.notify_user(crate::tr!(AccountsUnavailable), notices::Tone::Problem, cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Ask before taking an account off this computer.
    pub fn request_account_removal(
        &mut self,
        id: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The last one is started over instead, from Settings → Privacy: a
        // window with no account at all has nothing to show.
        if self.accounts.list.len() > 1 && self.overview(id).is_some() {
            self.confirm_about_account(AccountConfirmation::Remove(id), window, cx);
        }
    }

    fn remove_account(&mut self, id: AccountId, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.account_name_of(id);
        let Some(control) = self.control() else {
            self.notify_user(crate::tr!(AccountsUnavailable), notices::Tone::Problem, cx);
            return;
        };
        let answer = control.remove_account(id);
        // Detach immediately, keeping the draft in the per-account map.
        // Switching away from a pairing screen must not request removal twice.
        if id == self.account_selection.active
            && let Some(next) = self.next_account(id)
        {
            self.switch_account_inner(next, false, window, cx);
        }
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let answer = answer.await.ok();
            let _ = app.update(cx, |app, cx| app.removal_answer(id, name, answer, cx));
        })
        .detach();
    }

    fn removal_answer(
        &mut self,
        id: AccountId,
        name: String,
        answer: Option<Result<(), crate::session::Failure>>,
        cx: &mut Context<Self>,
    ) {
        match answer {
            Some(Ok(())) => {
                self.accounts.removing.insert(id);
                // The list can arrive before the reply on the control connection.
                self.reconcile_removals(cx);
                self.notify_user(crate::tr!(removing_account, name), notices::Tone::Info, cx);
            }
            Some(Err(failure)) => self.notify_user(
                crate::tr!(account_not_removed, name, failure.detail),
                notices::Tone::Problem,
                cx,
            ),
            None => self.notify_user(crate::tr!(AccountsUnavailable), notices::Tone::Problem, cx),
        }
    }

    /// Accepted means teardown started, not that it completed. A reset may
    /// also omit a row briefly, so only discard an acknowledged removal.
    fn reconcile_removals(&mut self, cx: &mut Context<Self>) {
        let accounts = &mut self.accounts;
        let mut save = false;
        accounts.removing.retain(|id| {
            if let Some(row) = accounts.list.iter().find(|row| row.id == *id) {
                // A failed teardown keeps its local state for a retry.
                return row.status != AccountStatus::Error;
            }
            accounts.drafts.remove(id);
            accounts.waiting_files.remove(id);
            save |= self.account_selection.pictures.remove(&id.get()).is_some();
            false
        });
        self.drafts_changed(cx);
        if save {
            self.save_account_selection(cx);
        }
    }

    /// Put a text field where an account's name is.
    pub fn begin_account_rename(
        &mut self,
        id: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overview(id).is_none() {
            return;
        }
        let name = self.account_name_of(id);
        let input = cx.new(|cx| {
            let mut input =
                InputState::new(window, cx).placeholder(crate::tr!(AccountNamePlaceholder));
            input.set_value(name, window, cx);
            input
        });
        cx.subscribe_in(&input, window, |app, _, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                app.finish_account_rename(cx);
            }
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.accounts.renaming = Some((id, input));
        cx.notify();
    }

    pub fn cancel_account_rename(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.accounts.renaming.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// Save the typed name. An empty one goes back to the WhatsApp name.
    pub fn finish_account_rename(&mut self, cx: &mut Context<Self>) {
        let Some((id, input)) = self.accounts.renaming.take() else {
            return;
        };
        cx.notify();
        let typed = input.read(cx).value().trim().to_string();
        // Unchanged, so there is nothing to record: saving the WhatsApp name
        // as a chosen one would stop it following a change on the phone.
        if typed == self.account_name_of(id) {
            return;
        }
        let Some(control) = self.control() else {
            self.notify_user(crate::tr!(AccountsUnavailable), notices::Tone::Problem, cx);
            return;
        };
        let answer = control.rename_account(id, (!typed.is_empty()).then_some(typed));
        cx.spawn(async move |app: WeakEntity<Self>, cx| {
            if let Ok(Err(failure)) = answer.await {
                let _ = app.update(cx, |app, cx| {
                    app.notify_user(
                        crate::tr!(account_not_renamed, failure.detail),
                        notices::Tone::Problem,
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    pub(super) fn register_account_handlers(root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        root.on_action(cx.listener(|app, action: &ShowAccountAt, window, cx| {
            if let Some(id) = app.accounts.list.get(action.0).map(|account| account.id) {
                app.show_account(id, window, cx);
            }
        }))
    }
}

/// Whether two addresses are one person's, whichever device they name.
fn same_person(a: &str, b: &str) -> bool {
    match (a.parse::<Jid>(), b.parse::<Jid>()) {
        (Ok(a), Ok(b)) => a.user_base() == b.user_base() && a.server == b.server,
        _ => false,
    }
}

/// Keep a chat of an account being left as something to list, not to hold:
/// its media goes, as it does from any conversation nobody is reading, and so
/// does a bubble whose real id will only ever be told to the connection that
/// is closing.
fn set_aside(chat: &mut Arc<Chat>) {
    let unnamed = |message: &velo_core::ChatMessage| is_local_id(&message.id);
    let holds = |message: &velo_core::ChatMessage| {
        message
            .media
            .as_ref()
            .is_some_and(|media| media.is_releasable() && !media.data.is_empty())
    };
    if chat.messages.iter().any(|m| unnamed(m) || holds(m)) {
        let chat = Arc::make_mut(chat);
        chat.messages.retain(|message| !unnamed(message));
        chat.release_media(0, |_| false);
    }
}

/// Title, body and button.
fn confirmation_text(
    app: &WhatsAppApp,
    what: AccountConfirmation,
    cx: &App,
) -> (String, &'static str, &'static str) {
    let (cost, go) = if app.leaving_ends_a_call(cx) {
        (
            crate::tr!(SwitchingEndsTheCall),
            crate::tr!(EndCallAndSwitch),
        )
    } else {
        (
            crate::tr!(SwitchingStopsSending),
            crate::tr!(SwitchAccountAnyway),
        )
    };
    match what {
        AccountConfirmation::Switch { to, .. } => (
            crate::tr!(switch_account_title, app.account_name_of(to)),
            cost,
            go,
        ),
        AccountConfirmation::Add => (crate::tr!(AddAccount).into(), cost, go),
        AccountConfirmation::Remove(id) => (
            crate::tr!(remove_account_title, app.account_name_of(id)),
            crate::tr!(RemovingAnAccount),
            crate::tr!(RemoveAccount),
        ),
    }
}

/// Stand-in accounts, for the review fixture and the tests.
#[cfg(test)]
pub(super) fn sample_accounts() -> AccountsSnapshot {
    let account = |id, label: Option<&str>, who: Option<(&str, &str)>, unread| AccountOverview {
        id: AccountId::new(id).unwrap(),
        status: AccountStatus::Running,
        label: label.map(Into::into),
        identity: who.map(|(name, number)| velo_ipc::AccountIdentity {
            name: Some(name.into()),
            jid: Some(format!("{number}@s.whatsapp.net")),
            lid: None,
        }),
        connected: who.is_some(),
        unread,
    };
    AccountsSnapshot {
        accounts: vec![
            account(1, None, Some(("Noor", "999000111")), 0),
            account(2, Some("Work"), Some(("Noor Studio", "999000222")), 12),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(raw: i32) -> AccountId {
        AccountId::new(raw).unwrap()
    }

    fn with_window(
        test: impl FnOnce(
            &mut gpui::HeadlessAppContext,
            gpui::WindowHandle<gpui_component::Root>,
            Entity<WhatsAppApp>,
        ),
    ) {
        let (mut cx, window, app) = super::super::body::tests::setup();
        app.update(&mut cx, |app, cx| {
            app.account_window = Some(window.into());
            app.adopt_accounts(sample_accounts(), cx);
        });
        test(&mut cx, window, app);
    }

    #[test]
    fn switching_shows_none_of_the_other_accounts_chats_and_keeps_its_drafts() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let jid = "999000@s.whatsapp.net";
                        app.chats.push(Arc::new(Chat::new(jid.into())));
                        app.drafts.insert(jid.into(), "half a thought".into());
                        app.account_jid = Some("999000111@s.whatsapp.net".into());

                        app.request_account(id(2), window, cx);
                        assert_eq!(app.account_selection.active, id(2));
                        assert!(app.chats.is_empty());
                        assert!(app.drafts.is_empty());
                        assert_eq!(app.account_jid, None);

                        // The same person in the other account has their own.
                        app.drafts.insert(jid.into(), "something else".into());
                        app.request_account(id(1), window, cx);
                        assert_eq!(app.drafts[jid].text(), "half a thought");
                        app.request_account(id(2), window, cx);
                        assert_eq!(app.drafts[jid].text(), "something else");
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn files_wait_in_the_account_they_were_added_in() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let jid = "999000@s.whatsapp.net";
                        app.chats.push(Arc::new(Chat::new(jid.into())));
                        let file = crate::platform::picker::Picked::automatic(
                            "notes.txt".into(),
                            "text/plain".into(),
                            b"notes".to_vec(),
                        );
                        let chosen = crate::platform::picker::Chosen {
                            files: vec![file],
                            refused: Vec::new(),
                        };
                        assert!(app.add_waiting_files(jid.into(), None, chosen, cx));

                        // The same person in the other account is offered nothing.
                        app.request_account(id(2), window, cx);
                        assert_eq!(app.account_selection.active, id(2));
                        assert!(app.waiting_files.is_empty());
                        app.request_account(id(1), window, cx);
                        assert_eq!(app.waiting_files[jid].files.len(), 1);
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn a_live_call_is_never_ended_without_asking() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        app.app_state = AppState::Connected;
                        let mut calls = CallState::default();
                        calls.set_incoming(velo_core::IncomingCall {
                            call_id: "CALL".into(),
                            caller_name: "Example".into(),
                            caller_jid: "999000@s.whatsapp.net".into(),
                            is_video: false,
                            is_offline: false,
                            received_at: velo_core::clock::now_utc(),
                        });
                        assert!(calls.connect(&"CALL".into()));
                        app.adopt_calls(calls, cx);

                        app.request_account(id(2), window, cx);
                        assert_eq!(app.account_selection.active, id(1));
                        assert_eq!(
                            app.accounts.confirming,
                            Some(AccountConfirmation::Switch {
                                to: id(2),
                                alone: false
                            })
                        );
                        assert!(app.cancel_account_confirmation(cx));
                        assert!(app.call_state(cx).stage().is_some(), "still talking");

                        app.request_account(id(2), window, cx);
                        app.accept_account_confirmation(window, cx);
                        assert_eq!(app.account_selection.active, id(2));
                        assert!(app.call_state(cx).stage().is_none());
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn a_forward_still_going_out_is_not_dropped_without_asking() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let going_out = app.forwarding.clone();
                        app.request_account(id(2), window, cx);
                        assert_eq!(app.account_selection.active, id(1));
                        assert!(app.accounts.confirming.is_some());

                        app.accept_account_confirmation(window, cx);
                        assert_eq!(app.account_selection.active, id(2));
                        assert!(!Arc::ptr_eq(&going_out, &app.forwarding));
                        // What is left of it is no reason to stay here.
                        app.request_account(id(1), window, cx);
                        assert_eq!(app.account_selection.active, id(1));
                    });
                })
                .unwrap();
        });
    }

    /// The same person can be chosen once for each account, and nothing is
    /// sent, nor the window closed, while one of the two cannot send.
    #[test]
    fn a_forward_goes_out_from_the_account_it_was_chosen_in() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let jid = "999000@s.whatsapp.net";
                        let mira = || Chat::with_name(jid.into(), "Mira".into());
                        app.show_all_accounts(window, cx);
                        app.chats = vec![Arc::new(mira())];
                        app.follow_event(id(2), FromDaemon::Summaries(vec![mira()]), cx);
                        let note = cx.new(|cx| InputState::new(window, cx));
                        let purpose = forward::Purpose::Forward {
                            source_jid: jid.into(),
                            message_ids: vec!["ONE".into()],
                            recipients: Vec::new(),
                            note,
                        };
                        app.open_picker(purpose, "", window, cx);
                        let to = |account| forward::Recipient {
                            account,
                            jid: jid.into(),
                        };
                        app.toggle_recipient(to(None), cx);
                        app.toggle_recipient(to(Some(id(2))), cx);
                        app.send_forwards(cx);

                        let picker = app.forward_picker.as_ref().expect("still open");
                        let forward::Purpose::Forward { recipients, .. } = &picker.purpose else {
                            panic!("expected forwarding");
                        };
                        assert_eq!(recipients, &[to(None), to(Some(id(2)))]);
                        assert_eq!(app.accounts.others.len(), 1);
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn messages_for_one_account_are_not_waiting_in_the_next() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let jid = "999000@g.us";
                        let mut chat = Chat::new(jid.into());
                        chat.is_group = true;
                        chat.unread_count = 1;
                        chat.unread_for_me = true;
                        let marked = |app: &WhatsAppApp, cx: &App| {
                            let list = app.get_chat_list_cache(cx);
                            list.rows.iter().any(|row| row.jid == jid && row.for_me)
                        };
                        app.set_destination(Destination::Chats, window, cx);
                        app.show_all_accounts(window, cx);
                        app.follow_event(id(2), FromDaemon::Summaries(vec![chat]), cx);
                        assert!(marked(app, cx));

                        app.for_me_waiting.insert("TAG".into());
                        app.pointed_out =
                            Some((jid.into(), "TAG".into(), wacore::time::Instant::now()));
                        app.switch_account(id(2), window, cx);
                        assert!(app.for_me_waiting.is_empty());
                        assert!(app.pointed_out.is_none());
                        assert!(marked(app, cx));
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn refused_or_interrupted_removal_keeps_drafts_and_pictures() {
        with_window(|cx, _, app| {
            app.update(cx, |app, cx| {
                let target = id(2);
                app.accounts
                    .drafts
                    .entry(target)
                    .or_default()
                    .insert("chat".into(), "draft".into());
                app.account_selection
                    .pictures
                    .insert(2, "remembered".into());
                for answer in [
                    None,
                    Some(Err(crate::session::Failure::permanent("refused"))),
                ] {
                    app.removal_answer(target, "Work".into(), answer, cx);
                    let mut snapshot = sample_accounts();
                    snapshot.accounts.pop();
                    app.adopt_accounts(snapshot, cx);
                    assert_eq!(app.accounts.drafts[&target]["chat"].text(), "draft");
                    assert_eq!(app.kept_picture(target).as_deref(), Some("remembered"));
                    app.adopt_accounts(sample_accounts(), cx);
                }
            });
        });
    }

    #[test]
    fn accepted_removal_waits_for_the_list_and_cleans_only_the_removed_account() {
        for list_first in [false, true] {
            with_window(|cx, _, app| {
                app.update(cx, |app, cx| {
                    let target = id(2);
                    app.accounts
                        .drafts
                        .entry(target)
                        .or_default()
                        .insert("chat".into(), "draft".into());
                    app.account_selection.pictures.insert(2, "work".into());
                    app.account_selection.pictures.insert(1, "home".into());
                    let mut snapshot = sample_accounts();
                    snapshot.accounts.pop();
                    if list_first {
                        app.adopt_accounts(snapshot.clone(), cx);
                        assert!(app.accounts.drafts.contains_key(&target));
                    }
                    app.removal_answer(target, "Work".into(), Some(Ok(())), cx);
                    if !list_first {
                        assert!(app.accounts.drafts.contains_key(&target));
                        assert!(app.kept_picture(target).is_some());
                        app.adopt_accounts(snapshot, cx);
                    }
                    assert!(!app.accounts.drafts.contains_key(&target));
                    assert!(app.kept_picture(target).is_none());
                    assert_eq!(app.kept_picture(id(1)).as_deref(), Some("home"));
                });
            });
        }
    }

    #[test]
    fn each_account_keeps_its_own_picture() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        app.account_jid = Some("999000111:7@s.whatsapp.net".into());
                        app.handle_event(
                            UiEvent::AvatarReady {
                                jid: "999000111@s.whatsapp.net".into(),
                                key: "a1-own".into(),
                            },
                            cx,
                        );
                        app.request_account(id(2), window, cx);
                        let pictures: Vec<_> = app
                            .account_rows()
                            .into_iter()
                            .map(|row| row.avatar_key)
                            .collect();
                        assert_eq!(pictures, [Some("a1-own".into()), None]);
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn all_accounts_share_one_list_and_a_chat_opens_in_its_own() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let jid = "999000@s.whatsapp.net";
                        let chat = |unread, secs| {
                            let mut chat = Chat::new(jid.into());
                            chat.name = "Mira".into();
                            chat.unread_count = unread;
                            chat.last_message_time = chrono::DateTime::from_timestamp(secs, 0);
                            chat
                        };
                        app.chats = vec![Arc::new(chat(0, 10))];
                        app.set_destination(Destination::Chats, window, cx);
                        app.invalidate_chat_cache();
                        let list = |app: &WhatsAppApp, cx: &App| {
                            app.get_chat_list_cache(cx)
                                .rows
                                .iter()
                                .map(|row| (row.is_elsewhere(), row.unread.clone()))
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(list(app, cx), [(false, Unread::None)]);

                        app.show_all_accounts(window, cx);
                        app.follow_event(id(2), FromDaemon::Summaries(vec![chat(3, 20)]), cx);
                        // The same person, once per account, newest first.
                        assert_eq!(
                            list(app, cx),
                            [(true, Unread::Count(3)), (false, Unread::None)]
                        );
                        assert_eq!(app.unread_chat_count(), 1);

                        let row = app.get_chat_list_cache(cx).rows[0].clone();
                        app.open_row(&row, ChatOpen::ToCompose, window, cx);
                        assert_eq!(app.account_selection.active, id(2));
                        assert_eq!(app.selected_chat.as_deref(), Some(jid));
                        // Neither list blinks out on the way across.
                        assert_eq!(app.chats.len(), 1);
                        assert_eq!(
                            list(app, cx),
                            [(false, Unread::Count(3)), (true, Unread::None)]
                        );

                        app.show_account(id(2), window, cx);
                        assert_eq!(list(app, cx).len(), 1);
                        assert!(app.accounts.others.is_empty());
                    });
                })
                .unwrap();
        });
    }

    /// Going to another account and back redraws nothing: not the ticks, not
    /// what kind of message a row ends in, not the conversation, not a face.
    #[test]
    fn a_switch_leaves_every_row_as_it_was() {
        use velo_core::{ChatMessage, MediaType, MessageStatus};
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let full = |n: i64, kind: MediaType| {
                            let mut chat = Chat::new(format!("99900{n}@s.whatsapp.net"));
                            for step in 0..3 {
                                let mut message = ChatMessage::new_outgoing(
                                    format!("m{n}-{step}"),
                                    String::new(),
                                );
                                message.timestamp =
                                    chrono::DateTime::from_timestamp(n * 100 + step, 0).unwrap();
                                message.status = MessageStatus::Read;
                                message.media = Some(velo_core::fixtures::media(kind.clone()));
                                chat.messages.push(message);
                            }
                            chat.last_message_time = chat.messages.last().map(|m| m.timestamp);
                            chat
                        };
                        // What the daemon's summary makes of a chat.
                        let summary = |chat: &Chat| {
                            let mut thin = Chat::new(chat.jid.clone());
                            thin.newest = chat.preview_message();
                            thin.last_message = Some("Document".into());
                            thin.last_message_time = chat.last_message_time;
                            thin
                        };
                        let (one, two) = (full(1, MediaType::Document), full(2, MediaType::Audio));
                        app.chats = vec![Arc::new(one.clone())];
                        app.set_destination(Destination::Chats, window, cx);
                        app.show_all_accounts(window, cx);
                        app.follow_event(id(2), FromDaemon::Summaries(vec![summary(&two)]), cx);
                        let rows = |app: &WhatsAppApp, cx: &App| {
                            app.get_chat_list_cache(cx)
                                .rows
                                .iter()
                                .map(|row| (row.jid.clone(), row.preview.clone()))
                                .collect::<Vec<_>>()
                        };
                        let before = rows(app, cx);
                        assert_eq!(
                            before[0].1,
                            ChatRow::new(&two, None, None, false).preview,
                            "a summary draws the row its messages would"
                        );

                        app.switch_account(id(2), window, cx);
                        assert!(app.arriving());
                        assert_eq!(rows(app, cx), before);
                        app.follow_event(id(1), FromDaemon::Summaries(vec![summary(&one)]), cx);
                        assert_eq!(rows(app, cx), before);

                        app.switch_account(id(1), window, cx);
                        assert_eq!(rows(app, cx), before);
                        assert_eq!(app.chats[0].messages.len(), 3, "kept, not fetched again");
                    });
                })
                .unwrap();
        });
    }

    /// The same address in two accounts: every way of stepping to a row has
    /// to open it in the account whose row it is.
    #[test]
    fn the_next_unread_chat_opens_in_its_own_account() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let jid = "999000@s.whatsapp.net";
                        app.chats = vec![Arc::new(Chat::new(jid.into()))];
                        app.set_destination(Destination::Chats, window, cx);
                        app.show_all_accounts(window, cx);
                        let mut unread = Chat::new(jid.into());
                        unread.unread_count = 2;
                        app.follow_event(id(2), FromDaemon::Summaries(vec![unread]), cx);

                        app.select_next_unread_chat(window, cx);
                        assert_eq!(app.account_selection.active, id(2));
                        assert_eq!(app.selected_chat.as_deref(), Some(jid));
                    });
                })
                .unwrap();
        });
    }

    /// Down the list and over into the other account, and from a search,
    /// which ends with the account it was made in.
    #[test]
    fn the_keyboard_walks_on_through_the_chats_of_every_account() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let chat = |n: i64| {
                            let mut chat = Chat::new(format!("99900{n}@s.whatsapp.net"));
                            chat.name = format!("Mira {n}");
                            chat.last_message_time = chrono::DateTime::from_timestamp(100 - n, 0);
                            Arc::new(chat)
                        };
                        app.chats = vec![chat(1), chat(3)];
                        app.set_destination(Destination::Chats, window, cx);
                        app.list_sample_accounts(vec![(*chat(2)).clone()], cx);

                        let at = |app: &WhatsAppApp| {
                            let chat = app.selected_chat.clone().unwrap();
                            (app.account_selection.active, chat)
                        };
                        app.select_next_chat(window, cx);
                        assert_eq!(at(app), (id(1), "999001@s.whatsapp.net".into()));
                        app.select_next_chat(window, cx);
                        assert_eq!(at(app), (id(2), "999002@s.whatsapp.net".into()));
                        app.select_next_chat(window, cx);
                        assert_eq!(at(app), (id(1), "999003@s.whatsapp.net".into()));

                        app.set_chat_search("mira 2".into(), cx);
                        assert!(app.is_searching(cx) && app.chat_search_open());
                        app.chat_search_to_list(window, cx);
                        assert_eq!(at(app), (id(2), "999002@s.whatsapp.net".into()));
                        assert!(!app.is_searching(cx) && !app.chat_search_open());
                        assert_eq!(app.get_chat_list_cache(cx).rows.len(), 3);
                    });
                })
                .unwrap();
        });
    }

    #[test]
    fn nothing_of_the_account_being_left_goes_along() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let mut chat = Chat::new("999000@s.whatsapp.net".into());
                        let mut photo =
                            velo_core::ChatMessage::new_outgoing("PHOTO".into(), String::new());
                        let mut media = velo_core::fixtures::media(velo_core::MediaType::Image);
                        media.data = Arc::new(vec![7; 64]);
                        let releasable = media.is_releasable();
                        photo.media = Some(media);
                        chat.messages.push(photo);
                        chat.messages.push(velo_core::ChatMessage::new_outgoing(
                            WhatsAppApp::next_local_id("local"),
                            "on its way".into(),
                        ));
                        app.chats = vec![Arc::new(chat)];
                        app.unwritten_chat = Some("999000@s.whatsapp.net".into());
                        app.show_all_accounts(window, cx);

                        app.switch_account(id(2), window, cx);
                        assert_eq!(app.unwritten_chat, None);
                        let kept = &app.accounts.others[&id(1)].chats[0].messages;
                        assert_eq!(kept.len(), 1, "the store names the other one");
                        assert_eq!(kept[0].id, "PHOTO");
                        let bytes = kept[0].media.as_ref().unwrap().data.len();
                        assert_eq!(bytes, if releasable { 0 } else { 64 });
                    });
                })
                .unwrap();
        });
    }

    /// A click on a notification can start the window, which is then told
    /// where to go before it knows which accounts there are.
    #[test]
    fn an_account_named_before_the_list_is_shown_once_the_list_is_here() {
        let (mut cx, window, app) = super::super::body::tests::setup();
        window
            .update(&mut cx, |_, window, cx| {
                app.update(cx, |app, cx| {
                    app.account_window = Some(window.window_handle());
                    app.focus_account(id(2), window, cx);
                    assert_eq!(app.account_selection.active, id(1));
                    app.adopt_accounts(sample_accounts(), cx);
                });
            })
            .unwrap();
        cx.run_until_parked();
        app.update(&mut cx, |app, _| {
            assert_eq!(app.account_selection.active, id(2));
        });
    }

    #[test]
    fn the_list_stays_in_order_and_ignores_what_is_not_there() {
        with_window(|cx, window, app| {
            window
                .update(cx, |_, window, cx| {
                    app.update(cx, |app, cx| {
                        let names = |app: &WhatsAppApp| {
                            app.switchable_accounts()
                                .into_iter()
                                .map(|row| (row.name, row.shown))
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(names(app), [("Noor".into(), true), ("Work".into(), false)]);
                        app.request_account(id(9), window, cx);
                        assert_eq!(app.account_selection.active, id(1));
                        app.request_account(id(2), window, cx);
                        assert_eq!(names(app), [("Noor".into(), false), ("Work".into(), true)]);

                        let mut one = sample_accounts();
                        one.accounts.truncate(1);
                        app.adopt_accounts(one, cx);
                        assert!(app.switchable_accounts().is_empty());
                        app.request_account_removal(id(1), window, cx);
                        assert_eq!(app.accounts.confirming, None, "the last one stays");
                    });
                })
                .unwrap();
        });
    }
}
