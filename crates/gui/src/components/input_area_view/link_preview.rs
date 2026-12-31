//! The preview of a link being written, shown before it is sent.
//!
//! What goes out is what stands above the field, so there is nothing to wait
//! for on send: a page that has not answered by then is sent as a plain link.

use std::time::Duration;

use gpui::{App, Context, Entity, SharedString, Task, div, img, prelude::*};
use gpui_component::{
    ActiveTheme as _, IconName, Sizable as _, button::Button, button::ButtonVariants as _,
};

use super::{InputAreaEvent, InputAreaView};
use crate::components::parts;
use crate::retained_image::RetainedImage;
use crate::theme::Metrics;
use velo_core::{LinkPreview, link_host};

/// Long enough that an address typed by hand is asked for once, whole.
const SETTLE: Duration = Duration::from_millis(600);

#[derive(Default)]
pub(super) struct Draft {
    link: Option<Link>,
    /// The wait before asking. Dropped to cancel it.
    settle: Option<Task<()>>,
}

struct Link {
    /// As it stands in the text, which is what the message must name.
    written: String,
    target: String,
    found: Option<(LinkPreview, Option<RetainedImage>)>,
    /// Turned down by the writer, which an answer still on its way respects.
    dismissed: bool,
}

/// The first web address in `text`: as written, and as opened.
fn first_link(text: &str) -> Option<(&str, String)> {
    // Before the parse, because this runs on every keystroke.
    if !text.contains("://") && !text.contains("www.") {
        return None;
    }
    velo_core::find_message_links(text)
        .into_iter()
        .find(|link| link.target.starts_with("https://") || link.target.starts_with("http://"))
        .and_then(|link| Some((text.get(link.range)?, link.target)))
}

impl InputAreaView {
    /// Notice the link in the field, and ask about a new one once typing
    /// rests.
    pub(super) fn follow_link(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_string();
        let link =
            first_link(&text).filter(|_| !self.editing && !crate::labs::current().no_link_previews);
        let Some((written, target)) = link else {
            self.forget_link(cx);
            return;
        };
        if self
            .link
            .link
            .as_ref()
            .is_some_and(|link| link.target == target)
        {
            return;
        }
        let asked = target.clone();
        self.forget_link(cx);
        self.link = Draft {
            link: Some(Link {
                written: written.to_owned(),
                target,
                found: None,
                dismissed: false,
            }),
            settle: Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = view.update(cx, |_, cx| cx.emit(InputAreaEvent::PreviewLink(asked)));
            })),
        };
    }

    fn forget_link(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .link
            .link
            .take()
            .is_some_and(|link| link.found.is_some());
        self.link.settle = None;
        if shown {
            cx.notify();
        }
    }

    /// The answer about `target`, which the text may have moved on from.
    pub fn set_link_preview(&mut self, target: &str, preview: LinkPreview, cx: &mut Context<Self>) {
        let Some(link) = self
            .link
            .link
            .as_mut()
            .filter(|link| link.target == target && !link.dismissed)
        else {
            return;
        };
        let preview = LinkPreview {
            url: link.written.clone(),
            ..preview
        };
        let picture = (!preview.thumbnail.is_empty()).then(|| {
            RetainedImage::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Jpeg,
                preview.thumbnail.as_ref().clone(),
            ))
        });
        link.found = Some((preview, picture));
        cx.notify();
    }

    /// Send the link on its own. It stays known, so it is not asked about
    /// again until the text names another.
    fn dismiss_link_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &mut self.link.link {
            link.found = None;
            link.dismissed = true;
        }
        cx.notify();
    }

    /// The preview to send with `text`, taken out of the composer.
    pub(super) fn take_link_preview(&mut self, text: &str) -> Option<LinkPreview> {
        let (preview, _) = std::mem::take(&mut self.link).link?.found?;
        (preview.target_in(text).is_some() && !crate::labs::current().no_link_previews)
            .then_some(preview)
    }

    pub(super) fn render_link_preview(
        &self,
        entity: Entity<Self>,
        metrics: Metrics,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let link = self.link.link.as_ref()?;
        let (preview, picture) = link.found.as_ref()?;
        let host = link_host(&link.target).unwrap_or_default().to_owned();
        Some(
            div()
                .debug_selector(|| "composer-link-preview".into())
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .pb(metrics.space_md())
                .children(picture.as_ref().map(|picture| {
                    img(picture.card_source())
                        .size(metrics.media_control())
                        .flex_shrink_0()
                        .rounded(metrics.radius_sm())
                        .object_fit(gpui::ObjectFit::Cover)
                }))
                .child(link_words(preview, host, metrics, cx))
                .child(
                    Button::new("remove-link-preview")
                        .icon(IconName::Close)
                        .ghost()
                        .xsmall()
                        .tooltip(crate::tr!(RemoveLinkPreview))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |view, cx| view.dismiss_link_preview(cx));
                        }),
                ),
        )
    }
}

