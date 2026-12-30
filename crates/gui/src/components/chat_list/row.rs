//! One row of the list of Chats: a conversation, or a message a search found.
//!
//! Everything on the right stands in one fixed place, whatever else changes
//! in the row. The pin above all: it is placed by itself, in the middle of
//! the row's height just before the column of the time and the number.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Div, Entity, FontWeight, HighlightStyle, Hsla, ImageSource, IntoElement,
    ParentElement, Pixels, Role, SharedString, Styled, StyledText, div, img, prelude::*,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::{ContextMenuExt as _, DropdownMenu as _};
use gpui_component::{Icon, IconName, Sizable as _};
use velo_core::format_duration;

use super::model::{ROW, Shape};
use crate::app::chat_actions::ArchiveChat;
use crate::app::global_search::GlobalHit;
use crate::app::{
    AccountRow, ChatOpen, ChatRow, Preview, PreviewDetail, PreviewGlyph, Unread, WhatsAppApp,
};
use crate::components::chat_item::{MenuAbout, chat_menu, format_count, icon_for};
use crate::components::message_bubble::audio::resample;
use crate::components::under_pointer::UnderPointer;
use crate::components::{AccountFace, Avatar, ProductIcon, parts, status_ticks};
use crate::responsive::ResponsiveLayout;
use crate::session::MediaCache;
use crate::theme::{ActiveProductTheme as _, Metrics, material};
use crate::utils::{contains_ignore_case, format_full_time, format_short_time};

const NEW: FontWeight = FontWeight(750.);
const NEW_TIME: FontWeight = FontWeight(650.);

/// Where a row's parts stand, in design px. Left, or from the right edge.
const PICTURE: (f32, f32) = (14., 11.);
const PICTURE_SIZE: f32 = 44.;
const TEXT_LEFT: f32 = 70.;
const NAME_TOP: f32 = 12.;
const PREVIEW_TOP: f32 = 34.;
const LINE: f32 = 21.;
const EDGE: f32 = 14.;
const TIME_WIDTH: f32 = 34.;
const PIN_RIGHT: f32 = 54.;
const PIN_SIZE: f32 = 15.;
/// Whose chat it is, on the corner of the picture, and the ring around it.
const ACCOUNT_SIZE: f32 = 19.;
const ACCOUNT_RING: f32 = 2.;

/// How a row is drawn apart from what is in it.
pub(super) struct Look {
    pub shape: Shape,
    /// Among the pinned ones, on their common ground.
    pub in_block: bool,
    pub open: bool,
    /// The keyboard is on it.
    pub ringed: bool,
    /// Its menu was opened from the button in it.
    pub menu_open: bool,
    /// What is searched for, in lower case.
    pub query: SharedString,
    pub picture: Option<ImageSource>,
}

/// Lengths in a row of the current height. A tighter density takes the same
/// from above and below, so the middle stays the middle.
#[derive(Clone, Copy)]
struct Frame {
    metrics: Metrics,
    shift: Pixels,
}

impl Frame {
    fn new(metrics: Metrics) -> Self {
        Self {
            metrics,
            shift: (metrics.dense(ROW) - metrics.scaled(ROW)) / 2.,
        }
    }

    fn px(&self, design_px: f32) -> Pixels {
        self.metrics.scaled(design_px)
    }

    fn top(&self, design_px: f32) -> Pixels {
        self.px(design_px) + self.shift
    }

    /// A line of text from the left of the text to `right`.
    fn line(&self, top: f32, right: f32) -> Div {
        div()
            .absolute()
            .left(self.px(TEXT_LEFT))
            .right(self.px(right))
            .top(self.top(top))
            .h(self.px(LINE))
            .flex()
            .items_center()
    }

    fn icon(&self, icon: impl Into<Icon>, size: f32, ink: Hsla) -> Icon {
        icon.into()
            .size(self.px(size))
            .flex_shrink_0()
            .text_color(ink)
    }
}

fn shaped<E: Styled>(element: E, shape: Shape, metrics: Metrics) -> E {
    element
        .rounded_tl(metrics.scaled(shape.top))
        .rounded_tr(metrics.scaled(shape.top))
        .rounded_bl(metrics.scaled(shape.bottom))
        .rounded_br(metrics.scaled(shape.bottom))
}

