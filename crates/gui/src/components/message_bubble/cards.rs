//! A place, and what a link leads to.
//!
//! Both are drawn from what the message carried. No map is loaded and no page
//! is asked: reading a message tells nobody that it was read.

use gpui::{
    App, Corners, Div, Entity, FontWeight, Hsla, ImageSource, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};

use super::rounded_corners;
use crate::app::WhatsAppApp;
use crate::app::link_pictures::LinkPicture;
use crate::components::rich_text::LINK_WEIGHT;
use crate::components::{ProductIcon, parts};
use crate::responsive::ResponsiveLayout;
use crate::retained_image::RetainedImage;
use crate::theme::liquid_glass::LiquidSurface as _;
use crate::theme::{ActiveProductTheme as _, Metrics};
use velo_core::{ChatMessage, LinkShape, LocationContent, shown_site};

fn card_width(layout: ResponsiveLayout) -> Pixels {
    let padding = layout.metrics().bubble_padding_x() * 2.;
    px(layout.max_media_size()).min(layout.max_bubble_width() - padding)
}

/// A picture filling a box of this size, whatever its own shape.
///
/// The box holds the size: an image alone takes its height from its shape
/// once it loads, and a row already measured would cut what is under it.
pub(super) fn cover(source: ImageSource, width: Pixels, height: Pixels) -> Div {
    div()
        .relative()
        .w(width)
        .h(height)
        .flex_shrink_0()
        .overflow_hidden()
        .child(
            img(source)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        )
}

/// A place: its picture, its coordinates, and the way to a map. Its name and
/// address are the message's text, so they can be selected and searched.
pub(super) fn render_location(
    place: &LocationContent,
    message: &ChatMessage,
    picture: Option<RetainedImage>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let message_id = &message.id;
    // A live location nobody described already has this for its text.
    let live = place.live && message.content != "Live location";
    let metrics = *layout.metrics();
    let width = card_width(layout);
    let height = width * 0.5;
    let url = place.map_url();
    let selector = format!("location-{message_id}");
    div()
        .when(cfg!(test), move |el| el.debug_selector(move || selector))
        .w(width)
        .rounded(metrics.radius_lg())
        .overflow_hidden()
        .glass_card(cx.theme().secondary, cx)
        .child(match picture {
            Some(picture) => cover(picture.card_source(), width, height).into_any_element(),
            None => div()
                .w(width)
                .h(height)
                .flex()
                .items_center()
                .justify_center()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    Icon::new(IconName::Map)
                        .size(metrics.media_control())
                        .text_color(cx.theme().muted_foreground),
                )
                .into_any_element(),
        })
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(metrics.space_xs())
                .px(metrics.space_md())
                .py(metrics.space_sm())
                .child(
                    div()
                        .max_w_full()
                        .children(live.then(|| {
                            parts::one_line()
                                .text_size(metrics.text_secondary())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child(crate::tr!(LiveLocation))
                        }))
                        .child(
                            parts::one_line()
                                .font_features(parts::tabular())
                                .text_size(metrics.text_small())
                                .text_color(cx.theme().muted_foreground)
                                .child(SharedString::from(place.coordinates())),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("open-map-{message_id}")))
                        .label(crate::tr!(OpenInMaps))
                        .icon(IconName::ExternalLink)
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(&url);
                        }),
                ),
        )
}

/// What a message says about its link, measured before it is drawn.
pub(super) struct LinkCard {
    /// The address the card opens, which stands in the message.
    target: SharedString,
    shape: Option<LinkShape>,
    plays: bool,
    /// Of the card: the bubble is wider by its inset on both sides.
    pub width: Pixels,
    picture: Option<LinkPicture>,
    /// The tiny picture that came with the message.
    tiny: Option<RetainedImage>,
}

impl LinkCard {
    /// Nothing when the text no longer holds the link, or the message was
    /// deleted.
    pub(super) fn of(
        message: &ChatMessage,
        picture: Option<LinkPicture>,
        tiny: Option<RetainedImage>,
        layout: ResponsiveLayout,
    ) -> Option<Self> {
        let preview = message
            .link_preview
            .as_ref()
            .filter(|_| !crate::labs::hidden_by_delete(message))?;
        let target = preview.target_in(&message.content)?;
        // The larger one is not coming: the message is drawn without it.
        let shape = if picture.is_none() && preview.picture.is_some() {
            let mut without = preview.clone();
            without.picture_is_gone();
            without.shape()
        } else {
            preview.shape()
        };
        let width = layout.link_picture_width(match shape {
            Some(LinkShape::Tall) => 240.,
            _ => 332.,
        });
        Some(Self {
            target: target.into(),
            shape,
            plays: preview.plays(),
            width,
            picture,
            tiny,
        })
    }

