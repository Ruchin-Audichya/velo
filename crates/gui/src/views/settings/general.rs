//! General, Chats, Language & accessibility, Updates and Keyboard shortcuts:
//! the pages made of settings that used to be spread over the others.

use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon};

use super::appearance;
use super::panes::{group, label, on_card, setting_card, setting_row, stack};
use crate::app::{SettingsState, WhatsAppApp};
use crate::components::ProductIcon;
use crate::theme::Metrics;
use crate::updates::UpdateState;

pub fn general(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    use crate::platform::notifications;
    let options = notifications::desktop_options();
    let startup = options.and_then(|options| {
        let on = options.startup?;
        let start = entity.clone();
        let window = entity.clone();
        let mut rows = vec![setting_row(
            crate::tr!(StartAtSignIn),
            Some(crate::tr!(StartAtSignInDetail)),
            Switch::new("start-at-sign-in")
                .accessibility_label(crate::tr!(StartAtSignIn))
                .checked(on)
                .cursor_pointer()
                .on_click(move |checked, _, cx| {
                    let checked = *checked;
                    start.update(cx, |app, cx| {
                        if let Err(error) = notifications::set_start_at_sign_in(checked) {
                            app.report_desktop_setting_error(error, cx);
                        }
                        cx.notify();
                    });
                }),
            metrics,
            cx,
        )];
        rows.extend(options.startup_window.map(|window_on| {
            setting_row(
                crate::tr!(OpenWindowAtSignIn),
                Some(crate::tr!(OpenWindowAtSignInDetail)),
                Switch::new("open-window-at-sign-in")
                    .accessibility_label(crate::tr!(OpenWindowAtSignIn))
                    .checked(window_on)
                    .cursor_pointer()
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        window.update(cx, |app, cx| {
                            if let Err(error) = notifications::set_window_at_sign_in(checked) {
                                app.report_desktop_setting_error(error, cx);
                            }
                            cx.notify();
                        });
                    }),
                metrics,
                cx,
            )
        }));
        Some(group(
            label(crate::tr!(Startup), metrics, cx),
            setting_card(rows, metrics, cx),
            metrics,
        ))
    });
    let rail = entity.clone();
    let window = group(
        label(crate::tr!(WindowLayout), metrics, cx),
        setting_card(
            vec![setting_row(
                crate::tr!(SidebarLabels),
                Some(crate::tr!(SidebarLabelsHint)),
                Switch::new("sidebar-labels")
                    .accessibility_label(crate::tr!(SidebarLabels))
                    .checked(app.rail_expanded)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        rail.update(cx, |app, cx| app.toggle_rail(cx));
                    }),
                metrics,
                cx,
            )],
            metrics,
            cx,
        ),
        metrics,
    );
    stack(metrics)
        .children(startup)
        .child(window)
        .into_any_element()
}

pub fn chats(
    app: &WhatsAppApp,
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let labs = crate::labs::current();
    stack(metrics)
        .child(appearance::render_message_scale(
            settings,
            entity.clone(),
            metrics,
            cx,
        ))
        .child(appearance::render_density(
            settings,
            entity.clone(),
            metrics,
            cx,
        ))
        .child(appearance::render_quick_reactions(
            &settings.draft.quick_reactions,
            app.quick_reaction_editor(),
            entity.clone(),
            metrics,
            cx,
        ))
        .child(group(
            label(crate::tr!(WritingTools), metrics, cx),
            stack(metrics)
                .gap(metrics.space_lg())
                .child(super::labs::messaging(
                    app,
                    &labs,
                    entity.clone(),
                    metrics,
                    cx,
                ))
                .child(super::labs::automation(app, entity, metrics, cx)),
            metrics,
        ))
        .into_any_element()
}

pub fn language(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    stack(metrics)
        .child(appearance::render_language(
            settings,
            entity.clone(),
            metrics,
            cx,
        ))
        // A page has one face, and nothing to choose from.
        .children(
            (crate::platform::fonts::offered(cx).len() > 1)
                .then(|| appearance::render_typeface(settings, entity.clone(), metrics, cx)),
        )
        .child(appearance::render_font_size(
            settings,
            entity.clone(),
            metrics,
            cx,
        ))
        .child(appearance::render_motion(settings, entity, metrics, cx))
        .into_any_element()
}