/// The grounds of a row, dark and light.
struct Grounds {
    rest: Hsla,
    hover: Hsla,
    /// Over the ground of an open chat.
    open: Hsla,
}

impl Grounds {
    fn of(in_block: bool, cx: &App) -> Self {
        let ink = cx.theme().foreground;
        let accent = cx.theme().primary;
        match (cx.product().preset.is_dark(), in_block) {
            (true, false) => Self {
                rest: gpui::transparent_black(),
                hover: ink.opacity(0.07),
                open: accent.opacity(0.09),
            },
            (true, true) => Self {
                rest: ink.opacity(0.07),
                hover: ink.opacity(0.13),
                open: accent.opacity(0.12),
            },
            (false, false) => Self {
                rest: gpui::transparent_black(),
                hover: ink.opacity(0.07),
                open: accent.opacity(0.08),
            },
            (false, true) => Self {
                rest: gpui::white(),
                hover: gpui::white().blend(ink.opacity(0.07)),
                open: accent.opacity(0.15),
            },
        }
    }
}

/// The colours of what is in a row.
struct Inks {
    name: Hsla,
    preview: Hsla,
    time: Hsla,
    name_weight: FontWeight,
    time_weight: FontWeight,
}

impl Inks {
    fn of(unread: bool, muted: bool, cx: &App) -> Self {
        let ink = cx.theme().foreground;
        let quiet = cx.theme().muted_foreground;
        let loud = unread && !muted;
        Self {
            name: if unread { ink } else { ink.opacity(0.84) },
            preview: if loud { ink } else { quiet },
            time: if loud { ink } else { quiet },
            name_weight: if unread { NEW } else { FontWeight::MEDIUM },
            time_weight: if loud { NEW_TIME } else { FontWeight::NORMAL },
        }
    }
}

pub(super) fn render_row(
    row: ChatRow,
    look: Look,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    media: Option<Arc<dyn MediaCache>>,
    cx: &App,
) -> AnyElement {
    let metrics = *layout.metrics();
    let frame = Frame::new(metrics);
    let muted = is_muted(&row);
    let unread = row.has_unread();
    let inks = Inks::of(unread, muted, cx);
    let grounds = Grounds::of(look.in_block, cx);
    let about = MenuAbout::of(&row, look.open);
    let key = row.element_key();
    let group: SharedString = format!("chat-row-{key}").into();
    // Not for another account's chat: they would act through the shown one.
    // Not for a finger either, which has no place to rest: what is only there
    // under the mouse would be tapped by accident.
    let has_buttons = !row.is_elsewhere() && !(cfg!(target_family = "wasm") && layout.is_mobile());
    // What the picture's own mark is cut out of.
    let mut behind = material::list_ground(cx).blend(grounds.rest);
    if look.open {
        behind = behind.blend(grounds.open);
    }

    shaped(div(), look.shape, metrics)
        .id(SharedString::from(format!("chat-{key}")))
        .debug_selector(|| "chat-row".into())
        .group(group.clone())
        .role(Role::ListBoxOption)
        .aria_selected(look.open)
        .aria_label(spoken(&row, muted))
        .relative()
        .w_full()
        .h(metrics.dense(ROW))
        .cursor_pointer()
        .bg(grounds.rest)
        .when(!look.open, |el| el.hover(move |s| s.bg(grounds.hover)))
        .on_click({
            let row = row.clone();
            let entity = entity.clone();
            move |_, window, cx| {
                entity.update(cx, |app, cx| {
                    app.open_row(&row, ChatOpen::ToCompose, window, cx);
                });
            }
        })
        .when(look.open, |el| {
            el.child(
                shaped(div().absolute().inset_0(), look.shape, metrics)
                    .debug_selector(|| "chat-row-open".into())
                    .bg(grounds.open),
            )
        })
        .child(
            div()
                .absolute()
                .left(frame.px(PICTURE.0))
                .top(frame.top(PICTURE.1))
                .debug_selector({
                    let key = key.clone();
                    move || format!("row-picture-{key}")
                })
                .child(
                    Avatar::new(row.jid.clone(), &row.name, frame.px(PICTURE_SIZE))
                        .group(row.is_group)
                        .picture(row.avatar_key.clone(), media)
                        .on(behind),
                )
                .children(
                    row.account
                        .as_ref()
                        .map(|account| account_letter(account, &key, behind, frame, cx)),
                ),
        )
        .child(name_line(&row, &look.query, muted, &inks, frame, cx))
        .children(preview_lines(&row, &look, &inks, muted, frame, cx))
        .children(row.pinned.then(|| pin(&key, frame, cx)))
        .children(row.timestamp.map(|at| {
            time(format_short_time(&at), &inks, frame)
                .when(look.menu_open, |el| el.opacity(0.))
                .when(has_buttons, |el| {
                    el.group_hover(group.clone(), |s| s.opacity(0.))
                })
        }))
        .when(has_buttons, |el| {
            let (jid, archived) = (row.jid.clone(), row.archived);
            let (about, hover, menu_open) = (about.clone(), group.clone(), look.menu_open);
            el.child(UnderPointer::new(group, menu_open, move |_, cx| {
                buttons(jid, archived, about, hover, menu_open, entity, frame, cx)
                    .into_any_element()
            }))
        })
        .when(look.ringed, |el| el.child(ring(look.shape, frame, cx)))
        // Every item is reachable without opening the chat, which is the
        // point of having it on the row.
        .context_menu(move |menu, _window, _cx| chat_menu(menu, &about))
        .into_any_element()
}

