//! The Settings screen.
//!
//! A screen rather than a dialog: choosing a theme is exploratory, and a modal
//! you have to dismiss to see what it did to the window is the wrong shape for
//! it. Edits apply live and Escape closes it.

mod about;
mod accounts;
mod appearance;
mod devices;
pub(crate) mod find;
mod general;
mod labs;
mod panes;

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
pub(crate) use appearance::render_quick_reactions;

use crate::theme::liquid_glass::LiquidSurface as _;
use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;
use gpui_component::{Icon, IconName, Selectable as _, Sizable as _};

use crate::app::{SettingsSection, WhatsAppApp};
use crate::components::ProductIcon;
use crate::components::parts;
use crate::theme::Metrics;

pub fn render_settings_view(
    app: &mut WhatsAppApp,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
) -> impl IntoElement + use<> {
    // Before anything reads a plugin's tree, exactly as the conversation
    // does it. Settings is where a plugin's own panel lives, so leaving this
    // to the connected view alone meant a text field a plugin published there
    // had nowhere to hold what was typed and drew no box at all — the one
    // screen where it matters most.
    app.sync_plugin_fields(window, cx);

    let layout = app.responsive_layout(window, cx);
    let metrics = *layout.metrics();
    let entity = cx.entity().clone();
    let Some(settings) = app.settings(cx) else {
        return div().into_any_element();
    };
    let section = settings.section;
    let account = app.account_summary();
    // A fixed column beside a pane needs a window with room to spare. On a
    // phone it left the Appearance previews a few characters wide, so the
    // sections become a strip above the pane instead and the screen is one
    // column all the way down.
    let is_mobile = layout.is_mobile();

    let search = app.settings_search.clone();
    let query = search
        .as_ref()
        .map(|input| input.read(cx).value().to_string())
        .unwrap_or_default();
    let found = (!query.trim().is_empty()).then(|| find::search(&query));
    let scroll = settings.scroll.clone();
    let results = found.map(|found| render_results(&found, entity.clone(), metrics, cx));
    let (nav_results, page_results) = if is_mobile {
        (None, results)
    } else {
        (results, None)
    };
    let nav = (!is_mobile).then(|| {
        render_nav(
            section,
            account,
            search.as_ref(),
            nav_results,
            entity.clone(),
            metrics,
            cx,
        )
    });

    div()
        .size_full()
        .flex()
        .when(!crate::theme::liquid_glass::active(cx), |el| {
            // What shows between the two columns belongs to the window.
            el.bg(crate::theme::material::ground(
                crate::theme::material::Area::Lists,
                cx,
                cx.theme().background,
            ))
        })
        .children(nav)
        .child(
            parts::detail_stack()
                .glass_page(cx.theme().background, cx)
                .child(render_header(
                    section,
                    is_mobile,
                    entity.clone(),
                    metrics,
                    cx,
                ))
                .when(is_mobile, |el| {
                    el.children(search.as_ref().map(|input| {
                        div()
                            .flex_shrink_0()
                            .px(metrics.space_lg())
                            .pt(metrics.space_md())
                            .child(search_field(input, metrics, cx))
                    }))
                    .child(render_section_strip(
                        section,
                        entity.clone(),
                        metrics,
                        cx,
                    ))
                })
                .child(match page_results {
                    Some(results) => results,
                    None => div()
                        .id("settings-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .p(metrics.space_xxl())
                        // Keyed by section, so choosing another fades it in
                        // and a repaint of the same one does not.
                        .child(crate::motion::fade_in(
                            div().w_full().flex().justify_center().child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .max_w(metrics.reading_width())
                                    .child(panes::render(
                                        section, app, settings, entity, metrics, cx,
                                    )),
                            ),
                            SharedString::from(format!("settings-pane-{section:?}")),
                        ))
                        .into_any_element(),
                }),
        )
        .into_any_element()
}

/// A rounded tile holding a picture, in its own tint.
fn tile(icon: Icon, tint: gpui::Hsla, metrics: Metrics) -> impl IntoElement + use<> {
    div()
        .size(metrics.scaled(36.))
        .flex_shrink_0()
        .rounded(metrics.radius_md())
        .bg(tint.opacity(0.12))
        .flex()
        .items_center()
        .justify_center()
        .child(icon.size(metrics.icon()).text_color(tint))
}

