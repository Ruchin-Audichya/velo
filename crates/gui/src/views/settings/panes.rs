//! The remaining Settings sections.
//!
//! Several of these describe capabilities the library does not have yet
//! (device selection, notification routing). They say so rather than offering
//! a control that quietly does nothing — a switch that does not switch is a
//! worse answer than an honest note about what is missing.

use crate::theme::liquid_glass::LiquidSurface as _;
use gpui::{
    AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, IconName, Sizable as _};

use velo_core::LogLevel;

use super::{find, general};
use crate::app::{SettingsSection, SettingsState, WhatsAppApp};
use crate::components::ProductIcon;
use crate::components::parts;
use crate::theme::Metrics;

pub fn render(
    section: SettingsSection,
    app: &WhatsAppApp,
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    match section {
        SettingsSection::General => general::general(app, entity, metrics, cx),
        SettingsSection::Account => account(app, entity, metrics, cx),
        SettingsSection::Appearance => {
            super::appearance::render(settings, entity, metrics, cx).into_any_element()
        }
        SettingsSection::Chats => general::chats(app, settings, entity, metrics, cx),
        SettingsSection::Notifications => notifications(entity, metrics, cx),
        SettingsSection::AudioVideo => super::devices::render(app, entity, metrics, cx),
        SettingsSection::Language => general::language(settings, entity, metrics, cx),
        SettingsSection::Storage => storage(app, entity, metrics, cx),
        SettingsSection::Privacy => privacy(entity, metrics, cx),
        SettingsSection::Developer => developer_setup(entity, metrics, cx),
        SettingsSection::Shortcuts => general::shortcuts(metrics, cx),
        SettingsSection::Labs => super::labs::render(app, entity, metrics, cx),
        SettingsSection::Updates => general::updates(app, entity, metrics, cx),
        SettingsSection::News => super::about::news(metrics, cx),
        SettingsSection::About => super::about::render(entity, metrics, cx),
        SettingsSection::Plugins => plugins(app, entity, metrics, cx),
        SettingsSection::Advanced => troubleshooting(settings, entity, metrics, cx),
    }
}

/// The blocks of a page, one under another.
pub fn stack(metrics: Metrics) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(metrics.space_xxl())
}

/// A choice chip: filled in the accent when it is the one in effect, so the
/// current setting reads at a glance. An outline's own selected state is a
/// shade apart from its resting one — too faint to tell on a dark theme. And
/// the filled button's selected state is its pressed one, a duller accent than
/// the rest of the app draws, so the state is only told to a screen reader.
pub fn chosen(button: Button, selected: bool) -> Button {
    if selected {
        button.primary().toggled(true)
    } else {
        button.outline().toggled(false)
    }
}

/// A quiet button that sits on a card. An outline is drawn in the card's own
/// colour, so there it needs a ground of its own to be seen as a button.
pub fn on_card(button: Button, cx: &App) -> Button {
    button.outline().bg(cx.theme().background)
}

/// A titled block: a label, then its content.
///
/// The two elements are named type parameters rather than `impl IntoElement`
/// so that the return type can say `use<H, C>`. An argument-position `impl
/// Trait` introduces a parameter with no name, and a `use<..>` list has to
/// name every parameter it captures — so with them spelled that way the bound
/// cannot be written at all, and the helper silently inherits `metrics`'s
/// lifetime the way the rule exists to prevent.
pub fn group<H: IntoElement, C: IntoElement>(
    heading: H,
    content: C,
    metrics: Metrics,
) -> impl IntoElement + use<H, C> {
    div()
        .flex()
        .flex_col()
        // The heading belongs to what follows it, so it sits closer to its
        // content than the block does to the next block.
        .gap(metrics.space_lg())
        .child(heading)
        .child(content)
}