/// A message found, in the shape of the chat it is in.
#[expect(clippy::too_many_arguments, reason = "one call, and each is a fact")]
pub(super) fn render_hit(
    hit: &GlobalHit,
    is_group: bool,
    avatar_key: Option<String>,
    query: &str,
    ringed: bool,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    media: Option<Arc<dyn MediaCache>>,
    cx: &App,
) -> AnyElement {
    let metrics = *layout.metrics();
    let frame = Frame::new(metrics);
    let inks = Inks::of(false, false, cx);
    let grounds = Grounds::of(false, cx);
    let snippet = near(&crate::app::single_line(&hit.snippet), query);
    let line = match &hit.sender {
        Some(sender) => format!("{sender}: {snippet}"),
        None => snippet,
    };
    let (jid, id) = (hit.chat_jid.clone(), hit.message_id.clone());
    let spoken = format!("{}, {line}, {}", hit.chat_name, format_full_time(&hit.at));

    shaped(div(), Shape::ALONE, metrics)
        .id(SharedString::from(format!("hit-{jid}-{id}")))
        .debug_selector(|| "message-hit".into())
        .role(Role::ListBoxOption)
        .aria_label(spoken)
        .relative()
        .w_full()
        .h(metrics.dense(ROW))
        .cursor_pointer()
        .hover(move |s| s.bg(grounds.hover))
        .on_click(move |_, window, cx| {
            let (jid, id) = (jid.clone(), id.clone());
            entity.update(cx, |app, cx| app.open_search_hit(jid, id, window, cx));
        })
        .child(
            div()
                .absolute()
                .left(frame.px(PICTURE.0))
                .top(frame.top(PICTURE.1))
                .child(
                    Avatar::new(hit.chat_jid.clone(), &hit.chat_name, frame.px(PICTURE_SIZE))
                        .group(is_group)
                        .picture(avatar_key, media)
                        .on(material::list_ground(cx)),
                ),
        )
        .child(
            frame
                .line(NAME_TOP, EDGE + TIME_WIDTH + 8.)
                .text_size(frame.px(15.))
                .font_weight(inks.name_weight)
                .text_color(inks.name)
                .child(parts::one_line().min_w_0().child(hit.chat_name.clone())),
        )
        .child(
            frame
                .line(PREVIEW_TOP, EDGE)
                .text_size(frame.px(13.5))
                .text_color(inks.preview)
                .child(
                    parts::one_line()
                        .flex_1()
                        .min_w_0()
                        .child(marked(line, query, cx)),
                ),
        )
        .child(time(format_short_time(&hit.at), &inks, frame))
        .when(ringed, |el| el.child(ring(Shape::ALONE, frame, cx)))
        .into_any_element()
}

