//! Appearance: the theme, as controls over the same file you can hand-edit.

use crate::theme::liquid_glass::LiquidSurface as _;
use gpui::{
    App, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, IconName, Selectable as _, Sizable as _};

use super::panes::{setting_card, setting_row};
use crate::app::quick_reactions::QuickReactionEditor;
use crate::app::{SettingsState, WhatsAppApp};
use crate::theme::config::{MAX_FONT_SIZE, MIN_FONT_SIZE};
use crate::theme::doodle::DoodleSize;
use crate::theme::material::Glass;
use crate::theme::metrics::Density;
use crate::theme::quick_reactions;
use crate::theme::typeface::Typeface;
use crate::theme::{ActiveProductTheme as _, Metrics, Preset};

use super::panes::{group, label, stack};

/// Which choice a preset card makes when clicked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PresetSlot {
    /// The theme in force when not following the system.
    Manual,
    Light,
    Dark,
}

/// The gallery's All / Dark / Light filter.
static THEME_FILTER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn render(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let drawn =
        crate::app::settings::drawn_preset(&settings.draft, crate::theme::system_is_dark(cx));
    stack(metrics)
        // First, for the month it is there: whoever minds it finds it at once.
        .children(crate::winter::season().then(|| render_winter(entity.clone(), metrics, cx)))
        .child(render_presets(settings, entity.clone(), metrics, cx))
        .when(
            crate::app::settings::shows_accents(&settings.draft, drawn),
            |el| el.child(render_accents(settings, entity.clone(), metrics, cx)),
        )
        .when(drawn.is_clear(), |el| {
            el.child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(ClearHint)),
            )
        })
        .children(render_window_material(
            settings,
            drawn,
            entity.clone(),
            metrics,
            cx,
        ))
        .child(render_wallpapers(settings, entity, metrics, cx))
}

/// The snow's switches, while there is snow.
fn render_winter(
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let labs = crate::labs::current();
    let choice = |id, title, hint, on: bool, set: fn(&mut crate::labs::Labs, bool)| {
        let entity = entity.clone();
        setting_row(
            title,
            Some(hint),
            gpui_component::switch::Switch::new(id)
                .checked(on)
                .accessibility_label(title)
                .cursor_pointer()
                .on_click(move |on, _, cx| {
                    let on = *on;
                    entity.update(cx, |app, cx| {
                        app.change_labs(move |labs| set(labs, on), cx);
                        // Switched on, it shows at once what it does.
                        crate::winter::hush();
                        crate::winter::snow(cx);
                    });
                }),
            metrics,
            cx,
        )
    };
    let mut rows = vec![choice(
        "winter-snow",
        crate::tr!(WinterSnow),
        crate::tr!(WinterSnowHint),
        !labs.no_snow,
        |labs, on| labs.no_snow = !on,
    )];
    if cfg!(windows) && !labs.no_snow {
        rows.push(choice(
            "winter-taskbar",
            crate::tr!(WinterTaskbar),
            crate::tr!(WinterTaskbarHint),
            !labs.no_taskbar_snow,
            |labs, on| labs.no_taskbar_snow = !on,
        ));
    }
    group(
        label(crate::tr!(Winter), metrics, cx),
        setting_card(rows, metrics, cx),
        metrics,
    )
}