/// Which Velo this is, whether there is a newer one, and getting it.
pub fn updates(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    // From the app handed in: reading the entity here would borrow it while
    // it is being drawn, which panics.
    let state = &app.update;
    let version = env!("CARGO_PKG_VERSION");
    let (icon, tint, line) = match state {
        UpdateState::Idle => (
            ProductIcon::VeloMark,
            cx.theme().primary,
            crate::tr!(this_version, version),
        ),
        UpdateState::Checking => (
            ProductIcon::Refresh,
            cx.theme().muted_foreground,
            crate::tr!(CheckingForUpdates).to_string(),
        ),
        UpdateState::UpToDate => (
            ProductIcon::CheckCheck,
            cx.theme().success,
            crate::tr!(latest_version, version),
        ),
        UpdateState::Available(release) => (
            ProductIcon::Download,
            cx.theme().primary,
            crate::tr!(version_available, release.version),
        ),
        UpdateState::Installing(progress) => {
            (ProductIcon::Download, cx.theme().primary, progress.label())
        }
        UpdateState::Ready(downloaded) => (
            ProductIcon::CheckCheck,
            cx.theme().success,
            crate::tr!(update_ready, downloaded.release.version),
        ),
        UpdateState::Installed(version) => (
            ProductIcon::CheckCheck,
            cx.theme().success,
            crate::tr!(update_installed, version),
        ),
        UpdateState::Failed(error) => (
            ProductIcon::WifiOff,
            cx.theme().warning,
            crate::tr!(update_check_failed, error),
        ),
    };
    let busy = matches!(state, UpdateState::Checking | UpdateState::Installing(_));
    let check = entity.clone();
    let cancel = entity.clone();
    let install = entity.clone();
    let notes = state.available().map(|release| release.page.clone());
    let buttons = div()
        .flex()
        .flex_wrap()
        .gap(metrics.space_md())
        .when(state.offered().is_some(), |row| {
            row.child(
                Button::new("install-update")
                    .label(if matches!(state, UpdateState::Ready(_)) {
                        crate::tr!(InstallUpdate)
                    } else {
                        crate::tr!(UpdateNow)
                    })
                    .primary()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        install.update(cx, |app, cx| app.install_update(cx));
                    }),
            )
        })
        .when(state.progress().is_some_and(|p| !p.verifying), |row| {
            row.child(
                on_card(Button::new("pause-update"), cx)
                    .label(crate::tr!(PauseDownload))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cancel.update(cx, |app, cx| app.pause_update(cx));
                    }),
            )
        })
        .children(
            notes
                .filter(|page| page.starts_with("https://"))
                .map(|page| {
                    on_card(Button::new("update-notes"), cx)
                        .label(crate::tr!(UpdateNotes))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| cx.open_url(&page))
                }),
        )
        .child(
            on_card(Button::new("check-updates"), cx)
                .label(crate::tr!(CheckForUpdates))
                .disabled(busy)
                .when(!busy, |button| button.cursor_pointer())
                .on_click(move |_, _, cx| {
                    check.update(cx, |app, cx| app.check_for_updates(true, cx));
                }),
        );
    let progress =
        state.progress().map(
            |progress| match progress.percent().filter(|_| !progress.verifying) {
                Some(percent) => gpui_component::progress::Progress::new("update-download")
                    .value(percent as f32)
                    .into_any_element(),
                None => {
                    crate::components::parts::transfer_ring("settings-update-activity".into(), cx)
                }
            },
        );
    let card = setting_card(
        vec![
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_xl())
                .p(metrics.space_xl())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_lg())
                        .child(super::tile(Icon::from(icon), tint, metrics))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(metrics.text_strong())
                                .text_color(cx.theme().foreground)
                                .child(line),
                        ),
                )
                .children(progress)
                .when(crate::updates::SUPPORTED, |el| el.child(buttons))
                .when(!crate::updates::SUPPORTED, |el| {
                    el.child(
                        div()
                            .text_size(metrics.text_small())
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::tr!(UpdatesElsewhere)),
                    )
                })
                .into_any_element(),
        ],
        metrics,
        cx,
    );
    let labs = crate::labs::current();
    let choice = |id: &'static str,
                  title: &'static str,
                  hint: &'static str,
                  on: bool,
                  set: fn(&mut crate::labs::Labs, bool)| {
        let entity = entity.clone();
        setting_row(
            title,
            Some(hint),
            Switch::new(id)
                .accessibility_label(title)
                .checked(on)
                .cursor_pointer()
                .on_click(move |checked, _, cx| {
                    let checked = *checked;
                    entity.update(cx, |app, cx| {
                        app.change_labs(move |labs| set(labs, checked), cx);
                    });
                }),
            metrics,
            cx,
        )
    };
    // What it does here: where installing takes no password, that too.
    let by_itself = if crate::updates::installs_by_itself() {
        (crate::tr!(UpdateByItself), crate::tr!(UpdateByItselfHint))
    } else {
        (crate::tr!(UpdateDownloads), crate::tr!(UpdateDownloadsHint))
    };
    stack(metrics)
        .child(card)
        .when(crate::updates::SUPPORTED, |el| {
            el.child(setting_card(
                vec![
                    choice(
                        "check-by-itself",
                        crate::tr!(UpdateChecks),
                        crate::tr!(UpdateChecksHint),
                        !labs.no_update_checks,
                        |labs, on| labs.no_update_checks = !on,
                    ),
                    choice(
                        "download-by-itself",
                        by_itself.0,
                        by_itself.1,
                        !labs.manual_updates,
                        |labs, on| labs.manual_updates = !on,
                    ),
                ],
                metrics,
                cx,
            ))
        })
        .into_any_element()
}

