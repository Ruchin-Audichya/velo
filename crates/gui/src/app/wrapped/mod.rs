//! Seasonal, on-demand recap. Closing the viewer drops its request and pictures.

mod artwork;

use std::time::Duration;

use chrono::{Local, Timelike};
use gpui::{
    ClipboardItem, Context, Entity, Image, ImageFormat, ObjectFit, StyledImage as _, Task, div,
    img, prelude::*, px, rgb,
};
use gpui_component::button::{Button, ButtonVariants as _};
use velo_core::Wrapped;

use super::{Destination, WhatsAppApp};
use crate::retained_image::RetainedImage;

#[derive(Default)]
pub(crate) struct State {
    year: Option<i32>,
    midnight: Option<Task<()>>,
    story: Option<Story>,
}

#[derive(Default)]
struct Story {
    slides: Vec<RetainedImage>,
    page: usize,
    note: String,
    hidden: Vec<String>,
    _loading: Option<Task<()>>,
    _saving: Option<Task<()>>,
}

fn exclusions() -> Vec<String> {
    let labs = crate::labs::current();
    if labs.enabled {
        labs.hidden_chats
    } else {
        Vec::new()
    }
}

impl WhatsAppApp {
    pub(crate) fn refresh_wrapped(&mut self, cx: &mut Context<Self>) {
        let now = velo_core::clock::now_utc().with_timezone(&Local);
        let year = Wrapped::season(now.date_naive());
        let changed = self
            .wrapped
            .story
            .as_ref()
            .is_some_and(|story| story.hidden != exclusions());
        if changed || year != self.wrapped.year {
            self.wrapped.close();
            self.wrapped.year = year;
        }
        if self.wrapped.midnight.is_none() && !cfg!(test) {
            let seconds = u64::from(now.num_seconds_from_midnight());
            let wait = Duration::from_secs(86_401 - seconds);
            self.wrapped.midnight = Some(cx.spawn(async move |app, cx| {
                crate::platform::clock::sleep(wait).await;
                let _ = app.update(cx, |app, cx| {
                    app.wrapped.midnight = None;
                    cx.notify();
                });
            }));
        }
    }

    pub(crate) fn wrapped_year(&self) -> Option<i32> {
        self.wrapped.year.filter(|year| {
            self.destination() == Destination::Chats
                && !crate::labs::current().wrapped_dismissed(*year)
                && self.client.is_some()
        })
    }

    pub(super) fn wrapped_visible(&self, cx: &gpui::App) -> bool {
        self.wrapped.open() && !self.showing_settings(cx) && !self.calls_open && !self.files_open
    }

    pub(super) fn close_wrapped(&mut self, cx: &mut Context<Self>) -> bool {
        if self.wrapped_visible(cx) {
            self.wrapped.close();
            cx.notify();
            return true;
        }
        false
    }

    fn open_wrapped(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.wrapped.open() {
            return;
        }
        let Some(year) = self.wrapped_year() else {
            return;
        };
        let Some(client) = &self.client else {
            return;
        };
        let hidden = exclusions();
        let request = client.wrapped(year, hidden.clone());
        self.close_chat(window, cx);
        window.focus(&self.root_focus, cx);
        let loading = cx.spawn(async move |app, cx| {
            let limit = Duration::from_secs(90);
            let response = crate::platform::clock::with_timeout(request, limit).await;
            let result = match response {
                Some(Ok(Ok(stats))) if stats.year == year && !stats.top.is_empty() => {
                    let stats = app.update(cx, |app, _| {
                        let mut stats = *stats;
                        for (jid, _) in &mut stats.top {
                            *jid = app.wrapped_name(jid);
                        }
                        if let Some((jid, _)) = &mut stats.streak {
                            *jid = app.wrapped_name(jid);
                        }
                        stats
                    });
                    let Ok(stats) = stats else {
                        return;
                    };
                    cx.background_spawn(async move { artwork::render(&stats) })
                        .await
                        .ok_or(crate::tr!(WrappedNotDrawn))
                }
                Some(Ok(Ok(_))) => Err(crate::tr!(WrappedNoChats)),
                _ => Err(crate::tr!(WrappedNotLoaded)),
            };
            let _ = app.update(cx, |app, cx| {
                if let Some(story) = &mut app.wrapped.story {
                    match result {
                        Ok(images) => {
                            story.slides = images
                                .into_iter()
                                .map(|bytes| {
                                    RetainedImage::new(Image::from_bytes(ImageFormat::Png, bytes))
                                })
                                .collect();
                            story.note.clear();
                        }
                        Err(message) => story.note = message.into(),
                    }
                    cx.notify();
                }
            });
        });
        self.wrapped.story = Some(Story {
            note: crate::tr!(WrappedCounting).into(),
            hidden,
            _loading: Some(loading),
            ..Default::default()
        });
        cx.notify();
    }

    fn wrapped_name(&self, jid: &str) -> String {
        self.find_chat(jid)
            .map(|chat| chat.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| crate::tr!(AChat).into())
    }
}