    /// The site it opens, for the line under the words.
    pub(super) fn site(&self, ink: Hsla, metrics: Metrics) -> impl IntoElement + use<> {
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(metrics.scaled(5.))
            .text_size(metrics.text_secondary())
            .line_height(metrics.scaled(18.))
            .font_weight(LINK_WEIGHT)
            .text_color(ink)
            .child(
                Icon::from(ProductIcon::Link)
                    .size(metrics.icon_small())
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    // Who owns a site stands at its end.
                    .text_ellipsis_start()
                    .child(SharedString::from(shown_site(&self.target))),
            )
    }

    pub(super) fn picture_on_top(&self) -> bool {
        self.shape.is_some_and(|shape| shape != LinkShape::Square)
    }

    /// The shape of its place, or nothing where the message has no picture.
    fn place(&self, metrics: Metrics) -> Option<(Pixels, Pixels)> {
        Some(match self.shape? {
            LinkShape::Wide => (self.width, self.width / 1.91),
            LinkShape::Video => (self.width, self.width * 9. / 16.),
            LinkShape::Tall => (self.width, self.width * 1.25),
            LinkShape::Square => (metrics.scaled(76.), metrics.scaled(76.)),
        })
    }
}

/// Where a link's card stands in its bubble.
pub(super) struct LinkPlace {
    pub outgoing: bool,
    /// The corners of the bubble around it.
    pub corners: Corners<Pixels>,
    /// Something of the message is drawn above it.
    pub words_over: bool,
    /// The sender's own words follow, and the card is set apart from them.
    pub words_under: bool,
}

/// What a link leads to: its picture, its title, and `foot` as the last line.
pub(super) fn render_link(
    card: LinkCard,
    message: &ChatMessage,
    place: LinkPlace,
    foot: gpui::AnyElement,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let preview = message.link_preview.as_ref();
    let selector = format!("link-preview-{}", message.id);
    let group = SharedString::from(selector.clone());
    let product = cx.product();
    let colours = product.quote_tile(place.outgoing, &message.sender);
    let wash = |strength| product.hsla(colours.wash).opacity(strength);
    let round = metrics.radius_bubble() - metrics.media_inset();
    let tight = metrics.scaled(5.);
    let top = |bubble: Pixels| {
        if place.words_over {
            tight
        } else {
            (bubble - metrics.media_inset()).clamp(metrics.media_inset() * 0.5, round)
        }
    };
    let corners = Corners {
        top_left: top(place.corners.top_left),
        top_right: top(place.corners.top_right),
        bottom_left: tight,
        bottom_right: tight,
    };
    let beside = card.shape == Some(LinkShape::Square);
    let picture = card.place(metrics).map(|size| {
        let corners = if beside {
            Corners::all(metrics.scaled(10.))
        } else if place.words_under {
            Corners {
                bottom_left: Pixels::ZERO,
                bottom_right: Pixels::ZERO,
                ..corners
            }
        } else {
            corners
        };
        link_picture(&card, size, corners, wash(colours.rest), metrics, cx)
            .debug_selector(|| format!("link-picture-{}", message.id))
    });

    let words_x = metrics.bubble_padding_x() - metrics.media_inset();
    // To the bubble's edge, less what the bubble itself keeps free.
    let words_top = if picture.is_some() && !beside || place.words_under {
        metrics.bubble_padding_y()
    } else if place.words_over {
        metrics.space_xxs()
    } else {
        metrics.bubble_padding_y() - metrics.media_inset()
    };
    let title = preview
        .map(|preview| preview.title.clone())
        .unwrap_or_default();
    let description = preview
        .map(|preview| preview.description.clone())
        .unwrap_or_default();
    let muted = if place.outgoing {
        cx.theme().foreground.opacity(0.8)
    } else {
        cx.theme().muted_foreground
    };
    let words = v_flex()
        .flex_1()
        .min_w_0()
        .pt(words_top)
        .pb(if place.words_under {
            metrics.scaled(9.)
        } else {
            metrics.bubble_padding_bottom() - metrics.media_inset()
        })
        .px(words_x)
        .when(beside, |el| el.pl_0())
        .when(!title.is_empty(), |el| {
            el.child(
                clamped(&title)
                    .debug_selector(|| format!("link-title-{}", message.id))
                    .text_size(metrics.text_message())
                    .line_height(metrics.text_message() * (19. / 14.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .group_hover(group.clone(), |style| style.underline()),
            )
        })
        .when(!description.is_empty(), |el| {
            el.child(
                clamped(&description)
                    .when(!title.is_empty(), |el| el.mt(metrics.scaled(3.)))
                    .text_size(metrics.text_secondary())
                    .line_height(metrics.scaled(18.))
                    .text_color(muted),
            )
        })
        .child(div().mt(metrics.space_sm()).child(foot));

    let tip = card.target.clone();
    let target = card.target.clone();
    div()
        .id(group.clone())
        .debug_selector(move || selector)
        .group(group)
        .w(card.width)
        .flex()
        .map(|el| {
            if beside {
                el.items_start()
            } else {
                el.flex_col()
            }
        })
        .when(place.words_under, |el| {
            rounded_corners(el, corners)
                .bg(wash(colours.rest))
                .hover(|style| style.bg(wash(colours.hover)))
        })
        .cursor_pointer()
        .tooltip(move |window, cx| parts::address_tip(tip.clone(), window, cx))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            entity.update(cx, |app, cx| {
                if !app.open_link_url(&target, window, cx) {
                    cx.open_url(&target);
                }
            });
        })
        .children(picture.map(|picture| {
            let edge = if place.words_under {
                metrics.space_md()
            } else {
                metrics.space_md() - metrics.media_inset()
            };
            picture.when(beside, |el| el.my(edge).ml(edge).mr(metrics.scaled(12.)))
        }))
        .child(words)
}