/// Every plugin this daemon knows about, and the two things that change the
/// list.
///
/// One list, in one shape. It used to be two — the plugins that published a
/// surface, drawn as cards, and below them the files that did not load, drawn
/// as a table of key/value rows with a column of identical Remove buttons
/// underneath it and nothing tying a button to a row. A module that failed to
/// load is still a plugin in the folder; the difference is a word in its
/// header, not a second layout.
fn plugins(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let ctx = crate::components::PluginContext {
        entity: entity.clone(),
        metrics,
    };
    let home = crate::platform::plugins::home();

    // Everything in the folder that published nothing. A module that fails to
    // parse, answers the wrong ABI version or traps in `oxi_init` has no
    // surface at all, so a screen drawn from the surfaces alone leaves the
    // one file somebody most needs to remove with no control anywhere — and
    // it goes on spending the folder's budget at every load.
    let unloaded: Vec<String> = app
        .installed_plugins(cx)
        .unwrap_or_default()
        .iter()
        .filter(|id| !app.plugins(cx).iter().any(|surface| &surface.id == *id))
        .cloned()
        .collect();

    let rows = app.plugins(cx).len() + unloaded.len();
    let list = div()
        .flex()
        .flex_col()
        .gap(metrics.space_lg())
        .children(app.plugins(cx).iter().map(|surface| {
            crate::components::plugin_ui::settings_entry(
                surface,
                app,
                &ctx,
                removal(&surface.id, app, entity.clone(), metrics, cx),
                cx,
            )
            .into_any_element()
        }))
        .children(unloaded.iter().map(|id| {
            crate::components::plugin_ui::unloaded_entry(
                id,
                removal(id, app, entity.clone(), metrics, cx),
                metrics,
                cx,
            )
            .into_any_element()
        }));

    group(
        label(crate::tr!(Plugins), metrics, cx),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_lg())
            // Prose, not a key/value row: "None loaded" against a sentence
            // read as a setting whose value happened to be an instruction.
            .child(if rows == 0 {
                empty(home.nothing_loaded(), metrics, cx).into_any_element()
            } else {
                list.into_any_element()
            })
            .child(plugin_controls(entity, metrics, cx)),
        metrics,
    )
    .into_any_element()
}

/// The control that takes one plugin back out of the folder, where this front
/// end has a folder to take it out of.
///
/// Inside the plugin's own card, which is the whole of what makes it
/// unambiguous. `None` twice over: where the folder is another process's, and
/// where this plugin's file has already gone — a Remove button over a file
/// that is not there is one whose second press answers "not found".
///
/// Absent from a folder that has been *read*. A listing nobody has answered
/// yet is not the folder saying no — the read is a task, so the first frame
/// after Settings opens has none of it, and taking that for absence would
/// tell somebody every plugin they are running had been removed.
fn removal(
    id: &str,
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> Option<gpui::AnyElement> {
    if app
        .installed_plugins(cx)
        .is_some_and(|ids| !ids.iter().any(|f| f == id))
    {
        // Said rather than left blank: a control that vanishes tells nobody
        // anything, which is the same reason a stopped plugin's widgets stay
        // on screen beside their reason.
        return Some(
            div()
                .flex_shrink_0()
                .text_size(metrics.text_meta())
                .text_color(cx.theme().muted_foreground)
                .child(crate::tr!(Removed))
                .into_any_element(),
        );
    }
    let id = id.to_owned();
    Some(
        Button::new(gpui::SharedString::from(format!("remove-plugin-{id}")))
            .label(crate::tr!(Remove))
            .ghost()
            .small()
            .cursor_pointer()
            .on_click(move |_, _window, cx| {
                let id = id.clone();
                entity.update(cx, |app, cx| app.remove_plugin(id, cx));
            })
            .flex_shrink_0()
            .into_any_element(),
    )
}

/// What stands where the list would be.
fn empty(what: &'static str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .w_full()
        .rounded(metrics.radius_md())
        .border_1()
        .border_color(cx.theme().border)
        .px(metrics.space_xl())
        .py(metrics.space_xl())
        .text_size(metrics.text_small())
        .text_color(cx.theme().muted_foreground)
        .child(what)
}

/// The row under the list: reload, and add.
///
/// Both are drawn everywhere, because both are requests on the wire: the
/// folder belongs to whichever daemon is running the plugins, and adding to
/// it and re-reading it are things every front end asks that daemon for. A
/// desktop window's Reload is also for somebody who has just dropped a
/// `.wasm` beside `velod` by hand; a follower tab's is for somebody whose
/// host is another tab.
///
/// With a line saying what Reload does, because "reload" over a list of
/// running things is a word somebody is right to hesitate over.
fn plugin_controls(
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let installer = entity.clone();
    div()
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(crate::tr!(
                    ReloadingStopsEveryPluginAndStartsWhatIsInTheFolderNow
                )),
        )
        .child(
            Button::new("reload-plugins")
                .label(crate::tr!(ReloadPlugins))
                .ghost()
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |app, cx| app.reload_plugins(cx));
                }),
        )
        .child(
            Button::new("install-plugin")
                .label(crate::tr!(AddAPlugin))
                .outline()
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    installer.update(cx, |app, cx| app.install_plugin(cx));
                }),
        )
}

