//! About & support, and What's new: who makes Velo, how to reach them, what
//! it is built on, and what the last release brought.

use crate::theme::liquid_glass::LiquidSurface as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::{Icon, IconName, Sizable as _};

use super::panes::{group, label, on_card, setting_card, stack};
use super::tile;
use crate::app::{SettingsSection, WhatsAppApp};
use crate::components::ProductIcon;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// Where the maker takes support: with a card, and with a card or UPI.
pub const COFFEE: &str = "https://buymeacoffee.com/ruchinaudik";
pub const SUPPORT: &str = "https://justathanks.com/roozinoddy";
pub const REPOSITORY: &str = "https://github.com/Ruchin-Audichya/velo";
const MAKER: &str = "https://github.com/Ruchin-Audichya";
const DISCORD: &str = "https://discord.gg/BaYD2g4WCP";
pub const BUG: &str = "https://github.com/Ruchin-Audichya/velo/issues/new?template=bug_report.yml";
const FEATURE: &str =
    "https://github.com/Ruchin-Audichya/velo/issues/new?template=feature_request.yml";
pub const TRANSLATE: &str =
    "https://github.com/Ruchin-Audichya/velo/blob/main/docs/localization.md#add-your-language";
const CONTRIBUTE: &str = "https://github.com/Ruchin-Audichya/velo/labels/good%20first%20issue";
const NOTICES: &str = "https://github.com/Ruchin-Audichya/velo/blob/main/THIRD-PARTY-NOTICES.txt";
const LICENCE: &str = "https://github.com/Ruchin-Audichya/velo/blob/main/LICENSE";

/// Who else made Velo what it is, by the names they go by.
pub const CONTRIBUTORS: [&str; 6] = [
    "Wasif",
    "Yug Dabgar",
    "Rupesh",
    "EggFine",
    "bimapopo345",
    "Zureor",
];

/// This version. A developer build also names the commit it was made from.
pub fn version() -> String {
    match option_env!("VELO_REV").filter(|rev| cfg!(debug_assertions) && !rev.is_empty()) {
        Some(rev) => format!("Velo {} ({rev})", env!("CARGO_PKG_VERSION")),
        None => format!("Velo {}", env!("CARGO_PKG_VERSION")),
    }
}