fn is_muted(row: &ChatRow) -> bool {
    row.muted_until
        .is_some_and(|until| until > velo_core::clock::now_utc())
}

/// Around the whole row, for the keyboard.
fn ring(shape: Shape, frame: Frame, cx: &App) -> Div {
    shaped(div().absolute().inset_0(), shape, frame.metrics)
        .debug_selector(|| "chat-row-ring".into())
        .border_2()
        .border_color(cx.theme().primary)
}

/// Which of the accounts listed together the chat is in. It covers the mark of
/// a group, which stands on the same corner.
fn account_letter(account: &AccountRow, key: &str, behind: Hsla, frame: Frame, cx: &App) -> Div {
    let selector = format!("row-account-{key}");
    div()
        .debug_selector(move || selector.clone())
        .absolute()
        .right(frame.px(-5.))
        .bottom(frame.px(-4.))
        .size(frame.px(ACCOUNT_SIZE + 2. * ACCOUNT_RING))
        .rounded_full()
        .bg(behind)
        .flex()
        .items_center()
        .justify_center()
        .child(AccountFace::new(account, frame.px(ACCOUNT_SIZE), cx))
}

/// Always here, by itself. Nothing in the row can move it.
fn pin(key: &str, frame: Frame, cx: &App) -> Div {
    let selector = format!("pin-{key}");
    div()
        .debug_selector(move || selector.clone())
        .absolute()
        .right(frame.px(PIN_RIGHT))
        .top(frame.top((ROW - PIN_SIZE) / 2.))
        .size(frame.px(PIN_SIZE))
        .child(frame.icon(
            ProductIcon::PinFilled,
            PIN_SIZE,
            cx.theme().foreground.opacity(0.8),
        ))
}

fn time(text: String, inks: &Inks, frame: Frame) -> Div {
    div()
        .debug_selector(|| "chat-row-time".into())
        .absolute()
        .right(frame.px(EDGE))
        .top(frame.top(NAME_TOP))
        .h(frame.px(LINE))
        .min_w(frame.px(TIME_WIDTH))
        .flex()
        .items_center()
        .justify_end()
        .whitespace_nowrap()
        .font_features(parts::tabular())
        .text_size(frame.px(12.))
        .font_weight(inks.time_weight)
        .text_color(inks.time)
        .child(text)
}

fn name_line(row: &ChatRow, query: &str, muted: bool, inks: &Inks, frame: Frame, cx: &App) -> Div {
    let quiet = cx.theme().muted_foreground;
    let sign = |icon: Icon| frame.icon(icon, 14., quiet);
    frame
        .line(NAME_TOP, if row.pinned { 77. } else { 56. })
        .gap(frame.px(6.))
        .text_size(frame.px(15.))
        .font_weight(inks.name_weight)
        .text_color(inks.name)
        .child(
            parts::one_line()
                .min_w_0()
                .child(marked(row.name.clone(), query, cx)),
        )
        .children(row.disambiguator.as_ref().map(|ordinal| {
            div()
                .flex_shrink_0()
                .font_weight(FontWeight::NORMAL)
                .text_size(frame.px(12.))
                .text_color(quiet)
                .child(format!("#{ordinal}"))
        }))
        .children(muted.then(|| sign(ProductIcon::BellOff.into())))
        .children(row.archived.then(|| sign(ProductIcon::Archive.into())))
}

