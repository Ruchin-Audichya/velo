//! The preview of a link being written, shown before it is sent.
//!
//! What goes out is what stands above the field, so there is nothing to wait
//! for on send: a page that has not answered by then is sent as a plain link.

use std::time::Duration;

use gpui::{App, Context, Pixels, SharedString, Task, div, prelude::*};
use gpui_component::button::Button;
use gpui_component::{ActiveTheme as _, Icon, IconName};

use super::{InputAreaEvent, InputAreaView, ReplyPicture, tool};
use crate::components::parts;
use crate::retained_image::RetainedImage;
use crate::theme::{ActiveProductTheme as _, Metrics, Rgb};
use velo_core::{LinkPreview, link_host};

/// Long enough that an address typed by hand is asked for once, whole.
const SETTLE: Duration = Duration::from_millis(600);

#[derive(Default)]
pub(super) struct Draft {
    link: Option<Link>,
    /// The wait before asking. Dropped to cancel it.
    _settle: Option<Task<()>>,
}

struct Link {
    /// As it stands in the text, which is what the message must name.
    written: String,
    target: String,
    /// Its site was asked and has not answered yet.
    asked: bool,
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
                asked: false,
                found: None,
                dismissed: false,
            }),
            _settle: Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = view.update(cx, |view, cx| {
                    if let Some(link) = &mut view.link.link {
                        link.asked = true;
                    }
                    view.follow_part(cx);
                    cx.emit(InputAreaEvent::PreviewLink(asked));
                });
            })),
        };
    }

    fn forget_link(&mut self, cx: &mut Context<Self>) {
        let shown = self.link_part().is_some();
        self.link = Draft::default();
        if shown {
            self.follow_part(cx);
        }
    }

    /// As it is while the site is asked, for the review.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub fn review_looking_up(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &mut self.link.link {
            link.asked = true;
        }
        self.link._settle = None;
        self.follow_part(cx);
    }

    /// The site of `target` has nothing to say, or did not answer.
    pub fn no_link_preview(&mut self, target: &str, cx: &mut Context<Self>) {
        if let Some(link) = &mut self.link.link
            && link.target == target
        {
            link.asked = false;
            self.follow_part(cx);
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
        self.follow_part(cx);
    }

    /// Send the link on its own. It stays known, so it is not asked about
    /// again until the text names another.
    fn dismiss_link_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = &mut self.link.link {
            link.found = None;
            link.dismissed = true;
        }
        self.follow_part(cx);
    }

    /// The preview to send with `text`, taken out of the composer.
    pub(super) fn take_link_preview(
        &mut self,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<LinkPreview> {
        let link = std::mem::take(&mut self.link).link;
        self.follow_part(cx);
        let (preview, _) = link?.found?;
        (preview.target_in(text).is_some() && !crate::labs::current().no_link_previews)
            .then_some(preview)
    }

    /// The link over the field, from the moment its site is asked until the
    /// site had nothing to say or the writer turned it down.
    pub(super) fn link_part(&self) -> Option<LinkPart> {
        let link = self.link.link.as_ref().filter(|link| !link.dismissed)?;
        let site = link_host(&link.target)
            .unwrap_or_default()
            .to_owned()
            .into();
        match &link.found {
            Some((preview, picture)) => Some(LinkPart {
                site,
                title: (!preview.title.is_empty()).then(|| preview.title.clone().into()),
                picture: picture.clone(),
            }),
            None => link.asked.then_some(LinkPart {
                site,
                title: None,
                picture: None,
            }),
        }
    }

    /// The same in the box itself, where the place over it is a reply's.
    pub(super) fn render_link_preview(
        &self,
        cell: Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.reply.as_ref()?;
        let link = self.link_part()?;
        let ground = cx.product().palette.elevated;
        Some(
            div()
                .debug_selector(|| "composer-link-preview".into())
                .flex()
                .items_center()
                .pb(metrics.space_md())
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .size(cell)
                        .child(link.front(ground, metrics, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl(metrics.composer_words_start())
                        .pr(metrics.composer_words_end())
                        .text_size(metrics.reply_part_text())
                        .line_height(metrics.reply_part_line())
                        .child(
                            parts::one_line()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(link.name()),
                        )
                        .children(link.line(metrics, cx)),
                )
                .child(self.link_close(cell, cx)),
        )
    }

    pub(super) fn link_close(&self, cell: Pixels, cx: &mut Context<Self>) -> Button {
        tool(
            "remove-link-preview",
            Icon::new(IconName::Close),
            crate::tr!(RemoveLinkPreview),
            cell,
        )
        .text_color(cx.theme().muted_foreground)
        .cursor_pointer()
        .on_click(cx.listener(|view, _, _, cx| view.dismiss_link_preview(cx)))
    }
}

/// A link that is being written, as it is drawn over the field.
#[derive(Clone)]
pub(super) struct LinkPart {
    pub site: SharedString,
    /// Nothing while its site is asked.
    title: Option<SharedString>,
    picture: Option<RetainedImage>,
}

impl LinkPart {
    pub(super) fn name(&self) -> SharedString {
        self.title.clone().unwrap_or_else(|| self.site.clone())
    }

    /// Its site, once there is a title to stand over it.
    pub(super) fn line(&self, metrics: Metrics, cx: &App) -> Option<gpui::AnyElement> {
        self.title.as_ref()?;
        Some(super::reply_part::words(self.site.clone(), metrics, cx).into_any_element())
    }

    pub(super) fn front(&self, ground: Rgb, metrics: Metrics, cx: &App) -> gpui::AnyElement {
        let picture = ReplyPicture::Link(self.picture.as_ref().map(RetainedImage::card_source));
        let palette = cx.product().palette;
        let hue = palette.legible(palette.primary, ground);
        super::reply_part::render_picture(
            &picture,
            hue,
            ground,
            metrics.composer_cell(),
            metrics,
            cx,
        )
    }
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
                    // Shown while it is looked up, and gone if nothing is
                    // found, unless the answer was about another one.
                    view.no_link_preview("https://elsewhere.example", cx);
                    assert!(view.link_part().is_some());
                    view.no_link_preview(PAGE, cx);
                    assert!(view.link_part().is_none());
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
