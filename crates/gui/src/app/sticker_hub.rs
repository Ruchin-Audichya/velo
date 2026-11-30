//! The Sticker Hub: adding sticker packs from outside Velo and removing them.
//!
//! A pack comes from a file (`.wastickers`, `.zip`, or pictures) or from a
//! link to one, the way sticker sites hand them out. The work — reading,
//! fetching, converting each sticker — happens off the UI thread; the
//! panel's shelves pick the new pack up as soon as it lands.

use super::*;
use crate::components::sticker_import;
use crate::theme::Metrics;
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};

pub(super) struct StickerHub {
    link: Entity<InputState>,
    busy: bool,
}

impl WhatsAppApp {
    pub(super) fn open_sticker_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Paste a link to a .wastickers or .zip pack")
        });
        self.sticker_hub = Some(StickerHub { link, busy: false });
        cx.notify();
    }

    pub(super) fn close_sticker_hub(&mut self, cx: &mut Context<Self>) -> bool {
        if self.sticker_hub.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    fn set_hub_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        if let Some(hub) = self.sticker_hub.as_mut() {
            hub.busy = busy;
        }
        cx.notify();
    }

    /// Choose pack files or pictures and add them.
    fn import_sticker_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let _ = entity.update(cx, |app, cx| app.set_hub_busy(true, cx));
            let results = cx
                .background_spawn(async move {
                    let root = sticker_import::packs_dir()
                        .ok_or_else(|| "Velo's data folder could not be found.".to_string())?;
                    Ok::<_, String>(
                        paths
                            .iter()
                            .map(|path| {
                                let name = path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let bytes =
                                    std::fs::read(path).map_err(|error| error.to_string())?;
                                sticker_import::import(&root, &name, &bytes)
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            let _ = entity.update(cx, |app, cx| app.finish_sticker_import(results, cx));
        })
        .detach();
    }

    /// Fetch the pack the link points at and add it.
    fn import_sticker_link(&mut self, cx: &mut Context<Self>) {
        let Some(hub) = self.sticker_hub.as_ref() else {
            return;
        };
        let url = hub.link.read(cx).value().trim().to_string();
        if !url.starts_with("https://") {
            self.notify_user(
                "Paste a link that starts with https://",
                notices::Tone::Problem,
                cx,
            );
            return;
        }
        self.set_hub_busy(true, cx);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let results = cx
                .background_spawn(async move {
                    let root = sticker_import::packs_dir()
                        .ok_or_else(|| "Velo's data folder could not be found.".to_string())?;
                    let (name, bytes) = imp::fetch(&url)?;
                    Ok::<_, String>(vec![sticker_import::import(&root, &name, &bytes)])
                })
                .await;
            let _ = entity.update(cx, |app, cx| app.finish_sticker_import(results, cx));
        })
        .detach();
    }

    fn finish_sticker_import(
        &mut self,
        results: Result<Vec<Result<sticker_import::Imported, String>>, String>,
        cx: &mut Context<Self>,
    ) {
        self.set_hub_busy(false, cx);
        crate::components::sticker_packs::invalidate_user_shelves();
        match results {
            Err(error) => self.notify_user(error, notices::Tone::Problem, cx),
            Ok(results) => {
                for result in results {
                    match result {
                        Ok(imported) => {
                            let skipped = if imported.skipped > 0 {
                                format!(" ({} couldn't be used)", imported.skipped)
                            } else {
                                String::new()
                            };
                            self.notify_user(
                                format!(
                                    "Added {} sticker{} to “{}”{skipped}.",
                                    imported.added,
                                    if imported.added == 1 { "" } else { "s" },
                                    imported.title
                                ),
                                notices::Tone::Info,
                                cx,
                            );
                        }
                        Err(error) => self.notify_user(error, notices::Tone::Problem, cx),
                    }
                }
                if let Some(hub) = self.sticker_hub.as_ref() {
                    let link = hub.link.clone();
                    if let Some(window) = self.modal_window {
                        let _ = window.update(cx, |_, window, cx| {
                            link.update(cx, |input, cx| input.set_value("", window, cx));
                        });
                    }
                }
            }
        }
        cx.notify();
    }

    fn remove_sticker_pack(&mut self, id: String, cx: &mut Context<Self>) {
        let result = sticker_import::packs_dir()
            .ok_or_else(|| "Velo's data folder could not be found.".to_string())
            .and_then(|root| sticker_import::remove(&root, &id));
        crate::components::sticker_packs::invalidate_user_shelves();
        if let Err(error) = result {
            self.notify_user(error, notices::Tone::Problem, cx);
        }
        cx.notify();
    }
}

/// Fetching a pack from a link: native only, a page has its own downloads.
#[cfg(not(target_family = "wasm"))]
mod imp {
    use std::io::Read as _;