/// A preview's title, description and site, one line each.
fn link_words(preview: &LinkPreview, host: String, metrics: Metrics, cx: &App) -> gpui::Div {
    let title = if preview.title.is_empty() {
        host.clone()
    } else {
        preview.title.clone()
    };
    parts::detail_stack()
        .gap(metrics.space_xxs())
        .child(
            div()
                .line_clamp(1)
                .text_ellipsis()
                .text_size(metrics.text_secondary())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(SharedString::from(title)),
        )
        .when(!preview.description.is_empty(), |el| {
            el.child(
                div()
                    .line_clamp(1)
                    .text_ellipsis()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(preview.description.clone())),
            )
        })
        .child(
            parts::one_line()
                .text_size(metrics.text_small())
                .text_color(parts::subtle(cx))
                .child(SharedString::from(host)),
        )
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::{InputAreaEvent, LinkPreview, SETTLE, first_link};
    use crate::components::input_area_view::tests::{ComposerFixture, setup};

    #[test]
    fn a_link_is_asked_about_once_and_sent_with_what_was_shown() {
        const PAGE: &str = "https://example.com/a";
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let events = Rc::new(RefCell::new((Vec::new(), Vec::new())));
        let seen = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| match event {
                InputAreaEvent::PreviewLink(target) => seen.borrow_mut().0.push(target.clone()),
                InputAreaEvent::SendMessage(.., preview) => {
                    seen.borrow_mut().1.push(preview.clone())
                }
                _ => {}
            })
        });
        for dismissed in [false, true] {
            // An address still being typed is not asked for.
            for text in ["see https://example.com", "see https://example.com/a"] {
                cx.update_window(*window, |_, window, cx| {
                    input.update(cx, |view, cx| view.swap_text(text, window, cx));
                })
                .unwrap();
                cx.run_until_parked();
            }
            cx.advance_clock(SETTLE);
            cx.run_until_parked();
            assert_eq!(std::mem::take(&mut events.borrow_mut().0), [PAGE]);
            cx.update_window(*window, |_, window, cx| {
                input.update(cx, |view, cx| {
                    let answer = LinkPreview::new(PAGE, "A page", "").unwrap();
                    view.set_link_preview("https://elsewhere.example", answer.clone(), cx);
                    assert!(view.link.link.as_ref().unwrap().found.is_none());
                    view.set_link_preview(PAGE, answer.clone(), cx);
                    assert!(view.link.link.as_ref().unwrap().found.is_some());
                    if dismissed {
                        view.dismiss_link_preview(cx);
                        view.set_link_preview(PAGE, answer, cx);
                    }
                    view.submit_input(window, cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
            let sent = std::mem::take(&mut events.borrow_mut().1);
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].is_none(), dismissed);
        }
    }

    #[test]
    fn the_first_web_address_is_the_one_previewed() {
        assert_eq!(first_link("no link here"), None);
        assert_eq!(
            first_link("see www.example.com/a, or https://other.example"),
            Some(("www.example.com/a", "https://www.example.com/a".to_owned()))
        );
        assert_eq!(first_link("ftp://example.com and mail a@example.com"), None);
    }
}
