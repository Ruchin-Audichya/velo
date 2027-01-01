//! The window's frame: the one ground everything stands on, the capsule the
//! side rail is, and the rounded window a screen is read in.
//!
//! The ground is painted once, behind the title row and every pane, so
//! neither the row nor a list has a colour or an edge of its own. Where a
//! phone's width leaves no room for a frame, both shapes fall back to plain
//! panes that fill the window.

use gpui::prelude::*;
use gpui::{AnyElement, App, AvailableSpace, BoxShadow, Div, Hsla, Pixels, Point, canvas, div};
use gpui_component::ActiveTheme as _;

use crate::responsive::ResponsiveLayout;
use crate::theme::liquid_glass::{self, Surface};
use crate::theme::{ActiveProductTheme as _, Metrics, material};

/// How strong the accent is where the tint starts. The blur takes about a
/// quarter of it in the corner itself.
const TINT: f32 = 0.15;

/// The ground of the whole window, for the root to paint first.
pub fn window_ground(cx: &App) -> Div {
    let product = cx.product();
    div()
        .debug_selector(|| "window-ground".into())
        .absolute()
        .inset_0()
        .bg(material::window_ground(cx))
        // The glass themes light their panels themselves.
        .when(product.glass.is_none(), |el| {
            el.child(corner_tint(product.metrics, cx.theme().primary))
        })
}

/// A breath of the accent in the top left corner, gone before the
/// conversation. A blurred shadow, because a gradient here has only one
/// direction, and one direction ends in an edge.
fn corner_tint(metrics: Metrics, accent: Hsla) -> Div {
    let (out_x, out_y) = (metrics.scaled(340.), metrics.scaled(510.));
    div()
        .absolute()
        .left(-out_x)
        .top(-out_y)
        .w(out_x + metrics.scaled(120.))
        .h(out_y + metrics.scaled(300.))
        .shadow(vec![
            BoxShadow::new(Pixels::ZERO, Pixels::ZERO, accent.opacity(TINT))
                .blur_radius(metrics.scaled(170.)),
        ])
}

/// The colour of a frame's outline.
fn outline(cx: &App) -> Hsla {
    cx.product()
        .glass
        .as_ref()
        .map_or(cx.theme().border, |glass| glass.edge)
}

/// The floating capsule the side rail stands in on a desktop.
pub fn rail_capsule(rail: impl IntoElement, layout: ResponsiveLayout, cx: &App) -> Div {
    let capsule = div()
        .debug_selector(|| "rail-capsule".into())
        .flex()
        .flex_shrink_0()
        .w(layout.rail_capsule_width())
        .ml(layout.frame_gap())
        .mt(layout.frame_top())
        .mb(layout.frame_gap())
        .rounded(layout.rail_radius())
        .overflow_hidden()
        .border_1()
        .border_color(outline(cx))
        .bg(material::rail_surface(cx));
    liquid_glass::glass_panel(capsule, Surface::Chrome, cx).child(rail)
}

/// A list with the window beside it, where the ground behind the list has to
/// be solid while the window's material shows in the frame around it.
pub fn back_lists(panes: Div, layout: ResponsiveLayout, cx: &App) -> Div {
    match material::list_backing(cx) {
        Some(ground) => panes.bg(ground).when(!layout.is_mobile(), |el| {
            el.rounded_tl(layout.window_radius())
        }),
        None => panes,
    }
}

/// The rounded window a conversation, or any other screen, is read in. Its
/// children lie in a row and are cut to its corners.
pub fn page_window(layout: ResponsiveLayout, cx: &App) -> Div {
    div()
        .debug_selector(|| "page-window".into())
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .when(!layout.is_mobile(), |el| {
            el.mx(layout.frame_gap())
                .mt(layout.frame_top())
                .mb(layout.frame_gap())
                .rounded(layout.window_radius())
                .overflow_hidden()
                .border_1()
                .border_color(outline(cx))
        })
        .when(liquid_glass::active(cx), |el| el.child(scene(cx)))
}

/// A whole screen in that window, with nothing beside it.
pub fn framed_page<P: IntoElement>(
    page: P,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<P> {
    let page: AnyElement = page.into_any_element();
    div()
        .size_full()
        .flex()
        .child(page_window(layout, cx).child(page))
}

/// Liquid Glass's artwork again, over the ground's own pane of glass, at the
/// place it has in the window rather than in this part of it: one picture,
/// whichever surface it is seen through.
fn scene(cx: &App) -> impl IntoElement + use<> {
    let theme = cx.product();
    let artwork = theme
        .wallpaper
        .paint(&theme.palette, theme.preset, theme.doodle_size);
    canvas(
        move |_, window, cx| {
            let whole = window.viewport_size();
            let mut artwork = artwork.w(whole.width).h(whole.height).into_any_element();
            artwork.prepaint_as_root(
                Point::default(),
                whole.map(AvailableSpace::Definite),
                window,
                cx,
            );
            artwork
        },
        |_, mut artwork, window, cx| artwork.paint(window, cx),
    )
    .absolute()
    .inset_0()
}