/// A short all-caps section label.
pub fn label(text: &'static str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    // A section heading in the pane: sentence case, Inter SemiBold, one step
    // below body. Not the small-caps-in-a-code-font tag it used to be, which
    // read as a debugging overlay rather than a settings page.
    let heading = div()
        .text_size(metrics.text_secondary())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text);
    find::lit(heading, text, metrics, cx)
}

/// A block of label/value lines, on the same card the switches sit on.
pub fn card(lines: Vec<(String, String)>, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let rows = lines
        .into_iter()
        .map(|(key, value)| row(key, value, metrics, cx).into_any_element())
        .collect();
    setting_card(rows, metrics, cx)
}

/// One label/value line.
fn row(key: String, value: String, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(metrics.space_xl())
        .px(metrics.space_xl())
        .py(metrics.space_lg())
        .child(
            div()
                .flex_shrink_0()
                .text_size(metrics.text_secondary())
                .text_color(cx.theme().muted_foreground)
                .child(key),
        )
        .child(
            // The value is the side that gives: a long push name or a path
            // should end in an ellipsis rather than push the label off screen.
            parts::one_line()
                .flex_1()
                .min_w_0()
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_secondary())
                .text_color(cx.theme().foreground)
                .text_right()
                .child(value),
        )
}

/// A sentence on a card of its own, beside the icon that says what kind it is.
fn note(icon: Icon, text: &'static str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .w_full()
        .flex()
        // Top, not centre: these run to two or three lines, and an icon
        // floating in the middle of a paragraph reads as unattached to it.
        .items_start()
        .gap(metrics.space_lg())
        .px(metrics.space_xl())
        .py(metrics.space_lg())
        .rounded(metrics.radius_lg())
        .glass_card(cx.theme().secondary, cx)
        .child(
            icon.size(metrics.icon_small())
                .flex_shrink_0()
                // Down to the middle of the first line, which is taller.
                .mt(metrics.scaled(3.)),
        )
        .child(
            // Without a shrinkable flex child the sentence lays out to its
            // natural width and runs off the pane; this is what makes it wrap.
            div()
                .flex_1()
                .min_w_0()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(text),
        )
}

fn account(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let retained = app.has_retained_history();
    let history = entity.clone();
    let open_history = move || {
        Button::new("account-retained-history")
            .label(crate::tr!(OpenRetainedHistory))
            .on_click(move |_, window, cx| {
                history.update(cx, |app, cx| app.open_retained_history(window, cx));
            })
    };
    if !app.account_rows().is_empty() {
        return group(
            label(crate::tr!(Accounts), metrics, cx),
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(super::accounts::render(app, entity, metrics, cx))
                .when(retained, |this| {
                    this.child(div().flex().child(open_history()))
                }),
            metrics,
        )
        .into_any_element();
    }

    // A daemon that keeps no account list: a browser tab's own.
    let account = app.account_summary();

    let mut lines = vec![(
        crate::tr!(Name).to_string(),
        account
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "—".to_string()),
    )];
    if let Some(jid) = app.account_jid() {
        lines.push((
            crate::tr!(Number).to_string(),
            // The user part alone: the server suffix is noise to a reader
            // checking which account this is.
            jid.split('@').next().unwrap_or(jid).to_string(),
        ));
    }
    lines.push((
        crate::tr!(Status).to_string(),
        account
            .as_ref()
            .map(|a| a.status.clone())
            .unwrap_or_else(|| crate::tr!(NotLinked).to_string()),
    ));

    group(
        label(crate::tr!(LinkedDevice), metrics, cx),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_lg())
            .child(card(lines, metrics, cx))
            .when(retained, |this| {
                this.child(div().flex().child(open_history()))
            }),
        metrics,
    )
    .into_any_element()
}

