//! The window's title row, drawn by the app instead of by the system.
//!
//! It has no ground and no rule of its own: the window's ground runs through
//! it, so the logo and the three buttons stand on the same sheet as the rail
//! and the lists. The logo is centred over the rail's icons.
//!
//! On Windows the row only marks *where* its parts are (`WindowControlArea`),
//! and the system does the rest: dragging, double-click to maximise, the
//! system menu, Snap layouts and the three buttons. macOS keeps its own
//! traffic lights, and Linux gets these buttons where the window draws its
//! own decorations.
//!
//! Not drawn on the web, where the browser owns the frame.

use gpui::prelude::*;
use gpui::{
    App, Decorations, Entity, Hsla, MouseButton, Pixels, Point, SharedString, Window,
    WindowControlArea, div, point, px,
};
use gpui_base::InteractiveElementExt as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, Sizable as _};

use crate::app::WhatsAppApp;
use crate::components::{ProductIcon, parts};
use crate::responsive::ResponsiveLayout;

/// Where macOS puts its traffic lights so that they are centred in the row.
/// In plain pixels, like the lights themselves, which no text size moves.
pub const TRAFFIC_LIGHTS: Point<Pixels> = point(px(20.), px(21.));
/// What the lights take from the row, up to the logo.
const TRAFFIC_LIGHTS_WIDTH: Pixels = px(88.);

/// `chats` says that the chats are on the screen, which snow can fall on.
pub fn render_window_bar(
    layout: ResponsiveLayout,
    chats: bool,
    app: Entity<WhatsAppApp>,
) -> impl IntoElement {
    WindowBar { layout, chats, app }
}

#[derive(IntoElement)]
struct WindowBar {
    layout: ResponsiveLayout,
    chats: bool,
    app: Entity<WhatsAppApp>,
}

/// Whether a press on the empty row may still become a drag.
struct Press(bool);