    pub(super) fn fetch(url: &str) -> Result<(String, Vec<u8>), String> {
        let response = ureq::get(url)
            .header("User-Agent", concat!("Velo/", env!("CARGO_PKG_VERSION")))
            .call()
            .map_err(|error| format!("The link couldn't be opened ({error})."))?;
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(super::sticker_import::MAX_IMPORT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("The download was interrupted ({error})."))?;
        let name = url
            .split(['?', '#'])
            .next()
            .and_then(|path| path.rsplit('/').next())
            .filter(|name| !name.is_empty())
            .unwrap_or("stickers.wastickers")
            .to_string();
        Ok((name, bytes))
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    pub(super) fn fetch(_: &str) -> Result<(String, Vec<u8>), String> {
        Err("Download the pack, then add it as a file.".into())
    }
}

pub(super) fn render_sticker_hub(
    hub: &StickerHub,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let muted = cx.theme().muted_foreground;
    let busy = hub.busy;
    let shelves = crate::components::sticker_packs::user_shelves();
    let close = app.clone();
    let files = app.clone();
    let link = app.clone();
    let remove = app;
    div()
        .id("sticker-hub-modal")
        .debug_selector(|| "sticker-hub".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(metrics.space_xxl())
        .bg(crate::components::parts::scrim(cx).opacity(0.92))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(crate::motion::rise_in(
            div()
                .id("sticker-hub-card")
                .w_full()
                .max_w(metrics.bubble_max_width())
                .max_h_full()
                .overflow_y_scroll()
                .p(metrics.space_xxl())
                .rounded(metrics.radius_xl())
                .bg(cx.theme().background)
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_md())
                        .child(
                            gpui_component::Icon::new(
                                crate::components::ProductIcon::AttachSticker,
                            )
                            .size(metrics.scaled(22.))
                            .text_color(cx.theme().green),
                        )
                        .child(
                            div()
                                .text_size(metrics.text_title())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Sticker Hub"),
                        ),
                )
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child(
                            "Add packs shared as .wastickers or .zip files, or single pictures. \
                             Each sticker is made 512 × 512 like WhatsApp's, and the pack \
                             appears in your Stickers tab.",
                        ),
                )
                .child(
                    Button::new("sticker-hub-file")
                        .label(if busy {
                            "Adding…"
                        } else {
                            "Choose a pack or pictures…"
                        })
                        .primary()
                        .disabled(busy)
                        .when(!busy, |button| button.cursor_pointer())
                        .on_click(move |_, _, cx| {
                            files.update(cx, |app, cx| app.import_sticker_files(cx));
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap(metrics.space_md())
                        .child(div().flex_1().child(Input::new(&hub.link)))
                        .child(
                            Button::new("sticker-hub-link")
                                .label("Add from link")
                                .outline()
                                .disabled(busy)
                                .when(!busy, |button| button.cursor_pointer())
                                .on_click(move |_, _, cx| {
                                    link.update(cx, |app, cx| app.import_sticker_link(cx));
                                }),
                        ),
                )
                .child(
                    div()
                        .pt(metrics.space_md())
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child(if shelves.is_empty() {
                            "No packs added yet.".to_string()
                        } else {
                            "Your packs".to_string()
                        }),
                )
                .children(shelves.into_iter().map(|shelf| {
                    let remove = remove.clone();
                    let id = shelf.id.to_string();
                    let count = shelf.tiles.len();
                    let cover = shelf.tiles.first().map(|tile| tile.image.clone());
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_lg())
                        .child(
                            div()
                                .size(metrics.avatar_inline())
                                .flex_shrink_0()
                                .children(cover.map(|image| {
                                    gpui::img(gpui::ImageSource::Image(image))
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Contain)
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(metrics.text_body())
                                        .child(shelf.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(metrics.text_small())
                                        .text_color(muted)
                                        .child(format!(
                                            "{count} sticker{}",
                                            if count == 1 { "" } else { "s" }
                                        )),
                                ),
                        )
                        .child(
                            Button::new(gpui::SharedString::from(format!("remove-pack-{id}")))
                                .label("Remove")
                                .ghost()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    let id = id.clone();
                                    remove.update(cx, |app, cx| app.remove_sticker_pack(id, cx));
                                }),
                        )
                }))
                .child(
                    div().flex().justify_end().child(
                        Button::new("sticker-hub-done")
                            .label("Done")
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                close.update(cx, |app, cx| {
                                    app.close_sticker_hub(cx);
                                });
                            }),
                    ),
                ),
            "sticker-hub-rise",
            metrics.scaled(12.),
        ))
        .focus_trap("sticker-hub-trap", focus)
}
