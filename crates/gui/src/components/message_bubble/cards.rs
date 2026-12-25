//! A place, and what a link leads to.
//!
//! Both are drawn from what the message carried. No map is loaded and no page
//! is asked: reading a message tells nobody that it was read.

use gpui::{
    App, Div, Entity, ImageSource, InteractiveElement as _, IntoElement, ObjectFit, ParentElement,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName, Sizable as _};

use crate::app::WhatsAppApp;
use crate::components::parts;
use crate::responsive::ResponsiveLayout;
use crate::retained_image::RetainedImage;
use crate::theme::liquid_glass::LiquidSurface as _;
use velo_core::{ChatMessage, LinkPreview, LocationContent, link_host};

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

/// What a link leads to, or nothing when the text no longer holds the link.
pub(super) fn render_link(
    preview: &LinkPreview,
    message: &ChatMessage,
    picture: Option<RetainedImage>,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let metrics = *layout.metrics();
    let target = preview.target_in(&message.content)?;
    let host = link_host(&target).unwrap_or_default().to_owned();
    let width = card_width(layout);
    let selector = format!("link-preview-{}", message.id);
    let tip: SharedString = target.clone().into();
    let picture_side = metrics.media_control() + metrics.space_xl();

    Some(
        div()
            .id(SharedString::from(selector.clone()))
            .when(cfg!(test), move |el| el.debug_selector(move || selector))
            .w(width)
            .flex()
            .rounded(metrics.radius_lg())
            .overflow_hidden()
            .glass_card(cx.theme().secondary, cx)
            .cursor_pointer()
            // The whole address: the host alone is what a lookalike relies on.
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                entity.update(cx, |app, cx| {
                    if !app.open_link_url(&target, window, cx) {
                        cx.open_url(&target);
                    }
                });
            })
            .children(
                picture.map(|picture| cover(picture.card_source(), picture_side, picture_side)),
            )
            .child(link_words(preview, host, 2, metrics, cx).p(metrics.space_md())),
    )
}

/// A preview's title, description and site, for the card and the composer.
pub(crate) fn link_words(
    preview: &LinkPreview,
    host: String,
    lines: usize,
    metrics: crate::theme::Metrics,
    cx: &App,
) -> Div {
    let title = if preview.title.is_empty() {
        host.clone()
    } else {
        preview.title.clone()
    };
    parts::detail_stack()
        .gap(metrics.space_xxs())
        .child(
            div()
                .line_clamp(lines)
                .text_ellipsis()
                .text_size(metrics.text_secondary())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(SharedString::from(title)),
        )
        .when(!preview.description.is_empty(), |el| {
            el.child(
                div()
                    .line_clamp(lines)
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
