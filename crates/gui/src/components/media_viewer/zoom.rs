//! Image-local camera. Scroll and drag only change the sampled region.
//! The decoder and its atlas texture are shared with the fitted image.
use super::*;
use crate::theme::ActiveProductTheme as _;
use gpui::{Bounds, CursorStyle, MouseButton, Pixels, Point, RenderOnce, Window, canvas, relative};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct Camera {
    scale: f32,
    // Offset from viewport centre in multiples of the fitted photo.
    offset: [f32; 2],
    drag: Option<Point<Pixels>>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            scale: 1.,
            offset: [0.; 2],
            drag: None,
        }
    }
}

impl Camera {
    fn pan(&mut self, delta: [f32; 2]) {
        let edge = (self.scale - 1.) * 0.5;
        for (v, d) in self.offset.iter_mut().zip(delta) {
            *v = (*v + d).clamp(-edge, edge);
        }
    }
    fn zoom(&mut self, target: f32, anchor: [f32; 2]) {
        let next = target.clamp(1., 8.);
        let ratio = next / self.scale;
        self.scale = next;
        let [x, y] = self.offset;
        self.pan([
            (anchor[0] - x) * (1. - ratio),
            (anchor[1] - y) * (1. - ratio),
        ]);
        self.drag = None;
    }
}

fn relative_to(point: Point<Pixels>, bounds: Bounds<Pixels>) -> [f32; 2] {
    let p = point - bounds.center();
    [
        f32::from(p.x) / f32::from(bounds.size.width).max(1.),
        f32::from(p.y) / f32::from(bounds.size.height).max(1.),
    ]
}

#[derive(IntoElement)]
pub(super) struct Photo(pub(super) RetainedImage, pub(super) bool);

