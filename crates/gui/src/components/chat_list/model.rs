//! What stands where in the list of Chats, counted rather than kept.
//!
//! The list is virtual, so it asks for the height of every item up front and
//! draws only the few on screen. An item is a chat, or in a search also a
//! heading or a message that was found.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Pixels, Size, size};

use crate::app::ChatRow;
use crate::theme::Metrics;

/// Design px, see [`Metrics::dense`].
pub(crate) const ROW: f32 = 66.;
const BLOCK_GAP: f32 = 3.;
const AFTER_BLOCK: f32 = 8.;
const HEADING: f32 = 28.;
const LOADING: f32 = 44.;

const OUTER: f32 = 24.;
const INNER: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    ChatsHeading,
    /// Which row.
    Chat(usize),
    MessagesHeading,
    /// Messages are still being looked for.
    Loading,
    /// Which of the messages found.
    Hit(usize),
}

/// How round a row is at its top and its bottom, in design px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    pub top: f32,
    pub bottom: f32,
}

impl Shape {
    pub const ALONE: Self = Self {
        top: OUTER,
        bottom: OUTER,
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListModel {
    chats: usize,
    /// The first ones are pinned and stand in one block.
    pinned: usize,
    hits: usize,
    searching: bool,
    loading: bool,
}

impl ListModel {
    /// `hits` and `loading` only count in a search.
    pub fn new(rows: &[ChatRow], searching: bool, hits: usize, loading: bool) -> Self {
        Self {
            chats: rows.len(),
            pinned: rows.iter().take_while(|row| row.pinned).count(),
            hits: if searching { hits } else { 0 },
            searching,
            loading: searching && loading && hits == 0,
        }
    }

    /// Items before the first chat.
    fn before_chats(&self) -> usize {
        usize::from(self.searching && self.chats > 0)
    }

    fn messages(&self) -> usize {
        if self.hits > 0 {
            1 + self.hits
        } else if self.loading {
            2
        } else {
            0
        }
    }

    pub fn len(&self) -> usize {
        self.before_chats() + self.chats + self.messages()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn item(&self, index: usize) -> Option<Item> {
        if index < self.before_chats() {
            return Some(Item::ChatsHeading);
        }
        let index = index - self.before_chats();
        if index < self.chats {
            return Some(Item::Chat(index));
        }
        match index - self.chats {
            at if at >= self.messages() => None,
            0 => Some(Item::MessagesHeading),
            _ if self.loading => Some(Item::Loading),
            at => Some(Item::Hit(at - 1)),
        }
    }

    /// Where a chat stands in the list.
    pub fn of_chat(&self, row: usize) -> usize {
        self.before_chats() + row
    }

    /// Where a found message stands in the list.
    pub fn of_hit(&self, hit: usize) -> usize {
        self.before_chats() + self.chats + 1 + hit
    }

    /// The chats among these items.
    pub fn chats_in(&self, items: &Range<usize>) -> Range<usize> {
        let row = |item: usize| item.saturating_sub(self.before_chats()).min(self.chats);
        row(items.start)..row(items.end)
    }

    pub fn in_block(&self, row: usize) -> bool {
        row < self.pinned
    }

    pub fn shape(&self, row: usize) -> Shape {
        if !self.in_block(row) {
            return Shape::ALONE;
        }
        Shape {
            top: if row == 0 { OUTER } else { INNER },
            bottom: if row + 1 == self.pinned { OUTER } else { INNER },
        }
    }

    /// With the free space below it.
    fn height(&self, index: usize) -> f32 {
        match self.item(index) {
            Some(Item::Chat(row)) if row + 1 < self.pinned => ROW + BLOCK_GAP,
            Some(Item::Chat(row)) if row + 1 == self.pinned => ROW + AFTER_BLOCK,
            Some(Item::Chat(_) | Item::Hit(_)) => ROW,
            Some(Item::ChatsHeading | Item::MessagesHeading) => HEADING,
            Some(Item::Loading) => LOADING,
            None => 0.,
        }
    }

    /// The size of every item. Kept between frames, because there is one for
    /// each of thousands of chats and they rarely change.
    pub fn sizes(&self, width: Pixels, metrics: Metrics) -> Rc<Vec<Size<Pixels>>> {
        type Key = (ListModel, Pixels, Pixels);
        type Sizes = Rc<Vec<Size<Pixels>>>;
        thread_local! {
            static SIZES: RefCell<Option<(Key, Sizes)>> = const { RefCell::new(None) };
        }
        // One dense length stands for the text size and the density.
        let key = (*self, width, metrics.dense(ROW));
        SIZES.with(|held| {
            let mut held = held.borrow_mut();
            if let Some((for_key, sizes)) = held.as_ref()
                && *for_key == key
            {
                return Rc::clone(sizes);
            }
            let sizes = Rc::new(
                (0..self.len())
                    .map(|index| size(width, metrics.dense(self.height(index))))
                    .collect::<Vec<_>>(),
            );
            *held = Some((key, Rc::clone(&sizes)));
            sizes
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;
    use velo_core::Chat;

    fn rows(pinned: usize, others: usize) -> Vec<ChatRow> {
        (0..pinned + others)
            .map(|n| {
                let chat = Chat::new(format!("peer{n}@example.invalid"));
                let mut row = ChatRow::new(&chat, None, None, false);
                row.pinned = n < pinned;
                row
            })
            .collect()
    }

    fn heights(model: ListModel) -> Vec<f32> {
        (0..model.len()).map(|index| model.height(index)).collect()
    }

    #[test]
    fn the_pinned_chats_are_one_block_and_a_gap_follows() {
        let model = ListModel::new(&rows(3, 2), false, 0, false);
        assert_eq!(heights(model), [69., 69., 74., 66., 66.]);
        let corners = |row| (model.shape(row).top, model.shape(row).bottom);
        assert_eq!(corners(0), (24., 6.));
        assert_eq!(corners(1), (6., 6.));
        assert_eq!(corners(2), (6., 24.));
        assert_eq!(corners(3), (24., 24.));
        assert!(model.in_block(2) && !model.in_block(3));
    }

    #[test]
    fn one_pinned_chat_is_round_all_over_and_none_is_no_block() {
        let one = ListModel::new(&rows(1, 1), false, 0, false);
        assert_eq!(one.shape(0), Shape::ALONE);
        assert_eq!(heights(one), [74., 66.]);
        assert_eq!(
            heights(ListModel::new(&rows(0, 2), false, 0, false)),
            [66., 66.]
        );
    }

    #[test]
    fn every_pinned_chat_is_shown() {
        let model = ListModel::new(&rows(20, 0), false, 0, false);
        assert_eq!(model.len(), 20);
        assert_eq!(model.item(19), Some(Item::Chat(19)));
    }

    #[test]
    fn a_search_has_headings_only_over_what_it_found() {
        let both = ListModel::new(&rows(0, 2), true, 2, false);
        let items: Vec<_> = (0..both.len()).filter_map(|at| both.item(at)).collect();
        assert_eq!(
            items,
            [
                Item::ChatsHeading,
                Item::Chat(0),
                Item::Chat(1),
                Item::MessagesHeading,
                Item::Hit(0),
                Item::Hit(1),
            ]
        );
        assert_eq!(both.item(both.len()), None);
        assert_eq!(both.item(both.of_chat(1)), Some(Item::Chat(1)));
        assert_eq!(both.item(both.of_hit(1)), Some(Item::Hit(1)));

        let messages = ListModel::new(&[], true, 1, false);
        assert_eq!(messages.item(0), Some(Item::MessagesHeading));
        assert_eq!(messages.item(messages.of_hit(0)), Some(Item::Hit(0)));

        let waiting = ListModel::new(&[], true, 0, true);
        assert_eq!(waiting.item(1), Some(Item::Loading));
        assert_eq!(waiting.len(), 2);

        assert!(ListModel::new(&[], true, 0, false).is_empty());
    }

    #[test]
    fn the_items_on_screen_name_the_chats_on_screen() {
        let model = ListModel::new(&rows(0, 5), true, 3, false);
        assert_eq!(model.chats_in(&(0..4)), 0..3);
        assert_eq!(model.chats_in(&(4..9)), 3..5);
        assert_eq!(model.chats_in(&(7..9)), 5..5);
        let plain = ListModel::new(&rows(0, 5), false, 3, true);
        assert_eq!(plain.len(), 5);
        assert_eq!(plain.chats_in(&(1..3)), 1..3);
    }

    #[test]
    fn the_sizes_are_built_once_for_the_same_list() {
        let model = ListModel::new(&rows(2, 2000), false, 0, false);
        let first = model.sizes(px(372.), Metrics::default());
        assert!(Rc::ptr_eq(
            &first,
            &model.sizes(px(372.), Metrics::default())
        ));
        assert_eq!(first.len(), 2002);
        let unpinned = ListModel::new(&rows(1, 2001), false, 0, false);
        assert!(!Rc::ptr_eq(
            &first,
            &unpinned.sizes(px(372.), Metrics::default())
        ));
    }
}
