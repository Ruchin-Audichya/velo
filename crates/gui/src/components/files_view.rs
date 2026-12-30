//! A searchable, paginated view of the client's categorized downloads.

use crate::theme::liquid_glass::LiquidSurface as _;
use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _};

use crate::app::WhatsAppApp;
use crate::components::controls::{filter_tab, search_field_on_page, tab_row};
use crate::platform::files::{self, Category, Entry};
use crate::theme::ActiveProductTheme as _;
use chrono::TimeZone as _;

pub struct FilesView {
    owner: WeakEntity<WhatsAppApp>,
    search: Entity<InputState>,
    /// Documents shared in any chat whose name matches the search, from the
    /// daemon's trigram index: found whether or not they were downloaded.
    shared: Vec<SharedFile>,
    /// Bumped by every keystroke, so a slower, older answer never replaces
    /// a newer one.
    search_generation: u64,
    entries: Vec<Entry>,
    category: Category,
    sort: usize,
    visible: usize,
    page: usize,
    loading: bool,
    refresh_pending: bool,
    error: Option<String>,
    /// Showing the Media grid rather than files.
    media: bool,
    /// Small previews read from the media cache for tiles whose photo is not
    /// downloaded, by message id; `None` once read and found missing.
    previews: std::collections::HashMap<String, Option<std::sync::Arc<gpui::Image>>>,
    reading_previews: bool,
    /// Which kind the Media grid shows: None for all.
    media_kind: Option<velo_core::MediaType>,
    /// Thumbnail size: 0 small, 1 medium, 2 large.
    tile_size: u8,
}

/// One document from the index, with the chat it was shared in.
struct SharedFile {
    found: velo_ipc::FileMatch,
    chat_name: String,
}