pub(crate) fn banner(year: i32, owner: Entity<WhatsAppApp>) -> impl IntoElement {
    let dismiss = owner.clone();
    div()
        .mx_2()
        .my_1()
        .rounded_lg()
        .bg(rgb(0xdccaff))
        .text_color(rgb(0x1b1236))
        .flex()
        .items_center()
        .px_2()
        .child(
            div()
                .id("open-wrapped")
                .flex_1()
                .py_2()
                .cursor_pointer()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(crate::tr!(wrapped_yours, year)),
                )
                .child(div().text_sm().child(crate::tr!(WrappedViewUntil)))
                .on_click(move |_, window, cx| {
                    owner.update(cx, |app, cx| app.open_wrapped(window, cx));
                }),
        )
        .child(
            Button::new("hide-wrapped")
                .ghost()
                // The theme's text colour can be as light as the banner.
                .child(div().text_color(rgb(0x1b1236)).child("×"))
                .tooltip(crate::tr!(WrappedDismiss))
                .on_click(move |_, _, cx| {
                    dismiss.update(cx, |app, cx| {
                        app.wrapped.close();
                        app.change_labs(move |labs| labs.wrapped_dismissed = Some(year), cx);
                    });
                }),
        )
}

impl State {
    pub(crate) fn open(&self) -> bool {
        self.story.is_some()
    }

    pub(super) fn close(&mut self) {
        self.story = None;
    }

    pub(super) fn step(&mut self, delta: isize, cx: &mut Context<WhatsAppApp>) {
        if let Some(story) = &mut self.story {
            let page = story.page.saturating_add_signed(delta);
            if page < story.slides.len() && page != story.page {
                story.page = page;
                cx.notify();
            }
        }
    }

    fn export(&mut self, copy: bool, cx: &mut Context<WhatsAppApp>) {
        let Some(story) = &mut self.story else {
            return;
        };
        let Some(card) = story.slides.last() else {
            return;
        };
        if copy {
            cx.write_to_clipboard(ClipboardItem::new_image(card));
            story.note = crate::tr!(WrappedCopied).into();
        } else {
            let bytes = card.bytes.clone();
            let name = format!("Velo-Wrapped-{}.png", self.year.unwrap_or_default());
            story.note = crate::tr!(Saving).into();
            story._saving = Some(cx.spawn(async move |owner, cx| {
                let saved = cx
                    .background_spawn(async move {
                        crate::platform::download::save_to_downloads(&name, &bytes).is_ok()
                    })
                    .await;
                let _ = owner.update(cx, |app, cx| {
                    if let Some(story) = &mut app.wrapped.story {
                        story.note = if saved {
                            crate::tr!(SavedToDownloads).into()
                        } else {
                            crate::tr!(WrappedNotSaved).into()
                        };
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    pub(crate) fn viewer(&self, owner: Entity<WhatsAppApp>) -> impl IntoElement + use<> {
        let story = self.story.as_ref().expect("open Wrapped");
        let page = story.page;
        let close = owner.clone();
        let previous = owner.clone();
        let next = owner.clone();
        let save = owner.clone();
        let picture = story.slides.get(page).map(|image| {
            crate::motion::rise_in(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(image.source(false))
                            .max_w_full()
                            .max_h_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                gpui::ElementId::Name(format!("wrapped-{page}").into()),
                px(12.0),
            )
        });
        // Measure the space between the toolbar and footer before laying out
        // the portrait. Its intrinsic height must never grow the flex row.
        let center = div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(div().absolute().inset_0().children(picture));
        let gutter = || div().w(px(40.0)).flex_shrink_0().flex().justify_center();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .h_full()
            .bg(rgb(0x090c20))
            .text_color(rgb(0xffffff))
            .p_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child("Velo Wrapped")
                    .child(
                        Button::new("wrapped-close")
                            .label("×")
                            .tooltip(crate::tr!(WrappedClose))
                            .on_click(move |_, _, cx| {
                                close.update(cx, |app, cx| {
                                    app.close_wrapped(cx);
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .child(gutter().when(page > 0, |el| {
                        el.child(
                            Button::new("wrapped-prev")
                                .label("‹")
                                .tooltip(crate::tr!(PreviousSlide))
                                .on_click(move |_, _, cx| {
                                    previous.update(cx, |app, cx| app.wrapped.step(-1, cx));
                                }),
                        )
                    }))
                    .child(center)
                    .child(gutter().when(page + 1 < story.slides.len(), |el| {
                        el.child(
                            Button::new("wrapped-next")
                                .label("›")
                                .tooltip(crate::tr!(NextSlide))
                                .on_click(move |_, _, cx| {
                                    next.update(cx, |app, cx| app.wrapped.step(1, cx));
                                }),
                        )
                    })),
            )
            .when(page == 7, |el| {
                el.child(
                    div()
                        .flex()
                        .justify_center()
                        .gap_2()
                        .child(
                            Button::new("wrapped-save")
                                .label(crate::tr!(Save))
                                .on_click(move |_, _, cx| {
                                    save.update(cx, |app, cx| app.wrapped.export(false, cx));
                                }),
                        )
                        .child(
                            Button::new("wrapped-share")
                                .label(crate::tr!(CopyToShare))
                                .on_click(move |_, _, cx| {
                                    owner.update(cx, |app, cx| app.wrapped.export(true, cx));
                                }),
                        ),
                )
            })
            .child(div().text_center().text_sm().child(story.note.clone()))
            .child(div().text_center().text_sm().child(crate::tr!(WrappedSpan)))
    }
}