/// The chime's volume as five steps, the saved one selected. Choosing a
/// step plays the chime at it, so the choice is heard, not guessed.
fn chime_volume_row(
    entity: Entity<WhatsAppApp>,
    current: u32,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    use crate::platform::notifications;
    let steps = [
        (20, crate::tr!(VolumeQuiet)),
        (40, crate::tr!(VolumeSoft)),
        (60, crate::tr!(VolumeMedium)),
        (80, crate::tr!(VolumeClear)),
        (100, crate::tr!(VolumeLoud)),
    ];
    div()
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .children(steps.into_iter().map(move |(volume, name)| {
            let entity = entity.clone();
            Button::new(SharedString::from(format!("chime-volume-{volume}")))
                .small()
                .map(|b| chosen(b, current == volume))
                .label(name)
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| {
                        match notifications::set_chime_volume(volume) {
                            Ok(()) => {
                                notifications::preview_chime(false);
                            }
                            Err(error) => app.report_desktop_setting_error(error, cx),
                        }
                        cx.notify();
                    });
                })
        }))
}

/// The chimes to choose from. Choosing one plays it.
fn chime_voice_row(
    entity: Entity<WhatsAppApp>,
    current: &'static str,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    use crate::platform::notifications;
    div()
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .children(
            [
                ("soft", crate::tr!(VoiceSoft)),
                ("glass", crate::tr!(VoiceGlass)),
                ("pluck", crate::tr!(VoicePluck)),
                ("drop", crate::tr!(VoiceDrop)),
            ]
            .map(|(id, name)| {
                let entity = entity.clone();
                Button::new(SharedString::from(format!("chime-voice-{id}")))
                    .small()
                    .map(|b| chosen(b, current == id))
                    .label(name)
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |app, cx| {
                            match notifications::set_chime_voice(id) {
                                Ok(()) => {
                                    notifications::preview_chime(false);
                                }
                                Err(error) => app.report_desktop_setting_error(error, cx),
                            }
                            cx.notify();
                        });
                    })
            }),
        )
}

fn preview_chime_button(
    id: &'static str,
    label: &'static str,
    group: bool,
    entity: Entity<WhatsAppApp>,
    cx: &App,
) -> impl IntoElement + use<> {
    use crate::platform::notifications;
    on_card(Button::new(id), cx)
        .small()
        .label(label)
        .on_click(move |_, _, cx| {
            if !notifications::preview_chime(group) {
                entity.update(cx, |app, cx| {
                    app.report_desktop_setting_error(crate::tr!(SoundFailed).into(), cx)
                });
            }
        })
}

/// A settings card: rows on one surface, a hairline between them — the
/// shape every desktop messenger's settings use.
pub fn setting_card(
    rows: Vec<gpui::AnyElement>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let last = rows.len().saturating_sub(1);
    let border = cx.theme().border;
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(metrics.radius_lg())
        .overflow_hidden()
        .glass_card(cx.theme().secondary, cx)
        .children(rows.into_iter().enumerate().map(move |(ix, row)| {
            div()
                .when(ix != last, |el| el.border_b_1().border_color(border))
                .child(row)
        }))
}

/// One row of a card: what it is and what it does on the left, its control
/// on the right.
pub fn setting_row(
    title: &'static str,
    description: Option<&'static str>,
    control: impl IntoElement + 'static,
    metrics: Metrics,
    cx: &App,
) -> gpui::AnyElement {
    let row = div()
        .flex()
        .items_center()
        .gap(metrics.space_xl())
        .px(metrics.space_xl())
        .py(metrics.space_lg())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(metrics.space_xxs())
                .child(
                    div()
                        .text_size(metrics.text_body())
                        .text_color(cx.theme().foreground)
                        .child(title),
                )
                .children(description.map(|text| {
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(text)
                })),
        )
        .child(div().flex_shrink_0().child(control));
    find::lit(row, title, metrics, cx).into_any_element()
}

