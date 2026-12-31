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
        let mut controls = div().flex().flex_wrap().gap_2().p_2();
        for (action, title) in [
            ("chat", "Chat"),
            ("toggle_reply", "Toggle reply"),
            ("loading", "Loading"),
            ("connecting", "Connecting"),
            ("syncing", "Syncing"),
        ] {
            controls = controls.child(
                Button::new(action)
                    .label(title)
                    .on_click(cx.listener(move |view, _, _, cx| view.apply(action, cx))),
            );
        }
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

pub(crate) fn run() {
    let application = crate::platform::application().with_assets(crate::assets::Assets);
    crate::platform::run(application, |cx| {
        crate::platform::fonts(cx);
        gpui_component::init(cx);
        crate::theme::init_qa(cx);
        let view = cx.new(|_| Preview {
            screen: "chat",
            reply: false,
        });
        let root = view.clone();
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
            cx.new(|cx| gpui_component::Root::new(root, window, cx))
        });
        cx.spawn(async move |cx| {
            let Ok(handle) = opening.await else {
                cx.update(|cx| cx.quit());
                return;
            };
            let handle: AnyWindowHandle = handle.into();
            while let Some(action) = smol::unblock(read_action).await {
                let result = handle.update(cx, |_, window, cx| {
                    match action.as_str() {
                        "narrow" => window.resize(size(px(360.), px(640.))),
                        "wide" => window.resize(size(px(1080.), px(720.))),
                        _ => view.update(cx, |view, cx| view.apply(&action, cx)),
                    }
                    window.refresh();
                    let viewport = window.viewport_size();
                    let mut state = json!({
                        "synthetic":true,"revision":option_env!("VELO_REV"),
                        "screen":view.read(cx).screen,"reply":view.read(cx).reply,
                        "width":f32::from(viewport.width),"height":f32::from(viewport.height)
                    });
                    if action == "capture" {
                        capture(window, cx, &mut state);
                    }
                    state
                });
                let Ok(reply) = result else {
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

fn read_action() -> Option<String> {
    let mut action = String::new();
    std::io::stdin()
        .lock()
        .take(64)
        .read_line(&mut action)
        .ok()?;
    action.ends_with('\n').then(|| action.trim().to_owned())
}

fn write_reply(reply: Value) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{reply}").is_ok() && out.flush().is_ok()
}

#[cfg(not(windows))]
fn capture(_: &mut Window, _: &mut App, _: &mut Value) {}

#[cfg(windows)]
fn capture(window: &mut Window, cx: &mut App, state: &mut Value) {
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