/// Two lines at most, from the side the script starts at.
fn clamped(text: &str) -> Div {
    div()
        .line_clamp(2)
        .text_ellipsis()
        .when(gpui::reads_right_to_left(text), |el| el.text_right())
        .child(SharedString::from(text.to_owned()))
}

/// The picture of a link in a place that has its size from the start.
fn link_picture(
    card: &LinkCard,
    (width, height): (Pixels, Pixels),
    corners: Corners<Pixels>,
    soft: Hsla,
    metrics: Metrics,
    cx: &App,
) -> Div {
    let tiny = card.tiny.as_ref();
    let source = match &card.picture {
        Some(LinkPicture::Here(picture)) => Some(picture.link_source()),
        // A few pixels wide: blurred they are a hint of what is coming.
        Some(LinkPicture::Loading) => tiny.map(|tiny| tiny.preview_source(true)),
        Some(LinkPicture::Failed) | None => tiny.map(RetainedImage::link_source),
    };
    let failed = source.is_none() && matches!(card.picture, Some(LinkPicture::Failed));
    let muted = cx.theme().muted_foreground;
    let missing = move || {
        h_flex()
            .size_full()
            .justify_center()
            .text_color(muted)
            .child(Icon::from(ProductIcon::ImageOff).size(metrics.scaled(26.)))
    };
    rounded_corners(div(), corners)
        .relative()
        .flex_shrink_0()
        .w(width)
        .h(height)
        .overflow_hidden()
        .bg(soft)
        .when_some(source, |el, source| {
            el.child(
                rounded_corners(img(source), corners)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(move || missing().into_any_element()),
            )
        })
        .when(failed, |el| el.child(missing()))
        .when(card.plays && !failed, |el| {
            let small = card.shape == Some(LinkShape::Square);
            let (mark, icon) = if small { (32., 15.) } else { (44., 20.) };
            el.child(
                h_flex().absolute().inset_0().justify_center().child(
                    h_flex()
                        .size(metrics.scaled(mark))
                        .justify_center()
                        .rounded_full()
                        .bg(parts::picture_backing(cx))
                        .text_color(parts::on_scrim(cx))
                        .child(Icon::from(ProductIcon::PlayFilled).size(metrics.scaled(icon))),
                ),
            )
        })
}