fn notifications(entity: Entity<WhatsAppApp>, metrics: Metrics, cx: &App) -> AnyElement {
    use crate::platform::notifications;
    use gpui_component::switch::Switch;
    let Some(options) = notifications::desktop_options() else {
        return group(
            label(crate::tr!(Notifications), metrics, cx),
            note(
                Icon::new(IconName::Info).text_color(cx.theme().muted_foreground),
                crate::tr!(NotificationsGuidance),
                metrics,
                cx,
            ),
            metrics,
        )
        .into_any_element();
    };
    let sound = entity.clone();
    let test = entity.clone();

    let sounds = setting_card(
        vec![
            setting_row(
                crate::tr!(MessageSounds),
                Some(crate::tr!(MessageSoundsHint)),
                Switch::new("message-chime")
                    .checked(options.sound)
                    .cursor_pointer()
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        sound.update(cx, |app, cx| {
                            if let Err(error) = notifications::set_message_sound(checked) {
                                app.report_desktop_setting_error(error, cx);
                            }
                            cx.notify();
                        });
                    }),
                metrics,
                cx,
            ),
            setting_row(
                crate::tr!(SoundVoice),
                None,
                chime_voice_row(entity.clone(), options.voice, metrics),
                metrics,
                cx,
            ),
            setting_row(
                crate::tr!(SoundVolume),
                None,
                chime_volume_row(entity.clone(), options.volume, metrics),
                metrics,
                cx,
            ),
            setting_row(
                crate::tr!(SoundPreview),
                Some(crate::tr!(SoundPreviewHint)),
                div()
                    .flex()
                    .gap(metrics.space_sm())
                    .child(preview_chime_button(
                        "preview-message-chime",
                        crate::tr!(SoundOfMessage),
                        false,
                        entity.clone(),
                        cx,
                    ))
                    .child(preview_chime_button(
                        "preview-group-chime",
                        crate::tr!(SoundOfGroup),
                        true,
                        entity,
                        cx,
                    )),
                metrics,
                cx,
            ),
        ],
        metrics,
        cx,
    );

    let check = options.can_test.then(|| {
        setting_card(
            vec![setting_row(
                crate::tr!(TestNotification),
                Some(crate::tr!(TestNotificationHint)),
                on_card(Button::new("test-message-alert"), cx)
                    .small()
                    .label(crate::tr!(SendTest))
                    .accessibility_id("test-message-alert")
                    .on_click(move |_, _, cx| {
                        #[cfg(windows)]
                        if crate::own_notification::show_test(cx) {
                            return;
                        }
                        if let Err(error) = notifications::test_message_alert() {
                            test.update(cx, |app, cx| app.report_desktop_setting_error(error, cx));
                        }
                    }),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
    });

    div()
        .flex()
        .flex_col()
        .gap(metrics.space_xxl())
        .child(group(
            label(crate::tr!(Sounds), metrics, cx),
            sounds,
            metrics,
        ))
        .children(check)
        .into_any_element()
}

/// The switch for the problem report and, while it is on, all there is in it.
fn help_improve(entity: Entity<WhatsAppApp>, metrics: Metrics, cx: &App) -> AnyElement {
    let switch = entity.clone();
    let mut rows = vec![setting_row(
        crate::tr!(HelpImproveSwitch),
        Some(crate::tr!(HelpImproveHint)),
        Switch::new("help-improve")
            .checked(crate::improve::on())
            .cursor_pointer()
            .on_click(move |checked, _, cx| {
                let result = crate::improve::switch(*checked);
                switch.update(cx, |app, cx| {
                    if let Err(error) = result {
                        app.report_desktop_setting_error(error, cx);
                    }
                    cx.notify();
                });
            }),
        metrics,
        cx,
    )];
    if crate::improve::on() {
        let report = crate::improve::report();
        let copied = report.clone();
        let saved = report.clone();
        rows.push(
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .py(metrics.space_lg())
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(HelpImproveReport)),
                )
                .child(
                    div()
                        .id("improve-report")
                        .debug_selector(|| "improve-report".into())
                        .max_h(metrics.scaled(220.))
                        .overflow_y_scroll()
                        .p(metrics.space_lg())
                        .rounded(metrics.radius_md())
                        .bg(cx.theme().background)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(metrics.text_small())
                        .child(SharedString::from(report)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(metrics.space_sm())
                        .child(
                            on_card(Button::new("improve-copy"), cx)
                                .small()
                                .label(crate::tr!(Copy))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copied.clone(),
                                    ));
                                }),
                        )
                        .child(
                            on_card(Button::new("improve-save"), cx)
                                .small()
                                .label(crate::tr!(SaveAs))
                                .on_click(move |_, _, cx| {
                                    let report = saved.clone();
                                    entity.update(cx, |app, cx| app.save_report_as(report, cx));
                                }),
                        )
                        .child(
                            on_card(Button::new("improve-bug"), cx)
                                .small()
                                .label(crate::tr!(HelpImproveBug))
                                .on_click(|_, _, cx| cx.open_url(super::about::BUG)),
                        ),
                )
                .into_any_element(),
        );
    }
    group(
        label(crate::tr!(HelpImprove), metrics, cx),
        setting_card(rows, metrics, cx),
        metrics,
    )
    .into_any_element()
}