/// The presets, each showing what it actually looks like.
///
/// A swatch rather than a name alone: "Storm" means nothing until you see that
/// it is the same hues on a lifted ground.
fn render_presets(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let follow = settings.draft.follow_system;
    let toggle = entity.clone();
    let switch = gpui_component::switch::Switch::new("follow-system")
        .label(crate::tr!(MatchSystemAppearance))
        .accessibility_label(crate::tr!(MatchSystemAppearance))
        .large()
        .checked(follow)
        .cursor_pointer()
        .on_click(move |on, window, cx| {
            toggle.update(cx, |app, cx| app.set_follow_system(*on, window, cx));
        });
    if follow {
        let slot_row = |slot: PresetSlot, chosen: Preset, title: &'static str| {
            let entity = entity.clone();
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(metrics.space_sm())
                .child(label(title, metrics, cx))
                .child(
                    div().flex().flex_wrap().gap(metrics.space_lg()).children(
                        Preset::ALL
                            .into_iter()
                            .filter(move |preset| preset.is_dark() == (slot == PresetSlot::Dark))
                            .map(move |preset| {
                                render_preset_card(
                                    preset,
                                    preset == chosen,
                                    slot,
                                    entity.clone(),
                                    metrics,
                                    cx,
                                )
                            }),
                    ),
                )
        };
        return group(
            label(crate::tr!(ThemePreset), metrics, cx),
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(switch)
                .child(slot_row(
                    PresetSlot::Light,
                    settings.draft.light_theme,
                    crate::tr!(LightThemeSlot),
                ))
                .child(slot_row(
                    PresetSlot::Dark,
                    settings.draft.dark_theme,
                    crate::tr!(DarkThemeSlot),
                ))
                .into_any_element(),
            metrics,
        );
    }

    let active = settings.draft.preset;
    // A palette that no longer matches its preset is a custom theme, whether
    // it got that way through this screen or through the file. An accent
    // chosen below is not: it is the preset wearing one of its own colours,
    // and calling that "edited by hand" would unselect the theme it is on.
    let is_custom = settings.draft.palette != active.palette()
        && !(crate::app::settings::is_classic(active)
            && crate::theme::accent::Accent::ALL.into_iter().any(|accent| {
                let mut base = active.palette();
                accent.apply(&mut base, active.is_dark());
                base == settings.draft.palette
            }));

    // All, Dark or Light: with two dozen themes, half of them are the wrong
    // kind for the person looking. Kept for the session, not saved.
    let filter = THEME_FILTER.load(std::sync::atomic::Ordering::Relaxed);
    let primary = cx.theme().primary;
    let border = cx.theme().border;
    let chips = div().flex().flex_wrap().gap(metrics.space_sm()).children(
        [
            (0u8, crate::tr!(GalleryAll)),
            (1, crate::tr!(GalleryDark)),
            (2, crate::tr!(GalleryLight)),
            (3, crate::tr!(GalleryFavourites)),
            (4, crate::tr!(GalleryRecent)),
        ]
        .into_iter()
        .map(move |(value, text)| {
            let on = filter == value;
            div()
                .id(gpui::SharedString::from(format!("theme-filter-{value}")))
                .px(metrics.space_lg())
                .py(metrics.space_xxs())
                .rounded_full()
                .cursor_pointer()
                .text_size(metrics.text_small())
                .border_1()
                .border_color(if on { primary } else { border })
                .when(on, |el| el.bg(primary.opacity(0.14)).text_color(primary))
                .child(text)
                .on_click(move |_, _, cx| {
                    THEME_FILTER.store(value, std::sync::atomic::Ordering::Relaxed);
                    cx.refresh_windows();
                })
        }),
    );
    group(
        label(crate::tr!(ThemePreset), metrics, cx),
        div()
            .flex()
            .flex_wrap()
            .gap(metrics.space_lg())
            .child(div().w_full().child(switch))
            .child(
                div()
                    .w_full()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(AppearanceAutoSave)),
            )
            .child(div().w_full().child(chips))
            .children(
                (if filter == 4 {
                    settings.draft.recent.clone()
                } else {
                    Preset::ALL.to_vec()
                })
                .into_iter()
                .filter(move |preset| match filter {
                    1 => preset.is_dark(),
                    2 => !preset.is_dark(),
                    3 => settings.draft.favourites.contains(preset),
                    _ => true,
                })
                .map(|preset| {
                    let favourite = settings.draft.favourites.contains(&preset);
                    let app = entity.clone();
                    // In the preview's own ink, over the preview.
                    let star = hsla_of(preset.palette().foreground).opacity(if favourite {
                        1.
                    } else {
                        0.45
                    });
                    div()
                        .relative()
                        .child(render_preset_card(
                            preset,
                            preset == active && !is_custom,
                            PresetSlot::Manual,
                            entity.clone(),
                            metrics,
                            cx,
                        ))
                        .child(
                            Button::new(SharedString::from(format!("favourite-{}", preset.id())))
                                .absolute()
                                .top(metrics.space_lg())
                                .right(metrics.space_lg())
                                .small()
                                .ghost()
                                .cursor_pointer()
                                .icon(
                                    Icon::new(if favourite {
                                        IconName::StarFill
                                    } else {
                                        IconName::Star
                                    })
                                    .text_color(star),
                                )
                                .tooltip(if favourite {
                                    crate::tr!(GalleryUnstar)
                                } else {
                                    crate::tr!(GalleryStar)
                                })
                                .on_click(move |_, window, cx| {
                                    app.update(cx, |app, cx| {
                                        app.toggle_theme_favourite(preset, window, cx)
                                    })
                                }),
                        )
                }),
            )
            .when(is_custom && filter == 0, |el| {
                el.child(render_custom_card(metrics, cx))
            })
            .into_any_element(),
        metrics,
    )
}