/// The second line, and what stands at its end.
///
/// With a pin the words end before it and the number stands behind it. With
/// none they go on to the number.
fn preview_lines(
    row: &ChatRow,
    look: &Look,
    inks: &Inks,
    muted: bool,
    frame: Frame,
    cx: &App,
) -> Vec<AnyElement> {
    let at = || {
        frame
            .icon(ProductIcon::At, 16., cx.theme().primary)
            .into_any_element()
    };
    let words = preview(row, look, inks, frame, cx);
    let number = number(row, muted, frame, cx);
    if !row.pinned {
        let line = frame
            .line(PREVIEW_TOP, EDGE)
            .child(words)
            .children(row.for_me.then(|| div().ml(frame.px(6.)).child(at())))
            .children(number.map(|number| {
                div()
                    .flex_shrink_0()
                    .ml(frame.px(if row.for_me { 5. } else { 8. }))
                    .child(number)
            }));
        return vec![line.into_any_element()];
    }
    let mut lines = vec![
        frame
            .line(PREVIEW_TOP, if row.for_me { 97. } else { 77. })
            .child(words)
            .into_any_element(),
    ];
    let behind_words = |right: f32| {
        div()
            .absolute()
            .right(frame.px(right))
            .top(frame.top(PREVIEW_TOP))
            .h(frame.px(LINE))
            .flex()
            .items_center()
    };
    if row.for_me {
        lines.push(behind_words(75.).child(at()).into_any_element());
    }
    if let Some(number) = number {
        lines.push(behind_words(EDGE).child(number).into_any_element());
    }
    lines
}

fn number(row: &ChatRow, muted: bool, frame: Frame, cx: &App) -> Option<AnyElement> {
    let (ground, ink) = if muted {
        (
            cx.theme().muted_foreground.opacity(0.28),
            cx.theme().foreground.opacity(0.82),
        )
    } else {
        (cx.theme().primary, cx.theme().primary_foreground)
    };
    let selector = format!("unread-{}", row.element_key());
    let badge = div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex_shrink_0()
        .h(frame.px(21.))
        .min_w(frame.px(21.))
        .rounded_full()
        .bg(ground)
        .flex()
        .items_center()
        .justify_center();
    Some(match row.unread {
        Unread::None => return None,
        // Marked as new by hand: there is no number to say.
        Unread::Marked => badge.into_any_element(),
        Unread::Count(count) => badge
            // The longest one has to end before the pin.
            .px(frame.px(if count > 999 { 2.5 } else { 6. }))
            .whitespace_nowrap()
            .line_height(gpui::relative(1.))
            .font_weight(FontWeight::BOLD)
            .font_features(parts::tabular())
            .text_size(frame.px(12.))
            .text_color(ink)
            .child(
                div()
                    .debug_selector(|| "unread-label".into())
                    .child(format_count(count)),
            )
            .into_any_element(),
    })
}

fn preview(row: &ChatRow, look: &Look, inks: &Inks, frame: Frame, cx: &App) -> AnyElement {
    let line = || {
        div()
            .flex()
            .items_center()
            .gap(frame.px(5.))
            .flex_1()
            .min_w_0()
            .text_size(frame.px(13.5))
            .text_color(inks.preview)
    };
    let text = |content: String| parts::one_line().flex_1().min_w_0().child(content);

    match &row.preview {
        Preview::Empty => line()
            .child(text(crate::tr!(NoMessages).to_owned()))
            .into_any_element(),

        // The one preview that is happening right now.
        Preview::Typing(summary) => crate::motion::breathe(
            line().text_color(cx.theme().primary).child(text(
                crate::i18n::Language::current().typing(summary, row.is_group, true),
            )),
            "typing-pulse",
        )
        .into_any_element(),

        Preview::Draft(draft) => line()
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(cx.theme().warning)
                    .child(crate::tr!(Draft)),
            )
            .child(text(draft.clone()))
            .into_any_element(),

        Preview::Message {
            prefix,
            glyph,
            text: body,
            status,
        } => {
            let ticks = if look.open {
                cx.product().ticks.list_active
            } else {
                cx.product().ticks.sidebar
            };
            let missed = *glyph == Some(PreviewGlyph::MissedCall);
            let ink = if missed {
                cx.theme().danger
            } else {
                inks.preview
            };
            let is_voice = matches!(row.detail, PreviewDetail::Voice { .. });
            let mark = match (&look.picture, glyph) {
                _ if is_voice => None,
                (Some(picture), _) => Some(thumbnail(picture.clone(), row, frame)),
                (None, Some(glyph)) => {
                    Some(frame.icon(icon_for(*glyph), 14., ink).into_any_element())
                }
                (None, None) => None,
            };
            let line = line()
                .when(missed, |el| el.text_color(ink))
                .children(status.map(|status| status_ticks(status, frame.px(14.), ticks, cx)))
                .children(mark)
                // It may shrink: the name is the other person's, and at any
                // length it would push the message out of the row.
                .children(
                    prefix
                        .as_ref()
                        .map(|prefix| parts::one_line().min_w_0().child(format!("{prefix}:"))),
                );
            if let PreviewDetail::Voice { secs, waveform } = &row.detail {
                return line
                    .child(frame.icon(ProductIcon::Mic, 14., inks.preview))
                    .child(wave(waveform, inks.preview, frame))
                    .child(div().flex_shrink_0().child(format_duration(*secs)))
                    .into_any_element();
            }
            line.child(text(body.clone())).into_any_element()
        }
    }
}