fn developer_setup(entity: Entity<WhatsAppApp>, metrics: Metrics, cx: &App) -> AnyElement {
    use crate::app::notices::Tone;

    let mut rows = Vec::new();
    let guide_owner = entity.clone();
    {
        let cli = format!("velo-cli{}", std::env::consts::EXE_SUFFIX);
        let path = std::env::current_exe()
            .map(|exe| exe.with_file_name(&cli))
            .ok()
            .filter(|path| path.is_file());
        let command = path
            .as_ref()
            .map_or(cli, |path| path.to_string_lossy().into_owned());
        let status = if path.is_some() {
            "CLI found beside Velo. Your AI app starts and stops the connection."
        } else {
            "CLI missing beside Velo. Install velo-cli or edit the copied path."
        };
        rows.push(setting_row(
            "Setup guide",
            Some(status),
            div().debug_selector(|| "mcp-guide-control".into()).child(
                on_card(Button::new("mcp-guide"), cx)
                    .small()
                    .label("Copy guide")
                    .on_click(move |_, _, cx| {
                        let guide = include_str!(concat!(
                            env!("CARGO_MANIFEST_DIR"),
                            "/../../docs/developer-mcp.md"
                        ));
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(guide.into()));
                        guide_owner.update(cx, |app, cx| {
                            app.notify_user("Setup guide copied to clipboard", Tone::Info, cx);
                        });
                    }),
            ),
            metrics,
            cx,
        ));
        for (id, title, hint, profile, flag) in [
            (
                "mcp-qa",
                "Offline QA",
                "Try fake chats and downloads.",
                "qa",
                "",
            ),
            (
                "mcp-layout",
                "Layout tests",
                "Use the matching Velo app to check message widths.",
                "qa",
                "--layout",
            ),
            (
                "mcp-gui",
                "Test window",
                "Control a synthetic window. Captures can reach your AI app.",
                "qa",
                "--gui",
            ),
            (
                "mcp-app",
                "Full application QA",
                "Open Velo with dummy chats. Screenshots can reach your AI app.",
                "qa",
                "--app",
            ),
            (
                "mcp-dev",
                "Diagnostics",
                "Inspect the CLI and its recent tool calls.",
                "developer",
                "",
            ),
            (
                "mcp-live",
                "Live diagnostics",
                "Share connection status and cache size with your AI app.",
                "developer",
                "--live",
            ),
        ] {
            if flag == "--app" && !cfg!(windows) {
                continue;
            }
            let owner = entity.clone();
            let mut args = vec!["mcp", "--serve", "--profile", profile];
            if !flag.is_empty() {
                args.push(flag);
            }
            let config = serde_json::json!({
                "mcpServers": {"velo": {"command": command, "args":args}}
            });
            rows.push(setting_row(
                title,
                Some(hint),
                on_card(Button::new(id), cx)
                    .small()
                    .label("Copy JSON")
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(config.to_string()));
                        owner.update(cx, |app, cx| {
                            app.notify_user("Configuration copied to clipboard", Tone::Info, cx);
                        });
                    }),
                metrics,
                cx,
            ));
        }
    }
    group(
        label("MCP setup", metrics, cx),
        setting_card(rows, metrics, cx),
        metrics,
    )
    .into_any_element()
}

fn privacy(entity: Entity<WhatsAppApp>, metrics: Metrics, cx: &App) -> AnyElement {
    let previews = entity.clone();
    div()
        .flex()
        .flex_col()
        .gap(metrics.space_xxl())
        .child(group(
            label(crate::tr!(Encryption), metrics, cx),
            note(
                Icon::new(ProductIcon::Lock).text_color(cx.theme().success),
                crate::tr!(PrivacyGuidance),
                metrics,
                cx,
            ),
            metrics,
        ))
        .child(group(
            label(crate::tr!(LinkPreviews), metrics, cx),
            setting_card(
                vec![setting_row(
                    crate::tr!(LinkPreviewsWhileTyping),
                    Some(crate::tr!(LinkPreviewsHint)),
                    Switch::new("link-previews")
                        .checked(!crate::labs::current().no_link_previews)
                        .cursor_pointer()
                        .on_click(move |checked, _, cx| {
                            let off = !*checked;
                            previews.update(cx, |app, cx| {
                                app.change_labs(move |labs| labs.no_link_previews = off, cx);
                            });
                        }),
                    metrics,
                    cx,
                )],
                metrics,
                cx,
            ),
            metrics,
        ))
        .children(
            (!cfg!(target_family = "wasm")).then(|| help_improve(entity.clone(), metrics, cx)),
        )
        .child(group(
            label(crate::tr!(StartOver), metrics, cx),
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        // Named before it is offered: this is the one action
                        // here that cannot be undone.
                        .child(crate::tr!(UnlinkGuidance)),
                )
                .child(
                    div().flex().child(
                        // Outline, not filled: destructive and deliberate, but
                        // not the emphasis of the screen.
                        // Prefixed by the screen it is on, like every other
                        // control here. The logged-out screen has a button
                        // with this action too, and gpui keys interaction
                        // state (hover, press, focus) by element id: two
                        // surfaces drawn in one frame would share it, for the
                        // one action in the app that erases the account.
                        Button::new("settings-pair-again")
                            .label(crate::tr!(ClearDataAndPairAgain))
                            .danger()
                            .outline()
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                entity.update(cx, |app, cx| app.reset_and_pair_again(window, cx));
                            }),
                    ),
                ),
            metrics,
        ))
        .into_any_element()
}