fn render_preset_card(
    preset: Preset,
    is_selected: bool,
    slot: PresetSlot,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    // A card, but a command: choosing a preset applies it. As a `div` these
    // were the one settings control a keyboard could not reach, which is a
    // poor showing for the accessibility pane's neighbour.
    //
    // The whole card is one child, and the column lives inside it. A
    // `Button` lays its children out in a centred row of its own — styling
    // the button as a column styles the frame and not the content — so a
    // preview with a relative width had nothing to be relative to and
    // collapsed into a strip beside its own label.
    let id = match slot {
        PresetSlot::Manual => format!("preset-{}", preset.id()),
        PresetSlot::Light => format!("preset-light-{}", preset.id()),
        PresetSlot::Dark => format!("preset-dark-{}", preset.id()),
    };
    Button::new(SharedString::from(id))
        .ghost()
        .selected(is_selected)
        .w(metrics.preset_card_width())
        .h_auto()
        .p(metrics.space_md())
        .rounded(metrics.radius_lg())
        .border_1()
        .map(|el| {
            if is_selected {
                el.border_color(cx.theme().primary)
                    .bg(cx.theme().list_active)
            } else {
                el.border_color(cx.theme().border)
            }
        })
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(metrics.space_md())
                .child(render_swatch(preset, metrics, cx))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(metrics.space_md())
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().foreground)
                        .child(preset.label())
                        .when(is_selected, |el| {
                            el.child(
                                Icon::new(IconName::Check)
                                    .size(metrics.icon_small())
                                    .text_color(cx.theme().primary),
                            )
                        }),
                ),
        )
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| match slot {
                PresetSlot::Manual => app.set_theme_preset(preset, window, cx),
                PresetSlot::Light => app.set_light_theme(preset, window, cx),
                PresetSlot::Dark => app.set_dark_theme(preset, window, cx),
            });
        })
}

/// The accent: one swatch per colour, each a sent bubble in that colour so
/// the choice shows what it changes.
fn render_accents(
    _settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    use crate::theme::accent::Accent;
    // Swatches follow the theme on screen. While matching the system that is
    // the active slot, not the manual preset Settings still saves.
    let drawn = crate::theme::ActiveProductTheme::product(cx);
    let dark = drawn.preset.is_dark();
    let active = drawn.accent();
    let system = drawn.system_accent.map(Accent::System);
    let ground = drawn.palette.background;
    group(
        label(crate::tr!(AccentColour), metrics, cx),
        div().flex().flex_wrap().gap(metrics.space_lg()).children(
            system.into_iter().chain(Accent::ALL).map(|accent| {
                let selected = Some(accent) == active;
                let entity = entity.clone();
                let swatch = accent.swatch(dark);
                Button::new(SharedString::from(format!("accent-{}", accent.id())))
                    .ghost()
                    .selected(selected)
                    .when(Some(accent) == system, |el| {
                        el.tooltip(crate::tr!(AccentAutomaticHint))
                    })
                    .h_auto()
                    .p(metrics.space_sm())
                    .rounded(metrics.radius_lg())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(metrics.space_sm())
                            .child(
                                // A ring of the accent around a gap of the
                                // ground when chosen: the selection reads in
                                // the colour itself, not in a second one.
                                div()
                                    .size(metrics.avatar_inline() + metrics.space_sm())
                                    .rounded_full()
                                    .p(metrics.space_xxs())
                                    .border_2()
                                    .border_color(if selected {
                                        hsla_of(swatch)
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .child(
                                        div()
                                            .size_full()
                                            .rounded_full()
                                            .bg(hsla_of(swatch))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(selected, |el| {
                                                el.child(
                                                    Icon::new(IconName::Check)
                                                        .size(metrics.icon_small())
                                                        .text_color(hsla_of(ground)),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(metrics.text_small())
                                    .text_color(if selected {
                                        cx.theme().foreground
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .child(accent.label()),
                            ),
                    )
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |app, cx| app.set_accent(accent, window, cx));
                    })
            }),
        ),
        metrics,
    )
}

/// The chat wallpapers, each drawn as itself under a pair of bubbles, in
/// the colours of the theme on screen.
fn render_wallpapers(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    use crate::theme::wallpaper::Wallpaper;
    let active = settings.draft.wallpaper;
    let drawn = crate::theme::ActiveProductTheme::product(cx);
    let (palette, preset) = (drawn.palette, drawn.preset);
    let doodles = settings.draft.doodle_size;
    let sizes = active
        .doodle()
        .map(|_| render_doodle_sizes(doodles, entity.clone(), metrics, cx));
    group(
        // The sizes come and go beside the heading, in room it always has:
        // choosing a wallpaper must not move the cards under the pointer.
        div()
            .min_h(metrics.scaled(24.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(metrics.space_md())
            .child(label(crate::tr!(ChatWallpaper), metrics, cx))
            .children(sizes),
        div()
            .flex()
            .flex_wrap()
            .gap(metrics.space_lg())
            .children(Wallpaper::ALL.into_iter().map(|wallpaper| {
                let selected = wallpaper == active;
                let entity = entity.clone();
                let glass = Glass::resolve(preset, palette, wallpaper);
                let bubble = |colour, right: bool| {
                    div().flex().when(right, |el| el.justify_end()).child(
                        div()
                            .w(metrics.space_xxxl() * 1.6)
                            .h(metrics.space_lg())
                            .rounded(metrics.radius_md())
                            .bg(glass.as_ref().map_or_else(
                                || gpui::Background::from(hsla_of(colour)),
                                |surface| surface.bubble(right),
                            )),
                    )
                };
                Button::new(SharedString::from(format!("wallpaper-{}", wallpaper.id())))
                    .ghost()
                    .selected(selected)
                    .w(metrics.preset_card_width())
                    .h_auto()
                    .p(metrics.space_sm())
                    .rounded(metrics.radius_lg())
                    .border_1()
                    .border_color(if selected {
                        cx.theme().primary
                    } else {
                        cx.theme().border
                    })
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(metrics.space_sm())
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(metrics.space_xxxl() * 2.4)
                                    .rounded(metrics.radius_md())
                                    .overflow_hidden()
                                    .child(
                                        wallpaper
                                            .swatch(&palette, preset, doodles)
                                            .absolute()
                                            .inset_0(),
                                    )
                                    .child(
                                        div()
                                            .relative()
                                            .size_full()
                                            .flex()
                                            .flex_col()
                                            .justify_center()
                                            .gap(metrics.space_sm())
                                            .px(metrics.space_md())
                                            .child(bubble(palette.message_received, false))
                                            .child(bubble(palette.message_sent, true)),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .justify_between()
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().foreground)
                                    .child(wallpaper.label())
                                    .when(selected, |el| {
                                        el.child(
                                            Icon::new(IconName::Check)
                                                .size(metrics.icon_small())
                                                .text_color(cx.theme().primary),
                                        )
                                    }),
                            ),
                    )
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |app, cx| app.set_wallpaper(wallpaper, window, cx));
                    })
            })),
        metrics,
    )
}

/// How large the chosen doodle's drawings are.
fn render_doodle_sizes(
    active: DoodleSize,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(metrics.space_sm())
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(crate::tr!(DoodleSizeTitle)),
        )
        .children(DoodleSize::ALL.into_iter().map(|size| {
            let entity = entity.clone();
            Button::new(SharedString::from(format!("doodle-size-{}", size.id())))
                .small()
                .label(size.label())
                .map(|button| super::panes::chosen(button, size == active))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    entity.update(cx, |app, cx| app.set_doodle_size(size, window, cx));
                })
        }))
}

