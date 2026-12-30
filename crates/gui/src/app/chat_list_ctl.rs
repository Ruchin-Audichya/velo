//! The list of Chats beyond its rows: the search that opens in place of the
//! title, and the keyboard walking on from the chats to the messages found.

use gpui::{App, Context, FocusHandle, ScrollStrategy, SharedString, Window};
use gpui_component::VirtualListScrollHandle;

use super::{ChatListCache, ChatOpen, Destination, WhatsAppApp};
use crate::components::ListModel;

pub(super) struct ChatListState {
    /// The search line is in the title's place, with or without a word in it.
    searching: bool,
    /// The magnifier. It has the keyboard again once the search is closed.
    magnifier: FocusHandle,
    /// The list as it was before a search took its place.
    place: Option<VirtualListScrollHandle>,
    /// Which of the messages found the keyboard is on.
    hit: Option<usize>,
    /// The chat whose menu was opened from the row's own button.
    menu: Option<String>,
}

impl ChatListState {
    pub fn new(cx: &mut App) -> Self {
        Self {
            searching: false,
            magnifier: cx.focus_handle(),
            place: None,
            hit: None,
            menu: None,
        }
    }

    pub fn forget(&mut self) {
        self.searching = false;
        self.place = None;
        self.hit = None;
        self.menu = None;
    }

    /// Another list is shown from now on. Returns where this one stood if a
    /// search hides it.
    pub fn leave(&mut self) -> Option<VirtualListScrollHandle> {
        let place = self.place.take();
        self.forget();
        place
    }
}

impl WhatsAppApp {
    pub(crate) fn chat_search_open(&self) -> bool {
        self.chat_list.searching
    }

    /// What is searched for, in lower case.
    pub(crate) fn chat_search_query(&self, cx: &App) -> SharedString {
        self.search.read(cx).list_query().to_owned().into()
    }

    pub(crate) fn chat_search_magnifier(&self) -> &FocusHandle {
        &self.chat_list.magnifier
    }

    pub(crate) fn chat_list_hit(&self) -> Option<usize> {
        self.chat_list.hit
    }

    /// A chat was chosen, so the keyboard goes on from that.
    pub(super) fn leave_chat_list_hit(&mut self) {
        self.chat_list.hit = None;
    }

    pub(crate) fn chat_list_menu(&self) -> Option<&str> {
        self.chat_list.menu.as_deref()
    }