impl RenderOnce for WindowBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { layout, chats, app } = self;
        let metrics = *layout.metrics();
        let is_macos = cfg!(target_os = "macos");
        let is_linux = cfg!(target_os = "linux");
        let own_decorations = matches!(window.window_decorations(), Decorations::Client { .. });
        let press = window.use_state(cx, |_, _| Press(false));

        let logo = layout.title_logo_size();
        // The lights stay at the left, where nothing is from right to left.
        let lead = if is_macos && !window.is_fullscreen() && !gpui::right_to_left() {
            layout.title_logo_inset().max(TRAFFIC_LIGHTS_WIDTH)
        } else {
            layout.title_logo_inset()
        };

        div()
            .id("title-row")
            .debug_selector(|| "title-row".into())
            .flex_shrink_0()
            .flex()
            .w_full()
            .h(layout.title_row_height())
            .when(is_linux, |row| {
                row.on_double_click(|_, window, _| window.zoom_window())
            })
            .when(is_macos, |row| {
                row.on_double_click(|_, window, _| window.titlebar_double_click())
            })
            .on_mouse_down_out(window.listener_for(&press, |press, _, _, _| press.0 = false))
            .on_mouse_down(
                MouseButton::Left,
                window.listener_for(&press, |press, _, _, _| press.0 = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                window.listener_for(&press, |press, _, _, _| press.0 = false),
            )
            .on_mouse_move(window.listener_for(&press, |press, _, window, _| {
                if std::mem::take(&mut press.0) {
                    window.start_window_move();
                }
            }))
            .child(
                div()
                    .id("title-row-drag")
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(metrics.space_lg())
                    .pl(lead)
                    .when(is_linux && own_decorations, |row| {
                        row.on_mouse_down(MouseButton::Right, |event, window, _| {
                            window.show_window_menu(event.position)
                        })
                    })
                    .child(
                        div()
                            .debug_selector(|| "title-logo".into())
                            .flex_shrink_0()
                            .size(logo)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(logo * 0.28)
                            // The accent, so the logo follows the colour
                            // chosen in Appearance.
                            .bg(cx.theme().primary)
                            .child(
                                Icon::from(ProductIcon::VeloMark)
                                    .size(logo * 0.68)
                                    // White on every accent, as on the app's
                                    // own icon.
                                    .text_color(gpui::white()),
                            ),
                    )
                    .child(
                        parts::one_line()
                            .text_size(metrics.text_heading())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child("Velo"),
                    )
                    .when(chats && crate::winter::on(), |row| {
                        row.child(
                            // The row moves the window; this is not part of that.
                            div().flex_shrink_0().occlude().child(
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
                    .when(crate::winter::new_year(), |row| {
                        row.child(
                            parts::one_line()
                                .text_size(metrics.text_small())
                                .text_color(cx.theme().primary)
                                .child(crate::tr!(HappyNewYear)),
                        )
                    }),
            )
            // Under the system's own decorations the buttons are there
            // already.
            .when(!is_macos && (!is_linux || own_decorations), |row| {
                let supported = window.window_controls();
                row.when(supported.minimize, |row| {
                    row.child(window_button(Control::Minimize, layout, cx))
                })
                .when(supported.maximize, |row| {
                    row.child(window_button(
                        if window.is_maximized() {
                            Control::Restore
                        } else {
                            Control::Maximize
                        },
                        layout,
                        cx,
                    ))
                })
                .child(window_button(Control::Close, layout, cx))
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Control {
    fn id(self) -> &'static str {
        match self {
            Self::Minimize => "window-minimize",
            Self::Maximize | Self::Restore => "window-maximize",
            Self::Close => "window-close",
        }
    }

    fn glyph(self) -> ProductIcon {
        match self {
            Self::Minimize => ProductIcon::WindowMinimize,
            Self::Maximize => ProductIcon::WindowMaximize,
            Self::Restore => ProductIcon::WindowRestore,
            Self::Close => ProductIcon::WindowClose,
        }
    }

    fn area(self) -> WindowControlArea {
        match self {
            Self::Minimize => WindowControlArea::Min,
            Self::Maximize | Self::Restore => WindowControlArea::Max,
            Self::Close => WindowControlArea::Close,
        }
    }
}

/// One of the three buttons: a round target drawn in a cell as tall as the
/// row. The cell is what is pressed, and the last one reaches the window's
/// corner, so a pointer thrown there in a maximised window still closes it.
fn window_button(control: Control, layout: ResponsiveLayout, cx: &App) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let id = control.id();
    let group = SharedString::from(id);
    let theme = cx.theme();
    let (tint, ink) = if control == Control::Close {
        (theme.danger, gpui::white())
    } else {
        (theme.foreground.opacity(0.11), theme.foreground)
    };
    let glyph = move |ink: Hsla| {
        Icon::from(control.glyph())
            .size(metrics.window_button_glyph())
            .text_color(ink)
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .group(group.clone())
        .flex_shrink_0()
        .h_full()
        .flex()
        .items_center()
        .px(metrics.space_xxs())
        .when(control == Control::Close, |cell| {
            cell.pr(if layout.is_mobile() {
                metrics.space_xs()
            } else {
                metrics.space_lg()
            })
        })
        .when(cfg!(target_os = "windows"), |cell| {
            cell.window_control_area(control.area())
        })
        .when(cfg!(target_os = "linux"), |cell| {
            cell.on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                match control {
                    Control::Minimize => window.minimize_window(),
                    Control::Maximize | Control::Restore => window.zoom_window(),
                    Control::Close => window.remove_window(),
                }
            })
        })
        .child(
            div()
                .relative()
                .size(metrics.window_button())
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(theme.muted_foreground))
                // The lit button lies over the quiet one, glyph and all.
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(tint)
                        .opacity(0.)
                        .group_hover(group, |lit| lit.opacity(1.))
                        .child(glyph(ink)),
                ),
        )
}