fn hsla_of(colour: crate::theme::palette::Rgb) -> Hsla {
    gpui::rgb(colour.0).into()
}

/// A miniature of the app: panel, two bubbles, accent.
fn render_swatch(preset: Preset, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let palette = preset.palette();
    let glass = Glass::resolve(preset, palette, cx.product().wallpaper);
    let product = cx.product();
    let hsla = |c| product.hsla(c);
    let bar = |colour: gpui::Background, width: f32| {
        div()
            .h(metrics.space_sm())
            .w(gpui::relative(width))
            .rounded_full()
            .bg(colour)
    };

    div()
        .w_full()
        .h(metrics.preset_preview_height())
        .rounded(metrics.radius_md())
        .overflow_hidden()
        .flex()
        .border_1()
        .border_color(hsla(palette.border))
        .bg(hsla(palette.background))
        .when(preset.is_clear(), |el| {
            el.bg(gpui::linear_gradient(
                125.,
                gpui::linear_color_stop(hsla(palette.ring), 0.),
                gpui::linear_color_stop(hsla(palette.background), 1.),
            ))
        })
        .child(
            div().w(gpui::relative(0.32)).h_full().bg(glass
                .as_ref()
                .map_or_else(|| hsla(palette.sidebar).into(), Glass::panel)),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .p(metrics.space_md())
                .flex()
                .flex_col()
                .justify_center()
                .gap(metrics.space_sm())
                .child(bar(
                    glass.as_ref().map_or_else(
                        || hsla(palette.message_received).into(),
                        |g| g.bubble(false),
                    ),
                    0.7,
                ))
                .child(
                    div().flex().justify_end().child(bar(
                        glass
                            .as_ref()
                            .map_or_else(|| hsla(palette.message_sent).into(), |g| g.bubble(true)),
                        0.55,
                    )),
                )
                .child(bar(hsla(palette.primary).into(), 0.3)),
        )
}

/// Where the row says the file has gone its own way.
///
/// Not a command — there is nothing to switch *to* — so it is a card and not
/// a button, but it is the same card: same width, same preview height, so
/// the row does not change shape the moment a hand-edit lands.
fn render_custom_card(metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .w(metrics.preset_card_width())
        .flex()
        .flex_col()
        .gap(metrics.space_md())
        .p(metrics.space_md())
        .rounded(metrics.radius_lg())
        .border_1()
        .border_color(cx.theme().primary)
        .bg(cx.theme().list_active)
        .child(
            div()
                .w_full()
                .h(metrics.preset_preview_height())
                .rounded(metrics.radius_md())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(metrics.space_xs())
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    Icon::new(IconName::Palette)
                        .size(metrics.icon())
                        .text_color(cx.theme().primary),
                )
                .child(
                    div()
                        .font_features(crate::components::parts::tabular())
                        .text_size(metrics.text_micro())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(EditedByHand)),
                ),
        )
        .child(
            div()
                .w_full()
                .text_size(metrics.text_small())
                .text_color(cx.theme().foreground)
                .child(crate::tr!(Custom)),
        )
}