fn storage(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let usage = app.storage_usage(cx);
    let can_clear_media = usage.is_some_and(|u| u.media_files > 0);
    let auto = crate::labs::current().auto_download;
    let switch_row = |id: &'static str,
                      title: &'static str,
                      hint: &'static str,
                      checked: bool,
                      set: fn(&mut crate::labs::AutoDownload, bool)| {
        let entity = entity.clone();
        setting_row(
            title,
            Some(hint),
            Switch::new(id)
                .checked(checked)
                .cursor_pointer()
                .on_click(move |checked, _, cx| {
                    let checked = *checked;
                    entity.update(cx, |app, cx| {
                        app.change_labs(move |labs| set(&mut labs.auto_download, checked), cx);
                    });
                }),
            metrics,
            cx,
        )
    };
    let mut auto_rows = vec![
        switch_row(
            "auto-download-photos",
            crate::tr!(AutoDownloadPhotos),
            crate::tr!(AutoDownloadPhotosHint),
            auto.photos,
            |a, on| a.photos = on,
        ),
        switch_row(
            "auto-download-audio",
            crate::tr!(AutoDownloadAudio),
            crate::tr!(AutoDownloadAudioHint),
            auto.audio,
            |a, on| a.audio = on,
        ),
        switch_row(
            "auto-download-videos",
            crate::tr!(AutoDownloadVideos),
            crate::tr!(AutoDownloadVideosHint),
            auto.videos,
            |a, on| a.videos = on,
        ),
        switch_row(
            "auto-download-documents",
            crate::tr!(AutoDownloadDocuments),
            crate::tr!(AutoDownloadDocumentsHint),
            auto.documents,
            |a, on| a.documents = on,
        ),
    ];
    if crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS {
        auto_rows.push(switch_row(
            "auto-download-save-to-downloads",
            crate::tr!(AutoDownloadSaveToDownloads),
            crate::tr!(AutoDownloadSaveToDownloadsHint),
            auto.save_to_downloads,
            |a, on| a.save_to_downloads = on,
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(metrics.space_xxl())
        .child(group(
            label(crate::tr!(AutoDownloadMedia), metrics, cx),
            setting_card(auto_rows, metrics, cx),
            metrics,
        ))
        .child(group(
            label(crate::tr!(OnDisk), metrics, cx),
            card(
                vec![
                    (
                        // The shared store: every local account lives in one
                        // database file, and SQLite cannot report one account's
                        // share of it. Said as the file it is rather than as
                        // this account's private usage.
                        crate::tr!(MessageStoreShared).to_string(),
                        // Until the first answer arrives. The daemon measures,
                        // and it is another process: there is a frame or two
                        // where the honest thing to show is that nobody has
                        // counted yet.
                        usage.map_or_else(
                            || crate::tr!(Measuring).to_string(),
                            |u| format_bytes(u.database_bytes),
                        ),
                    ),
                    (
                        crate::tr!(DownloadedMedia).to_string(),
                        usage.map_or_else(
                            || crate::tr!(Measuring).to_string(),
                            |u| {
                                format!(
                                    "{} · {}",
                                    format_bytes(u.media_bytes),
                                    files(u.media_files)
                                )
                            },
                        ),
                    ),
                ],
                metrics,
                cx,
            ),
            metrics,
        ))
        .child(group(
            label(crate::tr!(MediaCache), metrics, cx),
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        // What it costs, so the button is a decision rather
                        // than a dare: the history is untouched and every
                        // message keeps the means to fetch its media again.
                        .child(crate::tr!(CacheGuidance)),
                )
                .child(
                    div().flex().child(
                        Button::new("clear-media-cache")
                            .label(crate::tr!(ClearCachedMedia))
                            .outline()
                            .disabled(!can_clear_media)
                            .when(can_clear_media, |button| button.cursor_pointer())
                            .on_click(move |_, _window, cx| {
                                entity.update(cx, |app, cx| app.clear_media_cache(cx));
                            }),
                    ),
                ),
            metrics,
        ))
        .into_any_element()
}

/// A size a person can read. Binary units, because that is what a filesystem
/// reports and a number that disagrees with `du` invites a bug report.
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    // One decimal below ten, none above: "1.4 MiB" is useful, "847.3 MiB" is
    // three digits of noise.
    if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

fn files(count: u64) -> String {
    if count == 1 {
        crate::tr!(OneFile).to_string()
    } else {
        crate::tr!(files, count)
    }
}

/// Diagnostics: how loud the client is, and what is drawing it.
///
/// The level is a control rather than a line of text, which is the whole of
/// this section's reason to exist. It used to report `RUST_LOG` — a variable
/// a person can only set by restarting the client from a terminal they may
/// not have, and one a page has never had at all. What is drawn now takes
/// effect in this window and in the daemon at once, and is remembered.
fn troubleshooting(
    settings: &SettingsState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let active = velo_logging::current();
    // A level given for this run from outside — `RUST_LOG` on a desktop,
    // `?log=` in a page — is what the process *started* at. Said rather than
    // hidden: without it, a stored choice that a launch argument overrode
    // looks like a control that did not work.
    let forced = velo_logging::forced();
    let kept = velo_logging::location();

    let diagnostics = group(
        label(crate::tr!(Diagnostics), metrics, cx),
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_lg())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(metrics.space_md())
                    // `Button`s rather than styled `div`s, for the reason the
                    // density control uses them: picking a level changes
                    // application state, and a `div` carries no focus handle
                    // and no keyboard activation.
                    .children(LogLevel::ALL.into_iter().map(|level| {
                        let entity = entity.clone();
                        Button::new(SharedString::from(format!("log-level-{}", level.id())))
                            .label(level.label())
                            .map(|b| chosen(b, level == active))
                            .px(metrics.space_xl())
                            .py(metrics.space_md())
                            .rounded(metrics.radius_md())
                            .text_size(metrics.text_small())
                            .cursor_pointer()
                            .on_click(move |_, _window, cx| {
                                entity.update(cx, |app, cx| app.set_log_level(level, cx));
                            })
                    })),
            )
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::i18n::Language::current().log_note(active)),
            )
            .child(card(
                vec![
                    (crate::tr!(LogLevel).to_string(), active.label().to_string()),
                    (
                        crate::tr!(KeptIn).to_string(),
                        kept.unwrap_or_else(|| crate::tr!(NowhereItLastsForThisRun).to_string()),
                    ),
                    (crate::tr!(Renderer).to_string(), "GPUI".to_string()),
                    (
                        crate::tr!(VersionLabel).to_string(),
                        super::about::version(),
                    ),
                ],
                metrics,
                cx,
            ))
            .when_some(forced, |el, forced| {
                el.child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(
                            log_level_forced,
                            velo_logging::forced_by(),
                            forced
                        )),
                )
            }),
        metrics,
    );
    stack(metrics)
        .child(diagnostics)
        .child(super::appearance::render_theme_file(
            settings, entity, metrics, cx,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    /// The unit is binary and says so. A settings row that reports 1000-based
    /// "MB" over a filesystem that counts in 1024s is a number nobody can
    /// check against `du`, and the second formatter this file used to carry
    /// did exactly that — in KB, tested, and reachable from nothing.
    #[test]
    fn sizes_scale_to_a_readable_binary_unit() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(900), "900 B");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(10_485_760), "10 MiB");
    }

    /// One decimal below ten and none above: "1.4 MiB" is useful, "847.3 MiB"
    /// is three digits of noise.
    #[test]
    fn the_decimal_goes_where_it_carries_information() {
        assert_eq!(format_bytes(1_572_864), "1.5 MiB");
        assert_eq!(format_bytes(245_366_784), "234 MiB");
    }
}
