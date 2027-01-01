//! Online results are transient and belong only to the current picker.
use super::*;
use crate::platform::giphy as provider;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Picker {
    pub(super) task: Option<Task<()>>,
    rows: Vec<(provider::ResultItem, Arc<gpui::Image>)>,
    pub(super) notice: Option<&'static str>,
}

impl InputAreaView {
    pub(super) fn search_giphy(&mut self, cx: &mut Context<Self>) {
        let query = self.emoji_search.read(cx).value().trim().to_owned();
        if query.is_empty() || self.online.task.is_some() {
            return;
        }
        if query.chars().count() > 50 {
            self.online.notice = Some(crate::tr!(GiphyLength));
            cx.notify();
            return;
        }
        self.online = Picker::default();
        let results = cx.background_spawn(async move { provider::search(query) });
        self.online.task = Some(cx.spawn(async move |view, cx| {
            let rows = results.await;
            let mut error = rows.is_none();
            for row in rows.unwrap_or_default() {
                let url = row.preview.clone();
                let Some(bytes) = cx
                    .background_spawn(async move { provider::preview(url) })
                    .await
                else {
                    error = true;
                    continue;
                };
                if view
                    .update(cx, |v, cx| {
                        v.online.rows.push((
                            row,
                            Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Gif, bytes)),
                        ));
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = view.update(cx, |v, cx| {
                v.online.task = None;
                v.online.notice = if error {
                    Some(crate::tr!(GiphyError))
                } else if v.online.rows.is_empty() {
                    Some(crate::tr!(GiphyEmpty))
                } else {
                    None
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn giphy_page(
        &self,
        m: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let loading = self.online.task.is_some();
        let muted = cx.theme().muted_foreground;
        let side = m.touch_target() * 2.1;
        let status = if loading {
            Some(crate::tr!(Loading))
        } else {
            self.online.notice
        };
        let tiles = self
            .online
            .rows
            .iter()
            .enumerate()
            .map(|(i, (row, image))| {
                let url = row.clip.clone();
                Button::new(("giphy-tile", i))
                    .ghost()
                    .w(side)
                    .h(side)
                    .tooltip(row.title.clone())
                    .child(
                        gpui::img(image.clone())
                            .size_full()
                            .object_fit(gpui::ObjectFit::Contain)
                            .rounded(m.radius_md()),
                    )
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.emoji_open = false;
                        view.online = Default::default();
                        view.emoji_search
                            .update(cx, |s, cx| s.set_value("", window, cx));
                        window.focus(&view.focus_handle(cx), cx);
                        cx.emit(InputAreaEvent::AttachGiphy(url.clone()));
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        let field = self.emoji_search.clone();
        let view = cx.weak_entity();
        div()
            .capture_key_down(move |event, window, cx| {
                if event.keystroke.key == "enter"
                    && event.keystroke.modifiers == gpui::Modifiers::default()
                    && field.read(cx).focus_handle(cx).is_focused(window)
                    && !field.update(cx, |state, cx| {
                        state.marked_text_range(window, cx).is_some()
                    })
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    let _ = view.update(cx, |v, cx| v.search_giphy(cx));
                }
            })
            .flex()
            .flex_col()
            .gap(m.space_sm())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(m.space_sm())
                    .child(
                        div()
                            .flex_1()
                            .child(crate::components::controls::search_field_on_page(
                                &self.emoji_search,
                                cx,
                            )),
                    )
                    .child(
                        Button::new("giphy-search")
                            .small()
                            .primary()
                            .disabled(
                                !loading && self.emoji_search.read(cx).value().trim().is_empty(),
                            )
                            .label(if loading {
                                crate::tr!(Cancel)
                            } else {
                                crate::tr!(Search)
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                if v.online.task.take().is_some() {
                                    cx.notify()
                                } else {
                                    v.search_giphy(cx)
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .id("giphy-results")
                    .h(side * 2.)
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap(m.space_xs())
                    .children(tiles)
                    .when_some(status, |el, msg| {
                        el.child(div().text_color(muted).child(msg))
                    }),
            )
            .child(
                div()
                    .text_size(m.text_small())
                    .text_color(muted)
                    .child(crate::tr!(GiphyInfo)),
            )
            .child(
                Button::new("giphy-credit")
                    .ghost()
                    .small()
                    .label("Powered by GIPHY")
                    .on_click(|_, _, cx| cx.open_url("https://giphy.com/")),
            )
    }
}
