//! The panel of emoji, stickers and GIFs: a card over the end of the message
//! box, beside the conversation rather than in place of it.

use super::*;
use crate::components::sticker_packs;
use gpui::Animation;
use gpui::AnimationExt as _;
use gpui_component::menu::{ContextMenuExt as _, PopupMenuItem};

/// The shelf of favourites, which is no pack's id.
const FAVOURITES: &str = ":starred:";
/// The most tiles of one page.
const MOST: usize = 120;
/// Tiles side by side.
const ACROSS: f32 = 5.;

impl InputAreaView {
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn review_picker(&mut self, tab: &str, cx: &mut Context<Self>) {
        let (tab, pack) = tab.split_once(':').unwrap_or((tab, ""));
        self.emoji_open = true;
        self.picker_tab = match tab {
            "stickers" => PickerTab::Stickers,
            "gifs" => PickerTab::Gifs,
            _ => PickerTab::Emoji,
        };
        self.sticker_pack = (!pack.is_empty()).then(|| pack.to_owned().into());
        cx.notify();
    }

    /// The card itself. `box_height` is the message box's, which it stands on.
    pub(super) fn render_picker(
        &self,
        box_height: gpui::Pixels,
        metrics: Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = self.picker_tab;
        let query = self.emoji_search.read(cx).value().to_lowercase();
        let page = match tab {
            PickerTab::Giphy => self.giphy_page(metrics, cx).into_any_element(),
            PickerTab::Emoji => self.render_emoji_page(metrics, cx).into_any_element(),
            PickerTab::Stickers | PickerTab::Gifs => self
                .render_media_page(tab == PickerTab::Stickers, &query, metrics, cx)
                .into_any_element(),
        };
        // What a low window has over the message box, less a header.
        let room = window.viewport_size().height - box_height * 2. - metrics.space_xxl() * 2.;
        let card = div()
            .id("picker-card")
            .debug_selector(|| "picker-card".into())
            .role(gpui::Role::Dialog)
            .aria_label(crate::tr!(EmojiGifsStickers))
            .occlude()
            .w(metrics.scaled(392.))
            .max_w_full()
            .max_h(room.max(metrics.scaled(160.)))
            .overflow_y_scroll()
            .p(metrics.space_md())
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .rounded(metrics.radius_xl())
            .border_1()
            .border_color(cx.theme().border.opacity(0.65))
            .bg(cx.theme().popover.alpha(1.0))
            .text_color(cx.theme().popover_foreground)
            .shadow_lg()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.picker_tabs(metrics, cx))
            .child(crate::motion::swap_in(
                div().child(page),
                gpui::ElementId::Name(format!("picker-page-{}", tab.key()).into()),
            ));
        div()
            .absolute()
            .bottom(gpui::relative(1.))
            .left_0()
            .right_0()
            .mb(metrics.space_md())
            .flex()
            .justify_end()
            .child(card)
    }

    fn show_picker_tab(&mut self, which: PickerTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker_tab != which {
            self.online = Default::default();
            self.emoji_search
                .update(cx, |state, cx| state.set_value("", window, cx));
            window.focus(&self.emoji_search.read(cx).focus_handle(cx), cx);
        }
        self.picker_tab = which;
        let hint = match which {
            PickerTab::Emoji => crate::components::emoji_grid::placeholder(),
            PickerTab::Stickers => crate::tr!(SearchStickers),
            PickerTab::Gifs | PickerTab::Giphy => crate::tr!(SearchGifs),
        };
        self.emoji_search
            .update(cx, |state, cx| state.set_placeholder(hint, window, cx));
        cx.notify();
    }

    fn picker_tabs(&self, metrics: Metrics, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = self.picker_tab;
        let one = |which: PickerTab, label: &'static str, cx: &mut Context<Self>| {
            let selected = tab == which;
            Button::new(("picker-tab", which as usize))
                .label(label)
                .small()
                .ghost()
                .rounded_full()
                .flex_1()
                .role(gpui::Role::Tab)
                .aria_selected(selected)
                .map(|el| {
                    if selected {
                        el.bg(cx.theme().foreground.opacity(0.1))
                            .text_color(cx.theme().foreground)
                    } else {
                        el.text_color(cx.theme().muted_foreground)
                    }
                })
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.show_picker_tab(which, window, cx);
                }))
        };
        div()
            .id("picker-tabs")
            .role(gpui::Role::TabList)
            .flex()
            .gap(metrics.space_xs())
            .child(one(PickerTab::Emoji, crate::tr!(PickerEmoji), cx))
            .child(one(PickerTab::Stickers, crate::tr!(PickerStickers), cx))
            .child(one(PickerTab::Gifs, crate::tr!(PickerGifs), cx))
            .when(crate::platform::giphy::enabled(), |tabs| {
                tabs.child(one(PickerTab::Giphy, "GIPHY", cx))
            })
    }

    fn picker_search(&self, metrics: Metrics, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex()
            .items_center()
            .gap(metrics.space_sm())
            .child(
                div()
                    .flex_1()
                    .child(crate::components::controls::search_field_on_page(
                        &self.emoji_search,
                        cx,
                    )),
            )
            .child(
                Button::new("emoji-close")
                    .icon(IconName::Close)
                    .ghost()
                    .accessibility_label(crate::tr!(Close))
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.close_picker(window, cx);
                    })),
            )
    }

    /// One picture for each shelf of stickers, in a row that scrolls.
    fn sticker_shelves(
        &self,
        builtin: &[PickerMedia],
        own: &[sticker_packs::UserShelf],
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let side = metrics.scaled(36.);
        let shelf = self.sticker_pack.clone();
        let one = |pack: Option<gpui::SharedString>,
                   label: gpui::SharedString,
                   face: gpui::AnyElement,
                   cx: &mut Context<Self>| {
            let selected = shelf == pack;
            Button::new(gpui::SharedString::from(format!(
                "shelf-{}",
                pack.as_deref().unwrap_or("recent")
            )))
            .ghost()
            .flex_none()
            .size(side)
            .p_0()
            .rounded(metrics.radius_md())
            .tooltip(label.clone())
            .accessibility_label(label)
            .toggled(selected)
            .when(selected, |el| el.bg(cx.theme().foreground.opacity(0.12)))
            .child(face)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.sticker_pack = pack.clone();
                view.emoji_search
                    .update(cx, |state, cx| state.set_value("", window, cx));
                cx.notify();
            }))
        };
        let icon = |icon: Icon| icon.size(metrics.icon()).into_any_element();
        let cover = |image: std::sync::Arc<gpui::Image>| {
            gpui::img(image)
                .size(side - metrics.space_sm())
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element()
        };
        let mut row = div()
            .id("sticker-shelves")
            .flex()
            .items_center()
            .gap(metrics.space_xs())
            .overflow_x_scroll()
            .child(one(
                None,
                crate::tr!(GalleryRecent).into(),
                icon(Icon::new(ProductIcon::Clock)),
                cx,
            ))
            .child(one(
                Some(FAVOURITES.into()),
                crate::tr!(GalleryFavourites).into(),
                icon(Icon::new(IconName::Star)),
                cx,
            ));
        for shelf in own {
            if let Some(first) = shelf.tiles.first() {
                row = row.child(one(
                    Some(shelf.id.clone()),
                    shelf.title.clone(),
                    cover(first.image.clone()),
                    cx,
                ));
            }
        }
        for (pack, label) in sticker_packs::PACKS {
            let first = builtin.iter().find(|item| {
                item.builtin
                    .as_deref()
                    .is_some_and(|name| sticker_packs::pack_of(name) == pack)
            });
            if let Some(first) = first {
                row = row.child(one(
                    Some(pack.into()),
                    label.into(),
                    cover(first.image.clone()),
                    cx,
                ));
            }
        }
        row.child(
            Button::new("shelf-add")
                .debug_selector(|| "sticker-add".into())
                .ghost()
                .flex_none()
                .size(side)
                .p_0()
                .rounded(metrics.radius_md())
                .tooltip(crate::tr!(StickerPacks))
                .accessibility_label(crate::tr!(StickerPacks))
                .icon(IconName::Plus)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(InputAreaEvent::ImportStickers))),
        )
    }

    /// Stickers, or the GIFs already in the account's chats, as tiles.
    fn render_media_page(
        &self,
        stickers: bool,
        query: &str,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (mut packs, own) = if stickers {
            (sticker_packs::tiles(), sticker_packs::user_shelves())
        } else {
            Default::default()
        };
        let shelves = stickers.then(|| self.sticker_shelves(&packs, &own, metrics, cx));
        packs.extend(own.iter().flat_map(|shelf| shelf.tiles.iter().cloned()));
        let liked = crate::labs::current().favourite_stickers;
        for item in &mut packs {
            item.favourite = item
                .builtin
                .as_ref()
                .is_some_and(|name| liked.contains(name));
        }
        // A pack that was removed while its shelf was open.
        let shelf = self.sticker_pack.clone().filter(|shelf| {
            shelf == FAVOURITES
                || sticker_packs::PACKS.iter().any(|(pack, _)| shelf == pack)
                || own.iter().any(|pack| pack.id == *shelf)
        });
        let title: gpui::SharedString = match shelf.as_deref() {
            None => crate::tr!(GalleryRecent).into(),
            Some(FAVOURITES) => crate::tr!(GalleryFavourites).into(),
            Some(pack) => sticker_packs::PACKS
                .iter()
                .find(|(id, _)| *id == pack)
                .map(|(_, title)| gpui::SharedString::from(*title))
                .or_else(|| {
                    own.iter()
                        .find(|shelf| shelf.id == pack)
                        .map(|shelf| shelf.title.clone())
                })
                .unwrap_or_default(),
        };
        let from_chats = self
            .recent_media
            .iter()
            .filter(|item| item.sticker == stickers);
        // A search looks through every pack and your chats at once; without
        // one, the shelf that was picked.
        let tiles: Vec<&PickerMedia> = if !query.is_empty() {
            packs
                .iter()
                .chain(from_chats)
                .filter(|item| item.label.to_lowercase().contains(query))
                .take(MOST)
                .collect()
        } else if !stickers {
            from_chats.take(MOST).collect()
        } else {
            match shelf.as_deref() {
                Some(FAVOURITES) => packs
                    .iter()
                    .chain(from_chats)
                    .filter(|item| item.favourite)
                    .take(MOST)
                    .collect(),
                Some(pack) => packs
                    .iter()
                    .filter(|item| {
                        item.builtin.as_deref().map(sticker_packs::pack_of) == Some(pack)
                    })
                    .collect(),
                None => from_chats.take(MOST).collect(),
            }
        };
        let empty = tiles.is_empty().then(|| {
            if !query.is_empty() {
                crate::tr!(NoMatches)
            } else if stickers && shelf.as_deref() == Some(FAVOURITES) {
                crate::tr!(FavouriteStickersHint)
            } else if stickers {
                crate::tr!(RecentStickersHint)
            } else {
                crate::tr!(GifPickerEmpty)
            }
        });
        // Keyed by what is showing, so a new search replays the arrival.
        let round = format!(
            "{}-{}-{query}",
            if stickers { "s" } else { "g" },
            shelf.as_deref().unwrap_or("chats")
        );
        let tiles: Vec<_> = tiles
            .into_iter()
            .enumerate()
            .map(|(index, item)| self.picker_tile(&round, index, item, metrics, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .child(self.picker_search(metrics, cx))
            .children(shelves)
            .when(stickers && query.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().muted_foreground)
                                .child(title),
                        )
                        .child(
                            Button::new("sticker-create")
                                .label(crate::tr!(CreateSticker))
                                .icon(ProductIcon::Sticker)
                                .xsmall()
                                .ghost()
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(InputAreaEvent::CreateSticker);
                                })),
                        ),
                )
            })
            .child(
                div()
                    .id(gpui::SharedString::from(format!("picker-tiles-{round}")))
                    .h(metrics.scaled(264.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .children(tiles)
                    .children(empty.map(|empty| {
                        div()
                            .w_full()
                            .p(metrics.space_md())
                            .text_size(metrics.text_small())
                            .text_color(cx.theme().muted_foreground)
                            .child(empty)
                    })),
            )
    }

    fn picker_tile(
        &self,
        round: &str,
        index: usize,
        item: &PickerMedia,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let which = item.builtin.clone().map_or_else(
            || PickerSticker::Message {
                chat_jid: item.chat_jid.clone(),
                message_id: item.message_id.clone(),
            },
            PickerSticker::Pack,
        );
        let label: gpui::SharedString = item.label.clone().into();
        let hover = cx.theme().foreground.opacity(0.08);
        let send = which.clone();
        let group: gpui::SharedString = format!("picker-tile-{round}-{index}").into();
        let tile = div()
            .id(gpui::ElementId::Name(
                format!("picker-{round}-{}", item.message_id).into(),
            ))
            .group(group.clone())
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .focusable()
            .tab_index(0)
            .size_full()
            .p(metrics.space_xs())
            .rounded(metrics.radius_lg())
            .cursor_pointer()
            .relative()
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.bg(hover))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                cx.emit(match &send {
                    PickerSticker::Pack(name) => InputAreaEvent::SendBuiltinSticker(name.clone()),
                    PickerSticker::Message {
                        chat_jid,
                        message_id,
                    } => InputAreaEvent::SendExisting {
                        chat_jid: chat_jid.clone(),
                        message_id: message_id.clone(),
                    },
                });
                view.close_picker(window, cx);
            }))
            .child(
                gpui::img(item.image.clone())
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain)
                    .rounded(metrics.radius_md()),
            )
            .when(item.sticker, |tile| {
                tile.child(self.favourite_star(index, &group, item.favourite, &which, metrics, cx))
            });
        let jiggle = crate::motion::travel(metrics.space_xs());
        let tile = if cx.reduce_motion() || jiggle == gpui::Pixels::ZERO {
            tile.into_any_element()
        } else {
            tile.with_animation(
                gpui::ElementId::Name(format!("arrive-{round}-{index}").into()),
                Animation::new(crate::motion::duration(Duration::from_millis(
                    140 + (index as u64 % 10) * 18,
                )))
                .with_easing(gpui::ease_out_quint()),
                |el, t| el.opacity(0.2 + 0.8 * t),
            )
            .into_any_element()
        };
        let place = div()
            .id(gpui::SharedString::from(format!("place-{round}-{index}")))
            .w(gpui::relative(1. / ACROSS))
            .h(metrics.scaled(72.))
            .child(tile);
        // Only the person's own packs can lose one.
        let name = match which {
            PickerSticker::Pack(name) if name.starts_with("user/") => name,
            _ => return place.into_any_element(),
        };
        let view = cx.weak_entity();
        place
            .context_menu(move |menu, _, _| {
                let (view, name) = (view.clone(), name.clone());
                menu.item(
                    PopupMenuItem::new(crate::tr!(Remove))
                        .icon(ProductIcon::Trash)
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |_, cx| {
                                cx.emit(InputAreaEvent::RemoveSticker(name.clone()));
                            });
                        }),
                )
            })
            .into_any_element()
    }

    /// In the corner of a tile: always on a favourite, and on the others while
    /// the pointer is there.
    fn favourite_star(
        &self,
        index: usize,
        group: &gpui::SharedString,
        favourite: bool,
        which: &PickerSticker,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let which = which.clone();
        let label = if favourite {
            crate::tr!(Unstar)
        } else {
            crate::tr!(Star)
        };
        div()
            .absolute()
            .top_0()
            .right_0()
            .when(!favourite, |el| {
                el.invisible()
                    .group_hover(group.clone(), |style| style.visible())
            })
            .child(
                Button::new(("sticker-star", index))
                    .ghost()
                    .size(metrics.scaled(22.))
                    .p_0()
                    .rounded_full()
                    .bg(cx.theme().popover.opacity(0.85))
                    .tooltip(label)
                    .accessibility_label(label)
                    .toggled(favourite)
                    .child(
                        Icon::new(if favourite {
                            IconName::StarFill
                        } else {
                            IconName::Star
                        })
                        .size(metrics.scaled(13.))
                        .text_color(if favourite {
                            cx.theme().yellow
                        } else {
                            cx.theme().muted_foreground
                        }),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(InputAreaEvent::FavouriteSticker(which.clone()));
                    })),
            )
    }

    fn render_emoji_page(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity();
        let query = self.emoji_search.read(cx).value();
        let dismiss = entity.clone();
        crate::components::emoji_grid::grid(
            "composer-grid",
            &query,
            self.emoji_search.clone(),
            metrics,
            cx,
            move |emoji, window, cx| {
                entity.update(cx, |view, cx| {
                    view.input.update(cx, |state, cx| {
                        state.replace_text_in_range(None, emoji, window, cx)
                    });
                    crate::components::emoji_grid::record(emoji);
                    // The search keeps the keyboard while it is being typed
                    // in, so that several can be picked one after another.
                    cx.notify();
                });
            },
            move |window, cx| {
                dismiss.update(cx, |view, cx| {
                    view.close_picker(window, cx);
                })
            },
        )
    }
}
