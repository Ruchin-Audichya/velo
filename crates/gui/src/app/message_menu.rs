//! The menu of a message, in separate pieces: the reactions, the list with a
//! row of icons on top, and Delete.
//!
//! The library's `PopupMenu` is one card with one kind of row, so the pieces
//! are drawn here. The keys are the library's own. The menu lives at window
//! level, which is what lets all of it stay inside the window as one block.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Action, Anchor, AnyElement, App, Bounds, Context, DismissEvent, Div, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Point, Render, Role, ScrollHandle, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, Window, anchored,
    deferred, div, point, prelude::FluentBuilder as _,
};
use gpui_base::actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{ActiveTheme as _, ElementExt as _, Icon, IconName, h_flex, v_flex};

use super::WhatsAppApp;
use crate::theme::{ActiveProductTheme as _, Metrics};

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
thread_local! {
    pub(crate) static REVIEW_MENU:std::cell::RefCell<Option<MenuBuilder>>=const{std::cell::RefCell::new(None)};
}

/// The message whose menu the desktop review opens.
#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
pub(crate) fn review_message() -> &'static str {
    static ID: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        std::env::var("VELO_REVIEW_MENU_ID").unwrap_or_else(|_| "review-0-5".into())
    });
    &ID
}

/// What a bubble hands over with a right-click: it lists the commands the
/// message has at that moment.
pub type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Vec<MenuEntry>>;

/// How many icons the row on top of the list holds.
const QUICK: usize = 4;

/// What an entry does. The first ones, in this order, are what the row of
/// icons takes its four from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Command {
    Reply,
    Copy,
    Edit,
    Forward,
    Star,
    SendAgain,
    Download,
    Select,
    // From here on, only ever in the list.
    ReplyPrivately,
    OpenFile,
    SaveAs,
    KeepInVelo,
    Transcribe,
    MakeSticker,
    Info,
    CopySelection,
    CopyCaption,
    Reactions,
    Pin,
    RemindMe,
    OpenLink,
    CopyLink,
    Delete,
}

impl Command {
    fn fits_the_row(self) -> bool {
        self <= Self::Select
    }
}

enum Run {
    Now(Box<dyn Action>),
    /// Opens a second card beside the entry.
    Choose(Vec<(SharedString, Box<dyn Action>)>),
}

pub struct MenuEntry {
    pub command: Command,
    /// Written over the entry in small letters, whole: a link's address.
    heading: Option<SharedString>,
    label: SharedString,
    icon: Icon,
    run: Run,
}

impl MenuEntry {
    pub fn new(
        command: Command,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        action: impl Action,
    ) -> Self {
        Self {
            command,
            heading: None,
            label: label.into(),
            icon: icon.into(),
            run: Run::Now(Box::new(action)),
        }
    }

    pub fn choices<A: Action>(
        command: Command,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        choices: impl IntoIterator<Item = (&'static str, A)>,
    ) -> Self {
        Self {
            command,
            heading: None,
            label: label.into(),
            icon: icon.into(),
            run: Run::Choose(
                choices
                    .into_iter()
                    .map(|(label, action)| (label.into(), Box::new(action) as Box<dyn Action>))
                    .collect(),
            ),
        }
    }

    /// Put it under a line that says what it is about.
    pub fn under(mut self, heading: SharedString) -> Self {
        self.heading = Some(heading);
        self
    }

    fn choice_count(&self) -> usize {
        match &self.run {
            Run::Now(_) => 0,
            Run::Choose(choices) => choices.len(),
        }
    }
}

/// The entries in the order they are drawn: the row of icons, the list, then
/// Delete.
pub struct Sorted {
    entries: Vec<MenuEntry>,
    quick: usize,
    list_end: usize,
}

impl Sorted {
    pub fn new(mut entries: Vec<MenuEntry>) -> Self {
        let mut quick: Vec<_> = entries
            .iter()
            .map(|entry| entry.command)
            .filter(|command| command.fits_the_row())
            .collect();
        quick.sort();
        quick.truncate(QUICK);
        // Stable, so the list keeps the order the entries came in.
        entries.sort_by_key(|entry| {
            if entry.command == Command::Delete {
                (2, None)
            } else if quick.contains(&entry.command) {
                (0, Some(entry.command))
            } else {
                (1, None)
            }
        });
        let list_end = entries
            .iter()
            .position(|entry| entry.command == Command::Delete)
            .unwrap_or(entries.len());
        Self {
            entries,
            quick: quick.len(),
            list_end,
        }
    }