    pub(crate) fn set_chat_list_menu(&mut self, jid: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.chat_list.menu = Some(jid.to_owned());
        } else if self.chat_list.menu.as_deref() == Some(jid) {
            self.chat_list.menu = None;
        }
        cx.notify();
    }

    pub(super) fn open_chat_search(&mut self) {
        self.chat_list.searching = self.destination == Destination::Chats;
    }

    /// The title back in its place and the list where it was.
    pub(crate) fn close_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_list.searching = false;
        self.clear_search(window, cx);
        window.focus(&self.chat_list.magnifier, cx);
    }

    /// What is searched for has changed. The results have a list of their
    /// own, from the top, and the chats are found again where they were left.
    pub(super) fn chat_search_changed(&mut self, cx: &App) {
        self.chat_list.hit = None;
        if self.destination != Destination::Chats {
            return;
        }
        if self.is_searching(cx) {
            self.chat_list.searching = true;
            let shown =
                std::mem::replace(&mut self.chat_list_scroll, VirtualListScrollHandle::new());
            self.chat_list.place.get_or_insert(shown);
        } else if let Some(place) = self.chat_list.place.take() {
            self.chat_list_scroll = place;
        }
    }

    /// Other chats are listed: from the top, now and after a search.
    pub(super) fn chat_filter_changed(&mut self) {
        self.chat_list.hit = None;
        self.chat_list_scroll = VirtualListScrollHandle::new();
        if let Some(place) = self.chat_list.place.as_mut() {
            *place = VirtualListScrollHandle::new();
        }
    }

    fn hits_shown(&self) -> usize {
        self.global_search
            .visible_hits(&crate::labs::current())
            .len()
    }

    fn chat_list_model(&self, cache: &ChatListCache, cx: &App) -> ListModel {
        ListModel::new(
            &cache.rows,
            self.is_searching(cx),
            self.hits_shown(),
            self.message_hits_pending(cx),
        )
    }

    /// Bring a row of the list on screen.
    pub(super) fn scroll_to_chat_row(
        &self,
        cache: &ChatListCache,
        row: usize,
        strategy: ScrollStrategy,
        cx: &App,
    ) {
        let item = if self.destination == Destination::Chats {
            self.chat_list_model(cache, cx).of_chat(row)
        } else {
            row
        };
        self.chat_list_scroll.scroll_to_item(item, strategy);
    }

    /// Open the chat of a row, in the account it belongs to, and bring it on
    /// screen.
    pub(super) fn go_to_row(
        &mut self,
        cache: &ChatListCache,
        index: usize,
        open: ChatOpen,
        strategy: ScrollStrategy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = cache.rows[index].clone();
        self.open_row(&row, open, window, cx);
        if !row.is_elsewhere() {
            self.scroll_to_chat_row(cache, index, strategy, cx);
            return;
        }
        // Another account is shown now, which ended a search: the chat can
        // stand somewhere else.
        let cache = self.get_chat_list_cache(cx);
        if let Some(index) = cache.rows.iter().position(|now| now.is_same_chat(&row)) {
            self.scroll_to_chat_row(&cache, index, strategy, cx);
        }
    }

    /// Up and down among the messages found, which come after the chats.
    /// Says whether the step was one of those.
    pub(super) fn step_through_hits(
        &mut self,
        down: bool,
        cache: &ChatListCache,
        row: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let hits = if self.destination == Destination::Chats && self.is_searching(cx) {
            self.hits_shown()
        } else {
            0
        };
        let step = next_hit(down, self.chat_list.hit, hits, cache.rows.len(), row);
        let was_on_hit = self.chat_list.hit.is_some();
        let Some(hit) = step else {
            self.chat_list.hit = None;
            if was_on_hit && !cache.rows.is_empty() {
                // Up from the first message: the chat above it is still chosen.
                let above = row.unwrap_or(cache.rows.len() - 1);
                self.scroll_to_chat_row(cache, above, ScrollStrategy::Top, cx);
                cx.notify();
                return hits > 0;
            }
            return false;
        };
        self.chat_list.hit = Some(hit);
        let item = self.chat_list_model(cache, cx).of_hit(hit);
        self.chat_list_scroll
            .scroll_to_item(item, ScrollStrategy::Top);
        cx.notify();
        true
    }

    /// Down from the search field: to the first thing that was found.
    pub(crate) fn chat_search_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_list.hit = None;
        let cache = self.get_chat_list_cache(cx);
        if cache.rows.is_empty() {
            self.step_through_hits(true, &cache, None, cx);
        } else {
            let (open, strategy) = (ChatOpen::ToPreview, ScrollStrategy::Top);
            self.go_to_row(&cache, 0, open, strategy, window, cx);
        }
        // Last: a draft put into the message box takes the focus there.
        window.focus(&self.chat_list_focus, cx);
    }

    /// Enter in the list: write in the chosen chat, or go to the message.
    pub(crate) fn open_chosen_in_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.chat_list.hit {
            let hits = self.global_search.visible_hits(&crate::labs::current());
            if let Some(hit) = hits.into_iter().nth(at) {
                self.open_search_hit(hit.chat_jid, hit.message_id, window, cx);
            }
            return;
        }
        let cache = self.get_chat_list_cache(cx);
        if let Some(jid) = self.chat_list_selection_jid(&cache) {
            self.select_chat(jid, ChatOpen::ToCompose, window, cx);
        }
    }
}

