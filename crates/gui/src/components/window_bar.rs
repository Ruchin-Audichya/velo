//! The window's title strip, drawn by the app instead of by Windows.
//!
//! The system caption is a band of its own colour with a hairline under it,
//! which is what made the window read as a web page in a frame. This strip
//! is painted in the panels' own colour with no rule beneath it, so the
//! sidebar and the conversation run up to the window's top edge the way a
//! Mac app's do. Dragging, double-click to maximise, Snap layouts and the
//! three buttons keep their native behaviour: the strip only marks *where*
//! they are (`WindowControlArea`), and Windows does the rest.
//!
//! Not drawn on the web, where the browser owns the frame.

use gpui::{
    App, Decorations, Entity, InteractiveElement as _, IntoElement, ParentElement, Styled, Window,
    div, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, Sizable as _, TitleBar, h_flex};

use crate::app::WhatsAppApp;

use crate::components::{ProductIcon, parts};
use crate::theme::{ActiveProductTheme as _, material};

/// Whether Velo draws the strip itself.
///
/// Leaving it to the window manager needs one that decorates windows. Where
/// the desktop expects the app to do it, the strip stays whatever was chosen,
/// or the window would have no buttons and nothing to drag it by.
pub fn draws_window_bar(window: &Window, cx: &App) -> bool {
    let left_to_system =
        crate::platform::title_bar::OFFERED_BY_SYSTEM && cx.product().system_title_bar;
    !(left_to_system && matches!(window.window_decorations(), Decorations::Server))
}

pub fn render_window_bar(
    chats: bool,
    app: Entity<WhatsAppApp>,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    TitleBar::new()
        // The panels' colour, so the strip is part of them rather than a
        // frame around them, and no hairline under it to say otherwise.
        .bg(if crate::theme::liquid_glass::active(cx) {
            material::panel(cx, cx.theme().sidebar)
        } else {
            material::ground(material::Area::Frame, cx, cx.theme().sidebar).into()
        })
        .border_b_0()
        .child(
            h_flex()
                .gap(metrics.space_sm())
                .items_center()
                .child(
                    // Tinted with the accent, so the mark follows the colour
                    // chosen in Appearance.
                    Icon::from(ProductIcon::VeloMark)
                        .size(metrics.icon_small())
                        .text_color(cx.theme().primary),
                )
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(parts::subtle(cx))
                        .child("Velo"),
                )
                .when(chats && crate::winter::on(), |bar| {
                    bar.child(
                        // The strip moves the window; this is not part of that.
                        div().occlude().child(
                            Button::new("let-it-snow")
                                .ghost()
                                .xsmall()
                                .icon(
                                    Icon::from(ProductIcon::Snowflake)
                                        .text_color(parts::subtle(cx)),
                                )
                                .tooltip(crate::tr!(LetItSnow))
                                .accessibility_label(crate::tr!(LetItSnow))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    crate::winter::snow(cx);
                                    app.update(cx, |_, cx| cx.notify());
                                }),
                        ),
                    )
                })
                .when(crate::winter::new_year(), |bar| {
                    bar.child(
                        div()
                            .text_size(metrics.text_small())
                            .text_color(cx.theme().primary)
                            .child(crate::tr!(HappyNewYear)),
                    )
                }),
        )
}