/// The window's shortcuts. Written here by hand rather than read from the
/// keymap, because the keymap holds actions, not the sentence that says what
/// each is for.
pub fn shortcuts(metrics: Metrics, cx: &App) -> AnyElement {
    let mac = cfg!(target_os = "macos");
    let ctrl = if mac { "⌘" } else { "Ctrl" };
    let alt = if mac { "⌥" } else { "Alt" };
    let shift = if mac { "⇧" } else { "Shift" };
    let table = |title: &'static str, rows: Vec<(&'static str, Vec<&'static str>)>| {
        let rows = rows
            .into_iter()
            .map(|(what, keys)| setting_row(what, None, caps(keys, metrics, cx), metrics, cx))
            .collect();
        group(
            label(title, metrics, cx),
            setting_card(rows, metrics, cx),
            metrics,
        )
    };
    stack(metrics)
        .child(table(
            crate::tr!(KeysChats),
            vec![
                (crate::tr!(KeySearchAll), vec![ctrl, "K"]),
                (crate::tr!(KeySearchHere), vec![ctrl, "F"]),
                (crate::tr!(KeyNextChat), vec![alt, "↓"]),
                (crate::tr!(KeyPreviousChat), vec![alt, "↑"]),
                (crate::tr!(KeyNextUnread), vec![alt, shift, "↓"]),
                (crate::tr!(KeyContactInfo), vec![ctrl, shift, "I"]),
                (crate::tr!(KeySharedFiles), vec![ctrl, shift, "D"]),
                (crate::tr!(QuickDocument), vec![ctrl, "O"]),
                (crate::tr!(KeyMessageMenu), vec![shift, "F10"]),
                (crate::tr!(KeyMenuNextMessage), vec!["Page ↑", "Page ↓"]),
            ],
        ))
        .child(table(
            crate::tr!(KeysWindow),
            vec![
                (crate::tr!(QuickPalette), vec![ctrl, shift, "P"]),
                (crate::tr!(Settings), vec![ctrl, ","]),
                (crate::tr!(KeySidebar), vec![ctrl, "B"]),
                (crate::tr!(SwitchAccount), vec![ctrl, "1 – 9"]),
                (crate::tr!(KeyClose), vec!["Esc"]),
            ],
        ))
        .child(table(
            crate::tr!(KeysCalls),
            vec![
                (crate::tr!(KeyMute), vec![ctrl, shift, "M"]),
                (crate::tr!(KeyReturnToCall), vec![ctrl, shift, "C"]),
                (crate::tr!(KeyPhotos), vec!["←", "→"]),
            ],
        ))
        .into_any_element()
}

/// A shortcut as the keys to press, each on a cap of its own.
fn caps(keys: Vec<&'static str>, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let (ground, border) = (cx.theme().background, cx.theme().border);
    let ink = cx.theme().foreground;
    div()
        .flex()
        .items_center()
        .gap(metrics.space_xs())
        .children(keys.into_iter().map(move |key| {
            div()
                .min_w(metrics.scaled(24.))
                .h(metrics.scaled(24.))
                .px(metrics.space_sm())
                .flex()
                .items_center()
                .justify_center()
                .rounded(metrics.scaled(6.))
                .bg(ground)
                .border_1()
                .border_color(border)
                .text_size(metrics.text_small())
                .text_color(ink)
                .child(SharedString::from(key))
        }))
}