impl FilesView {
    pub fn new(
        owner: WeakEntity<WhatsAppApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(crate::tr!(SearchMediaHub)));
        cx.subscribe(&search, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.visible = 100;
                view.page = 0;
                view.search_shared(cx);
                cx.notify();
            }
        })
        .detach();
        if let Some(app) = owner.upgrade() {
            cx.observe(&app, |_, app, cx| {
                if app.read(cx).files_open {
                    cx.notify();
                }
            })
            .detach();
        }
        let mut view = Self {
            owner,
            search,
            shared: Vec::new(),
            search_generation: 0,
            entries: Vec::new(),
            category: Category::All,
            sort: 0,
            visible: 100,
            page: 0,
            loading: false,
            refresh_pending: false,
            error: None,
            media: true,
            previews: std::collections::HashMap::new(),
            reading_previews: false,
            media_kind: None,
            tile_size: 1,
        };
        #[cfg(test)]
        if std::env::var_os("VELO_REVIEW_GALLERY").is_some() {
            view.media = std::env::var_os("VELO_REVIEW_DOWNLOADS").is_none();
            for (name, size, category) in [
                ("Coastline.jpg", 3250000, Category::Images),
                ("Launch reel.mp4", 28540932, Category::Videos),
                ("Orchid study.jpg", 703212, Category::Images),
            ] {
                view.entries.push(Entry {
                    name: name.into(),
                    size,
                    category,
                    path: name.into(),
                    modified: None,
                });
            }
            return view;
        }
        view.refresh(cx);
        view.search_shared(cx);
        view
    }

    /// Query the index for what is typed, a moment after typing stops.
    fn search_shared(&mut self, cx: &mut Context<Self>) {
        self.search_generation += 1;
        let generation = self.search_generation;
        let query = self.search.read(cx).value().trim().to_string();
        let owner = self.owner.clone();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(120))
                .await;
            let current = view
                .read_with(cx, |view, _| view.search_generation == generation)
                .unwrap_or(false);
            if !current {
                return;
            }
            let Some(request) = owner
                .read_with(cx, |app, _| app.search_files_request(query, 100))
                .ok()
                .flatten()
            else {
                return;
            };
            let Ok(Ok(found)) = request.await else {
                return;
            };
            let shared: Vec<SharedFile> = owner
                .read_with(cx, |app, _| {
                    found
                        .into_iter()
                        .map(|found| SharedFile {
                            chat_name: app
                                .chat_named(&found.chat_jid)
                                .map(|chat| chat.name.clone())
                                .filter(|name| !name.trim().is_empty())
                                .unwrap_or_else(|| crate::tr!(AChat).into()),
                            found,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let _ = view.update(cx, |view, cx| {
                if view.search_generation == generation {
                    view.shared = shared;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.refresh_pending = true;
            return;
        }
        self.loading = true;
        self.error = None;
        let owner = self.owner.clone();
        cx.spawn(async move |entity, cx| {
            let exports = owner
                .read_with(cx, |app, _| app.recent_exports.clone())
                .unwrap_or_default();
            let result = cx
                .background_spawn(async move {
                    files::scan().map(|mut entries| {
                        files::include_exports(&mut entries, exports);
                        entries
                    })
                })
                .await;
            let _ = entity.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(entries) => view.entries = entries,
                    Err(error) => view.error = Some(error),
                }
                if std::mem::take(&mut view.refresh_pending) {
                    view.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for FilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = cx.product().metrics;
        if self.media {
            return self.render_media(window, cx).into_any_element();
        }
        let query = self.search.read(cx).value().to_lowercase();
        let mut entries: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| {
                (self.category == Category::All || self.category == entry.category)
                    && entry.name.to_lowercase().contains(&query)
            })
            .collect();
        match self.sort {
            1 => entries.sort_by_cached_key(|entry| entry.name.to_lowercase()),
            2 => entries.sort_by(|a, b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
            _ => entries.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name))),
        }
        let count = entries.len();
        let total = files::size_label(entries.iter().map(|e| e.size).sum());
        let mut transfers = self
            .owner
            .upgrade()
            .map(|app| app.read(cx).active_downloads(app.clone(), cx))
            .unwrap_or_default();
        let size: u64 = entries.iter().map(|e| e.size).sum();
        let bins = Category::ALL
            .into_iter()
            .skip(1)
            .enumerate()
            .filter_map(|(i, category)| {
                let bytes: u64 = entries
                    .iter()
                    .filter(|e| e.category == category)
                    .map(|e| e.size)
                    .sum();
                (bytes > 0).then(|| {
                    (
                        category,
                        bytes,
                        cx.product().speaker(&format!("file-type-{i}")),
                    )
                })
            })
            .collect::<Vec<_>>();
        let summary = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(metrics.space_sm())
            .p(metrics.space_lg())
            .rounded(metrics.radius_xl())
            .bg(linear_gradient(
                105.,
                linear_color_stop(cx.theme().primary.opacity(0.14), 0.),
                linear_color_stop(cx.theme().success.opacity(0.07), 1.),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(metrics.text_title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(total),
                    )
                    .child(
                        div()
                            .text_size(metrics.text_secondary())
                            .child(crate::tr!(downloaded_files, count)),
                    ),
            )
            .when(size > 0, |card| {
                card.child(
                    div()
                        .w_full()
                        .rounded_full()
                        .overflow_hidden()
                        .flex()
                        .h(metrics.space_sm())
                        .children(bins.iter().map(|(_, bytes, color)| {
                            div()
                                .h_full()
                                .w(relative(*bytes as f32 / size as f32))
                                .bg(*color)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(metrics.space_lg())
                        .children(bins.iter().map(|(category, bytes, color)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(metrics.space_xs())
                                .text_size(metrics.text_small())
                                .child(div().size(metrics.space_sm()).rounded_full().bg(*color))
                                .child(format!(
                                    "{}  {}",
                                    category.label(),
                                    files::size_label(*bytes)
                                ))
                        })),
                )
            });
        let rows = entries
            .into_iter()
            .take(self.visible)
            .map(|entry| {
                let open = entry.path.clone();
                let reveal = entry.path.clone();
                let key = entry.path.to_string_lossy().into_owned();
                let name = entry.name.clone();
                let detail = format!(
                    "{} · {}",
                    entry.category.label(),
                    files::size_label(entry.size)
                );
                // The same coloured type tile the chat's own Files panel and
                // document bubbles use, so a spreadsheet looks like one here
                // too, instead of every file being the same grey page.
                let kind = match entry.category {
                    Category::Images => crate::components::file_badge::FileKind::Image,
                    Category::Videos => crate::components::file_badge::FileKind::Video,
                    Category::Audio => crate::components::file_badge::FileKind::Audio,
                    Category::Stickers => crate::components::file_badge::FileKind::Sticker,
                    _ => crate::components::file_badge::FileKind::Document,
                };
                let label = crate::components::file_badge::extension_label(&entry.name, "");
                let hover = cx.theme().list_hover;
                div()
                    .id(SharedString::from(key.clone()))
                    .flex()
                    .items_center()
                    .gap(metrics.space_lg())
                    .flex_shrink_0()
                    .bg(cx.theme().secondary.opacity(0.58))
                    .h(metrics.chat_row_height())
                    .px(metrics.space_lg())
                    .rounded(metrics.radius_lg())
                    .hover(move |style| style.bg(hover))
                    .child(crate::components::file_badge::file_badge(
                        kind,
                        label.as_deref(),
                        metrics.avatar_row(),
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(name))
                            .child(
                                div()
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(detail),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("open-{key}")))
                            .icon(IconName::ExternalLink)
                            .tooltip(crate::tr!(Open))
                            .ghost()
                            .small()
                            .on_click(move |_, _, cx| {
                                crate::platform::pdf::open(&open, cx);
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("reveal-{key}")))
                            .icon(IconName::FolderOpen)
                            .tooltip(crate::tr!(RevealInFolder))
                            .ghost()
                            .small()
                            .on_click(move |_, _, cx| {
                                cx.reveal_path(&reveal);
                            }),
                    )
            })
            .collect::<Vec<_>>();

        // Documents from the index: everything shared in any chat, which the
        // downloads folder alone cannot list. Shown for All and Documents,
        // the two filters a document belongs to.
        let show_shared = matches!(self.category, Category::All | Category::Documents);
        let shared_rows: Vec<AnyElement> = if show_shared {
            let labs = crate::labs::current();
            self.shared
                .iter()
                .filter(|item| !labs.is_hidden(&item.found.chat_jid))
                .enumerate()
                .map(|(index, item)| {
                    let found = &item.found;
                    let label = crate::components::file_badge::extension_label(
                        &found.file_name,
                        found.mime.as_deref().unwrap_or(""),
                    );
                    let when = chrono::Local
                        .timestamp_millis_opt(found.timestamp_ms)
                        .single()
                        .map(|time| crate::utils::day_month_year(time.date_naive()))
                        .unwrap_or_default();
                    let mut detail = format!("{} · {when}", item.chat_name);
                    if let Some(size) = found.size {
                        detail.push_str(&format!(" · {}", files::size_label(size)));
                    }
                    let owner = self.owner.clone();
                    let chat = found.chat_jid.clone();
                    let message = found.msg_id.clone();
                    let hover = cx.theme().list_hover;
                    div()
                        .id(("shared-file", index))
                        .flex()
                        .items_center()
                        .gap(metrics.space_lg())
                        .h(metrics.chat_row_height())
                        .px(metrics.space_lg())
                        .rounded(metrics.radius_lg())
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .on_click(move |_, window, cx| {
                            let chat = chat.clone();
                            let message = message.clone();
                            let _ = owner.update(cx, |app, cx| {
                                app.files_open = false;
                                app.open_search_hit(chat, message, window, cx);
                            });
                        })
                        .child(crate::components::file_badge::file_badge(
                            crate::components::file_badge::FileKind::Document,
                            label.as_deref(),
                            metrics.avatar_row(),
                            cx,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(found.file_name.clone()))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(metrics.text_small())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(detail),
                                ),
                        )
                        .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };
        let searching = !self.search.read(cx).value().trim().is_empty();
        let shared_heading = if searching {
            crate::tr!(InYourChats)
        } else {
            crate::tr!(RecentlyShared)
        };
        let section = |label: String| {
            div()
                .pt(metrics.space_md())
                .pb(metrics.space_xs())
                .px(metrics.space_lg())
                .text_size(metrics.text_small())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(label)
                .into_any_element()
        };
        let mut list: Vec<AnyElement> = Vec::new();
        if !rows.is_empty() {
            list.push(section(crate::tr!(SavedFiles).into()));
            list.extend(rows.into_iter().map(IntoElement::into_any_element));
        }
        if !shared_rows.is_empty() {
            list.push(section(format!("{shared_heading} · {}", shared_rows.len())));
            list.extend(shared_rows);
        }
        if !transfers.is_empty() {
            transfers.insert(0, section(crate::tr!(transfers_count, transfers.len())));
            transfers.append(&mut list);
            list = transfers;
        }
        let nothing = list.is_empty();

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .px(metrics.space_xl())
            .pb(metrics.space_lg())
            .glass_page(cx.theme().background, cx)
            .text_color(cx.theme().foreground)
            // The rail is the way back, as on every other screen.
            .child(
                div()
                    .h(metrics.sidebar_header_height())
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(self.mode_tabs(cx))
                    .child(
                        div()
                            .flex()
                            .gap(metrics.space_xs())
                            .child(
                                Button::new("files-folder")
                                    .icon(IconName::FolderOpen)
                                    .tooltip(crate::tr!(OpenDownloadsFolder))
                                    .ghost()
                                    .small()
                                    .on_click(|_, _, cx| {
                                        if let Ok(path) = files::downloads() {
                                            cx.open_with_system(&path);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("files-refresh")
                                    .icon(IconName::Redo)
                                    .tooltip(crate::tr!(GroupRefresh))
                                    .ghost()
                                    .small()
                                    .disabled(self.loading)
                                    .on_click(cx.listener(|view, _, _, cx| view.refresh(cx))),
                            ),
                    ),
            )
            .child(search_field_on_page(&self.search, cx))
            .child(
                tab_row(metrics).children(Category::ALL.into_iter().map(|category| {
                    filter_tab(
                        category.label(),
                        category.label(),
                        self.category == category,
                        cx,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.category = category;
                        view.visible = 100;
                        view.page = 0;
                        cx.notify();
                    }))
                })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr!(SortActivity)),
                    )
                    .child(
                        Button::new("files-sort")
                            .label(
                                [
                                    crate::tr!(NewestFirst),
                                    crate::tr!(NameAToZ),
                                    crate::tr!(LargestFirst),
                                ][self.sort],
                            )
                            .ghost()
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.sort = (view.sort + 1) % 3;
                                cx.notify();
                            })),
                    ),
            )
            .children(
                self.error
                    .clone()
                    .map(|error| div().text_color(cx.theme().danger).child(error)),
            )
            .when(self.loading, |view| {
                view.child(crate::tr!(LoadingDownloads))
            })
            .when(nothing && !self.loading && self.error.is_none(), |view| {
                view.child(
                    div()
                        .px(metrics.space_lg())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(NoFilesMatchHub)),
                )
            })
            .child(
                div()
                    .id("files-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(metrics.space_xs())
                    .child(summary)
                    .children(list)
                    .when(count > self.visible, |list| {
                        list.child(
                            Button::new("files-more")
                                .label(crate::tr!(ShowMore))
                                .outline()
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.visible += 100;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}

impl FilesView {
    /// Media | Files, where the title was: the two halves of this screen.
    fn mode_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let metrics = cx.product().metrics;
        div()
            .flex()
            .items_center()
            .p(metrics.space_xxs())
            .rounded_full()
            .bg(cx.theme().secondary)
            .children(
                [(true, crate::tr!(Gallery)), (false, crate::tr!(Downloads))]
                    .into_iter()
                    .map(|(media, label)| {
                        filter_tab(label, label, self.media == media, cx).on_click(cx.listener(
                            move |view, _, _, cx| {
                                view.media = media;
                                view.visible = 100;
                                view.page = 0;
                                cx.notify();
                            },
                        ))
                    }),
            )
    }

    /// Photos, videos and stickers from every chat, newest first, as a grid.
    fn render_media(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let metrics = cx.product().metrics;
        let query = self.search.read(cx).value().to_string();
        let kind = self.media_kind.clone();
        const PAGE: usize = 36;
        let (tiles, total) = self
            .owner
            .upgrade()
            .map(|app| {
                app.read(cx)
                    .media_hub(&query, kind.as_ref(), self.page, PAGE, cx)
            })
            .unwrap_or_default();
        let more = (self.page + 1) * PAGE < total;
        let first = self.page * PAGE + 1;
        let last = self.page * PAGE + tiles.len();
        self.read_missing_previews(&tiles, cx);
        let empty = tiles.is_empty();
        let tile = metrics.avatar_row() * [2.6, 3.6, 4.8][usize::from(self.tile_size.min(2))];
        let scrim = crate::components::parts::scrim(cx);
        let on_scrim = crate::components::parts::on_scrim(cx);
        let secondary = cx.theme().secondary;
        let owner = self.owner.clone();
        let paging = div()
            .flex()
            .items_center()
            .gap(metrics.space_sm())
            .text_color(cx.theme().muted_foreground)
            .when(self.page > 0, |e| {
                e.child(
                    Button::new("newer")
                        .ghost()
                        .small()
                        .icon(IconName::ChevronLeft)
                        .tooltip(crate::tr!(NewerMedia))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.page = v.page.saturating_sub(1);
                            cx.notify();
                        })),
                )
            })
            .child(if self.page == 0 && !more {
                crate::tr!(items_count, total)
            } else if tiles.is_empty() {
                crate::tr!(EndOfGallery).into()
            } else {
                crate::tr!(range_of, first, last, total)
            })
            .when(more, |e| {
                e.child(
                    Button::new("older")
                        .ghost()
                        .small()
                        .icon(IconName::ChevronRight)
                        .tooltip(crate::tr!(OlderMedia))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.page += 1;
                            cx.notify();
                        })),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .px(metrics.space_xl())
            .pb(metrics.space_lg())
            .glass_page(cx.theme().background,cx)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .h(metrics.sidebar_header_height())
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between().child(self.mode_tabs(cx)).child(paging),
            )
            .child(search_field_on_page(&self.search, cx))
            .child({
                let current = self.media_kind.clone();
                let size = self.tile_size;
                let chip = |id: String, label: &'static str, on: bool, cx: &App| {
                    filter_tab(SharedString::from(id), label, on, cx)
                };
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(metrics.space_md())
                    .child(tab_row(metrics).children(
                        [
                            (None, crate::tr!(AllMedia)),
                            (Some(velo_core::MediaType::Image), crate::tr!(Photos)),
                            (Some(velo_core::MediaType::Video), crate::tr!(AutoDownloadVideos)),
                            (Some(velo_core::MediaType::Sticker), crate::tr!(PickerStickers)),
                        ]
                        .into_iter()
                        .map(|(kind, label)| {
                            let on = current == kind;
                            chip(format!("hub-kind-{label}"), label, on, cx).on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.media_kind = kind.clone(); view.page=0;
                                    cx.notify();
                                },
                            ))
                        }),
                    ))
                    .child(tab_row(metrics).children(
                        [(0u8, "S"), (1, "M"), (2, "L")].into_iter().map(|(value, label)| {
                            chip(format!("hub-size-{value}"), label, size == value, cx).on_click(
                                cx.listener(move |view, _, _, cx| {
                                    view.tile_size = value;
                                    cx.notify();
                                }),
                            )
                        }),
                    ))
            })
            .when(empty, |view| {
                view.child(
                    div()
                        .px(metrics.space_lg())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(NoMediaLoaded)),
                )
            })
            .child(
                div()
                    .id(("media-hub-grid",self.page))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children({
                        let now = velo_core::clock::now_utc();
                        let mut sections: Vec<(String, Vec<crate::app::media_ctl::HubTile>)> = Vec::new();
                        for item in tiles {
                            let heading = crate::app::media_ctl::date_group(item.at, now);
                            match sections.last_mut() {
                                Some((last, items)) if *last == heading => items.push(item),
                                _ => sections.push((heading, vec![item])),
                            }
                        }
                        let muted = cx.theme().muted_foreground;
                        sections.into_iter().map(move |(heading, items)| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(metrics.space_sm())
                                .pb(metrics.space_lg())
                                .child(
                                    div()
                                        .pt(metrics.space_md())
                                        .text_size(metrics.text_secondary())
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(muted)
                                        .child(format!("{heading}  ·  {}",items.len())),
                                )
                                .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(metrics.space_sm())
                            .children(items.into_iter().map(|item| {
                                let owner = owner.clone();
                                let id = item.message_id.clone();
                                let jid = item.chat_jid.clone();
                                let source = item.source.or_else(|| {
                                    self.previews
                                        .get(item.preview_key.as_ref()?)
                                        .cloned()
                                        .flatten()
                                        .map(ImageSource::Image)
                                });
                                let picture = match source {
                                    Some(source) => img(source)
                                        .size(tile)
                                        .object_fit(ObjectFit::Cover)
                                        .into_any_element(),
                                    None => div()
                                        .size(tile)
                                        .bg(secondary)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            gpui_component::Icon::new(if item.video {
                                                crate::components::ProductIcon::Video
                                            } else {
                                                crate::components::ProductIcon::Image
                                            })
                                            .size(metrics.icon_media())
                                            .text_color(cx.theme().muted_foreground),
                                        )
                                        .into_any_element(),
                                };
                                div()
                                    .id(SharedString::from(format!("hub-{}-{}", item.chat_jid, item.message_id)))
                                    .relative()
                                    .size(tile)
                                    .rounded(metrics.radius_lg())
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .hover(|tile| tile.opacity(0.88))
                                    .child(picture)
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .right_0()
                                            .px(metrics.space_sm())
                                            .py(metrics.space_sm())
                                            .bg(linear_gradient(180.,linear_color_stop(scrim.opacity(0.36),0.),linear_color_stop(scrim.opacity(0.94),1.)))
                                            .text_size(metrics.text_small())
                                            .text_color(on_scrim)
                                            .truncate()
                                            .child(item.chat_name.clone()),
                                    )
                                    .child({
                                        let owner=owner.clone();
                                        let jid=jid.clone();
                                        let id=id.clone();
                                        div().absolute().top(metrics.space_sm()).left(metrics.space_sm()).rounded_full().bg(scrim.opacity(0.76))
                                            .child(Button::new("save-photo").icon(crate::components::ProductIcon::Download).ghost().small()
                                                .text_color(on_scrim).rounded(metrics.radius_xl()).tooltip(crate::tr!(DownloadToFolder)).accessibility_label(crate::tr!(DownloadToFolder))
                                                .on_click(move|_,_,cx|{
                                                    cx.stop_propagation();
                                                    if let Some(app)=owner.upgrade(){app.update(cx,|app,cx|app.save_tile(&jid,&id,cx));}
                                                }))
                                    })
                                    .when(item.video, |tile| {
                                        tile.child(
                                            div()
                                                .absolute()
                                                .top(metrics.space_sm())
                                                .right(metrics.space_sm())
                                                .size(metrics.space_xxl())
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded_full()
                                                .bg(scrim.opacity(0.76))
                                                .child(
                                                    gpui_component::Icon::new(crate::components::ProductIcon::Play)
                                                        .size(metrics.icon_small())
                                                        .text_color(on_scrim),
                                                ),
                                        )
                                    })
                                    .on_click(move |_, window, cx| {
                                        let (jid, id) = (jid.clone(), id.clone());
                                        if let Some(app) = owner.upgrade() {
                                            app.update(cx, |app, cx| {
                                                app.files_open=false; app.open_search_hit(jid, id.clone(), window, cx);
                                                app.open_media_viewer(&id, window, cx);
                                            });
                                        }
                                    })
                            })),
                    )
                                .into_any_element()
                        })
                    })
                    ,
            )
    }
}