pub(super) fn render_message_scale(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let active = settings.draft.message_scale;
    let sample = crate::tr!(MessageSizeSample);
    group(
        label(crate::tr!(MessageTextSize), metrics, cx),
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(metrics.space_md())
            .child(
                div().flex().flex_wrap().gap(metrics.space_sm()).children(
                    crate::theme::config::MESSAGE_SCALES
                        .into_iter()
                        .map(|scale| {
                            let entity = entity.clone();
                            Button::new(SharedString::from(format!("message-scale-{scale}")))
                                .label(format!("{scale}%"))
                                .map(|button| super::panes::chosen(button, scale == active))
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    entity.update(cx, |app, cx| {
                                        app.set_message_scale(scale, window, cx)
                                    });
                                })
                        }),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .p(metrics.space_md())
                    .rounded(metrics.radius_md())
                    .bg(cx.theme().list_active)
                    .text_color(cx.theme().foreground)
                    .text_size(metrics.text_message())
                    .line_height(gpui::relative(crate::theme::metrics::message_leading(
                        sample,
                    )))
                    .child(sample),
            ),
        metrics,
    )
}

/// The emoji offered first when reacting: each one opens the emoji grid to
/// be replaced, and the row goes back to the usual six in one step.
pub(crate) fn render_quick_reactions(
    row: &[&'static str],
    editor: Option<&QuickReactionEditor>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let active = editor.map(|editor| editor.slot);
    let cell = metrics.touch_target();
    let place = |slot: usize| {
        let entity = entity.clone();
        Button::new(("quick-reaction-place", slot))
            .outline()
            .rounded_full()
            .size(cell)
            .p_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(active == Some(slot), |button| {
                button
                    .bg(cx.theme().primary.opacity(0.22))
                    .border_color(cx.theme().primary)
            })
            .on_click(move |_, window, cx| {
                entity.update(cx, |app, cx| app.edit_quick_reaction(slot, window, cx));
            })
    };
    let places = row.iter().enumerate().map(|(slot, emoji)| {
        place(slot)
            .child(
                div()
                    .text_size(metrics.text_title())
                    .line_height(gpui::relative(1.0))
                    .child(crate::components::emoji_art::symbol(
                        emoji,
                        metrics.text_title(),
                    )),
            )
            .tooltip(*emoji)
            .accessibility_label(*emoji)
    });
    let add = (row.len() < quick_reactions::MOST).then(|| {
        place(row.len())
            .child(Icon::new(IconName::Plus).small())
            .tooltip(crate::tr!(QuickReactionsAdd))
            .accessibility_label(crate::tr!(QuickReactionsAdd))
    });
    let reset = (*row != quick_reactions::USUAL).then(|| {
        let entity = entity.clone();
        Button::new("quick-reactions-reset")
            .label(crate::tr!(QuickReactionsReset))
            .ghost()
            .small()
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                entity.update(cx, |app, cx| app.reset_quick_reactions(window, cx));
            })
    });
    let removable = row.len() > 1 && active.is_some_and(|slot| slot < row.len());
    group(
        label(crate::tr!(QuickReactions), metrics, cx),
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(metrics.space_md())
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(QuickReactionsHint)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(metrics.space_sm())
                    .children(places)
                    .children(add)
                    .children(reset),
            )
            .children(editor.map(|editor| {
                let pick = entity.clone();
                let close = entity.clone();
                let remove = entity.clone();
                div()
                    .id("quick-reaction-editor")
                    .w_full()
                    .max_w(metrics.touch_target() * 9.0)
                    .flex()
                    .flex_col()
                    .gap(metrics.space_sm())
                    .p(metrics.space_md())
                    .rounded(metrics.radius_lg())
                    .glass_card(cx.theme().secondary, cx)
                    // The wheel belongs to the grid, not to the page under it.
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(crate::components::emoji_grid::grid(
                        "quick-reaction-grid",
                        &editor.query,
                        editor.search.clone(),
                        metrics,
                        cx,
                        move |emoji, window, cx| {
                            pick.update(cx, |app, cx| app.pick_quick_reaction(emoji, window, cx));
                        },
                        move |_, cx| {
                            close.update(cx, |app, cx| {
                                app.close_quick_reaction_editor(cx);
                            });
                        },
                    ))
                    .when(removable, |el| {
                        el.child(
                            div().flex().child(
                                Button::new("quick-reaction-remove")
                                    .label(crate::tr!(Remove))
                                    .ghost()
                                    .small()
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        remove.update(cx, |app, cx| {
                                            app.remove_quick_reaction(window, cx);
                                        });
                                    }),
                            ),
                        )
                    })
            })),
        metrics,
    )
}