    pub fn quick(&self) -> Range<usize> {
        0..self.quick
    }

    pub fn list(&self) -> Range<usize> {
        self.quick..self.list_end
    }

    pub fn delete(&self) -> Range<usize> {
        self.list_end..self.entries.len()
    }

    #[cfg(test)]
    pub fn commands(&self, range: Range<usize>) -> Vec<Command> {
        self.entries[range].iter().map(|e| e.command).collect()
    }

    /// The entry above or below, where the row of icons is one line. Going up
    /// into the row returns to the icon it was left from.
    fn vertical(&self, from: Option<usize>, down: bool, column: usize) -> Option<usize> {
        let last = self.entries.len().checked_sub(1)?;
        let row = column.min(self.quick.saturating_sub(1));
        Some(match (from, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(ix), true) if ix < self.quick => {
                if self.quick <= last {
                    self.quick
                } else {
                    ix
                }
            }
            (Some(ix), true) if ix >= last => row,
            (Some(ix), true) => ix + 1,
            (Some(ix), false) if ix < self.quick => last,
            (Some(ix), false) if ix == self.quick => row,
            (Some(ix), false) => ix - 1,
        })
    }
}

/// One open message menu, and where it was asked for.
pub struct MessageMenu {
    pub message_id: String,
    /// Where the right-click landed, in window coordinates. The list starts
    /// there and the reactions float just above it.
    pub position: Point<Pixels>,
    pub menu: Entity<MenuPieces>,
    /// Whether the message takes a reaction, and the pill belongs above it.
    pub react: bool,
    /// Where focus goes when the menu closes, unless an entry moved it
    /// somewhere of its own (a picker's search box, for one).
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

impl WhatsAppApp {
    pub(crate) fn open_message_menu(
        &mut self,
        message_id: &str,
        position: Point<Pixels>,
        builder: MenuBuilder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A second right-click replaces the first menu rather than stacking.
        self.dismiss_message_menu(window, cx);
        let react = self.takes_reaction(message_id);
        let previous_focus = window.focused(cx);
        let entries = builder(window, cx);
        let menu = gpui::AppContext::new(cx, |cx| MenuPieces::new(entries, react, cx));
        menu.focus_handle(cx).focus(window, cx);
        let subscription =
            cx.subscribe_in(&menu, window, |app, _, _: &DismissEvent, window, cx| {
                app.dismiss_message_menu(window, cx);
            });
        self.message_menu = Some(MessageMenu {
            message_id: message_id.to_string(),
            position,
            menu,
            react,
            previous_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Whether a message of the open chat can be reacted to.
    fn takes_reaction(&self, message_id: &str) -> bool {
        self.selected_chat_data().is_some_and(|chat| {
            let block = self
                .group_members(&chat.jid)
                .and_then(|roster| roster.posting_blocked);
            chat.messages
                .iter()
                .find(|message| message.id == message_id)
                .is_some_and(|message| {
                    crate::components::message_bubble::answers(message, &chat.jid, block).react
                })
        })
    }

    /// The menu of a message, asked for with a key: `by` rows from the one it
    /// is open for, or of the newest message in view.
    pub(super) fn open_message_menu_by_key(
        &mut self,
        by: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::app::messages::TimelineItem;

        if self.showing_settings(cx) || !self.message_selection.is_empty() {
            return;
        }
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        let state = self.message_list().clone();
        let view = state.viewport_bounds();
        let current = self.message_menu.as_ref().map(|menu| &menu.message_id);
        let found = {
            let cache = self.message_list_cache.borrow();
            let Some(rows) = cache.get(&jid) else { return };
            let messages: Vec<(usize, usize)> = rows
                .items
                .iter()
                .enumerate()
                .filter_map(|(row, item)| match item {
                    TimelineItem::Message { ix, .. } if rows.messages[*ix].system.is_none() => {
                        Some((row, *ix))
                    }
                    _ => None,
                })
                .collect();
            let at = match current {
                Some(id) => messages
                    .iter()
                    .position(|(_, ix)| rows.messages[*ix].id == *id)
                    .and_then(|at| at.checked_add_signed(by)),
                None => messages.iter().rposition(|(row, _)| {
                    state
                        .bounds_for_item(*row)
                        .is_some_and(|bounds| bounds.top() < view.bottom())
                }),
            };
            at.and_then(|at| messages.get(at)).map(|(row, ix)| {
                (
                    *row,
                    Arc::clone(&rows.messages[*ix]),
                    rows.text[*ix].link_targets().clone(),
                )
            })
        };
        let Some((row, message, links)) = found else {
            return;
        };
        state.scroll_to_reveal_item(row);
        let bounds = state.bounds_for_item(row).unwrap_or(view);
        // Over the message, on the side its bubble is on.
        let inset = cx.product().metrics.menu_width() + cx.product().metrics.space_xxl();
        let position = point(
            if message.is_from_me != gpui::right_to_left() {
                (view.right() - inset).max(view.left())
            } else {
                view.left() + cx.product().metrics.space_xxl() * 2.
            },
            bounds.bottom().clamp(view.top(), view.bottom()),
        );
        let pinned = self.find_chat(&jid).is_some_and(|chat| {
            let now = wacore::time::now_millis();
            chat.pinned_messages
                .iter()
                .any(|(id, _, until)| *id == message.id && *until > now)
        });
        let block = self
            .group_members(&jid)
            .and_then(|roster| roster.posting_blocked);
        let menu = crate::components::message_bubble::menu_for(
            &message,
            &jid.clone().into(),
            links,
            self.saved_document_path(&message.id).is_some(),
            pinned,
            crate::components::message_bubble::answers(&message, &jid, block).reply,
            self.transcript(&jid, &message.id).is_some(),
        );
        self.open_message_menu(&message.id, position, menu, window, cx);
        if let Some(open) = &self.message_menu {
            open.menu.update(cx, |menu, cx| menu.select(Some(0), cx));
        }
    }

    /// Close the menu, and give focus back unless an entry already gave it
    /// to something else.
    pub(super) fn dismiss_message_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.message_menu.take() else {
            return;
        };
        let menu_focused = menu
            .menu
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx);
        if (menu_focused || window.focused(cx).is_none())
            && let Some(focus) = menu.previous_focus
        {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// The message whose menu is open.
    #[cfg(test)]
    pub(crate) fn message_menu_for(&self) -> Option<&str> {
        self.message_menu
            .as_ref()
            .map(|menu| menu.message_id.as_str())
    }

    /// The Escape path: true when there was a menu to close.
    pub(super) fn close_message_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.message_menu.is_none() {
            return false;
        }
        self.dismiss_message_menu(window, cx);
        true
    }

    /// A press on one of the pill's emojis.
    ///
    /// The menu under the pill dismisses itself on any press outside its own
    /// pieces, so this reacts on the press itself rather than waiting for the
    /// release that would never reach a pill already gone.
    pub(crate) fn react_from_message_menu(
        &mut self,
        message_id: &str,
        emoji: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_message_menu(window, cx);
        self.toggle_reaction(message_id, emoji, window, cx);
    }

    /// The pill's "+": the full emoji grid replaces the menu under the bubble.
    pub(crate) fn open_reaction_grid_from_menu(
        &mut self,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_message_menu(window, cx);
        self.open_full_reaction_picker(message_id, window, cx);
    }
}

/// The surface every piece shares. Its shadow is short enough not to reach
/// the piece above it.
pub(crate) fn piece(width: Pixels, metrics: Metrics, cx: &App) -> Div {
    div()
        .w(width)
        .rounded(metrics.menu_radius())
        .bg(cx.theme().popover.alpha(1.0))
        .text_color(cx.theme().popover_foreground)
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .shadow_md()
}

/// Behind the entry the pointer or the keyboard is on.
pub(crate) fn mark(cx: &App) -> Hsla {
    cx.theme().popover_foreground.opacity(0.09)
}

fn line(cx: &App) -> Hsla {
    cx.theme().popover_foreground.opacity(0.14)
}

fn menu_width(metrics: Metrics, window: &Window) -> Pixels {
    metrics
        .menu_width()
        .min(window.viewport_size().width - metrics.space_md() * 2.)
}

fn lift(metrics: Metrics) -> Pixels {
    crate::components::message_bubble::reaction_pill_height(metrics) + metrics.space_sm()
}

/// The pieces under the reactions. They hold the focus and answer the keys.
pub struct MenuPieces {
    entries: Sorted,
    /// Whether the reactions stand over these pieces and take some height.
    react: bool,
    focus: FocusHandle,
    /// The entry the pointer or the keyboard is on. One with choices shows
    /// them for as long as it is this one.
    selected: Option<usize>,
    /// The choice in the second card, once it is reached.
    choice: Option<usize>,
    /// The icon the keyboard left the row from.
    column: usize,
    scroll: ScrollHandle,
    bounds: Bounds<Pixels>,
    choices_bounds: Bounds<Pixels>,
}

impl EventEmitter<DismissEvent> for MenuPieces {}

impl Focusable for MenuPieces {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MenuPieces {
    fn new(entries: Vec<MenuEntry>, react: bool, cx: &mut Context<Self>) -> Self {
        Self {
            entries: Sorted::new(entries),
            react,
            focus: cx.focus_handle(),
            selected: None,
            choice: None,
            column: 0,
            scroll: ScrollHandle::new(),
            bounds: Bounds::default(),
            choices_bounds: Bounds::default(),
        }
    }

    fn select(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        self.selected = ix;
        self.choice = None;
        if let Some(ix) = ix {
            if ix < self.entries.quick {
                self.column = ix;
            } else if self.entries.list().contains(&ix) {
                self.scroll.scroll_to_item(ix - self.entries.quick);
            }
        }
        cx.notify();
    }

    /// How many choices the selected entry shows beside it.
    fn choice_count(&self) -> usize {
        self.selected
            .map_or(0, |ix| self.entries.entries[ix].choice_count())
    }

    fn vertical(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(choice) = self.choice {
            let count = self.choice_count();
            self.choice = Some(if down {
                (choice + 1) % count
            } else {
                (choice + count - 1) % count
            });
            cx.notify();
        } else {
            let next = self.entries.vertical(self.selected, down, self.column);
            self.select(next, cx);
        }
    }

    fn horizontal(&mut self, right: bool, window: &Window, cx: &mut Context<Self>) {
        match self.selected {
            None => self.select((!self.entries.entries.is_empty()).then_some(0), cx),
            Some(ix) if ix < self.entries.quick => {
                let next = if right != gpui::right_to_left() {
                    (ix + 1).min(self.entries.quick - 1)
                } else {
                    ix.saturating_sub(1)
                };
                self.select(Some(next), cx);
            }
            Some(_) if self.choice_count() > 0 => {
                // Towards the second card goes into it, and away comes back.
                let into = right == self.choices_go_right(window, cx);
                self.choice = into.then(|| self.choice.unwrap_or(0));
                cx.notify();
            }
            Some(_) => {}
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.selected else { return };
        let action = match (&self.entries.entries[ix].run, self.choice) {
            (Run::Now(action), _) => action,
            (Run::Choose(choices), Some(choice)) => &choices[choice].1,
            (Run::Choose(_), None) => {
                self.choice = Some(0);
                cx.notify();
                return;
            }
        };
        window.dispatch_action(action.boxed_clone(), cx);
        cx.emit(DismissEvent);
    }

    /// Whether there is room for the second card on the right. It is as wide
    /// as its longest choice, which is never more than the list.
    fn choices_go_right(&self, window: &Window, cx: &App) -> bool {
        let metrics = cx.product().metrics;
        let room = metrics.menu_width() + metrics.space_md();
        if gpui::right_to_left() {
            self.bounds.left() < room
        } else {
            self.bounds.right() + room <= window.viewport_size().width
        }
    }

    /// What all entries share: the name, the pointer and the click.
    fn entry(&self, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &self.entries.entries[ix];
        let command = entry.command;
        let selected = self.selected == Some(ix);
        let has_choices = entry.choice_count() > 0;
        div()
            .id(("message-menu-entry", ix))
            .when(cfg!(test), |el| {
                el.debug_selector(move || format!("message-menu-{command:?}"))
            })
            .role(Role::MenuItem)
            .aria_label(entry.label.clone())
            .aria_selected(selected)
            .when(has_choices, |el| el.aria_expanded(selected))
            .when(selected && self.choice.is_none(), |el| {
                el.aria_active_descendant()
            })
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if *hovered {
                    if this.selected != Some(ix) || this.choice.is_some() {
                        // The pointer never scrolls what is under it.
                        this.selected = Some(ix);
                        this.choice = None;
                        cx.notify();
                    }
                } else if !has_choices
                    && this.selected == Some(ix)
                    // A key press ends the hover of a resting pointer. Keep the
                    // mark, so the next arrow moves on from this entry.
                    && !window.last_input_was_keyboard()
                {
                    this.select(None, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.selected = Some(ix);
                this.choice = None;
                this.confirm(window, cx);
            }))
    }

    /// The row of icons on top of the list.
    fn quick_row(&self, metrics: Metrics, cx: &mut Context<Self>) -> Div {
        let mut row = h_flex().w_full().h(metrics.menu_quick_height());
        for ix in self.entries.quick() {
            let entry = &self.entries.entries[ix];
            let label = entry.label.clone();
            row = row.child(
                self.entry(ix, cx)
                    .relative()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .when(ix > 0, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(
                                    (metrics.menu_quick_height() - metrics.menu_quick_divider())
                                        / 2.,
                                )
                                .w(metrics.hairline())
                                .h(metrics.menu_quick_divider())
                                .bg(line(cx)),
                        )
                    })
                    .child(
                        div()
                            .size(metrics.menu_quick_mark())
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(self.selected == Some(ix), |el| el.bg(mark(cx)))
                            .child(entry.icon.clone().size(metrics.menu_quick_icon())),
                    ),
            );
        }
        row
    }

    fn row(
        &self,
        ix: usize,
        metrics: Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entry = &self.entries.entries[ix];
        let selected = self.selected == Some(ix);
        let danger = entry.command == Command::Delete;
        row_frame(self.entry(ix, cx), metrics)
            .relative()
            .when(danger, |el| el.text_color(cx.theme().danger))
            .when(selected, |el| el.bg(mark(cx)))
            .child(
                entry
                    .icon
                    .clone()
                    .size(metrics.menu_row_icon())
                    .flex_shrink_0()
                    .text_color(if danger {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(entry.label.clone()),
            )
            .when_some(
                match &entry.run {
                    Run::Now(_) => None,
                    Run::Choose(choices) => Some(choices),
                },
                |el, choices| {
                    el.child(
                        Icon::new(IconName::ChevronRight)
                            .size(metrics.icon_small())
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .when(selected, |el| {
                        el.child(self.choices(choices, metrics, window, cx))
                    })
                },
            )
    }

    /// The second card, beside the entry it belongs to.
    fn choices(
        &self,
        choices: &[(SharedString, Box<dyn Action>)],
        metrics: Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let right = self.choices_go_right(window, cx);
        let view = cx.entity();
        // Past the padding of the list, and a small gap after it.
        let away = metrics.space_md() + metrics.space_xs();
        let mut card = piece(metrics.menu_width(), metrics, cx)
            .w_auto()
            .min_w(metrics.menu_width() * 0.6)
            .max_w(metrics.menu_width())
            .id("message-menu-choices")
            .role(Role::Menu)
            .occlude()
            .p(metrics.space_md());
        for (ix, (label, _)) in choices.iter().enumerate() {
            let selected = self.choice == Some(ix);
            card = card.child(
                row_frame(div().id(("message-menu-choice", ix)), metrics)
                    .when(cfg!(test), |el| {
                        el.debug_selector(move || format!("message-menu-choice-{ix}"))
                    })
                    .role(Role::MenuItem)
                    .aria_label(label.clone())
                    .aria_selected(selected)
                    .when(selected, |el| el.bg(mark(cx)).aria_active_descendant())
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        if *hovered {
                            this.choice = Some(ix);
                            cx.notify();
                        } else if this.choice == Some(ix) && !window.last_input_was_keyboard() {
                            this.choice = None;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.choice = Some(ix);
                        this.confirm(window, cx);
                    }))
                    .child(div().truncate().child(label.clone())),
            );
        }
        let card = card.on_prepaint(move |bounds, _, cx| {
            view.update(cx, |this, _| this.choices_bounds = bounds);
        });
        div()
            .absolute()
            .top(-metrics.space_md())
            .map(|el| {
                if right != gpui::right_to_left() {
                    el.right_0()
                } else {
                    el.left_0()
                }
            })
            .child(
                deferred(
                    anchored()
                        .anchor(if right {
                            Anchor::TopLeft
                        } else {
                            Anchor::TopRight
                        })
                        .offset(point(if right { away } else { -away }, Pixels::ZERO))
                        .snap_to_window_with_margin(metrics.space_xs())
                        .child(card),
                )
                .with_priority(gpui_base::POPUP_PRIORITY + 1),
            )
            .into_any_element()
    }
}

/// The shape of one line, in the list and in the second card.
fn row_frame(el: Stateful<Div>, metrics: Metrics) -> Stateful<Div> {
    el.w_full()
        .flex_shrink_0()
        .h(metrics.menu_row_height())
        .px(metrics.scaled(10.))
        .flex()
        .items_center()
        .gap(metrics.scaled(10.))
        .rounded(metrics.menu_row_radius())
        .text_size(metrics.scaled(13.5))
        .font_weight(FontWeight::MEDIUM)
}

impl Render for MenuPieces {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = cx.product().metrics;
        let width = menu_width(metrics, window);
        let gap = metrics.space_sm();
        let has_quick = !self.entries.quick().is_empty();
        let has_delete = !self.entries.delete().is_empty();
        // Only the list scrolls, so it gets what the fixed parts leave.
        let edges = metrics.hairline() * 2.;
        let delete_padding = metrics.space_xs();
        let mut room = window.viewport_size().height - gap * 2. - gap - edges;
        if self.react {
            room -= lift(metrics);
        }
        if has_quick {
            room -= metrics.menu_quick_height() + metrics.hairline() + gap;
        }
        if has_delete {
            room -= gap + metrics.menu_row_height() + delete_padding * 2. + edges;
        }
        let room = room.max(metrics.menu_row_height());

        let rows: Vec<_> = self
            .entries
            .list()
            .map(|ix| {
                let row = self.row(ix, metrics, window, cx);
                let Some(heading) = self.entries.entries[ix].heading.clone() else {
                    return row.into_any_element();
                };
                v_flex()
                    .flex_shrink_0()
                    .child(
                        div()
                            .px(metrics.scaled(10.))
                            .pt(metrics.space_xs())
                            .pb(metrics.space_xxs())
                            .line_clamp(8)
                            .whitespace_normal()
                            .text_size(metrics.text_small())
                            .line_height(metrics.scaled(17.))
                            .text_color(cx.theme().muted_foreground)
                            .child(heading),
                    )
                    .child(row)
                    .into_any_element()
            })
            .collect();
        let list = piece(width, metrics, cx)
            .pb(gap)
            .map(|el| {
                if has_quick {
                    el.child(self.quick_row(metrics, cx)).child(
                        div()
                            .h(metrics.hairline())
                            .mx(metrics.space_xl())
                            .mb(gap)
                            .bg(line(cx)),
                    )
                } else {
                    el.pt(gap)
                }
            })
            .child(
                div()
                    .relative()
                    .child(
                        v_flex()
                            .id("message-menu-list")
                            .max_h(room)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px(gap)
                            .children(rows),
                    )
                    .vertical_scrollbar(&self.scroll),
            );
        let delete: Vec<_> = self
            .entries
            .delete()
            .map(|ix| {
                piece(width, metrics, cx).p(delete_padding).child(
                    self.row(ix, metrics, window, cx)
                        .rounded(metrics.menu_radius() - delete_padding),
                )
            })
            .collect();
        let view = cx.entity();
        v_flex()
            .id("message-menu")
            .role(Role::Menu)
            // The library binds the arrows, Enter and Escape to this name.
            .key_context("PopupMenu MessageMenu")
            .track_focus(&self.focus)
            .occlude()
            .gap(gap)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.vertical(false, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.vertical(true, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
                this.horizontal(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
                this.horizontal(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.confirm(window, cx)))
            .on_action(cx.listener(|_, _: &Cancel, _, cx| cx.emit(DismissEvent)))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // The second card is drawn outside of these bounds.
                if this.choice_count() == 0 || !this.choices_bounds.contains(&event.position) {
                    cx.emit(DismissEvent);
                }
            }))
            .child(list)
            .children(delete)
            .on_prepaint(move |bounds, _, cx| {
                view.update(cx, |this, _| this.bounds = bounds);
            })
    }
}

/// The reactions over the other pieces, all kept inside the window together.
pub(super) fn render(
    menu: &MessageMenu,
    app: Entity<WhatsAppApp>,
    metrics: Metrics,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let pill = menu.react.then(|| {
        crate::components::message_bubble::render_reaction_pill(
            &menu.message_id,
            app,
            menu_width(metrics, window),
            metrics,
            cx,
        )
    });
    let mut position = menu.position;
    if menu.react {
        position.y -= lift(metrics);
    }
    let pieces = v_flex()
        .gap(metrics.space_sm())
        .children(pill)
        .child(menu.menu.clone());
    let pieces = if cx.reduce_motion() {
        pieces.into_any_element()
    } else {
        crate::motion::swap_in(
            pieces,
            SharedString::from(format!("message-menu-in-{}", menu.message_id)),
        )
        .into_any_element()
    };
    deferred(
        anchored()
            .position(position)
            .snap_to_window_with_margin(metrics.space_md())
            .child(pieces),
    )
    .with_priority(gpui_base::POPUP_PRIORITY)
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{CopyLiteral, ReplyToMessage};

    fn entry(command: Command) -> MenuEntry {
        let label = format!("{command:?}");
        if matches!(command, Command::Pin | Command::RemindMe) {
            let choices =
                ["one", "two", "three"].map(|text| (text, CopyLiteral { text: text.into() }));
            return MenuEntry::choices(command, label, IconName::Copy, choices);
        }
        MenuEntry::new(
            command,
            label,
            IconName::Copy,
            ReplyToMessage { id: "first".into() },
        )
    }

    fn all() -> Vec<MenuEntry> {
        use Command::*;
        [
            Reply, Copy, Edit, Forward, Info, Star, Pin, RemindMe, Select, Delete,
        ]
        .map(entry)
        .into()
    }

    fn open(
        cx: &mut gpui::TestAppContext,
    ) -> (
        gpui::VisualTestContext,
        Entity<WhatsAppApp>,
        Entity<MenuPieces>,
    ) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(cx);
        let menu = cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .push(velo_core::ChatMessage::new_incoming(
                        "first".into(),
                        "peer@example.invalid".into(),
                        "hello".into(),
                    ));
                let at = window.viewport_size();
                app.open_message_menu(
                    "first",
                    point(at.width * 0.4, at.height * 0.9),
                    Rc::new(|_, _| all()),
                    window,
                    cx,
                );
                app.message_menu.as_ref().unwrap().menu.clone()
            })
        });
        settle(&mut cx);
        (cx, app, menu)
    }

    fn settle(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn selected(
        cx: &mut gpui::VisualTestContext,
        menu: &Entity<MenuPieces>,
    ) -> (Option<Command>, Option<usize>) {
        cx.update(|_, cx| {
            let menu = menu.read(cx);
            (
                menu.selected.map(|ix| menu.entries.entries[ix].command),
                menu.choice,
            )
        })
    }

    #[gpui::test]
    fn arrows_reach_every_piece_and_the_second_card(cx: &mut gpui::TestAppContext) {
        use Command::*;
        let (mut cx, app, menu) = open(cx);
        for (key, expected) in [
            ("down", (Some(Reply), None)),
            ("right", (Some(Copy), None)),
            ("right", (Some(Edit), None)),
            ("down", (Some(Info), None)),
            ("up", (Some(Edit), None)),
            ("up", (Some(Delete), None)),
            ("up", (Some(Select), None)),
            ("up", (Some(RemindMe), None)),
            ("up", (Some(Pin), None)),
            ("right", (Some(Pin), Some(0))),
            ("up", (Some(Pin), Some(2))),
            ("left", (Some(Pin), None)),
            ("enter", (Some(Pin), Some(0))),
        ] {
            cx.simulate_keystrokes(key);
            settle(&mut cx);
            assert_eq!(selected(&mut cx, &menu), expected, "{key}");
        }
        cx.simulate_keystrokes("escape");
        settle(&mut cx);
        cx.update(|_, cx| assert!(app.read(cx).message_menu.is_none()));
    }

    #[gpui::test]
    fn an_admins_only_group_takes_reactions_and_no_replies(cx: &mut gpui::TestAppContext) {
        use velo_core::PostingBlock;
        const PEER: &str = "peer@example.invalid";
        let (mut cx, app, _) = open(cx);
        app.update(&mut cx, |app, _| {
            for (block, react, reply) in [
                (None, true, true),
                (Some(PostingBlock::AdminsOnly), true, false),
                (Some(PostingBlock::NotMember), false, false),
            ] {
                let roster = velo_core::GroupRoster {
                    jid: PEER.into(),
                    members: Vec::new(),
                    posting_blocked: block,
                    details: None,
                    posting_known: true,
                };
                app.group_rosters.insert(PEER.into(), roster);
                assert_eq!(app.takes_reaction("first"), react, "{block:?}");
                let chat = app.selected_chat_data().unwrap();
                let message = chat.messages.iter().find(|m| m.id == "first").unwrap();
                let answers = crate::components::message_bubble::answers(message, PEER, block);
                assert_eq!(answers.reply, reply, "{block:?}");
            }
        });
    }

    #[gpui::test]
    fn enter_runs_the_icon_and_closes_the_menu(cx: &mut gpui::TestAppContext) {
        let (mut cx, app, _) = open(cx);
        cx.simulate_keystrokes("down enter");
        settle(&mut cx);
        cx.update(|_, cx| {
            let app = app.read(cx);
            assert!(app.message_menu.is_none());
            assert!(app.reply_to.is_some());
        });
    }

    #[gpui::test]
    fn the_menu_fits_the_smallest_window_and_scrolls_to_the_entry(cx: &mut gpui::TestAppContext) {
        let (mut cx, _, _) = open(cx);
        let size = crate::platform::window_state::MIN_SIZE;
        cx.simulate_resize(size);
        settle(&mut cx);
        settle(&mut cx);
        let window = Bounds::new(Point::default(), size);
        let inside = |cx: &mut gpui::VisualTestContext, name: &'static str| {
            let bounds = cx.debug_bounds(name).unwrap();
            assert!(
                window.contains(&bounds.origin) && window.contains(&bounds.bottom_right()),
                "{name}: {bounds:?}"
            );
        };
        inside(&mut cx, "message-menu-Reply");
        inside(&mut cx, "message-menu-Delete");
        cx.simulate_keystrokes("up up");
        settle(&mut cx);
        settle(&mut cx);
        inside(&mut cx, "message-menu-Select");
        let select = cx.debug_bounds("message-menu-Select").unwrap();
        let delete = cx.debug_bounds("message-menu-Delete").unwrap();
        assert!(select.bottom() <= delete.top());
    }

    #[gpui::test]
    fn a_press_outside_closes_and_one_in_the_second_card_does_not(cx: &mut gpui::TestAppContext) {
        let (mut cx, app, menu) = open(cx);
        let none = gpui::Modifiers::default();
        let pin = cx.debug_bounds("message-menu-Pin").unwrap().center();
        cx.simulate_mouse_move(pin, None, none);
        settle(&mut cx);
        settle(&mut cx);
        let choice = cx.debug_bounds("message-menu-choice-1").unwrap().center();
        cx.simulate_mouse_move(choice, None, none);
        settle(&mut cx);
        assert_eq!(selected(&mut cx, &menu), (Some(Command::Pin), Some(1)));
        cx.simulate_mouse_down(choice, MouseButton::Left, none);
        settle(&mut cx);
        cx.update(|_, cx| assert!(app.read(cx).message_menu.is_some()));
        cx.simulate_mouse_up(choice, MouseButton::Left, none);
        settle(&mut cx);
        cx.update(|_, cx| {
            assert!(app.read(cx).message_menu.is_none());
            let copied = cx.read_from_clipboard().and_then(|item| item.text());
            assert_eq!(copied.as_deref(), Some("two"));
        });

        let (mut cx, app, _) = open(&mut cx.cx);
        cx.simulate_click(point(gpui::px(4.), gpui::px(4.)), none);
        settle(&mut cx);
        cx.update(|_, cx| assert!(app.read(cx).message_menu.is_none()));
    }
}