/// The message to go to, or `None` for a step among the chats.
fn next_hit(
    down: bool,
    at: Option<usize>,
    hits: usize,
    rows: usize,
    row: Option<usize>,
) -> Option<usize> {
    let last = hits.checked_sub(1)?;
    match (down, at) {
        (true, Some(at)) => Some((at + 1).min(last)),
        (true, None) => (rows == 0 || row == Some(rows - 1)).then_some(0),
        (false, Some(0)) => (rows == 0).then_some(0),
        (false, Some(at)) => Some(at - 1),
        (false, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Bounds, Entity, Pixels, VisualTestContext, px};
    use velo_core::Chat;

    use super::*;
    use crate::app::body::tests::connected_app_fixture;

    fn redraw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn bounds(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(id).unwrap_or_else(|| panic!("no {id}"))
    }

    fn click(cx: &mut VisualTestContext, id: &'static str) {
        let at = bounds(cx, id).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        redraw(cx);
    }

    /// `peer0` and on, the first ones pinned.
    fn fill(
        cx: &mut VisualTestContext,
        app: &Entity<WhatsAppApp>,
        pinned: usize,
        all: usize,
        change: impl Fn(usize, &mut Chat),
    ) {
        let now = velo_core::clock::now_utc();
        app.update(cx, |app, cx| {
            app.chats.clear();
            for n in 0..all {
                let ago = chrono::TimeDelta::minutes(n as i64);
                let mut chat =
                    Chat::with_name(format!("peer{n}@example.invalid"), format!("Peer {n}"));
                chat.last_message_time = Some(now - ago);
                chat.pinned_at = (n < pinned).then(|| now - ago);
                change(n, &mut chat);
                app.chats.push(Arc::new(chat));
            }
            app.invalidate_chat_cache();
            cx.notify();
        });
        redraw(cx);
    }

    #[gpui::test]
    fn nothing_in_a_row_moves_its_pin(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        let changes: [fn(&mut Chat); 9] = [
            |_| {},
            |chat| chat.unread_count = 2,
            |chat| chat.unread_count = 4_312,
            |chat| chat.manually_unread = true,
            |chat| chat.muted_until = Some(chrono::DateTime::<chrono::Utc>::MAX_UTC),
            |chat| chat.name = "Neighbours of the old harbour and of the new one".into(),
            |chat| chat.last_message = Some("word ".repeat(40)),
            |chat| chat.last_message_time = None,
            |chat| {
                chat.last_message_time =
                    Some(velo_core::clock::now_utc() - chrono::TimeDelta::days(1));
            },
        ];
        let mut stood = None;
        for change in changes {
            fill(&mut cx, &app, 1, 1, |_, chat| change(chat));
            let row = bounds(&mut cx, "chat-row");
            let pin = bounds(&mut cx, "pin-peer0@example.invalid");
            assert!((pin.center().y - row.center().y).abs() < px(0.6));
            assert_eq!(*stood.get_or_insert(pin), pin);
        }
        // Under the mouse, and open.
        let row = bounds(&mut cx, "chat-row");
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
        redraw(&mut cx);
        assert_eq!(stood, Some(bounds(&mut cx, "pin-peer0@example.invalid")));
        click(&mut cx, "chat-row");
        assert_eq!(stood, Some(bounds(&mut cx, "pin-peer0@example.invalid")));
    }

    #[gpui::test]
    fn the_longest_number_ends_before_the_pin(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        for width in [1000., 460., 880.] {
            cx.simulate_resize(gpui::size(px(width), px(800.)));
            fill(&mut cx, &app, 1, 1, |_, chat| chat.unread_count = u32::MAX);
            let row = bounds(&mut cx, "chat-row");
            let number = bounds(&mut cx, "unread-peer0@example.invalid");
            let pin = bounds(&mut cx, "pin-peer0@example.invalid");
            assert!(pin.right() <= number.left(), "at {width}");
            assert!(number.right() <= row.right(), "at {width}");
        }
    }

    #[gpui::test]
    fn the_search_opens_over_the_title_and_leaves_the_list_where_it_was(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = connected_app_fixture(cx);
        fill(&mut cx, &app, 2, 60, |_, _| {});
        let first = bounds(&mut cx, "pin-peer0@example.invalid");
        assert!(cx.debug_bounds("chats-search-line").is_none());

        click(&mut cx, "chats-search");
        assert!(cx.debug_bounds("chats-search-line").is_some());
        assert!(cx.debug_bounds("chats-title").is_none());
        assert!(cx.debug_bounds("new-chat").is_none());
        assert_eq!(bounds(&mut cx, "pin-peer0@example.invalid"), first);

        let down = gpui::point(px(0.), px(-300.));
        for by_cross in [true, false] {
            app.update(&mut cx, |app, cx| {
                app.chat_list.searching = true;
                app.chat_list_scroll.set_offset(down);
                cx.notify();
            });
            redraw(&mut cx);
            app.update(&mut cx, |app, cx| {
                app.set_chat_search("peer 1".into(), cx);
            });
            redraw(&mut cx);
            assert!(cx.debug_bounds("chat-list-heading-Chats").is_some());
            assert!(cx.debug_bounds("chat-list-heading-Messages").is_none());
            app.read_with(&cx, |app, _| {
                assert_eq!(app.chat_list_scroll.offset().y, px(0.));
            });
            app.update(&mut cx, |app, cx| {
                app.set_chat_search("nowhere".into(), cx);
            });
            redraw(&mut cx);
            assert!(cx.debug_bounds("chat-list-no-matches").is_some());

            if by_cross {
                click(&mut cx, "chats-search-close");
            } else {
                cx.update(|window, cx| app.update(cx, |app, cx| app.close_overlay(window, cx)));
                redraw(&mut cx);
            }
            assert!(cx.debug_bounds("chats-search-line").is_none());
            assert!(cx.debug_bounds("chats-title").is_some());
            cx.update(|window, cx| {
                let app = app.read(cx);
                assert!(!app.is_searching(cx));
                assert_eq!(app.chat_list_scroll.offset(), down);
                assert!(app.chat_list.magnifier.is_focused(window));
            });
        }
    }

    #[gpui::test]
    fn the_keyboard_goes_from_the_field_through_chats_and_messages(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        fill(&mut cx, &app, 1, 2, |_, _| {});
        let hit = |n: usize| crate::app::global_search::GlobalHit {
            chat_jid: "peer1@example.invalid".into(),
            chat_name: "Peer 1".into(),
            message_id: format!("found{n}"),
            sender: None,
            snippet: "a peer".into(),
            when: String::new(),
            at: velo_core::clock::now_utc(),
        };
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.focus_search(window, cx);
                app.set_chat_search("peer".into(), cx);
                app.global_search.hits = vec![hit(0), hit(1)];
                app.chat_search_to_list(window, cx);
                assert_eq!(app.selected_chat.as_deref(), Some("peer0@example.invalid"));
                assert!(app.chat_list_focus.is_focused(window));
                app.select_next_chat(window, cx);
                assert_eq!(app.selected_chat.as_deref(), Some("peer1@example.invalid"));
                assert_eq!(app.chat_list_hit(), None);
                for at in [0, 1, 1] {
                    app.select_next_chat(window, cx);
                    assert_eq!(app.chat_list_hit(), Some(at));
                }
                app.select_previous_chat(window, cx);
                assert_eq!(app.chat_list_hit(), Some(0));
                app.select_previous_chat(window, cx);
                assert_eq!(app.chat_list_hit(), None);
                assert_eq!(app.selected_chat.as_deref(), Some("peer1@example.invalid"));
                app.select_previous_chat(window, cx);
                assert_eq!(app.selected_chat.as_deref(), Some("peer0@example.invalid"));
            });
        });
        redraw(&mut cx);
        assert!(cx.debug_bounds("chat-list-heading-Messages").is_some());
        assert!(cx.debug_bounds("message-hit").is_some());
    }

    #[gpui::test]
    fn the_list_scrolls_to_the_chosen_chat_past_the_gaps(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        fill(&mut cx, &app, 30, 40, |_, _| {});
        assert!(cx.debug_bounds("pin-peer29@example.invalid").is_none());
        app.update(&mut cx, |app, cx| {
            let cache = app.get_chat_list_cache(cx);
            app.scroll_to_chat_row(&cache, 29, ScrollStrategy::Top, cx);
            cx.notify();
        });
        redraw(&mut cx);
        let pin = bounds(&mut cx, "pin-peer29@example.invalid");
        assert!(pin.top() > px(0.) && pin.bottom() < px(800.));
    }

    /// The same person in both accounts, pinned in both.
    #[gpui::test]
    fn the_chats_of_all_accounts_share_the_pinned_block(cx: &mut gpui::TestAppContext) {
        const MINE: &str = "peer0@example.invalid";
        let (mut cx, app) = connected_app_fixture(cx);
        fill(&mut cx, &app, 1, 2, |_, _| {});
        let now = velo_core::clock::now_utc();
        app.update(&mut cx, |app, cx| {
            let mut theirs = Chat::with_name(MINE.into(), "Peer 0".into());
            theirs.pinned_at = Some(now - chrono::TimeDelta::days(1));
            theirs.last_message_time = Some(now - chrono::TimeDelta::days(1));
            theirs.unread_count = 3;
            theirs.unread_for_me = true;
            app.list_sample_accounts(vec![theirs], cx);
        });
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat(MINE.into(), ChatOpen::ToPreview, window, cx);
                let cache = app.get_chat_list_cache(cx);
                let rows: Vec<_> = cache
                    .rows
                    .iter()
                    .map(|row| (row.element_key(), row.pinned, row.for_me))
                    .collect();
                assert_eq!(
                    rows,
                    [
                        (MINE.to_owned(), true, false),
                        (format!("2-{MINE}"), true, true),
                        ("peer1@example.invalid".to_owned(), false, false),
                    ]
                );
                let model = app.chat_list_model(&cache, cx);
                assert!(model.in_block(1) && !model.in_block(2));
            });
        });
        redraw(&mut cx);

        let mine = bounds(&mut cx, "pin-peer0@example.invalid");
        let theirs = bounds(&mut cx, "pin-2-peer0@example.invalid");
        assert_eq!((mine.left(), mine.size), (theirs.left(), theirs.size));
        assert!(theirs.top() > mine.bottom());

        // Whose it is, and nothing that would act through the shown account.
        let letter = bounds(&mut cx, "row-account-2-peer0@example.invalid");
        let picture = bounds(&mut cx, "row-picture-2-peer0@example.invalid");
        assert!(letter.center().x > picture.center().x);
        assert!(letter.center().y > picture.center().y);
        assert!(
            cx.debug_bounds("row-account-peer0@example.invalid")
                .is_some()
        );
        const MY_BUTTONS: &str = "row-buttons-peer0@example.invalid";
        assert!(cx.debug_bounds(MY_BUTTONS).is_none());
        for (row, shown) in [(mine, true), (theirs, false)] {
            cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
            redraw(&mut cx);
            redraw(&mut cx);
            assert_eq!(cx.debug_bounds(MY_BUTTONS).is_some(), shown);
            assert!(
                cx.debug_bounds("row-buttons-2-peer0@example.invalid")
                    .is_none()
            );
        }
        // Only the shown account's own row is the open one.
        let open = bounds(&mut cx, "chat-row-open");
        assert!(open.contains(&mine.center()) && !open.contains(&theirs.center()));
    }

    #[gpui::test]
    fn one_account_alone_puts_no_letter_on_its_chats(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        fill(&mut cx, &app, 1, 1, |_, _| {});
        assert!(
            cx.debug_bounds("row-picture-peer0@example.invalid")
                .is_some()
        );
        assert!(
            cx.debug_bounds("row-account-peer0@example.invalid")
                .is_none()
        );
    }

    #[gpui::test]
    fn choosing_a_filter_lists_other_chats_from_the_top(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        fill(&mut cx, &app, 0, 60, |_, _| {});
        app.update(&mut cx, |app, cx| {
            app.chat_list_scroll
                .set_offset(gpui::point(px(0.), px(-300.)));
            cx.notify();
        });
        redraw(&mut cx);
        click(&mut cx, "filter-personal");
        app.read_with(&cx, |app, _| {
            assert_eq!(app.chat_filter(), crate::app::ChatFilter::Personal);
            assert_eq!(app.chat_list_scroll.offset().y, px(0.));
        });
        click(&mut cx, "filter-all");
        app.read_with(&cx, |app, _| {
            assert_eq!(app.chat_filter(), crate::app::ChatFilter::All);
        });
    }

    #[test]
    fn the_messages_found_follow_the_last_chat() {
        // Two chats, three messages.
        assert_eq!(next_hit(true, None, 3, 2, Some(0)), None);
        assert_eq!(next_hit(true, None, 3, 2, Some(1)), Some(0));
        assert_eq!(next_hit(true, Some(0), 3, 2, Some(1)), Some(1));
        assert_eq!(next_hit(true, Some(2), 3, 2, Some(1)), Some(2));
        assert_eq!(next_hit(false, Some(1), 3, 2, Some(1)), Some(0));
        assert_eq!(next_hit(false, Some(0), 3, 2, Some(1)), None);
        // Messages alone, and none at all.
        assert_eq!(next_hit(true, None, 3, 0, None), Some(0));
        assert_eq!(next_hit(false, Some(0), 3, 0, None), Some(0));
        assert_eq!(next_hit(true, None, 0, 2, Some(1)), None);
    }
}