/// What the window is made of, and how far that shows.
///
/// Nothing at all where no window has a material. Anywhere else the choices
/// this system cannot draw stay in the row, greyed, with the reason under it:
/// a list that is shorter on one computer than on another explains nothing.
fn render_window_material(
    settings: &SettingsState,
    drawn: Preset,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    use crate::theme::window_material::{SeeThrough, WindowMaterial};
    let desktop = crate::platform::backdrop::desktop();
    let listed = WindowMaterial::listed(desktop);
    if listed.is_empty() {
        return None;
    }
    let active = settings.draft.window_material;
    let reach = settings.draft.see_through;
    // The most particular reason first: a different theme, then a switch
    // further down this page, then one in the system's own settings.
    let blocked = if drawn.is_glass() {
        Some(crate::tr!(MaterialGlassTheme))
    } else if settings.draft.reduce_transparency {
        Some(crate::tr!(MaterialReduced))
    } else if !cx.product().system_effects {
        Some(crate::tr!(MaterialSystemOff))
    } else {
        None
    };
    let note = |text: &'static str| {
        div()
            .text_size(metrics.text_small())
            .text_color(cx.theme().muted_foreground)
            .child(text)
    };
    let chip = |id: String, text: &'static str, selected: bool, enabled: bool| {
        Button::new(SharedString::from(id))
            .label(text)
            .map(|b| super::panes::chosen(b, selected))
            .px(metrics.space_xl())
            .py(metrics.space_md())
            .rounded(metrics.radius_md())
            .text_size(metrics.text_small())
            .disabled(!enabled)
            .when(enabled, |b| b.cursor_pointer())
    };
    let row = || div().flex().flex_wrap().gap(metrics.space_md());
    let works = blocked.is_none() && active.works_on(desktop);
    let pick = entity.clone();

    Some(group(
        label(crate::tr!(WindowMaterialTitle), metrics, cx),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .child(row().children(listed.iter().map(|&material| {
                let entity = pick.clone();
                chip(
                    format!("window-material-{}", material.id()),
                    material.label(),
                    material == active,
                    blocked.is_none() && material.works_on(desktop),
                )
                .on_click(move |_, window, cx| {
                    entity.update(cx, |app, cx| app.set_window_material(material, window, cx));
                })
            })))
            .children(works.then(|| note(active.hint())))
            .children(
                blocked
                    .or_else(|| WindowMaterial::missing(desktop))
                    .map(note),
            )
            .when(works && active != WindowMaterial::Off, |el| {
                el.child(label(crate::tr!(SeeThroughTitle), metrics, cx))
                    .child(row().children(SeeThrough::ALL.into_iter().map(|choice| {
                        let entity = entity.clone();
                        chip(
                            format!("see-through-{}", choice.id()),
                            choice.label(),
                            choice == reach,
                            true,
                        )
                        .on_click(move |_, window, cx| {
                            entity.update(cx, |app, cx| app.set_see_through(choice, window, cx));
                        })
                    })))
                    .child(note(reach.hint()))
            }),
        metrics,
    ))
}

pub(super) fn render_density(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let active = settings.draft.density;

    group(
        label(crate::tr!(Density), metrics, cx),
        div()
            .flex()
            .flex_wrap()
            .gap(metrics.space_md())
            // `Button`s, because picking a density changes application
            // state: a styled `div` carries no focus handle and no keyboard
            // activation, and this pane is where someone adjusting the
            // interface to suit them is most likely to be doing it without a
            // pointer.
            .children(Density::ALL.into_iter().map(|density| {
                let entity = entity.clone();
                Button::new(SharedString::from(format!("density-{}", density.id())))
                    .label(density.label())
                    .map(|b| super::panes::chosen(b, density == active))
                    .px(metrics.space_xl())
                    .py(metrics.space_md())
                    .rounded(metrics.radius_md())
                    .text_size(metrics.text_small())
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |app, cx| app.set_theme_density(density, window, cx));
                    })
            })),
        metrics,
    )
}