fn thumbnail(picture: ImageSource, row: &ChatRow, frame: Frame) -> AnyElement {
    let whole = matches!(&row.detail, PreviewDetail::Picture { whole: true, .. });
    img(picture)
        .debug_selector(|| "chat-row-picture".into())
        .flex_shrink_0()
        .h(frame.px(20.))
        .w(frame.px(if whole { 20. } else { 30. }))
        .when(whole, |el| el.object_fit(gpui::ObjectFit::Contain))
        .when(!whole, |el| el.rounded(frame.px(4.)))
        .into_any_element()
}

/// A voice note's own shape, small.
fn wave(waveform: &[u8], ink: Hsla, frame: Frame) -> Div {
    div()
        .debug_selector(|| "chat-row-wave".into())
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(frame.px(2.))
        .children(resample(Some(waveform), 15).into_iter().map(move |level| {
            div()
                .w(frame.px(2.))
                .h(frame.px(2.5 + f32::from(level) * 0.115))
                .rounded_full()
                .bg(ink)
        }))
}

/// Archive and the menu, in place of the time while the mouse is on the row.
#[expect(clippy::too_many_arguments, reason = "one call, and each is a fact")]
fn buttons(
    menu_of: String,
    archived: bool,
    about: MenuAbout,
    group: SharedString,
    menu_open: bool,
    entity: Entity<WhatsAppApp>,
    frame: Frame,
    cx: &App,
) -> impl IntoElement + use<> {
    let ink = cx.theme().foreground;
    let button = |name: &str, icon: Icon, label: &'static str| {
        Button::new(SharedString::from(format!("{name}-{menu_of}")))
            .ghost()
            .xsmall()
            // Reached by the keyboard they would be two stops in every row.
            .tab_stop(false)
            .accessibility_label(label)
            .tooltip(label)
            .cursor_pointer()
            .w(frame.px(22.))
            .h(frame.px(24.))
            .p_0()
            .child(frame.icon(icon, 16., ink))
    };
    let jid: SharedString = menu_of.clone().into();

    div()
        .id(SharedString::from(format!("chat-buttons-{jid}")))
        .debug_selector({
            let jid = jid.clone();
            move || format!("row-buttons-{jid}")
        })
        .absolute()
        .right(frame.px(6.))
        .top(frame.top(10.))
        .flex()
        .when(!menu_open, |el| {
            el.opacity(0.).group_hover(group, |s| s.opacity(1.))
        })
        // A click here is not one on the row.
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            if archived {
                button(
                    "chat-archive",
                    ProductIcon::ArchiveRestore.into(),
                    crate::tr!(UnarchiveThisChat),
                )
            } else {
                button(
                    "chat-archive",
                    ProductIcon::Archive.into(),
                    crate::tr!(ArchiveThisChat),
                )
            }
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(
                    Box::new(ArchiveChat {
                        jid: jid.clone(),
                        archive: !archived,
                    }),
                    cx,
                );
            }),
        )
        .child(
            button("chat-more", IconName::Ellipsis.into(), crate::tr!(More))
                .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _window, _cx| {
                    chat_menu(menu, &about)
                })
                // The mouse leaves the row for the menu, and the button the
                // menu hangs on stays.
                .on_open_change(move |open, _window, cx| {
                    let open = *open;
                    entity.update(cx, |app, cx| app.set_chat_list_menu(&menu_of, open, cx));
                }),
        )
}