impl RenderOnce for Photo {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let controls = window.use_keyed_state(
            SharedString::from(format!("photo-camera-{}", self.0.id)),
            cx,
            |_, _| Camera::default(),
        );
        let camera = *controls.read(cx);
        let scale = camera.scale;
        let metrics = cx.product().metrics;
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measure = bounds.clone();
        let wheel = bounds.clone();
        let scroll = controls.clone();
        let down = controls.clone();
        let pan = controls.clone();
        let toggle = controls.clone();
        let click = bounds.clone();
        let up = controls.clone();
        let off = controls.clone();
        let ink = parts::on_scrim(cx);
        let mut tool = div()
            .absolute()
            .bottom(metrics.space_md())
            .rounded_full()
            .bg(parts::scrim(cx).opacity(0.82))
            .shadow_md()
            .flex()
            .items_center()
            .p(metrics.space_xxs())
            .id("zoom-controls")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation());
        for (id, label, tip, target) in [
            ("zoom-out", "−".to_owned(), crate::tr!(ZoomOut), scale / 1.5),
            (
                "zoom-reset",
                format!("{scale:.1}×"),
                crate::tr!(FitPhoto),
                1.,
            ),
            ("zoom-in", "+".to_owned(), crate::tr!(ZoomIn), scale * 1.5),
        ] {
            let control = controls.clone();
            tool = tool.child(
                Button::new(id)
                    .debug_selector(move || id.into())
                    .ghost()
                    .rounded_full()
                    .small()
                    .accessibility_label(tip)
                    .tooltip(tip)
                    .disabled((scale <= 1. && target < 1.) || (scale >= 8. && target > 8.))
                    .child(
                        div()
                            .text_color(ink)
                            .font_features(parts::tabular())
                            .child(label),
                    )
                    .on_click(move |_, _, cx| {
                        control.update(cx, |state, cx| {
                            state.zoom(target, [0.; 2]);
                            cx.notify();
                        })
                    }),
            );
        }
        let origin = (1. - scale) * 0.5;
        div()
            .id("zoom-photo")
            .relative()
            .max_w_full()
            .max_h_full()
            .flex()
            .justify_center()
            .rounded(metrics.radius_lg())
            .overflow_hidden()
            .cursor(if camera.drag.is_some() {
                CursorStyle::ClosedHand
            } else if scale > 1. {
                CursorStyle::OpenHand
            } else {
                CursorStyle::Arrow
            })
            .on_scroll(move |e, window, cx| {
                cx.stop_propagation();
                let delta = f32::from(e.delta.pixel_delta(window.rem_size()).y);
                if delta.abs() > 0. {
                    scroll.update(cx, |s, cx| {
                        s.zoom(
                            s.scale * (delta * 0.004).exp(),
                            relative_to(e.position, wheel.get()),
                        );
                        cx.notify();
                    });
                }
            })
            .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                if scale > 1. {
                    down.update(cx, |s, cx| {
                        s.drag = Some(e.position);
                        cx.notify();
                    });
                }
            })
            .on_mouse_move(move |e, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) && pan.read(cx).drag.is_some() {
                    pan.update(cx, |s, cx| {
                        if let Some(previous) = s.drag.replace(e.position) {
                            let area = bounds.get();
                            let [a, b] = relative_to(previous, area);
                            let [x, y] = relative_to(e.position, area);
                            s.pan([x - a, y - b]);
                            cx.notify();
                        }
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| release(&up, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| release(&off, cx))
            .on_click(move |e, _, cx| {
                cx.stop_propagation();
                if e.click_count() == 2 {
                    toggle.update(cx, |s, cx| {
                        s.zoom(
                            if s.scale > 1. { 1. } else { 2. },
                            relative_to(e.position(), click.get()),
                        );
                        cx.notify();
                    });
                }
            })
            // Keep the same intrinsic layout at every zoom level.
            .child(
                img(self.0.source(false))
                    .max_w_full()
                    .max_h_full()
                    .object_fit(gpui::ObjectFit::Contain)
                    .rounded(metrics.radius_lg())
                    .when(scale > 1., |img| img.opacity(0.)),
            )
            .when(scale > 1., |frame| {
                frame.child(
                    div()
                        .id("zoom-crop")
                        .debug_selector(|| "zoom-crop".into())
                        .absolute()
                        .left(relative(origin + camera.offset[0]))
                        .top(relative(origin + camera.offset[1]))
                        .w(relative(scale))
                        .h(relative(scale))
                        .child(
                            img(self.0.source(false))
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain),
                        ),
                )
            })
            .child(
                canvas(move |area, _, _| measure.set(area), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .when(!self.1, |el| el.child(tool))
    }
}

fn release(entity: &Entity<Camera>, cx: &mut App) {
    if entity.read(cx).drag.is_some() {
        entity.update(cx, |s, cx| {
            s.drag = None;
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(RetainedImage);
    impl gpui::Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().flex().child(Photo(self.0.clone(), false))
        }
    }

    #[gpui::test]
    fn zoom_buttons_change_the_visible_crop_and_restore_fit(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| {
            Fixture(RetainedImage::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Jpeg,
                include_bytes!("../../../assets/wallpapers/previews/alpine-dawn.jpg").to_vec(),
            )))
        });
        cx.run_until_parked();
        for (id, cropped) in [("zoom-in", true), ("zoom-reset", false)] {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let area = cx.debug_bounds(id).unwrap();
            cx.simulate_click(area.center(), gpui::Modifiers::default());
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            assert_eq!(cx.debug_bounds("zoom-crop").is_some(), cropped);
        }
    }

    #[test]
    fn zoom_preserves_point_under_pointer_and_clamps_pan() {
        let mut camera = Camera::default();
        camera.zoom(2., [0.25, -0.125]);
        assert_eq!(camera.offset, [-0.25, 0.125]);
        camera.pan([9., -9.]);
        assert_eq!(camera.offset, [0.5, -0.5]);
        camera.zoom(100., [0.; 2]);
        assert_eq!(camera.scale, 8.);
        camera.zoom(0.1, [0.; 2]);
        assert_eq!(camera.scale, 1.);
        assert_eq!(camera.offset, [0.; 2]);
    }
}
