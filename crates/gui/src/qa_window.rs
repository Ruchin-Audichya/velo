//! A single synthetic GPUI surface. This entry point never constructs
//! WhatsAppApp, registers a URL handler, or connects to a daemon.
use std::io::{BufRead as _, Read as _, Write as _};

use gpui::{prelude::*, *};
use gpui_component::ActiveTheme as _;
use gpui_component::button::Button;
use serde_json::{Value, json};

use crate::components::{BubbleText, render_rich_text};
use crate::responsive::{MobilePanel, ResponsiveLayout};

struct Preview {
    screen: &'static str,
    reply: bool,
}

impl Preview {
    fn apply(&mut self, action: &str, cx: &mut Context<Self>) {
        match action {
            "loading" => self.screen = "loading",
            "connecting" => self.screen = "connecting",
            "syncing" => self.screen = "syncing",
            "chat" => self.screen = "chat",
            "toggle_reply" => {
                self.screen = "chat";
                self.reply = !self.reply;
            }
            _ => return,
        }
        cx.notify();
    }

    fn control(action: &'static str, title: &'static str, cx: &Context<Self>) -> Button {
        Button::new(action)
            .label(title)
            .on_click(cx.listener(move |view, _, _, cx| view.apply(action, cx)))
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = ResponsiveLayout::new(
            window.viewport_size(),
            MobilePanel::Chat,
            crate::theme::Metrics::default(),
        );
        let message = |text: &str, index: u64| {
            div()
                .max_w(layout.max_bubble_width())
                .p_3()
                .rounded_lg()
                .bg(cx.theme().secondary)
                .child(render_rich_text(
                    &BubbleText::of(text),
                    format!("qa-{index}").into(),
                    index,
                    cx.theme().link,
                    cx,
                ))
        };
        let body = match self.screen {
            "loading" => crate::views::render_loading_view(cx).into_any_element(),
            "connecting" => crate::views::render_connecting_view(cx).into_any_element(),
            "syncing" => crate::views::render_syncing_view(cx).into_any_element(),
            _ => div()
                .flex()
                .flex_col()
                .items_start()
                .p_4()
                .gap_3()
                .child("QA peer")
                .child(message("Can you check how this *message* wraps?", 1))
                .when(self.reply, |el| {
                    el.child(message("Yes, this is a simulated reply.", 2))
                })
                .into_any_element(),
        };
        let controls = if layout.is_mobile() {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .p_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(Self::control("chat", "Chat", cx))
                        .child(Self::control("toggle_reply", "Toggle reply", cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(Self::control("loading", "Loading", cx))
                        .child(Self::control("connecting", "Connecting", cx))
                        .child(Self::control("syncing", "Syncing", cx)),
                )
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .p_2()
                .child(Self::control("chat", "Chat", cx))
                .child(Self::control("toggle_reply", "Toggle reply", cx))
                .child(Self::control("loading", "Loading", cx))
                .child(Self::control("connecting", "Connecting", cx))
                .child(Self::control("syncing", "Syncing", cx))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(controls)
            .child(div().flex_1().min_h_0().child(body))
    }
}

const RESIZE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) fn run() {
    let application = crate::platform::application().with_assets(crate::assets::Assets);
    crate::platform::run(application, |cx| {
        crate::platform::fonts(cx);
        gpui_component::init(cx);
        crate::theme::init_qa(cx);
        let (bounds_tx, bounds) = smol::channel::bounded(1);
        let view = cx.new(|_| Preview {
            screen: "chat",
            reply: false,
        });
        let root = view.clone();
        let observer = view.clone();
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Velo QA | Synthetic preview".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(720.), px(600.)),
                cx,
            ))),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            observer.update(cx, |_, cx| {
                cx.observe_window_bounds(window, move |_, _, _| {
                    let _ = bounds_tx.try_send(());
                })
                .detach();
            });
            cx.new(|cx| gpui_component::Root::new(root, window, cx))
        });
        cx.spawn(async move |cx| {
            let Ok(handle) = opening.await else {
                cx.update(|cx| cx.quit());
                return;
            };
            let handle: AnyWindowHandle = handle.into();
            while let Some(action) = smol::unblock(read_action).await {
                let result = match action.as_str() {
                    "narrow" => {
                        resize_preview(handle, cx, &bounds, &view, size(px(360.), px(640.))).await
                    }
                    "wide" => {
                        resize_preview(handle, cx, &bounds, &view, size(px(1080.), px(720.))).await
                    }
                    _ => handle
                        .update(cx, |_, window, cx| {
                            view.update(cx, |view, cx| view.apply(&action, cx));
                            window.refresh();
                            let mut state = preview_state(&view, window, cx);
                            if action == "capture" {
                                capture(window, cx, &mut state);
                            }
                            state
                        })
                        .ok(),
                };
                let Some(reply) = result else {
                    break;
                };
                if !smol::unblock(move || write_reply(reply)).await {
                    break;
                }
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn preview_state(view: &Entity<Preview>, window: &Window, cx: &App) -> Value {
    let viewport = window.viewport_size();
    let preview = view.read(cx);
    json!({
        "synthetic":true,"revision":option_env!("VELO_REV"),
        "screen":preview.screen,"reply":preview.reply,
        "width":f32::from(viewport.width),"height":f32::from(viewport.height)
    })
}

/// Resize the preview and wait for the platform to report the new bounds.
///
/// Windows applies `resize` later on the platform executor. Waiting for the
/// bounds observer keeps the reply from describing the previous size. If the
/// OS clamps or refuses the request, the timeout returns the measured size.
async fn resize_preview(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
    bounds: &smol::channel::Receiver<()>,
    view: &Entity<Preview>,
    target: Size<Pixels>,
) -> Option<Value> {
    while bounds.try_recv().is_ok() {}
    let before = handle
        .update(cx, |_, window, _| {
            let before = window.viewport_size();
            if before != target {
                window.resize(target);
                window.refresh();
            }
            before
        })
        .ok()?;
    if before != target {
        let settled = async {
            while bounds.recv().await.is_ok() {
                let measured = handle
                    .update(cx, |_, window, _| window.viewport_size())
                    .ok()?;
                if measured == target || measured != before {
                    return Some(());
                }
            }
            None
        };
        let _ = crate::platform::clock::with_timeout(settled, RESIZE_TIMEOUT).await;
    }
    handle
        .update(cx, |_, window, cx| preview_state(view, window, cx))
        .ok()
}

pub(crate) fn read_action() -> Option<String> {
    let mut action = String::new();
    std::io::stdin()
        .lock()
        .take(8192)
        .read_line(&mut action)
        .ok()?;
    action.ends_with('\n').then(|| action.trim().to_owned())
}

pub(crate) fn write_reply(reply: Value) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{reply}").is_ok() && out.flush().is_ok()
}

#[cfg(not(windows))]
fn capture(_: &mut Window, _: &mut App, _: &mut Value) {}

#[cfg(windows)]
pub(crate) fn capture(window: &mut Window, cx: &mut App, state: &mut Value) {
    use image::ImageEncoder as _;

    let viewport = window.viewport_size();
    let scale = window.scale_factor();
    if f32::from(viewport.width) * f32::from(viewport.height) * scale * scale > 4_194_304. {
        return;
    }
    window.draw(cx).clear(cx);
    let Ok(frame) = window.render_to_image() else {
        return;
    };
    let mut bytes = Vec::new();
    let png = image::codecs::png::PngEncoder::new(&mut bytes);
    if png
        .write_image(
            frame.as_raw(),
            frame.width(),
            frame.height(),
            image::ExtendedColorType::Rgba8,
        )
        .is_ok()
        && bytes.len() <= 5 * 1024 * 1024
    {
        state["png"] = json!(velo_core::base64::encode(&bytes));
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AnyWindowHandle, px, size};
    use serde_json::json;

    use super::{Preview, resize_preview};

    #[gpui::test]
    async fn resize_reports_the_measured_size(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init_qa(cx);
        });
        let (bounds_tx, bounds) = smol::channel::bounded(1);
        let window = cx.open_window(size(px(720.), px(600.)), |window, cx| {
            cx.observe_window_bounds(window, move |_, _, _| {
                let _ = bounds_tx.try_send(());
            })
            .detach();
            Preview {
                screen: "chat",
                reply: false,
            }
        });
        let view = window.root(cx).unwrap();
        let handle: AnyWindowHandle = window.into();
        let requested = size(px(360.), px(640.));
        let task = cx.spawn(move |mut cx| async move {
            resize_preview(handle, &mut cx, &bounds, &view, requested).await
        });
        cx.run_until_parked();
        let constrained = size(px(320.), px(560.));
        cx.simulate_window_resize(handle, constrained);
        cx.run_until_parked();
        let reply = task.await.expect("preview should reply");
        assert_eq!(reply["width"], json!(320.));
        assert_eq!(reply["height"], json!(560.));
    }
}