/// What a screen reader says of a row.
fn spoken(row: &ChatRow, muted: bool) -> String {
    let mut said = vec![row.name.clone()];
    said.extend(row.account.as_ref().map(|account| account.name.clone()));
    match &row.preview {
        Preview::Empty => {}
        Preview::Typing(summary) => {
            said.push(crate::i18n::Language::current().typing(summary, row.is_group, true));
        }
        Preview::Draft(draft) => said.push(format!("{} {draft}", crate::tr!(Draft))),
        Preview::Message { prefix, text, .. } => said.push(match prefix {
            Some(prefix) => format!("{prefix}: {text}"),
            None => text.clone(),
        }),
    }
    said.extend(row.timestamp.map(|at| format_full_time(&at)));
    match row.unread {
        Unread::None => {}
        Unread::Count(count) => said.push(format!("{} {count}", crate::tr!(Unread))),
        Unread::Marked => said.push(crate::tr!(Unread).to_owned()),
    }
    if row.pinned {
        said.push(crate::tr!(Pinned).to_owned());
    }
    if muted {
        said.push(crate::tr!(Muted).to_owned());
    }
    said.join(", ")
}

/// Text with the letters that were searched for in the accent colour.
fn marked(text: String, query: &str, cx: &App) -> StyledText {
    let found = found_in(&text, query);
    let style = HighlightStyle {
        color: Some(cx.theme().primary),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    StyledText::new(text).with_highlights(found.into_iter().map(move |range| (range, style)))
}

/// Where `query`, in lower case, stands in `text`, in its bytes.
fn found_in(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() || !contains_ignore_case(text, query) {
        return Vec::new();
    }
    // A letter can become longer or shorter in lower case, so every byte of
    // the lower-case text remembers the letter it came from.
    let mut lower = String::with_capacity(text.len());
    let mut from = Vec::with_capacity(text.len());
    for (at, letter) in text.char_indices() {
        for small in letter.to_lowercase() {
            lower.push(small);
            from.resize(lower.len(), at..at + letter.len_utf8());
        }
    }
    let mut found: Vec<Range<usize>> = Vec::new();
    for (at, hit) in lower.match_indices(query) {
        let range = from[at].start..from[at + hit.len() - 1].end;
        // Two halves of one letter are that letter once.
        if found.last().is_none_or(|last| last.end <= range.start) {
            found.push(range);
        }
    }
    found
}

/// The text from shortly before what was found, if that is far into it: a row
/// shows only the beginning.
fn near(text: &str, query: &str) -> String {
    const BEFORE: usize = 12;
    const FAR: usize = 24;
    let Some(first) = found_in(text, query).into_iter().next() else {
        return text.to_owned();
    };
    let letters = text[..first.start].chars().count();
    if letters <= FAR {
        return text.to_owned();
    }
    let rest: String = text.chars().skip(letters - BEFORE).collect();
    format!("…{}", rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(text: &'a str, query: &str) -> Vec<&'a str> {
        found_in(text, query)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn the_letters_found_are_marked_in_any_case_and_script() {
        assert_eq!(found("Arun", "ar"), ["Ar"]);
        assert_eq!(found("Neighbours of the old harbour", "ar"), ["ar"]);
        assert_eq!(found("Ar ar AR", "ar"), ["Ar", "ar", "AR"]);
        assert_eq!(found("नमस्ते", "नम"), ["नम"]);
        // Longer in lower case than it was.
        assert_eq!(found("İpek", "pek"), ["pek"]);
        assert_eq!(found("Mira", ""), Vec::<&str>::new());
        assert_eq!(found("Mira", "x"), Vec::<&str>::new());
    }

    #[test]
    fn a_message_is_shown_from_near_what_was_found() {
        assert_eq!(
            near("The market opens at ten", "ar"),
            "The market opens at ten"
        );
        let long = format!("{} market opens", "word ".repeat(12));
        let shown = near(&long, "ar");
        assert!(shown.starts_with('…') && shown.contains("market opens"));
        assert!(shown.chars().count() < 40);
    }
}