impl FilesView {
    /// Read, off the UI thread, the cached previews of tiles that have no
    /// picture in hand yet, a batch at a time.
    fn read_missing_previews(
        &mut self,
        tiles: &[crate::app::media_ctl::HubTile],
        cx: &mut Context<Self>,
    ) {
        let keep: std::collections::HashSet<_> = tiles
            .iter()
            .filter_map(|t| t.preview_key.as_ref())
            .collect();
        self.previews.retain(|key, _| keep.contains(key));
        if self.reading_previews {
            return;
        }
        let wanted: Vec<(String, String)> = tiles
            .iter()
            .filter(|tile| {
                tile.source.is_none()
                    && tile
                        .preview_key
                        .as_ref()
                        .is_some_and(|k| !self.previews.contains_key(k))
            })
            .filter_map(|tile| Some((tile.preview_key.clone()?, tile.preview_key.clone()?)))
            .take(48)
            .collect();
        if wanted.is_empty() {
            return;
        }
        let Some(cache) = self
            .owner
            .upgrade()
            .and_then(|app| app.read(cx).media_cache())
        else {
            return;
        };
        self.reading_previews = true;
        let task = cx.background_spawn(async move {
            wanted
                .into_iter()
                .map(|(id, key)| {
                    let image = cache.read(&key).ok().and_then(|bytes| {
                        let format = match bytes.get(..4) {
                            Some([0x89, b'P', b'N', b'G']) => ImageFormat::Png,
                            Some([b'R', b'I', b'F', b'F']) => ImageFormat::Webp,
                            _ => ImageFormat::Jpeg,
                        };
                        (!bytes.is_empty())
                            .then(|| std::sync::Arc::new(Image::from_bytes(format, bytes.to_vec())))
                    });
                    (id, image)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |view: WeakEntity<Self>, cx| {
            let read = task.await;
            let _ = view.update(cx, |view, cx| {
                view.previews.extend(read);
                view.reading_previews = false;
                cx.notify();
            });
        })
        .detach();
    }
}