fn search_field(
    input: &Entity<InputState>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    crate::components::text_field(input)
        .prefix(
            Icon::new(IconName::Search)
                .size(metrics.icon_small())
                .text_color(cx.theme().muted_foreground),
        )
        .cleanable(true)
}

/// What the search found, each one opening its page at that setting.
fn render_results(
    found: &[find::Found],
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let rows = found.iter().enumerate().map(|(index, &found)| {
        let entity = entity.clone();
        let title = found.title.unwrap_or_else(|| found.section.label());
        Button::new(("settings-found", index))
            .ghost()
            .accessibility_label(title)
            // Enter opens the first, so it is shown as the one it opens.
            .selected(index == 0)
            .w_full()
            .h_auto()
            .px(metrics.space_lg())
            .py(metrics.space_md())
            .rounded(metrics.radius_md())
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(metrics.space_lg())
                    .child(
                        icon_for(found.section)
                            .size(metrics.icon())
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        parts::detail_stack()
                            .child(
                                parts::one_line()
                                    .text_size(metrics.text_body())
                                    .text_color(cx.theme().foreground)
                                    .child(title),
                            )
                            .when(found.title.is_some(), |el| {
                                el.child(
                                    parts::one_line()
                                        .text_size(metrics.text_small())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(found.section.label()),
                                )
                            }),
                    ),
            )
            .on_click(move |_, window, cx| {
                entity.update(cx, |app, cx| app.open_found_setting(found, window, cx));
            })
    });
    div()
        .id("settings-results")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(metrics.space_xxs())
        .px(metrics.space_md())
        .py(metrics.space_md())
        .when(found.is_empty(), |el| {
            el.child(
                div()
                    .p(metrics.space_lg())
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(SettingsNothingFound)),
            )
        })
        .children(rows)
        .into_any_element()
}

fn render_nav(
    section: SettingsSection,
    account: Option<crate::components::AccountSummary>,
    search: Option<&Entity<InputState>>,
    // Drawn in place of the pages while something is being looked for.
    results: Option<AnyElement>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let close_entity = entity.clone();
    // A page reached from another belongs to it.
    let current = section.parent().unwrap_or(section);
    let list = results.unwrap_or_else(|| {
        div()
            .id("settings-nav-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(metrics.space_xl())
            .px(metrics.space_md())
            .py(metrics.space_md())
            .children(account.map(|account| render_profile(account, entity.clone(), metrics, cx)))
            .children(SettingsSection::GROUPS.into_iter().map(|group| {
                div().flex().flex_col().gap(metrics.space_xxs()).children(
                    group
                        .iter()
                        .filter(|section| section.offered())
                        .map(|&item| {
                            render_nav_item(item, item == current, entity.clone(), metrics, cx)
                        }),
                )
            }))
            .into_any_element()
    });

    div()
        .w(metrics.settings_nav_width())
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(crate::theme::material::panel(cx, cx.theme().sidebar))
        .child(
            div()
                .h(metrics.sidebar_header_height())
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(metrics.space_lg())
                .px(metrics.space_lg())
                .child(
                    Button::new("settings-back")
                        .icon(IconName::ArrowLeft)
                        .ghost()
                        .small()
                        .tooltip(crate::tr!(BackToChats))
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            close_entity.update(cx, |app, cx| {
                                app.close_settings(cx);
                            });
                        }),
                )
                .child(
                    div()
                        .text_size(metrics.text_title())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(crate::tr!(Settings)),
                ),
        )
        .children(search.map(|input| {
            div()
                .flex_shrink_0()
                .px(metrics.space_lg())
                .pb(metrics.space_sm())
                .child(search_field(input, metrics, cx))
        }))
        .child(list)
}