/// How much the interface moves: Off, Minimal, Balanced or Expressive.
///
/// Windows' own "Animation effects" switch still wins: with it off, every
/// animation ends the moment it starts whatever is chosen here.
pub(super) fn render_motion(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let active = settings.draft.motion;
    let toggle = entity.clone();
    group(
        label(crate::tr!(GraphicsMotion), metrics, cx),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .child(
                gpui_component::switch::Switch::new("reduce-transparency")
                    .label(crate::tr!(ReduceTransparency))
                    .accessibility_label(crate::tr!(ReduceTransparency))
                    .large()
                    .checked(settings.draft.reduce_transparency)
                    .cursor_pointer()
                    .on_click(move |reduce, window, cx| {
                        toggle.update(cx, |app, cx| {
                            app.set_reduce_transparency(*reduce, window, cx)
                        });
                    }),
            )
            .child(label(crate::tr!(MotionTitle), metrics, cx))
            .child(div().flex().flex_wrap().gap(metrics.space_md()).children(
                crate::motion::MotionLevel::ALL.into_iter().map(|level| {
                    let entity = entity.clone();
                    Button::new(SharedString::from(format!("motion-{}", level.id())))
                        .label(level.label())
                        .map(|b| super::panes::chosen(b, level == active))
                        .px(metrics.space_xl())
                        .py(metrics.space_md())
                        .rounded(metrics.radius_md())
                        .text_size(metrics.text_small())
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            entity.update(cx, |app, cx| app.set_theme_motion(level, window, cx));
                        })
                }),
            )),
        metrics,
    )
}

/// The face the interface is set in, each choice drawn in its own.
pub(super) fn render_typeface(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let active = settings.draft.typeface;
    group(
        label(crate::tr!(TypefaceTitle), metrics, cx),
        div()
            .debug_selector(|| "settings-typeface".into())
            .flex()
            .flex_wrap()
            .gap(metrics.space_lg())
            .children(crate::platform::fonts::offered(cx).iter().map(|&typeface| {
                render_typeface_card(typeface, typeface == active, entity.clone(), metrics, cx)
            })),
        metrics,
    )
}

fn render_typeface_card(
    typeface: Typeface,
    selected: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let family = crate::platform::fonts::ui_family(typeface, cx);
    Button::new(SharedString::from(format!("typeface-{}", typeface.id())))
        .ghost()
        .selected(selected)
        .w(metrics.preset_card_width())
        .h_auto()
        .p(metrics.space_md())
        .rounded(metrics.radius_lg())
        .border_1()
        .border_color(if selected {
            cx.theme().primary
        } else {
            cx.theme().border
        })
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(metrics.space_xs())
                .font_family(family)
                .text_color(cx.theme().foreground)
                .child(
                    div()
                        .text_size(metrics.scaled(26.))
                        .line_height(metrics.scaled(34.))
                        .child("Aa"),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(metrics.space_sm())
                        .text_size(metrics.text_small())
                        .child(div().min_w_0().truncate().child(typeface.label()))
                        .when(selected, |el| {
                            el.child(
                                Icon::new(IconName::Check)
                                    .size(metrics.icon_small())
                                    .text_color(cx.theme().primary),
                            )
                        }),
                ),
        )
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| app.set_typeface(typeface, window, cx));
        })
}

/// The base font, which is the application's zoom control.
///
/// Stepped rather than a free slider: the interesting range is small, and
/// discrete steps are reachable from the keyboard where a drag is not.
pub(super) fn render_font_size(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let size = settings.draft.font_size;
    let smaller = entity.clone();
    let larger = entity;

    group(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(metrics.space_lg())
            .child(label(crate::tr!(BaseFontSize), metrics, cx))
            .child(
                div()
                    .font_features(crate::components::parts::tabular())
                    .text_size(metrics.text_meta())
                    .text_color(cx.theme().foreground)
                    .child(format!("{size:.0}px")),
            ),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .child(
                div()
                    .debug_selector(|| "settings-font-controls".into())
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(metrics.space_md())
                    .child(
                        Button::new("font-smaller")
                            .icon(IconName::Minus)
                            .outline()
                            .small()
                            .tooltip(crate::tr!(Smaller))
                            .disabled(size <= MIN_FONT_SIZE)
                            .when(size > MIN_FONT_SIZE, |button| button.cursor_pointer())
                            .on_click(move |_, window, cx| {
                                smaller.update(cx, |app, cx| app.step_font_size(-1.0, window, cx));
                            }),
                    )
                    .child(render_scale(size, metrics, cx))
                    .child(
                        Button::new("font-larger")
                            .icon(IconName::Plus)
                            .outline()
                            .small()
                            .tooltip(crate::tr!(Larger))
                            .disabled(size >= MAX_FONT_SIZE)
                            .when(size < MAX_FONT_SIZE, |button| button.cursor_pointer())
                            .on_click(move |_, window, cx| {
                                larger.update(cx, |app, cx| app.step_font_size(1.0, window, cx));
                            }),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "settings-font-description".into())
                    .min_w_0()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(SpacingControlsAndIconsScaleWithThisNotJustText)),
            ),
        metrics,
    )
}

fn render_scale(size: f32, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let fraction = ((size - MIN_FONT_SIZE) / (MAX_FONT_SIZE - MIN_FONT_SIZE)).clamp(0.0, 1.0);

    div()
        .flex_1()
        .h(metrics.space_xs())
        .rounded_full()
        .glass_card(cx.theme().secondary, cx)
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded_full()
                .bg(cx.theme().primary),
        )
}

