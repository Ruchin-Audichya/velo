//! Bundled highlights for an installed release. Never render remote release text.
use super::*;
use crate::{
    components::{ProductIcon, parts},
    motion,
    theme::liquid_glass::{Surface, glass_panel},
};
use gpui::{Animation, AnimationExt as _};
use gpui_component::{
    ActiveTheme as _, FocusTrapElement as _, Icon, IconName,
    button::{Button, ButtonVariants as _},
};
use std::time::Duration;

// Change alongside the highlights. A maintenance build without new copy stays quiet.
const RELEASE: &str = "1.7.0";
const EXIT: Duration = Duration::from_millis(165);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum State {
    Hidden,
    Pending,
    Open,
    Leaving,
}

impl State {
    pub(super) fn initial() -> Self {
        if !cfg!(test) && env!("CARGO_PKG_VERSION") == RELEASE && imp::unseen() {
            Self::Pending
        } else {
            Self::Hidden
        }
    }
    pub(super) fn visible(self, connected: bool) -> bool {
        match self {
            Self::Hidden => false,
            Self::Pending => connected,
            Self::Open | Self::Leaving => true,
        }
    }
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use std::path::PathBuf;
    fn marker() -> Option<PathBuf> {
        crate::platform::prefs::config_dir()
            .map(|dir| dir.join(format!("whats-new-{}.seen", super::RELEASE)))
    }
    pub(super) fn unseen() -> bool {
        marker().is_some_and(|path| !path.exists())
    }
    pub(super) fn remember(cx: &gpui::App) {
        if cfg!(test) || env!("CARGO_PKG_VERSION") != super::RELEASE {
            return;
        }
        if let Some(path) = marker() {
            cx.background_executor()
                .spawn(async move {
                    if let Some(dir) = path.parent()
                        && let Err(e) = std::fs::create_dir_all(dir)
                            .and_then(|()| std::fs::File::create_new(&path))
                        && e.kind() != std::io::ErrorKind::AlreadyExists
                    {
                        log::warn!("Could not save release acknowledgement: {e}");
                    }
                })
                .detach();
        }
    }
}
#[cfg(target_family = "wasm")]
mod imp {
    pub(super) fn unseen() -> bool {
        false
    }
    pub(super) fn remember(_: &gpui::App) {}
}