/// Who this device is linked to, at the top of Settings: the account's name
/// large, and whether the link is healthy beneath it.
fn render_profile(
    account: crate::components::AccountSummary,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let dot = if account.is_healthy {
        cx.theme().success
    } else {
        cx.theme().warning
    };
    let row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .child(
            crate::components::Avatar::new(
                account.name.clone(),
                &account.name,
                metrics.avatar_row(),
            )
            .picture(account.avatar_key.clone(), None)
            .on(cx.theme().sidebar),
        )
        .child(
            parts::detail_stack()
                .gap(metrics.space_xxs())
                .child(
                    parts::one_line()
                        .text_size(metrics.text_strong())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(account.name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_sm())
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(div().size(metrics.space_sm()).rounded_full().bg(dot))
                        .child(account.status),
                ),
        );
    Button::new("settings-profile")
        .ghost()
        .accessibility_label(account.name)
        .w_full()
        .h_auto()
        .px(metrics.space_md())
        .py(metrics.space_md())
        .rounded(metrics.radius_lg())
        .cursor_pointer()
        .child(row)
        .on_click(move |_, _, cx| {
            entity.update(cx, |app, cx| {
                app.set_settings_section(SettingsSection::Account, cx);
            });
        })
}

/// One destination in the side nav.
///
/// A `Button`, because picking a section is a command and a styled `div`
/// carries neither focus nor keyboard activation — which left the whole
/// desktop navigation pointer-only while the phone strip beside it, built from
/// `Button`s, was reachable from the keyboard. The selection bar is drawn as a
/// child rather than through a variant, because it is the same bar the
/// conversation list uses and "where am I" should read the same way in both.
///
/// The row is one child rather than two, because a `Button` centres its own
/// content: `justify_start` on the frame left seven destinations reading down
/// the middle of a column, which is neither where a list of places starts nor
/// where the eye looks for the next one.
///
/// And the bar is a sibling of the button rather than a child of it, for the
/// same reason turned inside out. A button's children go into that content
/// box, which sits inside the button's own padding — so an absolutely
/// positioned child pinned to "the left edge" lands at the left edge of the
/// *text*, drawn straight through the icon it was supposed to sit beside.
fn render_nav_item(
    section: SettingsSection,
    is_selected: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .relative()
        .w_full()
        .child(
            Button::new(SharedString::from(format!("settings-nav-{}", section.id())))
                .ghost()
                .selected(is_selected)
                // The button's own colour for this is grey in every theme.
                .when(is_selected, |el| el.bg(cx.theme().list_active))
                .w_full()
                .h_auto()
                .py(metrics.space_md())
                // Room for the bar, and the same room on every row, so the
                // labels line up whether or not one is selected.
                .pl(metrics.space_xl())
                .pr(metrics.space_lg())
                .rounded(metrics.radius_md())
                .text_size(metrics.text_secondary())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_start()
                        .gap(metrics.space_lg())
                        .child(
                            icon_for(section)
                                .size(metrics.icon())
                                .flex_shrink_0()
                                .text_color(if is_selected {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted_foreground
                                }),
                        )
                        .child(
                            parts::one_line()
                                .text_size(metrics.text_body())
                                .when(is_selected, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
                                .text_color(cx.theme().foreground)
                                .child(section.label()),
                        ),
                )
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |app, cx| app.set_settings_section(section, cx));
                }),
        )
        .when(is_selected, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top(metrics.space_md())
                    .bottom(metrics.space_md())
                    .w(metrics.selection_bar_width())
                    .rounded_r(metrics.selection_bar_width())
                    .bg(cx.theme().primary),
            )
        })
}

/// The sections as a scrolling strip, for a window with no room beside the
/// pane. Same destinations as the side nav, same selection.
fn render_section_strip(
    section: SettingsSection,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .id("settings-sections")
        .flex_shrink_0()
        .flex()
        .gap(metrics.space_xs())
        .px(metrics.space_lg())
        .py(metrics.space_md())
        .overflow_x_scroll()
        .border_b_1()
        .border_color(cx.theme().border)
        .children(SettingsSection::all().map(|item| {
            let entity = entity.clone();
            Button::new(SharedString::from(format!("settings-tab-{}", item.id())))
                .label(item.label())
                .ghost()
                .small()
                .selected(item == section.parent().unwrap_or(section))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |app, cx| app.set_settings_section(item, cx));
                })
        }))
}