/// A row that leads somewhere: what it is, a line under it, and the mark that
/// says whether that is a web page or another page of Settings.
fn way(
    id: &'static str,
    icon: Option<ProductIcon>,
    title: &'static str,
    hint: Option<&'static str>,
    web: bool,
    cx: &App,
    go: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let metrics = cx.product().metrics;
    let muted = cx.theme().muted_foreground;
    let mark = if web {
        Icon::from(ProductIcon::LinkOut)
    } else {
        Icon::new(IconName::ChevronRight)
    };
    let button = Button::new(id)
        .ghost()
        .debug_selector(move || id.into())
        .accessibility_label(title)
        .w_full()
        .h_auto()
        .rounded_none()
        .px(metrics.space_xl())
        .py(metrics.space_lg())
        .cursor_pointer()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(metrics.space_lg())
                .children(icon.map(|icon| {
                    Icon::from(icon)
                        .size(metrics.icon())
                        .flex_shrink_0()
                        .text_color(cx.theme().primary)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(metrics.space_xxs())
                        .child(
                            div()
                                .text_size(metrics.text_body())
                                .text_color(cx.theme().foreground)
                                .child(title),
                        )
                        .children(hint.map(|hint| {
                            div()
                                .w_full()
                                .whitespace_normal()
                                .text_left()
                                .when(gpui::right_to_left(), |hint| hint.text_right())
                                .text_size(metrics.text_small())
                                .text_color(muted)
                                .child(hint)
                        })),
                )
                .child(
                    mark.size(metrics.icon_small())
                        .flex_shrink_0()
                        .text_color(muted),
                ),
        )
        .on_click(move |_, _, cx| go(cx));
    super::find::lit(div().child(button), title, metrics, cx).into_any_element()
}

/// Asking for support, once, in words. It never moves, counts or comes back
/// by itself.
pub fn support(metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let tint = cx.theme().primary;
    super::find::lit(
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(metrics.space_xl())
            .p(metrics.space_xl())
            .rounded(metrics.radius_lg())
            .glass_card(cx.theme().secondary, cx)
            .child(crate::components::Artwork::Support.render(metrics.scaled(64.), tint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(metrics.space_md())
                    .child(
                        div()
                            .text_size(metrics.text_strong())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(crate::tr!(SupportVelo)),
                    )
                    .child(
                        div()
                            .text_size(metrics.text_small())
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::tr!(SupportStory)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(metrics.space_lg())
                            .child(
                                // In the colours the page behind it is known by, so in
                                // no theme's.
                                Button::new("buy-a-coffee")
                                    .custom(
                                        ButtonCustomVariant::new(cx)
                                            .color(gpui::rgb(0xffdd00).into())
                                            .hover(gpui::rgb(0xffe640).into())
                                            .active(gpui::rgb(0xf2d000).into())
                                            .foreground(gpui::rgb(0x0d0c22).into()),
                                    )
                                    // The variant alone is only a tint of it.
                                    .bg(gpui::rgb(0xffdd00))
                                    .label(crate::tr!(BuyACoffee))
                                    .icon(Icon::from(ProductIcon::Coffee))
                                    .small()
                                    .cursor_pointer()
                                    .on_click(|_, _, cx| cx.open_url(COFFEE)),
                            )
                            .child(
                                on_card(Button::new("support-velo"), cx)
                                    .label(crate::tr!(SayThanks))
                                    .icon(Icon::from(ProductIcon::Heart))
                                    .small()
                                    .cursor_pointer()
                                    .on_click(|_, _, cx| cx.open_url(SUPPORT)),
                            )
                            .child(
                                div()
                                    .text_size(metrics.text_small())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(crate::tr!(SupportFree)),
                            ),
                    ),
            ),
        crate::tr!(SupportVelo),
        metrics,
        cx,
    )
}

pub fn render(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let hero = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_sm())
        .py(metrics.space_lg())
        .child(
            div()
                .size(metrics.scaled(76.))
                .rounded(metrics.scaled(20.))
                .bg(cx.theme().primary.opacity(0.13))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::from(ProductIcon::VeloMark)
                        .size(metrics.scaled(50.))
                        .text_color(cx.theme().primary),
                ),
        )
        .child(
            div()
                .id("about-version")
                .debug_selector(|| "about-version".into())
                .mt(metrics.space_sm())
                .px(metrics.space_sm())
                .rounded(metrics.radius_md())
                .text_size(metrics.text_title())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                // It looks like a line of text, and to a keyboard and a
                // screen reader it says that it can be pressed.
                .track_focus(app.version_focus())
                .tab_index(0)
                .role(gpui::Role::Button)
                .aria_label(version())
                .focus_visible(|style| style.bg(cx.theme().primary.opacity(0.28)))
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |app, cx| app.press_version(cx))
                })
                .child(version()),
        )
        .child(
            div()
                .text_center()
                .text_size(metrics.text_secondary())
                .text_color(muted)
                .child(crate::tr!(MakerLine)),
        );

    let link = |id, icon, title: &'static str, hint: &'static str, url: &'static str| {
        way(id, Some(icon), title, Some(hint), true, cx, move |cx| {
            cx.open_url(url)
        })
    };
    let involved = setting_card(
        vec![
            link(
                "about-bug",
                ProductIcon::Bug,
                crate::tr!(ReportABug),
                crate::tr!(ReportABugHint),
                BUG,
            ),
            link(
                "about-feature",
                ProductIcon::Bulb,
                crate::tr!(RequestAFeature),
                crate::tr!(RequestAFeatureHint),
                FEATURE,
            ),
            link(
                "about-translate",
                ProductIcon::Translate,
                crate::tr!(TranslateVelo),
                crate::tr!(TranslateVeloHint),
                TRANSLATE,
            ),
            link(
                "about-code",
                ProductIcon::Code,
                crate::tr!(ContributeCode),
                crate::tr!(ContributeCodeHint),
                CONTRIBUTE,
            ),
            link(
                "about-discord",
                ProductIcon::Messages,
                crate::tr!(JoinDiscord),
                crate::tr!(JoinDiscordHint),
                DISCORD,
            ),
        ],
        metrics,
        cx,
    );

    let credit = |id, name: &'static str, what: &'static str, url: &'static str| {
        way(id, None, name, Some(what), true, cx, move |cx| {
            cx.open_url(url)
        })
    };
    let people = setting_card(
        vec![
            credit(
                "credit-ruchin",
                "Ruchin Audichya",
                crate::tr!(MakerRole),
                MAKER,
            ),
            credit(
                "credit-wachi",
                CONTRIBUTORS[0],
                crate::tr!(RoleWachi),
                "https://github.com/wachi35676",
            ),
            credit(
                "credit-yug",
                CONTRIBUTORS[1],
                crate::tr!(RoleYug),
                "https://github.com/yugdabgar21",
            ),
            credit(
                "credit-rupesh",
                CONTRIBUTORS[2],
                crate::tr!(RoleRupesh),
                "https://github.com/ok-rupesh",
            ),
            credit(
                "credit-eggfine",
                CONTRIBUTORS[3],
                crate::tr!(RoleEgg),
                "https://github.com/EggFine",
            ),
            credit(
                "credit-bima",
                CONTRIBUTORS[4],
                crate::tr!(RoleBima),
                "https://github.com/bimapopo345",
            ),
            credit(
                "credit-zureor",
                CONTRIBUTORS[5],
                crate::tr!(RoleZureor),
                "https://github.com/Zureor",
            ),
        ],
        metrics,
        cx,
    );
    let foundations = setting_card(
        vec![
            credit(
                "credit-client",
                "oxidezap/client",
                crate::tr!(CreditClient),
                "https://github.com/oxidezap/client",
            ),
            credit(
                "credit-library",
                "whatsapp-rust",
                crate::tr!(CreditLibrary),
                "https://github.com/oxidezap/whatsapp-rust",
            ),
            credit(
                "credit-gpui",
                "GPUI",
                crate::tr!(CreditGpui),
                "https://github.com/zed-industries/zed",
            ),
            credit(
                "credit-kit",
                "GPUI Kit & GPUI Fast",
                crate::tr!(CreditKit),
                "https://github.com/longbridge/gpui-kit",
            ),
        ],
        metrics,
        cx,
    );
    let plain = |id, title: &'static str, url: &'static str| {
        way(id, None, title, None, true, cx, move |cx| cx.open_url(url))
    };
    let legal = setting_card(
        vec![
            plain("about-source", crate::tr!(SourceCode), REPOSITORY),
            way(
                "about-licence",
                None,
                "MIT",
                Some(crate::tr!(LicenceMit)),
                true,
                cx,
                |cx| cx.open_url(LICENCE),
            ),
            plain("about-notices", crate::tr!(NoticesOfOthers), NOTICES),
            way(
                "about-troubleshooting",
                None,
                crate::tr!(SettingsTroubleshooting),
                Some(crate::tr!(TroubleshootingHint)),
                false,
                cx,
                move |cx| {
                    entity.update(cx, |app, cx| {
                        app.set_settings_section(SettingsSection::Advanced, cx);
                    });
                },
            ),
        ],
        metrics,
        cx,
    );

    stack(metrics)
        .child(hero)
        .child(support(metrics, cx))
        .child(group(
            label(crate::tr!(GetInvolved), metrics, cx),
            involved,
            metrics,
        ))
        .child(group(
            label(crate::tr!(ContributorsTitle), metrics, cx),
            people,
            metrics,
        ))
        .child(group(
            label(crate::tr!(BuiltOn), metrics, cx),
            foundations,
            metrics,
        ))
        .child(group(
            label(crate::tr!(LicencesTitle), metrics, cx),
            legal,
            metrics,
        ))
        .child(
            div()
                .text_center()
                .text_size(metrics.text_small())
                .text_color(muted)
                .child(crate::tr!(NotAffiliated)),
        )
        .into_any_element()
}

/// What the release this is brought, as the card of its first start says it.
pub fn news(metrics: Metrics, cx: &App) -> AnyElement {
    let rows = crate::app::news_items()
        .into_iter()
        .map(|(icon, text)| {
            div()
                .flex()
                .items_center()
                .gap(metrics.space_xl())
                .px(metrics.space_xl())
                .py(metrics.space_lg())
                .child(tile(Icon::from(icon), cx.theme().primary, metrics))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(metrics.text_body())
                        .text_color(cx.theme().foreground)
                        .child(text),
                )
                .into_any_element()
        })
        .collect();
    let release = format!("{REPOSITORY}/releases/tag/v{}", env!("CARGO_PKG_VERSION"));
    stack(metrics)
        .child(group(
            label(crate::tr!(NewsTitle), metrics, cx),
            setting_card(rows, metrics, cx),
            metrics,
        ))
        .child(
            div().flex().child(
                Button::new("news-notes")
                    .label(crate::tr!(UpdateNotes))
                    .outline()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| cx.open_url(&release)),
            ),
        )
        .child(support(metrics, cx))
        .into_any_element()
}