/// Where the theme lives, and what it could not honour.
pub(super) fn render_theme_file(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let path = settings
        .config_location()
        .unwrap_or_else(|| crate::tr!(NowhereToKeepAThemeOnThisPlatform).to_string());
    let problems = settings.draft.problems.clone();
    let is_dirty = settings.is_dirty();

    let save_entity = entity.clone();
    let reload_entity = entity.clone();
    let revert_entity = entity;

    group(
        div()
            .debug_selector(|| "settings-theme-file-header".into())
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(metrics.space_lg())
            .child(label(crate::tr!(ThemeFile), metrics, cx))
            .child(
                div()
                    .debug_selector(|| "settings-theme-file-actions".into())
                    .flex()
                    .flex_wrap()
                    .gap(metrics.space_md())
                    .when(is_dirty, |el| {
                        el.child(
                            Button::new("theme-revert")
                                .label(crate::tr!(Revert))
                                .ghost()
                                .small()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    revert_entity
                                        .update(cx, |app, cx| app.revert_theme(window, cx));
                                }),
                        )
                    })
                    .child(
                        Button::new("theme-reload")
                            .label(crate::tr!(Reload))
                            .outline()
                            .small()
                            .tooltip(crate::tr!(ReReadTheFileFromDisk))
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                reload_entity.update(cx, |app, cx| app.reload_theme(window, cx));
                            }),
                    )
                    .child(
                        Button::new("theme-save")
                            .label(crate::tr!(Save))
                            .primary()
                            .small()
                            .disabled(!is_dirty)
                            .when(is_dirty, |button| button.cursor_pointer())
                            .on_click(move |_, _window, cx| {
                                save_entity.update(cx, |app, cx| app.save_theme(cx));
                            }),
                    ),
            ),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .child(
                div()
                    .id("theme-location")
                    .min_w_0()
                    .overflow_x_scroll()
                    .p(metrics.space_lg())
                    .rounded(metrics.radius_md())
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(cx.theme().border)
                    .font_features(crate::components::parts::tabular())
                    .text_size(metrics.text_meta())
                    .text_color(cx.theme().muted_foreground)
                    .child(path),
            )
            // What Save would put in that file. Read-only on purpose: this
            // pane's controls are the way to change it, and a text field
            // would be a second, worse editor of the same thing.
            .child(
                div()
                    .id("theme-json")
                    .min_w_0()
                    .overflow_x_scroll()
                    .max_h(metrics.config_block_height())
                    .overflow_y_scroll()
                    .p(metrics.space_lg())
                    .rounded(metrics.radius_md())
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(cx.theme().border)
                    .font_features(crate::components::parts::tabular())
                    .text_size(metrics.text_micro())
                    .text_color(cx.theme().muted_foreground)
                    .child(settings.draft_json()),
            )
            // Only when there is something to say. The file is usually fine,
            // and an empty "no problems" panel is noise.
            .when(!problems.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(metrics.space_md())
                        .p(metrics.space_lg())
                        .rounded(metrics.radius_md())
                        .bg(cx.theme().warning.opacity(0.12))
                        .border_1()
                        .border_color(cx.theme().warning.opacity(0.4))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(metrics.space_md())
                                .text_size(metrics.text_small())
                                .text_color(cx.theme().warning)
                                .child(
                                    Icon::new(IconName::TriangleAlert).size(metrics.icon_small()),
                                )
                                .child(
                                    // The point of the fallback: nothing broke,
                                    // some keys were simply not applied.
                                    crate::tr!(ThemeWarning),
                                ),
                        )
                        .children(problems.into_iter().map(|problem| {
                            div()
                                .font_features(crate::components::parts::tabular())
                                .text_size(metrics.text_micro())
                                .text_color(cx.theme().muted_foreground)
                                .child(problem)
                        })),
                )
            }),
        metrics,
    )
}

pub(super) fn render_language(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    group(
        label(crate::tr!(Language), metrics, cx),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .child(
                div().flex().flex_wrap().gap(metrics.space_md()).children(
                    std::iter::once(None)
                        .chain(crate::i18n::Language::ALL.iter().copied().map(Some))
                        .map(|choice| {
                            let entity = entity.clone();
                            let (code, name) = choice
                                .map_or(("auto", crate::tr!(LanguageAutomatic)), |language| {
                                    (language.code(), language.name())
                                });
                            let current =
                                (!settings.draft.language_auto).then_some(settings.draft.language);
                            Button::new(SharedString::from(format!("language-{code}")))
                                .label(name)
                                .map(|b| super::panes::chosen(b, current == choice))
                                .on_click(move |_, window, cx| {
                                    entity
                                        .update(cx, |app, cx| app.set_language(choice, window, cx));
                                })
                        }),
                ),
            )
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(LanguageHint)),
            ),
        metrics,
    )
}