fn render_header(
    section: SettingsSection,
    is_mobile: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let back_entity = entity.clone();
    let parent_entity = entity.clone();

    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(metrics.space_lg())
        .py(metrics.space_md())
        .px(metrics.space_xxl())
        .border_b_1()
        .border_color(cx.theme().border)
        // With no side nav there is no back button in it either, and Escape
        // is not a key a phone has.
        .when(is_mobile, |el| {
            el.child(
                Button::new("settings-back-mobile")
                    .icon(IconName::ArrowLeft)
                    .flex_shrink_0()
                    .ghost()
                    .small()
                    .tooltip(crate::tr!(BackToChats))
                    .cursor_pointer()
                    .on_click(move |_, _window, cx| {
                        back_entity.update(cx, |app, cx| app.close_settings(cx));
                    }),
            )
        })
        .children(section.parent().map(|parent| {
            Button::new("settings-parent")
                .icon(IconName::ChevronLeft)
                .flex_shrink_0()
                .ghost()
                .small()
                .tooltip(parent.label())
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    parent_entity.update(cx, |app, cx| app.set_settings_section(parent, cx));
                })
        }))
        .child(
            div()
                .debug_selector(|| "settings-header-text".into())
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .justify_center()
                // Room for the title and the line under it on every page, so
                // the pane does not move between a page with that line and
                // one without.
                .min_h(metrics.scaled(48.))
                .child(
                    div()
                        .min_w_0()
                        .text_size(metrics.text_heading())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(section.label()),
                )
                .children(description_for(section).map(|text| {
                    div()
                        .min_w_0()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(text)
                })),
        )
        .child(
            Button::new("settings-close")
                .icon(IconName::Close)
                .flex_shrink_0()
                .ghost()
                .small()
                .tooltip(crate::tr!(CloseSettings))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |app, cx| {
                        app.close_settings(cx);
                    });
                }),
        )
}

fn description_for(section: SettingsSection) -> Option<&'static str> {
    Some(match section {
        SettingsSection::General => crate::tr!(AboutGeneral),
        SettingsSection::Account => crate::tr!(AboutAccounts),
        SettingsSection::Appearance => crate::tr!(AboutAppearance),
        SettingsSection::Chats => crate::tr!(AboutChats),
        SettingsSection::Notifications => crate::tr!(AboutNotifications),
        SettingsSection::AudioVideo => crate::tr!(AboutVoiceVideo),
        SettingsSection::Language => crate::tr!(AboutLanguage),
        SettingsSection::Storage => crate::tr!(AboutStorage),
        SettingsSection::Privacy => crate::tr!(AboutPrivacy),
        SettingsSection::Updates => crate::tr!(AboutUpdates),
        SettingsSection::Advanced => crate::tr!(AboutTroubleshooting),
        SettingsSection::Plugins => match crate::platform::plugins::home() {
            crate::platform::PluginHome::Folder => {
                crate::tr!(LoadedFromThePluginsFolderEachOneSaysWhatItMayDo)
            }
            crate::platform::PluginHome::Page => {
                crate::tr!(KeptInThisBrowserEachOneSaysWhatItMayDo)
            }
            crate::platform::PluginHome::AnotherTab => {
                crate::tr!(KeptInThisBrowserAndLoadedByTheTabHoldingThisAccount)
            }
        },
        SettingsSection::Shortcuts
        | SettingsSection::Labs
        | SettingsSection::News
        | SettingsSection::About => return None,
    })
}

fn icon_for(section: SettingsSection) -> Icon {
    match section {
        SettingsSection::General => Icon::new(ProductIcon::Sliders),
        SettingsSection::Account => Icon::new(IconName::CircleUser),
        SettingsSection::Appearance => Icon::new(IconName::Palette),
        SettingsSection::Chats => Icon::new(ProductIcon::MessageSquare),
        SettingsSection::Notifications => Icon::new(IconName::Bell),
        SettingsSection::AudioVideo => Icon::new(ProductIcon::Volume),
        SettingsSection::Language => Icon::new(ProductIcon::Globe),
        SettingsSection::Storage => Icon::new(IconName::HardDrive),
        SettingsSection::Privacy => Icon::new(ProductIcon::Shield),
        SettingsSection::Shortcuts => Icon::new(ProductIcon::Keyboard),
        SettingsSection::Labs => Icon::new(ProductIcon::Flask),
        SettingsSection::Updates => Icon::new(ProductIcon::Refresh),
        SettingsSection::News => Icon::new(ProductIcon::Sparkle),
        SettingsSection::About => Icon::new(ProductIcon::Heart),
        SettingsSection::Plugins => Icon::new(IconName::LayoutDashboard),
        SettingsSection::Advanced => Icon::new(ProductIcon::Bug),
    }
}