impl WhatsAppApp {
    pub(crate) fn open_news(&mut self, cx: &mut Context<Self>) {
        self.news = State::Open;
        cx.notify();
    }
    pub(super) fn dismiss_news(&mut self, animate: bool, cx: &mut Context<Self>) -> bool {
        match self.news {
            State::Hidden => return false,
            State::Leaving => return true,
            _ => {}
        }
        imp::remember(cx);
        if animate && !cx.reduce_motion() && motion::level() != motion::MotionLevel::Off {
            self.news = State::Leaving;
            let delay = cx.background_executor().timer(motion::duration(EXIT));
            cx.spawn(async move |entity: WeakEntity<Self>, cx| {
                delay.await;
                let _ = entity.update(cx, |app, cx| {
                    if app.news == State::Leaving {
                        app.news = State::Hidden;
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.news = State::Hidden;
        }
        cx.notify();
        true
    }
}

pub(super) fn render(
    state: State,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let m = cx.product().metrics;
    let t = cx.theme();
    let escape = app.clone();
    let close = app.clone();
    let advance = app.clone();
    let rows = [
        (ProductIcon::Image, crate::tr!(NewsTheme)),
        (ProductIcon::Paperclip, crate::tr!(NewsDocument)),
        (ProductIcon::Download, crate::tr!(NewsSave)),
        (ProductIcon::Image, crate::tr!(NewsGroup)),
        (ProductIcon::Grid, crate::tr!(NewsPalette)),
    ];
    let card = div()
        .id("release-highlights")
        .w_full()
        .max_w(m.scaled(470.))
        .max_h_full()
        .rounded(m.radius_xl())
        .bg(t.sidebar)
        .border_1()
        .border_color(t.border)
        .flex()
        .flex_col()
        .gap(m.space_xl())
        .p(m.space_xxl())
        .text_color(t.foreground)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(m.space_sm())
                .relative()
                .child(
                    div()
                        .size(m.scaled(62.))
                        .rounded_full()
                        .bg(t.primary.opacity(0.13))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::from(ProductIcon::VeloMark)
                                .size(m.scaled(42.))
                                .text_color(t.primary),
                        ),
                )
                .child(
                    div().absolute().top_0().right_0().child(
                        parts::icon_button(
                            "news-close",
                            Icon::new(IconName::Close).size(m.icon_small()),
                            crate::tr!(Close),
                            m.icon_button(),
                        )
                        .tab_stop(true)
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            close.update(cx, |app, cx| {
                                app.dismiss_news(false, cx);
                            });
                        }),
                    ),
                )
                .child(
                    div()
                        .text_size(m.text_title())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(crate::tr!(NewsTitle)),
                )
                .child(
                    div()
                        .text_size(m.text_small())
                        .text_color(t.primary)
                        .child(format!("Velo {RELEASE}")),
                ),
        )
        .child(
            div()
                .id("news-rows")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(m.space_lg())
                .children(rows.into_iter().enumerate().map(|(index, (icon, text))| {
                    let row = div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(m.space_lg())
                        .child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .size(m.scaled(36.))
                                .rounded(m.radius_md())
                                .bg(t.primary.opacity(0.09))
                                .items_center()
                                .justify_center()
                                .child(Icon::from(icon).size(m.scaled(20.)).text_color(t.primary)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(m.text_body())
                                .child(text),
                        );
                    motion::stagger_in(row, ("news-item", index), index, m.space_sm())
                })),
        )
        .child(
            Button::new("news-continue")
                .debug_selector(|| "news-continue".into())
                .primary()
                .w_full()
                .h(m.scaled(44.))
                .rounded(m.radius_lg())
                .label(crate::tr!(NewsContinue))
                .tab_stop(true)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    advance.update(cx, |app, cx| {
                        app.dismiss_news(true, cx);
                    });
                }),
        );
    let card = glass_panel(card, Surface::Popover, cx);
    let card = if state == State::Leaving {
        let distance = motion::travel(m.space_xl());
        card.with_animation(
            "news-depart",
            Animation::new(motion::duration(EXIT)),
            move |el, t| el.relative().top(distance * t * t),
        )
        .into_any_element()
    } else {
        motion::rise_in(card, "news-arrive", m.space_xl()).into_any_element()
    };
    let overlay = div()
        .id("news-modal")
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(m.space_lg())
        .bg(parts::scrim(cx).opacity(0.58))
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_action(move |_: &CloseOverlay, _, cx| {
            cx.stop_propagation();
            escape.update(cx, |app, cx| {
                app.dismiss_news(false, cx);
            });
        })
        .on_key_down(move |event, _, cx| {
            if event.keystroke.key == "enter" {
                cx.stop_propagation();
                app.update(cx, |app, cx| {
                    app.dismiss_news(true, cx);
                });
            }
        })
        .child(card)
        .focus_trap("news-trap", focus);
    if state == State::Leaving {
        overlay
            .with_animation(
                "news-dismiss",
                Animation::new(motion::duration(EXIT)),
                |el, t| el.opacity(1. - t * t),
            )
            .into_any_element()
    } else {
        overlay.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn release_card_handles_escape_and_continue(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(clock);
        for escape in [true, false] {
            cx.update(|_, cx| app.update(cx, |app, cx| app.open_news(cx)));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let button = cx.debug_bounds("news-continue").expect("Continue button");
            if escape {
                cx.simulate_keystrokes("escape");
            } else {
                cx.simulate_click(button.center(), gpui::Modifiers::default());
            }
            cx.run_until_parked();
            cx.read(|cx| {
                let state = app.read(cx).news;
                assert!(
                    state == State::Hidden || (!escape && state == State::Leaving),
                    "{state:?}"
                );
            });
            clock
                .background_executor
                .advance_clock(Duration::from_millis(400));
            cx.run_until_parked();
            cx.read(|cx| assert_eq!(app.read(cx).news, State::Hidden));
        }
    }

    #[test]
    fn automatic_highlights_wait_for_connection_and_manual_review_works_offline() {
        assert!(!State::Pending.visible(false));
        assert!(State::Pending.visible(true));
        assert!(State::Open.visible(false));
        assert!(!State::Hidden.visible(true));
    }
}
