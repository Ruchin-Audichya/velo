//! The screen below the call overlay, cached independently of call pictures.

use super::*;
use crate::components::window_frame::framed_page;

pub(super) struct Body {
    app: WeakEntity<WhatsAppApp>,
    calls: CallState,
}

impl Body {
    pub(super) fn new(
        state: &WhatsAppApp,
        app: Entity<WhatsAppApp>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        // These controllers are data entities, not rendered descendants.
        // GPUI cannot propagate their notifications up the dispatch tree.
        cx.observe(&state.pages, |_, _, cx| cx.notify()).detach();
        cx.observe(&state.viewer, |_, _, cx| cx.notify()).detach();
        cx.observe(&state.search, |_, _, cx| cx.notify()).detach();
        cx.observe(&state.recorder, |_, _, cx| cx.notify()).detach();
        cx.observe(&state.recovery, |_, _, cx| cx.notify()).detach();
        cx.observe(&state.plugins, |_, _, cx| cx.notify()).detach();
        cx.observe(&state.settings, |_, _, cx| cx.notify()).detach();
        // Picture-only updates do not change the body's return-to-call banner.
        // Its elapsed label still follows the call timer's root notification.
        cx.observe(&state.calls, |body, calls, cx| {
            let state = calls.read(cx).state();
            if body.calls != *state {
                body.calls = state.clone();
                cx.notify();
            }
        })
        .detach();
        Self {
            app: app.downgrade(),
            calls: state.calls.read(cx).state().clone(),
        }
    }
}

impl Render for Body {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.app
            .update(cx, |app, cx| {
                #[cfg(test)]
                {
                    app.body_renders += 1;
                }
                // Cache hits keep these reports because they keep the same screen.
                app.visible_chat = None;
                app.keyboard_surfaces = KeyboardSurfaces::default();
                let entity = cx.entity();
                // The screens with no side rail. Not the plain loading one:
                // it is what a switch itself shows for a moment.
                let doorless = matches!(
                    app.app_state,
                    AppState::WaitingForPairing { .. }
                        | AppState::Error(_)
                        | AppState::Refused { .. }
                        | AppState::LoggedOut { .. }
                ) || (!app.arriving()
                    && matches!(app.app_state, AppState::Connecting | AppState::Syncing));
                let others = if doorless {
                    app.switchable_accounts()
                } else {
                    Vec::new()
                };
                let switcher = entity.clone();
                let layout = app.responsive_layout(window, cx);
                let screen = match &app.app_state {
                    AppState::Loading if !app.arriving() => {
                        render_loading_view(cx).into_any_element()
                    }
                    AppState::Connecting if !app.arriving() => {
                        render_connecting_view(cx).into_any_element()
                    }
                    AppState::WaitingForPairing { qr_code, pair_code } => render_pairing_view(
                        qr_code.as_ref(),
                        pair_code.clone(),
                        app.has_retained_history().then(|| entity.clone()),
                        cx,
                    )
                    .into_any_element(),
                    AppState::Syncing if !app.arriving() => {
                        render_syncing_view(cx).into_any_element()
                    }
                    AppState::Loading
                    | AppState::Connecting
                    | AppState::Syncing
                    | AppState::Connected
                    | AppState::Offline
                    | AppState::OfflineLoggedOut { .. } => {
                        if app.showing_settings(cx) {
                            if gpui_base::TextSelection::has_selection(window, cx) {
                                super::clear_window_message_selection(window, cx);
                            }
                            let settings = render_settings_view(app, window, cx).into_any_element();
                            beside_the_rail(app, settings, layout, cx)
                        } else if let Some(view) =
                            app.call_history_view.clone().filter(|_| app.calls_open)
                        {
                            app.note_visible_conversation(None, window, cx);
                            let calls = div().flex_1().min_w_0().min_h_0().child(view);
                            beside_the_rail(app, calls, layout, cx)
                        } else if app.files_open {
                            app.note_visible_conversation(None, window, cx);
                            if app.files_view.is_none() {
                                let owner = cx.entity().downgrade();
                                app.files_view = Some(cx.new(|cx| {
                                    crate::components::files_view::FilesView::new(owner, window, cx)
                                }));
                            }
                            let files = app.files_view.clone().unwrap();
                            let files = framed_page(files, layout, cx);
                            beside_the_rail(app, files, layout, cx)
                        } else {
                            if app.shared_files_search.is_none() {
                                use gpui_component::input::{InputEvent, InputState};
                                let input = cx.new(|cx| {
                                    InputState::new(window, cx)
                                        .placeholder(crate::tr!(SearchFilesInChat))
                                });
                                cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                                    if matches!(event, InputEvent::Change) {
                                        cx.notify();
                                    }
                                })
                                .detach();
                                app.shared_files_search = Some(input);
                            }
                            render_connected_view(app, &self.calls, window, cx).into_any_element()
                        }
                    }
                    AppState::Error(fault) => render_error_view(
                        fault,
                        app.retry_countdown(cx),
                        app.error_detail_open(cx),
                        entity,
                        cx,
                    )
                    .into_any_element(),
                    AppState::Refused { reason } => {
                        render_refused_view(reason, app.error_detail_open(cx), entity, cx)
                            .into_any_element()
                    }
                    AppState::LoggedOut { message } => {
                        render_logged_out_view(message, entity, cx).into_any_element()
                    }
                };
                // Before there is anything to list, the whole screen is what
                // the window is for.
                let screen = if app.arriving()
                    || matches!(
                        app.app_state,
                        AppState::Connected | AppState::Offline | AppState::OfflineLoggedOut { .. }
                    ) {
                    screen
                } else {
                    framed_page(screen, layout, cx).into_any_element()
                };
                if others.is_empty() {
                    return screen;
                }
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(div().flex_1().min_h_0().child(screen))
                    .child(crate::components::render_other_accounts(
                        others, switcher, cx,
                    ))
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

/// A whole screen where the conversations are otherwise, with the rail.
fn beside_the_rail(
    app: &WhatsAppApp,
    screen: impl IntoElement,
    layout: ResponsiveLayout,
    cx: &Context<WhatsAppApp>,
) -> gpui::AnyElement {
    let rail = crate::views::render_rail(app, cx.entity(), layout, cx);
    crate::views::beside_rail(app, Some(rail), screen, layout).into_any_element()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::app) fn setup() -> (
        gpui::HeadlessAppContext,
        gpui::WindowHandle<gpui_component::Root>,
        Entity<WhatsAppApp>,
    ) {
        let mut cx = gpui::HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("DejaVu Sans")),
            Arc::new(crate::assets::Assets),
        );
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut app_entity = None;
        let window = cx
            .open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
                let app = cx.new(|cx| {
                    let mut app = WhatsAppApp::new(cx);
                    app.app_state = AppState::Offline;
                    app.destination = Destination::Status;
                    app.chats
                        .push(Arc::new(Chat::new("peer@example.invalid".into())));
                    app
                });
                app_entity = Some(app.clone());
                cx.new(|cx| gpui_component::Root::new(app, window, cx))
            })
            .unwrap();
        let app = app_entity.unwrap();
        cx.run_until_parked();
        (cx, window, app)
    }

    fn assert_calls_cached(cx: &mut gpui::HeadlessAppContext, app: &Entity<WhatsAppApp>) {
        // A changed input extent can request one follow-up frame after layout.
        // Measure steady-state calls after that notification has been consumed.
        app.update(cx, |app, cx| {
            app.calls.update(cx, |_, cx| cx.notify());
        });
        let before = cx.update(|cx| app.read(cx).body_renders);
        assert!(before > 0);
        for _ in 0..60 {
            app.update(cx, |app, cx| {
                app.calls.update(cx, |_, cx| cx.notify());
            });
        }
        let after = cx.update(|cx| app.read(cx).body_renders);
        println!("body builds for 60 call notifications: {}", after - before);
        assert_eq!(after, before);
    }

    #[test]
    fn call_notifications_preserve_status_and_settings_body() {
        let (mut cx, window, app) = setup();
        assert_calls_cached(&mut cx, &app);
        window
            .update(&mut cx, |_, window, cx| {
                app.update(cx, |app, cx| app.open_settings(window, cx));
            })
            .unwrap();
        cx.update(|cx| assert_eq!(app.read(cx).keyboard_owner, Some(KeyboardOwner::Screen)));
        assert_calls_cached(&mut cx, &app);
        let before = cx.update(|cx| app.read(cx).body_renders);
        app.update(&mut cx, |app, cx| {
            app.calls.update(cx, |calls, cx| {
                calls.place_outgoing(
                    OutgoingCall::new(
                        "test-call",
                        "peer@example.invalid".into(),
                        "Test peer".into(),
                        false,
                    ),
                    cx,
                );
            });
        });
        cx.update(|cx| {
            assert!(app.read(cx).body_renders > before);
            assert_eq!(
                app.read(cx).keyboard_owner,
                Some(KeyboardOwner::RingingCall("test-call".into()))
            );
            assert!(app.read(cx).keyboard_surfaces.call_card);
        });
        assert_calls_cached(&mut cx, &app);
        app.update(&mut cx, |app, cx| {
            app.calls.update(cx, |calls, cx| {
                calls.end(cx);
            });
        });
        cx.update(|cx| {
            assert_eq!(app.read(cx).keyboard_owner, Some(KeyboardOwner::Screen));
            assert!(!app.read(cx).keyboard_surfaces.call_card);
        });
        assert_calls_cached(&mut cx, &app);
    }

    #[test]
    fn call_notifications_do_not_rebuild_chat_body() {
        let (mut cx, window, app) = setup();
        app.update(&mut cx, |app, cx| {
            app.destination = Destination::Chats;
            cx.notify();
        });
        assert_calls_cached(&mut cx, &app);

        window
            .update(&mut cx, |_, window, cx| {
                app.update(cx, |app, cx| {
                    let chat = Arc::make_mut(&mut app.chats[0]);
                    for n in 0..100 {
                        chat.messages.push(ChatMessage::new_incoming(
                            format!("message-{n}"),
                            chat.jid.clone(),
                            "A synthetic message".into(),
                        ));
                    }
                    app.app_state = AppState::Connected;
                    app.select_chat(
                        "peer@example.invalid".into(),
                        ChatOpen::ToCompose,
                        window,
                        cx,
                    );
                });
            })
            .unwrap();
        assert_calls_cached(&mut cx, &app);
        cx.update(|cx| {
            let app = app.read(cx);
            assert_eq!(app.visible_chat.as_deref(), Some("peer@example.invalid"));
            assert!(app.keyboard_surfaces.composer);
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::Composer));
        });

        let before = cx.update(|cx| app.read(cx).body_renders);
        app.update(&mut cx, |app, cx| {
            app.input_area
                .as_ref()
                .unwrap()
                .update(cx, |_, cx| cx.notify());
        });
        assert!(cx.update(|cx| app.read(cx).body_renders) > before);
        assert_calls_cached(&mut cx, &app);
    }

    #[test]
    fn call_focus_delivers_input_blur_and_restoration_without_another_redraw() {
        use gpui_component::WindowExt as _;
        use std::rc::Rc;

        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.app_state = AppState::Connected;
                    app.destination = Destination::Chats;
                    app.select_chat(
                        "peer@example.invalid".into(),
                        ChatOpen::ToCompose,
                        window,
                        cx,
                    );
                });
            })
            .unwrap();
        cx.run_until_parked();

        let events = Rc::new(RefCell::new(Vec::new()));
        let (composer, call) = cx
            .update_window(window.into(), |_, window, cx| {
                app.update(cx, |app, cx| {
                    let composer = app.input_area.as_ref().unwrap().read(cx).focus_handle(cx);
                    let call = app.call_focus.clone();
                    assert!(composer.is_focused(window));
                    assert_eq!(window.focused_input(cx).unwrap().focus_handle(cx), composer,);
                    for (handle, focused, blurred) in [
                        (&composer, "composer focused", "composer blurred"),
                        (&call, "call focused", "call blurred"),
                    ] {
                        let focus_events = events.clone();
                        cx.on_focus(handle, window, move |_, _, _| {
                            focus_events.borrow_mut().push(focused);
                        })
                        .detach();
                        let blur_events = events.clone();
                        cx.on_blur(handle, window, move |_, _, _| {
                            blur_events.borrow_mut().push(blurred);
                        })
                        .detach();
                    }
                    (composer, call)
                })
            })
            .unwrap();

        app.update(&mut cx, |app, cx| {
            app.calls.update(cx, |calls, cx| {
                calls.place_outgoing(
                    OutgoingCall::new(
                        "focus-call",
                        "peer@example.invalid".into(),
                        "Test peer".into(),
                        false,
                    ),
                    cx,
                );
            });
        });
        assert_eq!(*events.borrow(), ["composer blurred", "call focused"]);
        cx.update_window(window.into(), |_, window, cx| {
            assert!(call.is_focused(window));
            assert!(!window.has_focused_input(cx));
        })
        .unwrap();

        app.update(&mut cx, |app, cx| {
            app.calls.update(cx, |calls, cx| {
                calls.end(cx);
            });
        });
        assert_eq!(
            *events.borrow(),
            [
                "composer blurred",
                "call focused",
                "call blurred",
                "composer focused"
            ],
        );
        cx.update_window(window.into(), |_, window, cx| {
            assert!(composer.is_focused(window));
            assert_eq!(window.focused_input(cx).unwrap().focus_handle(cx), composer);
        })
        .unwrap();
        assert_calls_cached(&mut cx, &app);
    }

    #[test]
    fn escape_unfocuses_the_composer() {
        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.app_state = AppState::Connected;
                    app.destination = Destination::Chats;
                    app.select_chat(
                        "peer@example.invalid".into(),
                        ChatOpen::ToCompose,
                        window,
                        cx,
                    );
                    app.close_overlay(window, cx);
                });
            })
            .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            let app = app.read(cx);
            let composer = app.input_area.as_ref().unwrap().read(cx).focus_handle(cx);
            assert!(!composer.is_focused(window));
        })
        .unwrap();
    }

    /// Escape dismisses one layer per press. The first leaves the composer;
    /// the second leaves the conversation, which must clear the selection and
    /// leave the window running rather than close the application.
    #[test]
    fn escape_closes_the_conversation_after_leaving_the_composer() {
        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.app_state = AppState::Connected;
                    app.destination = Destination::Chats;
                    app.select_chat(
                        "peer@example.invalid".into(),
                        ChatOpen::ToCompose,
                        window,
                        cx,
                    );
                    app.close_overlay(window, cx);
                    assert_eq!(
                        app.selected_chat_jid().as_deref(),
                        Some("peer@example.invalid"),
                        "the first Escape only leaves the composer"
                    );
                    app.close_overlay(window, cx);
                    assert_eq!(app.selected_chat_jid(), None);
                    assert!(app.mobile_panel.is_chat_list());
                });
            })
            .unwrap();
    }

    #[gpui::test]
    fn directory_escape_and_chat_switch_never_leave_a_hidden_member_search(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut visual, app) = connected_app_fixture(cx);
        let jid = "review@g.us";
        visual.update(|window, cx| {
            app.update(cx, |app, cx| {
                let mut group = Chat::new(jid.into());
                group.is_group = true;
                group.name = "Review".into();
                app.chats.push(Arc::new(group));
                app.invalidate_chat_cache();
                app.group_rosters.insert(
                    jid.into(),
                    velo_core::GroupRoster {
                        jid: jid.into(),
                        members: vec![velo_core::GroupMember {
                            jid: "sample@example.invalid".into(),
                            name: Some("Sample".into()),
                            phone: None,
                            is_self: false,
                            is_admin: true,
                        }],
                        posting_blocked: None,
                        details: Some(Box::new(velo_core::GroupSummary {
                            description: Some("Review group".into()),
                            announce_only: true,
                            locked: false,
                            protected_members: Vec::new(),
                        })),
                        posting_known: true,
                    },
                );
                app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
                app.toggle_contact_info(cx);
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.update(cx, |app, cx| app.show_members(window, cx));
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.update(cx, |app, cx| {
                assert!(app.member_search.is_some());
                app.close_overlay(window, cx);
                assert!(app.member_search.is_none());
                assert!(app.contact_info_open);
                app.close_overlay(window, cx);
                assert!(!app.contact_info_open);
                assert_eq!(app.selected_chat_jid().as_deref(), Some(jid));
                app.toggle_contact_info(cx);
                app.show_members(window, cx);
                app.select_chat(
                    "peer@example.invalid".into(),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
                assert!(app.member_search.is_none());
                assert!(!app.contact_info_open);
            });
        });
    }

    /// The details pane is drawn inside the conversation, so Escape closes it
    /// before it reaches the conversation itself. A press on it that appeared
    /// to do nothing is what made it look like the pane needed two.
    #[test]
    fn escape_closes_the_details_pane_before_the_conversation() {
        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.app_state = AppState::Connected;
                    app.destination = Destination::Chats;
                    app.select_chat(
                        "peer@example.invalid".into(),
                        ChatOpen::ToCompose,
                        window,
                        cx,
                    );
                    app.contact_info_open = true;
                    // The pane is above the composer, and opening it leaves
                    // the keyboard where it was, so the very first press is
                    // the one that closes it.
                    app.close_overlay(window, cx);
                    assert!(!app.contact_info_open, "the first Escape closes the pane");
                    assert_eq!(
                        app.selected_chat_jid().as_deref(),
                        Some("peer@example.invalid"),
                        "closing the pane must leave the conversation open"
                    );
                    // The keyboard is still in the composer underneath: the
                    // next press leaves it, and the one after leaves the chat.
                    app.close_overlay(window, cx);
                    assert_eq!(
                        app.selected_chat_jid().as_deref(),
                        Some("peer@example.invalid"),
                        "the composer is the layer under the pane"
                    );
                    app.close_overlay(window, cx);
                    assert_eq!(app.selected_chat_jid(), None);
                });
            })
            .unwrap();
    }

    /// The composer is one field shared by every conversation, so the text in
    /// it is the closing chat's draft. Escape must put it back in the map
    /// rather than hand it to the next chat or drop it.
    #[test]
    fn closing_a_conversation_keeps_its_draft() {
        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.app_state = AppState::Connected;
                    app.destination = Destination::Chats;
                    app.select_chat(
                        "peer@example.invalid".into(),
                        ChatOpen::ToCompose,
                        window,
                        cx,
                    );
                    let input = app.input_area.clone().expect("the composer exists");
                    input.update(cx, |view, cx| {
                        view.swap_text("half written", window, cx);
                    });
                    app.close_overlay(window, cx);
                    app.close_overlay(window, cx);
                    assert_eq!(app.selected_chat_jid(), None);
                    assert_eq!(
                        app.drafts
                            .get("peer@example.invalid")
                            .map(|draft| draft.text().as_str()),
                        Some("half written")
                    );
                });
            })
            .unwrap();
    }

    #[test]
    fn closing_after_erasing_a_draft_clears_cached_text_and_playback() {
        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                app.update(cx, |app, cx| {
                    let jid = "peer@example.invalid";
                    app.destination = Destination::Chats;
                    app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
                    app.drafts.insert(jid.into(), "old draft".into());
                    app.active_media = ActiveMedia::Audio {
                        message_id: "voice-note".into(),
                    };
                    assert!(app.close_chat(window, cx));
                    assert!(!app.drafts.contains_key(jid));
                    assert!(matches!(app.active_media, ActiveMedia::None));
                    assert!(app.selected_destination_jid().is_none());
                });
            })
            .unwrap();
    }

    /// With no conversation open there is nothing below the composer to
    /// dismiss, and Escape must not manufacture one to close.
    #[test]
    fn escape_on_the_chat_list_closes_nothing() {
        let (mut cx, window, app) = setup();
        window
            .update(&mut cx, |_, window, cx| {
                window.activate_window();
                app.update(cx, |app, cx| {
                    app.app_state = AppState::Connected;
                    app.destination = Destination::Chats;
                    assert!(app.selected_chat_jid().is_none());
                    app.close_overlay(window, cx);
                    assert!(app.selected_chat_jid().is_none());
                });
            })
            .unwrap();
    }

    #[cfg(not(target_family = "wasm"))]
    #[gpui::test]
    fn localized_settings_controls_stay_inside_the_viewport(cx: &mut gpui::TestAppContext) {
        // Exercise each locale in a child without sharing the theme file
        // with concurrent test processes or the user's installed app.
        const CHILD: &str = "OXIDE_SETTINGS_LAYOUT_CHILD";
        if std::env::var(CHILD).as_deref() != Ok("1") {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "app::body::tests::localized_settings_controls_stay_inside_the_viewport",
                    "--test-threads=1",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env_remove("LOCALAPPDATA")
                .env_remove("XDG_CONFIG_HOME")
                .env_remove("HOME")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            return;
        }
        let (mut visual, app) = connected_app_fixture(cx);
        for &language in crate::i18n::Language::ALL {
            for width in [1000.0, 360.0] {
                // Enough height to measure the complete form without scrolling;
                // the production pane still scrolls at ordinary window heights.
                visual.simulate_resize(gpui::size(gpui::px(width), gpui::px(2000.0)));
                visual.update(|window, cx| {
                    let settings = crate::theme::ThemeSettings {
                        language,
                        ..crate::theme::ThemeSettings::default()
                    };
                    crate::theme::install(settings, cx);
                    app.update(cx, |app, cx| {
                        app.close_settings(cx);
                        app.open_settings(window, cx);
                        // Show Revert with an unsaved edit. Selecting a preset
                        // saves immediately and would also change the locale on disk.
                        app.toggle_theme_favourite(
                            crate::theme::Preset::TokyoNightStorm,
                            window,
                            cx,
                        );
                    });
                });
                let viewport = visual.update(|window, _| window.viewport_size());
                for (section, selectors) in [
                    (
                        SettingsSection::Language,
                        &[
                            "settings-header-text",
                            "settings-font-controls",
                            "settings-font-description",
                        ][..],
                    ),
                    (
                        SettingsSection::Advanced,
                        &["settings-theme-file-header", "settings-theme-file-actions"][..],
                    ),
                ] {
                    visual.update(|_, cx| {
                        app.update(cx, |app, cx| app.set_settings_section(section, cx));
                    });
                    visual.run_until_parked();
                    visual.update(|window, cx| window.draw(cx).clear(cx));
                    for selector in selectors {
                        let bounds = visual
                            .debug_bounds(selector)
                            .unwrap_or_else(|| panic!("{language:?}, {width}: missing {selector}"));
                        assert!(
                            bounds.origin.x >= gpui::px(-0.1)
                                && bounds.right() <= viewport.width + gpui::px(0.1),
                            "{language:?}, {width}, {selector}: {bounds:?} outside {viewport:?}"
                        );
                        assert!(bounds.size.width > gpui::px(0.0), "{selector} has no width");
                    }
                }
            }
        }
        crate::i18n::Language::English.activate();
    }

    #[gpui::test]
    fn glass_wallpaper_tracks_the_whole_window_across_resizes(cx: &mut gpui::TestAppContext) {
        use crate::theme::{Preset, ThemeSettings, wallpaper::Wallpaper};
        let (mut visual, _app) = connected_app_fixture(cx);
        for (preset, wallpaper, opaque) in [
            (Preset::ClearDark, Wallpaper::AuroraVeil, false),
            (Preset::LiquidGlassLight, Wallpaper::Mist, false),
            (Preset::ClearLight, Wallpaper::Plain, false),
            (Preset::LiquidGlassDark, Wallpaper::OceanGlass, true),
        ] {
            visual.update(|_, cx| {
                crate::theme::install(
                    ThemeSettings {
                        preset,
                        palette: preset.palette(),
                        wallpaper,
                        reduce_transparency: opaque,
                        ..Default::default()
                    },
                    cx,
                )
            });
            for (w, h) in [(1200., 720.), (420., 840.)] {
                visual.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
                let (viewport, active) = visual.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                    (
                        window.viewport_size(),
                        crate::theme::liquid_glass::active(cx),
                    )
                });
                let scene = visual.debug_bounds("window-wallpaper");
                if opaque || wallpaper == Wallpaper::Plain {
                    assert!(!active);
                }
                if active {
                    let bounds = scene.expect("the root owns the wallpaper");
                    assert_eq!(bounds.origin, gpui::Point::default());
                    assert_eq!(bounds.size, viewport);
                } else {
                    assert!(scene.is_none());
                }
            }
        }
    }

    #[gpui::test]
    fn the_frame_floats_evenly_on_the_window(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = connected_app_fixture(cx);
        for expanded in [false, true] {
            for (w, h) in [(1200., 760.), (740., 450.)] {
                app.update(&mut visual, |app, cx| {
                    app.rail_expanded = expanded;
                    cx.notify();
                });
                visual.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
                visual.update(|window, cx| window.draw(cx).clear(cx));
                let layout = visual.update(|window, cx| {
                    app.update(cx, |app, cx| app.responsive_layout(window, cx))
                });
                let gap = layout.frame_gap();
                let near = |a: gpui::Pixels, b: gpui::Pixels| {
                    assert!((a - b).abs() <= gpui::px(1.), "{a} is not {b} at {w}x{h}");
                };
                let row = visual.debug_bounds("title-row").expect("title row");
                let logo = visual.debug_bounds("title-logo").expect("logo");
                let rail = visual.debug_bounds("rail-capsule").expect("rail");
                let page = visual.debug_bounds("page-window").expect("conversation");
                assert_eq!(row.size.width, gpui::px(w));
                near(logo.top() - row.top(), row.bottom() - logo.bottom());
                near(rail.left(), gap);
                near(rail.top(), row.bottom());
                near(rail.bottom(), gpui::px(h) - gap);
                near(page.top(), row.bottom());
                near(page.right(), gpui::px(w) - gap);
                near(page.bottom(), gpui::px(h) - gap);
                // The logo stays where the closed rail's icons are.
                if !cfg!(target_os = "macos") {
                    near(logo.center().x, gap + layout.rail_radius());
                }
            }
        }
    }

    #[gpui::test]
    fn a_phones_width_has_no_frame(cx: &mut gpui::TestAppContext) {
        let (mut visual, _app) = connected_app_fixture(cx);
        visual.simulate_resize(gpui::size(gpui::px(420.), gpui::px(840.)));
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let row = visual.debug_bounds("title-row").expect("title row");
        let page = visual.debug_bounds("page-window").expect("conversation");
        assert!(visual.debug_bounds("rail-capsule").is_none());
        assert_eq!(page.left(), gpui::px(0.));
        assert_eq!(page.right(), gpui::px(420.));
        assert_eq!(page.top(), row.bottom());
        assert_eq!(page.bottom(), gpui::px(840.));
    }

    #[gpui::test]
    fn a_phone_has_its_bar_at_the_foot_of_calls(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = connected_app_fixture(cx);
        visual.simulate_resize(gpui::size(gpui::px(420.), gpui::px(840.)));
        app.update(&mut visual, |app, cx| app.open_call_history(cx));
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let calls = visual.debug_bounds("nav-calls").expect("the bar");
        let list = visual.debug_bounds("calls-list").expect("the calls");
        assert!(calls.top() >= list.bottom());
        assert_eq!(list.size.width, gpui::px(420.));
        assert!(visual.debug_bounds("page-window").is_none());
    }

    /// A pointer thrown into the corner of a maximised window closes it, so
    /// the pressed cell has to reach further than the round button does.
    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn the_close_button_reaches_the_windows_corner(cx: &mut gpui::TestAppContext) {
        let (mut visual, _app) = connected_app_fixture(cx);
        for (w, h) in [(1200., 760.), (420., 840.)] {
            visual.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let row = visual.debug_bounds("title-row").expect("title row");
            let close = visual.debug_bounds("window-close").expect("close");
            assert_eq!(close.top(), gpui::px(0.));
            assert_eq!(close.right(), gpui::px(w));
            assert_eq!(close.bottom(), row.bottom());
            let maximize = visual.debug_bounds("window-maximize").expect("maximise");
            assert_eq!(maximize.right(), close.left());
        }
    }

    #[gpui::test]
    fn microphone_hover_reaches_the_picker_and_leaving_the_card_closes_it(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut visual, app) = connected_app_fixture(cx);
        for video in [false, true] {
            visual.update(|window, cx| {
                app.update(cx, |app, cx| {
                    app.calls.update(cx, |calls, cx| {
                        calls.review_microphone_menu(video);
                        cx.notify();
                    });
                    app.show_call_devices(false, cx);
                });
                window.refresh();
                window.draw(cx).clear(cx);
            });
            let hover = |visual: &mut gpui::VisualTestContext, point| {
                visual.simulate_mouse_move(point, None, gpui::Modifiers::default());
                visual.run_until_parked();
                visual.update(|window, cx| {
                    window.draw(cx).clear(cx);
                });
            };
            let mic = visual.debug_bounds("call-mic-group").expect("mute target");
            hover(&mut visual, mic.center());
            let menu = visual
                .debug_bounds("live-input-menu")
                .expect("input picker");
            assert!(menu.bottom() <= mic.top());
            hover(&mut visual, menu.center());
            assert!(
                visual.debug_bounds("live-input-menu").is_some(),
                "picker closed on entry"
            );
            hover(&mut visual, gpui::point(gpui::px(4.), gpui::px(4.)));
            assert!(visual.debug_bounds("live-input-menu").is_none());
        }
    }

    #[gpui::test]
    fn own_reply_retains_identity_without_storing_a_translated_role(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = connected_app_fixture(cx);
        visual.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.account_jid = Some("1@s.whatsapp.net".into());
                app.account_name = Some("Account owner".into());
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .push(velo_core::ChatMessage::new_outgoing(
                        "own-reply-target".into(),
                        "Synthetic body".into(),
                    ));
                app.begin_reply("own-reply-target", window, cx);
                let draft = app.reply_to.as_ref().unwrap();
                assert!(draft.sender_is_self);
                assert_eq!(draft.sender_name, "Account owner");
                assert_eq!(
                    draft.sender_label(crate::i18n::Language::Portuguese),
                    "Você"
                );
                assert_eq!(draft.sender_label(crate::i18n::Language::English), "You");
                let quote: velo_core::QuotedMessage = draft.clone().into();
                assert!(app.is_own_number(&quote.sender));
                assert_eq!(quote.sender_name, "Account owner");
                let mut reply = velo_core::ChatMessage::new_outgoing(
                    "own-reply".into(),
                    "Synthetic reply".into(),
                );
                reply.quoted = Some(quote);
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .push(reply);
                cx.notify();
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// A poll says its question in the bar above the message box and in the
    /// quote that is sent, not an empty line.
    #[gpui::test]
    fn a_reply_to_a_poll_quotes_its_question(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = connected_app_fixture(cx);
        visual.update(|window, cx| {
            app.update(cx, |app, cx| {
                let mut poll =
                    velo_core::ChatMessage::new_outgoing("own-poll".into(), String::new());
                poll.poll = Some(velo_core::PollContent {
                    question: "Which day?".into(),
                    options: vec!["Saturday".into(), "Sunday".into()],
                    selectable_count: 1,
                    votes: Vec::new(),
                });
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .push(poll);
                app.begin_reply("own-poll", window, cx);
                let quote: velo_core::QuotedMessage = app.reply_to.clone().unwrap().into();
                assert_eq!(quote.preview, "Which day?");
                assert_eq!(quote.kind, Some(velo_core::QuotedKind::Poll));
                cx.notify();
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// The answer goes to the person, and says which group it is about.
    #[gpui::test]
    fn a_groups_message_is_answered_in_private(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = connected_app_fixture(cx);
        visual.update(|window, cx| {
            app.update(cx, |app, cx| {
                let group = "999000@g.us";
                let mut chat = Chat::with_name(group.into(), "Book club".into());
                chat.is_group = true;
                let theirs = |id: &str| {
                    let person = "peer@example.invalid".to_owned();
                    velo_core::ChatMessage::new_incoming(id.into(), person, "Which day?".into())
                };
                chat.messages.push(theirs("ASKED"));
                app.chats.insert(0, Arc::new(chat));
                app.invalidate_chat_cache();
                app.select_chat(group.into(), ChatOpen::ToCompose, window, cx);
                app.begin_private_reply("ASKED", window, cx);

                assert_eq!(app.selected_chat.as_deref(), Some("peer@example.invalid"));
                let quote: velo_core::QuotedMessage = app.reply_to.clone().unwrap().into();
                assert_eq!(quote.preview, "Which day?");
                assert_eq!(quote.from_chat.as_deref(), Some(group));

                let mut answer =
                    velo_core::ChatMessage::new_outgoing("ANSWER".into(), "Sunday".into());
                answer.quoted = Some(quote);
                app.add_message_to_chat("peer@example.invalid", answer, cx);
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        // Pressing the quote goes back to the message in the group.
        visual.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.reveal_quoted("ASKED", Some("999000@g.us"), window, cx);
                assert_eq!(app.selected_chat.as_deref(), Some("999000@g.us"));
                assert!(
                    app.pointed_out
                        .as_ref()
                        .is_some_and(|(_, id, _)| id == "ASKED")
                );
            });
        });
    }

    pub(crate) fn connected_app_fixture(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::VisualTestContext, Entity<WhatsAppApp>) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
            init_app_bindings(cx);
        });
        let mut app_entity = None;
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(|cx| {
                let mut app = WhatsAppApp::new(cx);
                app.app_state = AppState::Connected;
                app.destination = Destination::Chats;
                app.chats
                    .push(Arc::new(Chat::new("peer@example.invalid".into())));
                app
            });
            app_entity = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = app_entity.unwrap();
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.update(cx, |app, cx| {
                // Beside the app the way production does, for what
                // needs it outside an event.
                app.set_modal_window(window.window_handle());
                app.select_chat(
                    "peer@example.invalid".into(),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (cx, app)
    }

    #[gpui::test]
    fn status_arrows_follow_the_focused_viewer_and_stop_at_the_ends(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let author = "author@s.whatsapp.net";
                let mut chat = Chat::new(velo_core::STATUS_BROADCAST_JID.into());
                for id in ["a", "b", "c"] {
                    chat.messages.push(velo_core::ChatMessage::new_incoming(
                        id.into(),
                        author.into(),
                        "update".into(),
                    ));
                }
                app.chats.push(Arc::new(chat));
                app.set_destination(Destination::Status, window, cx);
                app.open_status(author.into(), cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for (key, index) in [
            ("left", 0),
            ("right", 1),
            ("down", 2),
            ("right", 2),
            ("up", 1),
            ("left", 0),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(app.read(cx).status_pane().index_in(3), index, "{key}"));
        }
    }

    #[gpui::test]
    fn destination_switches_preserve_selection_and_never_expose_another_tabs_chat(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let mut channel = Chat::new("channel@newsletter".into());
                channel.unread_count = 7;
                app.chats.push(Arc::new(channel));
                let mut parent = Chat::new("community@g.us".into());
                parent.is_group = true;
                parent.group_hierarchy = Some(velo_core::GroupHierarchy::Community);
                app.chats.push(Arc::new(parent));
                let mut child = Chat::new("child@g.us".into());
                child.is_group = true;
                child.group_hierarchy = Some(velo_core::GroupHierarchy::Subgroup {
                    parent_jid: "community@g.us".into(),
                    kind: velo_core::SubgroupKind::Regular,
                });
                app.chats.push(Arc::new(child));
                app.invalidate_chat_cache();
                assert_eq!(app.get_chat_list_cache(cx).rows.len(), 2);
                app.set_chat_filter(ChatFilter::Groups, cx);
                app.set_destination(Destination::Channels, window, cx);
                assert_eq!(app.selected_destination_jid(), None);
                assert_eq!(
                    app.get_chat_list_cache(cx).rows[0].jid,
                    "channel@newsletter"
                );
                assert_eq!(
                    app.get_chat_list_cache(cx).rows.len(),
                    1,
                    "chat chips do not narrow Channels"
                );
                app.select_chat("channel@newsletter".into(), ChatOpen::ToPreview, window, cx);
                for _ in 0..3 {
                    app.set_destination(Destination::Communities, window, cx);
                    assert_eq!(app.selected_destination_jid(), None);
                    assert_eq!(app.get_chat_list_cache(cx).rows.len(), 2);
                    assert_eq!(
                        app.chat_list_selection_jid(&app.get_chat_list_cache(cx)),
                        None
                    );
                    app.toggle_community("community@g.us", cx);
                    assert_eq!(app.get_chat_list_cache(cx).rows.len(), 1);
                    app.toggle_community("community@g.us", cx);
                    app.set_destination(Destination::Chats, window, cx);
                    assert_eq!(
                        app.selected_destination_jid().as_deref(),
                        Some("peer@example.invalid")
                    );
                    assert_eq!(app.chat_filter(), ChatFilter::Groups);
                    app.set_destination(Destination::Channels, window, cx);
                    assert_eq!(
                        app.selected_destination_jid().as_deref(),
                        Some("channel@newsletter")
                    );
                    assert!(app.visible_panel().is_chat_list());
                }
                app.select_next_chat(window, cx);
                assert_eq!(
                    app.selected_chat_jid().as_deref(),
                    Some("channel@newsletter")
                );
            });
        });
        cx.run_until_parked();
        cx.simulate_resize(gpui::size(gpui::px(360.), gpui::px(720.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.navigate_back(cx);
                assert!(app.responsive_layout(window, cx).show_sidebar());
                app.set_destination(Destination::Communities, window, cx);
                app.select_chat("child@g.us".into(), ChatOpen::ToCompose, window, cx);
                assert!(app.responsive_layout(window, cx).show_chat_area());
                app.navigate_back(cx);
                assert!(app.responsive_layout(window, cx).show_sidebar());
            });
        });
    }

    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn restoring_a_tab_keeps_unseen_messages_unread_until_its_conversation_is_shown(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::io::Read as _;
        let (mut cx, app) = connected_app_fixture(cx);
        cx.simulate_resize(gpui::size(gpui::px(360.), gpui::px(800.)));
        let path =
            std::env::temp_dir().join(format!("velo-hidden-tab-read-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let endpoint = velo_ipc::Endpoint::connect_at(&path).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_nonblocking(true).unwrap();
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.client = Some(Session::recording_test_session(endpoint));
                app.window_focused = true;
                app.set_destination(Destination::Channels, window, cx);
                let chat = app.find_chat_mut("peer@example.invalid").unwrap();
                chat.add_message(ChatMessage::new_incoming(
                    "UNSEEN".into(),
                    "peer@example.invalid".into(),
                    "unseen text".into(),
                ));
                chat.unread_count = 1;
                app.set_destination(Destination::Chats, window, cx);
                assert!(app.visible_panel().is_chat_list());
                assert_eq!(
                    app.chat_named("peer@example.invalid").unwrap().unread_count,
                    1,
                    "restoration must not mark a hidden timeline read"
                );
                assert!(!app.owed_reads.contains("peer@example.invalid"));
            });
        });
        cx.run_until_parked();
        let mut frames = String::new();
        let _ = peer.read_to_string(&mut frames);
        assert!(
            !frames.contains("\"request\":\"mark_read\""),
            "no receipt while only the list is shown"
        );
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat(
                    "peer@example.invalid".into(),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
                assert_eq!(
                    app.chat_named("peer@example.invalid").unwrap().unread_count,
                    0
                );
            });
        });
        cx.run_until_parked();
        let mut frames = String::new();
        let _ = peer.read_to_string(&mut frames);
        assert!(
            frames.contains("\"request\":\"mark_read\""),
            "opening the conversation commits the receipt"
        );
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.set_destination(Destination::Channels, window, cx);
                let chat = app.find_chat_mut("peer@example.invalid").unwrap();
                chat.add_message(ChatMessage::new_incoming(
                    "DESKTOP-UNSEEN".into(),
                    "peer@example.invalid".into(),
                    "another unseen message".into(),
                ));
                chat.unread_count = 1;
            });
        });
        cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(800.)));
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.set_destination(Destination::Chats, window, cx);
                assert_eq!(
                    app.chat_named("peer@example.invalid").unwrap().unread_count,
                    1,
                    "restoration itself still does not read on desktop"
                );
            });
        });
        cx.run_until_parked();
        cx.read(|cx| {
            assert_eq!(
                app.read(cx)
                    .chat_named("peer@example.invalid")
                    .unwrap()
                    .unread_count,
                0,
                "the drawn desktop conversation resumes its read"
            )
        });
        let mut frames = String::new();
        let _ = peer.read_to_string(&mut frames);
        assert!(frames.contains("\"request\":\"mark_read\""));
        std::fs::remove_file(path).unwrap();
    }

    fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
        let button = cx.debug_bounds(id).unwrap_or_else(|| panic!("no {id}"));
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        redraw(cx);
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// `time` later, with the frame that is drawn then.
    fn later(cx: &mut gpui::VisualTestContext, app: &Entity<WhatsAppApp>, time: u64) -> usize {
        app.read_with(cx, |app, _| {
            app.place_motion
                .pass(std::time::Duration::from_millis(time));
        });
        // What else moves goes by the clock of the executor.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(time));
        let asked = cx.update(|window, cx| window.simulate_next_frame(cx));
        redraw(cx);
        asked
    }

    const RAIL: [(&str, Place); 8] = [
        ("nav-chats", Place::In(Destination::Chats)),
        ("nav-status", Place::In(Destination::Status)),
        ("nav-channels", Place::In(Destination::Channels)),
        ("nav-communities", Place::In(Destination::Communities)),
        ("nav-calls", Place::Calls),
        ("nav-files", Place::Files),
        ("nav-labs", Place::Labs),
        ("nav-settings", Place::Settings),
    ];

    #[gpui::test]
    fn every_place_slides_in_from_its_side_and_leaves_nothing_behind(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = connected_app_fixture(cx);
        redraw(&mut cx);
        // On a desktop up and down, on a phone sideways.
        for width in [1000., 520.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
            app.update(&mut cx, |app, cx| {
                app.navigate_back(cx);
                cx.notify();
            });
            redraw(&mut cx);
            for (from, (old, _)) in RAIL.into_iter().enumerate() {
                for (to, (new, place)) in RAIL.into_iter().enumerate() {
                    // The neighbours and the ends; the rest is arithmetic.
                    if from.abs_diff(to) > 1 && to != 0 && to != 7 {
                        continue;
                    }
                    click(&mut cx, old);
                    later(&mut cx, &app, 500);
                    later(&mut cx, &app, 0);
                    let rail = cx.debug_bounds("navigation-rail");
                    click(&mut cx, new);
                    app.read_with(&cx, |app, cx| {
                        assert_eq!(app.place(cx), place);
                        let motion = &app.place_motion;
                        assert_eq!(motion.is_moving(), old != new, "{old} to {new}");
                        assert_eq!(motion.holds_still(), old != new);
                        if old != new {
                            assert_eq!(motion.position() > 0., to > from, "{old} to {new}");
                        }
                    });
                    assert_eq!(cx.debug_bounds("navigation-rail"), rail);
                    later(&mut cx, &app, 500);
                    later(&mut cx, &app, 0);
                    app.read_with(&cx, |app, _| {
                        assert!(!app.place_motion.is_moving());
                        assert!(!app.place_motion.holds_still());
                        assert_eq!(app.place_motion.position(), 0.);
                    });
                }
            }
        }
    }

    #[gpui::test]
    fn the_frames_on_the_way_build_no_place_again(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        redraw(&mut cx);
        click(&mut cx, "nav-calls");
        later(&mut cx, &app, 20);
        let builds = |cx: &gpui::VisualTestContext| app.read_with(cx, |app, _| app.body_renders);
        let before = builds(&cx);
        let mut last = 1.;
        for _ in 0..10 {
            later(&mut cx, &app, 20);
            let position = app.read_with(&cx, |app, _| app.place_motion.position());
            assert!(position > 0. && position < last);
            last = position;
        }
        assert_eq!(builds(&cx), before);
        // The one that puts the rail's own mark back.
        later(&mut cx, &app, 500);
        later(&mut cx, &app, 0);
        assert!(builds(&cx) > before);
        let after = builds(&cx);
        for _ in 0..3 {
            later(&mut cx, &app, 20);
        }
        assert_eq!(builds(&cx), after, "nothing goes on afterwards");
    }

    #[gpui::test]
    fn a_click_on_the_way_goes_on_from_there(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        redraw(&mut cx);
        let position =
            |cx: &gpui::VisualTestContext| app.read_with(cx, |app, _| app.place_motion.position());
        click(&mut cx, "nav-status");
        later(&mut cx, &app, 140);
        let status = position(&cx);
        assert!(status > 0. && status < 1.);
        // Back: Chats is as far above as Status is below its place.
        click(&mut cx, "nav-chats");
        assert!((position(&cx) - (status - 1.)).abs() < 0.1);
        later(&mut cx, &app, 60);
        assert!(position(&cx) < 0.);
        // On to a third: it follows from below, once.
        click(&mut cx, "nav-files");
        assert!(position(&cx) > 0.8);
        later(&mut cx, &app, 500);
        later(&mut cx, &app, 0);
        app.read_with(&cx, |app, cx| {
            assert_eq!(app.place(cx), Place::Files);
            assert!(!app.place_motion.is_moving());
        });
    }

    #[gpui::test]
    fn the_keyboard_and_less_motion_go_there_at_once(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        redraw(&mut cx);
        let moving =
            |cx: &gpui::VisualTestContext| app.read_with(cx, |app, _| app.place_motion.is_moving());
        click(&mut cx, "nav-settings");
        assert!(moving(&cx));
        // Escape leaves Settings, in the middle of the way there.
        cx.simulate_keystrokes("escape");
        redraw(&mut cx);
        app.read_with(&cx, |app, cx| {
            assert_eq!(app.place(cx), Place::In(Destination::Chats));
            assert!(!app.place_motion.is_moving() && !app.place_motion.holds_still());
        });
        cx.update(|_, cx| cx.set_reduce_motion(true));
        click(&mut cx, "nav-files");
        assert!(!moving(&cx));
        app.read_with(&cx, |app, cx| assert_eq!(app.place(cx), Place::Files));
    }

    #[gpui::test]
    fn a_place_has_the_keyboard_from_the_first_frame(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        redraw(&mut cx);
        click(&mut cx, "nav-calls");
        cx.update(|window, cx| assert!(app.read(cx).root_focus.is_focused(window)));
        // The chat that was open is back with its message box.
        click(&mut cx, "nav-chats");
        assert!(app.read_with(&cx, |app, _| app.place_motion.is_moving()));
        cx.simulate_input("hello");
        let input = app.read_with(&cx, |app, _| {
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::Composer));
            app.input_area().unwrap()
        });
        let typed =
            cx.update(|window, cx| input.update(cx, |input, cx| input.swap_text("", window, cx)));
        assert_eq!(typed, "hello");
    }

    #[gpui::test]
    fn a_list_is_found_where_it_was_left(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        let down = gpui::point(gpui::px(0.), gpui::px(-300.));
        app.update(&mut cx, |app, cx| {
            for n in 0..60 {
                let chat = Chat::new(format!("peer{n}@example.invalid"));
                app.chats.push(Arc::new(chat));
            }
            app.invalidate_chat_cache();
            cx.notify();
        });
        redraw(&mut cx);
        app.update(&mut cx, |app, cx| {
            app.chat_list_scroll.set_offset(down);
            cx.notify();
        });
        redraw(&mut cx);
        let offset = |cx: &gpui::VisualTestContext| {
            app.read_with(cx, |app, _| app.chat_list_scroll.offset())
        };
        click(&mut cx, "nav-channels");
        assert_eq!(offset(&cx).y, gpui::px(0.));
        click(&mut cx, "nav-chats");
        assert_eq!(offset(&cx), down);
    }

    #[gpui::test]
    fn a_section_chosen_within_settings_does_not_slide(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        redraw(&mut cx);
        click(&mut cx, "nav-settings");
        later(&mut cx, &app, 500);
        later(&mut cx, &app, 0);
        app.update(&mut cx, |app, cx| {
            app.set_settings_section(SettingsSection::Labs, cx);
        });
        redraw(&mut cx);
        app.read_with(&cx, |app, cx| {
            assert_eq!(app.place(cx), Place::Labs);
            assert!(!app.place_motion.is_moving());
        });
        // From the rail it does.
        click(&mut cx, "nav-settings");
        app.read_with(&cx, |app, cx| {
            assert_eq!(app.place(cx), Place::Settings);
            assert!(app.place_motion.position() > 0.);
        });
    }

    #[gpui::test]
    fn navigation_rail_buttons_are_keyboard_reachable(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|window, cx| {
            cx.set_global(RailProbe(cx.focus_handle()));
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let channels = cx.debug_bounds("nav-channels").expect("Channels tab");
        cx.simulate_click(channels.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.read(|cx| assert_eq!(app.read(cx).destination(), Destination::Channels));
        cx.update(|window, cx| {
            window.blur(cx);
            // Locate the actual button in the tab cycle. The number of
            // preceding controls depends on the title bar and empty state.
            let target = cx.global::<RailProbe>().0.clone();
            for _ in 0..32 {
                window.focus_next(cx);
                if target.is_focused(window) {
                    break;
                }
            }
            assert!(
                target.is_focused(window),
                "Communities missing from tab order"
            );
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        cx.run_until_parked();
        cx.read(|cx| assert_eq!(app.read(cx).destination(), Destination::Communities));
    }

    #[gpui::test]
    fn chat_rows_span_a_window_that_shows_only_the_list(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|_, cx| app.update(cx, |app, cx| app.navigate_back(cx)));
        for width in [360., 580.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
            cx.update(|_, cx| app.update(cx, |_, cx| cx.notify()));
            cx.run_until_parked();
            let row = cx.debug_bounds("chat-row").expect("chat row");
            assert!(
                f32::from(row.size.width) > width * 0.9,
                "row is {} wide at {width}",
                row.size.width
            );
        }
    }

    #[gpui::test]
    fn a_long_notice_wraps_and_stays_clear_of_the_message_box(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        let mut raise = |text: String| {
            cx.update(|_, cx| {
                app.update(cx, |app, cx| {
                    app.notify_user(text, notices::Tone::Problem, cx);
                })
            });
            cx.run_until_parked();
            cx.debug_bounds("notice").expect("notice")
        };
        let short = raise("Saved".into());
        let long = raise("The file could not be saved. ".repeat(6));
        assert!(
            long.size.height > short.size.height * 2.,
            "the sentence has to wrap, not run out of the card"
        );
        let attach = cx.debug_bounds("attach-trigger").expect("message box");
        assert!(long.bottom() <= attach.top());
    }

    #[gpui::test]
    fn unread_badges_fit_the_row_and_label_at_narrow_widths(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let mut channel = Chat::new("channel@newsletter".into());
                channel.name = "A channel with a title that must truncate before the badge".into();
                channel.unread_count = u32::MAX;
                app.chats.push(Arc::new(channel));
                app.set_destination(Destination::Channels, window, cx);
            });
        });
        for width in [1000., 320., 360., 1600.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
            cx.update(|_window, cx| app.update(cx, |_, cx| cx.notify()));
            cx.run_until_parked();
            let row = cx.debug_bounds("chat-row").expect("channel row");
            let badge = cx
                .debug_bounds("unread-channel@newsletter")
                .expect("unread count badge");
            let label = cx.debug_bounds("unread-label").expect("count label");
            assert!(
                row.contains(&badge.origin) && row.contains(&badge.bottom_right()),
                "badge must fit inside the row at {width}"
            );
            assert!(
                badge.contains(&label.origin) && badge.contains(&label.bottom_right()),
                "label must fit inside its badge at {width}"
            );
            assert!(
                badge.size.width > label.size.width,
                "count needs horizontal padding"
            );
            assert!(
                badge.size.height > label.size.height,
                "font needs vertical padding"
            );
        }
    }

    #[gpui::test]
    fn navigation_badges_fit_compact_buttons_with_three_digit_labels(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                for index in 0..110 {
                    let mut channel = Chat::new(format!("channel{index}@newsletter"));
                    channel.unread_count = 1;
                    app.chats.push(Arc::new(channel));
                }
                app.set_destination(Destination::Channels, window, cx);
            });
        });
        for width in [1000., 320., 360., 1600.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
            cx.update(|_, cx| app.update(cx, |_, cx| cx.notify()));
            cx.run_until_parked();
            let button = cx.debug_bounds("nav-channels").expect("Channels button");
            let badge = cx
                .debug_bounds("nav-badge-nav-channels")
                .expect("99+ badge");
            let label = cx.debug_bounds("nav-badge-label").expect("99+ label");
            // Over the corner of the button, and still inside the rail.
            assert!(badge.intersects(&button));
            let rail = cx.debug_bounds("navigation-rail").expect("the rail");
            assert!(rail.contains(&badge.origin) && rail.contains(&badge.bottom_right()));
            assert!(badge.contains(&label.origin) && badge.contains(&label.bottom_right()));
        }
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.set_destination(Destination::Communities, window, cx)
            })
        });
        cx.run_until_parked();
        let badge = cx
            .debug_bounds("nav-badge-nav-channels")
            .expect("Channels unread badge");
        cx.simulate_click(badge.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.read(|cx| {
            assert_eq!(
                app.read(cx).destination(),
                Destination::Channels,
                "badge must not block the tab button"
            )
        });
    }

    #[gpui::test]
    fn a_number_stands_half_way_to_the_edge_of_the_rail(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        let mut added = 0;
        for count in [2, 12, 120] {
            app.update(&mut cx, |app, cx| {
                for index in added..count {
                    let mut channel = Chat::new(format!("channel{index}@newsletter"));
                    channel.unread_count = 1;
                    app.chats.push(Arc::new(channel));
                }
                cx.notify();
            });
            added = count;
            cx.run_until_parked();
            for width in [1000., 420.] {
                cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
                app.update(&mut cx, |app, cx| {
                    app.mobile_panel = crate::responsive::MobilePanel::ChatList;
                    cx.notify();
                });
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                let metrics =
                    cx.update(|window, cx| *app.read(cx).responsive_layout(window, cx).metrics());
                let rail = cx.debug_bounds("navigation-rail").expect("the rail");
                let item = cx.debug_bounds("nav-channels").expect("the item");
                let badge = cx
                    .debug_bounds("nav-badge-nav-channels")
                    .expect("the number");
                let near = |a: gpui::Pixels, b: gpui::Pixels| {
                    assert!(
                        (a - b).abs() <= gpui::px(1.5),
                        "{a} is not {b}, {count} at {width}"
                    );
                };
                near(badge.size.height, metrics.rail_badge());
                near(item.center().y - badge.top(), metrics.rail_badge_rise());
                near(badge.right() - item.center().x, metrics.rail_badge_reach());
                let ring = metrics.space_xxs();
                assert!(badge.top() - ring >= rail.top());
                assert!(badge.left() - ring >= rail.left());
                assert!(badge.right() + ring <= rail.right() + gpui::px(0.5));
            }
        }
    }

    #[gpui::test]
    fn a_low_window_keeps_the_foot_of_the_rail_and_overlaps_nothing(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        for expanded in [false, true] {
            app.update(&mut cx, |app, cx| {
                app.rail_expanded = expanded;
                cx.notify();
            });
            for height in [860., 650., 480., 320.] {
                cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(height)));
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                let rail = cx.debug_bounds("rail-capsule").expect("the rail");
                let settings = cx.debug_bounds("nav-settings").expect("Settings");
                assert!(settings.bottom() <= rail.bottom(), "at {height}");
                let mut above: Option<gpui::Bounds<gpui::Pixels>> = None;
                for id in [
                    "nav-chats",
                    "nav-status",
                    "nav-channels",
                    "nav-communities",
                    "nav-calls",
                    "nav-files",
                    "nav-labs",
                ] {
                    let item = cx.debug_bounds(id).expect("a place");
                    if let Some(above) = above {
                        assert!(item.top() > above.bottom(), "{id} at {height}");
                        assert!((item.size.height - above.size.height).abs() <= gpui::px(1.));
                    }
                    above = Some(item);
                }
            }
        }
    }

    fn one_pixel_png() -> Vec<u8> {
        vec![
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 240, 31, 0, 3, 3, 1, 0, 24, 251, 3, 253, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
            130,
        ]
    }

    fn start_outgoing_call(
        cx: &mut gpui::VisualTestContext,
        app: &Entity<WhatsAppApp>,
        call_id: &str,
    ) {
        app.update(cx, |app, cx| {
            app.calls.update(cx, |calls, cx| {
                calls.place_outgoing(
                    OutgoingCall::new(
                        call_id,
                        "peer@example.invalid".into(),
                        "Test peer".into(),
                        false,
                    ),
                    cx,
                );
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn outgoing_call_cancel_point(cx: &mut gpui::VisualTestContext) -> gpui::Point<gpui::Pixels> {
        cx.debug_bounds("call-cancel")
            .expect("the outgoing call must render its Cancel control")
            .center()
    }

    #[gpui::test]
    fn media_viewer_scrim_does_not_activate_overlapping_call_control(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(1100.)));
        cx.run_until_parked();

        start_outgoing_call(&mut cx, &app, "test-call-before-viewer");
        let baseline_point = outgoing_call_cancel_point(&mut cx);
        cx.simulate_click(baseline_point, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.read(|cx| assert!(app.read(cx).call_state(cx).stage().is_none()));

        start_outgoing_call(&mut cx, &app, "test-call-under-viewer");
        let call_cancel_point = outgoing_call_cancel_point(&mut cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let mut photo = ChatMessage::new_incoming(
                    "viewer-photo".into(),
                    "peer@example.invalid".into(),
                    String::new(),
                );
                photo.media = Some(
                    velo_core::MediaContent::image(
                        std::sync::Arc::new(one_pixel_png()),
                        "image/png".into(),
                        false,
                    )
                    .with_size(Some(1), Some(1)),
                );
                Arc::make_mut(&mut app.chats[0]).messages.push(photo);
                app.open_media_viewer("viewer-photo", window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));

        cx.read(|cx| {
            let app = app.read(cx);
            assert!(app.media_viewer(cx).is_some());
            assert!(app.call_state(cx).stage().is_some());
            assert!(
                !app.keyboard_surfaces.call_card,
                "a fullscreen viewer must temporarily hide the interactive call card"
            );
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::Viewer));
        });

        cx.simulate_click(call_cancel_point, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(
                app.media_viewer(cx).is_none(),
                "the scrim keeps its close action"
            );
            assert!(
                app.call_state(cx).stage().is_some(),
                "the call control behind the scrim must not receive its click"
            );
            assert_eq!(
                app.keyboard_owner,
                Some(KeyboardOwner::RingingCall("test-call-under-viewer".into()))
            );
            assert!(
                app.keyboard_surfaces.call_card,
                "the card returns after close"
            );
        });

        cx.simulate_click(call_cancel_point, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.read(|cx| assert!(app.read(cx).call_state(cx).stage().is_none()));
    }

    /// A click in the conversation, then the whole keyboard.
    #[cfg(not(target_family = "wasm"))]
    #[gpui::test]
    fn a_video_opens_large_and_answers_the_keyboard(cx: &mut gpui::TestAppContext) {
        use crate::video::VideoPlayerState;
        use std::time::Duration;
        cx.executor().allow_parking();
        let (mut cx, app) = connected_app_fixture(cx);
        cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(1100.)));
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                for id in ["clip-one", "clip-two"] {
                    let mut clip = ChatMessage::new_incoming(
                        id.into(),
                        "peer@example.invalid".into(),
                        String::new(),
                    );
                    let mut media = velo_core::MediaContent::video(
                        std::sync::Arc::new(crate::video::synthetic_clip(2000)),
                        Some(1),
                    );
                    media.data_is_preview = false;
                    clip.media = Some(media.with_size(Some(320), Some(240)));
                    Arc::make_mut(&mut app.chats[0]).messages.push(clip);
                }
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let bubble = cx.debug_bounds("video-open-clip-two").expect("a bubble");
        // Beside the play button: the whole picture opens it.
        cx.simulate_click(
            bubble.origin + gpui::point(gpui::px(12.), gpui::px(12.)),
            gpui::Modifiers::default(),
        );
        let shown = |cx: &mut gpui::VisualTestContext| {
            app.read_with(cx, |app, cx| {
                let id = app.media_viewer(cx).and_then(|viewer| viewer.current_id());
                (
                    id.unwrap_or_default().to_owned(),
                    app.viewer_video_props().expect("a video is shown"),
                )
            })
        };
        let plays = |cx: &mut gpui::VisualTestContext, id: &str| {
            for _ in 0..500 {
                cx.run_until_parked();
                let (current, video) = shown(cx);
                assert_eq!(current, id);
                if video.state == VideoPlayerState::Playing {
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("{id} never played");
        };
        plays(&mut cx, "clip-two");
        assert!(cx.debug_bounds("viewer-video-controls").is_some());

        cx.simulate_keystrokes("space");
        let (_, video) = shown(&mut cx);
        assert_eq!(video.state, VideoPlayerState::Paused);
        let start = video.position;
        cx.simulate_keystrokes("right");
        let (id, video) = shown(&mut cx);
        assert_eq!(id, "clip-two", "an arrow seeks");
        let moved = video.position - start;
        assert!((4.9..5.1).contains(&moved.as_secs_f32()), "{moved:?}");
        cx.simulate_keystrokes("left");
        assert!(shown(&mut cx).1.position < start + Duration::from_millis(100));

        cx.simulate_keystrokes("m");
        assert!(shown(&mut cx).1.muted);
        cx.simulate_keystrokes("m");
        assert!(!shown(&mut cx).1.muted);

        cx.simulate_keystrokes("k");
        assert_eq!(shown(&mut cx).1.state, VideoPlayerState::Playing);
        cx.simulate_keystrokes("k");
        assert_eq!(shown(&mut cx).1.state, VideoPlayerState::Paused);

        cx.simulate_keystrokes("pageup");
        plays(&mut cx, "clip-one");
        cx.simulate_keystrokes("pagedown");
        plays(&mut cx, "clip-two");

        // On the bar, three quarters along.
        let bar = cx.debug_bounds("viewer-bar-Position").expect("a bar");
        cx.simulate_click(
            gpui::point(bar.left() + bar.size.width * 0.75, bar.center().y),
            gpui::Modifiers::default(),
        );
        let video = shown(&mut cx).1;
        let part = video.position.as_secs_f32() / video.duration.unwrap().as_secs_f32();
        assert!((0.74..0.95).contains(&part), "{part}");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(app.media_viewer(cx).is_none());
            assert!(app.viewer_video_props().is_none());
        });
    }
    #[test]
    fn body_invalidates_for_controllers_theme_resize_and_focus() {
        let (mut cx, window, app) = setup();
        let controllers = cx.update(|cx| {
            let state = app.read(cx);
            [
                app.entity_id(),
                state.pages.entity_id(),
                state.viewer.entity_id(),
                state.search.entity_id(),
                state.recorder.entity_id(),
                state.recovery.entity_id(),
                state.plugins.entity_id(),
                state.settings.entity_id(),
            ]
        });
        for controller in controllers {
            let before = cx.update(|cx| app.read(cx).body_renders);
            app.update(&mut cx, |_, cx| gpui::App::notify(cx, controller));
            assert!(cx.update(|cx| app.read(cx).body_renders) > before);
            assert_calls_cached(&mut cx, &app);
        }
        let before = cx.update(|cx| app.read(cx).body_renders);
        window
            .update(&mut cx, |_, window, cx| {
                let mut theme = cx.product().settings();
                theme.font_size += 1.;
                crate::theme::install(theme, cx);
                window.refresh();
            })
            .unwrap();
        assert!(cx.update(|cx| app.read(cx).body_renders) > before);
        assert_calls_cached(&mut cx, &app);

        let before = cx.update(|cx| app.read(cx).body_renders);
        window
            .update(&mut cx, |_, window, cx| {
                window.resize(gpui::size(gpui::px(480.), gpui::px(640.)));
                window.bounds_changed(cx);
            })
            .unwrap();
        assert!(cx.update(|cx| app.read(cx).body_renders) > before);
        assert_calls_cached(&mut cx, &app);

        window
            .update(&mut cx, |_, window, cx| {
                app.update(cx, |app, cx| app.open_settings(window, cx));
            })
            .unwrap();
        window
            .update(&mut cx, |_, window, cx| {
                app.update(cx, |app, cx| app.close_overlay(window, cx));
            })
            .unwrap();
        cx.update(|cx| {
            assert_eq!(app.read(cx).keyboard_owner, Some(KeyboardOwner::Root));
            assert!(!app.read(cx).keyboard_surfaces.composer);
        });
    }

    fn simulate_double_click(visual: &mut gpui::VisualTestContext, pos: gpui::Point<gpui::Pixels>) {
        let modifiers = gpui::Modifiers::default();
        for count in [1usize, 2usize] {
            visual.simulate_event(gpui::MouseDownEvent {
                position: pos,
                modifiers,
                button: gpui::MouseButton::Left,
                click_count: count,
                first_mouse: false,
            });
            visual.simulate_event(gpui::MouseUpEvent {
                position: pos,
                modifiers,
                button: gpui::MouseButton::Left,
                click_count: count,
            });
        }
    }

    #[gpui::test]
    fn double_clicking_in_front_of_message_replies_while_double_clicking_text_keeps_selection(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut visual, app) = connected_app_fixture(cx);
        app.update(cx, |app, cx| {
            app.account_jid = Some("1@s.whatsapp.net".into());
            app.find_chat_mut("peer@example.invalid")
                .unwrap()
                .messages
                .extend([
                    velo_core::ChatMessage::new_incoming(
                        "m-incoming".into(),
                        "peer@example.invalid".into(),
                        "Synthetic alpha beta".into(),
                    ),
                    velo_core::ChatMessage::new_outgoing(
                        "m-outgoing".into(),
                        "Synthetic outgoing reply".into(),
                    ),
                ]);
            app.invalidate_message_cache("peer@example.invalid", cx);
            cx.notify();
        });
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));

        // Double-clicking a word inside the text bubble must NOT open reply.
        let text_bounds = visual
            .debug_bounds("message-text-wrap-m-incoming")
            .expect("incoming message text wrap");
        simulate_double_click(
            &mut visual,
            gpui::point(text_bounds.origin.x + gpui::px(8.), text_bounds.center().y),
        );
        visual.run_until_parked();
        app.read_with(cx, |app, _| {
            assert!(
                app.reply_to.is_none(),
                "double-clicking text inside bubble must keep text selection instead of replying"
            );
        });

        // Double-clicking the empty space in front of the incoming bubble opens reply.
        let incoming_row = visual.debug_bounds("row-m-incoming").expect("incoming row");
        let incoming_bubble = visual
            .debug_bounds("msg-m-incoming")
            .expect("incoming bubble");
        assert!(incoming_row.right() > incoming_bubble.right() + gpui::px(120.));
        simulate_double_click(
            &mut visual,
            gpui::point(
                incoming_row.right() - gpui::px(24.),
                incoming_row.center().y,
            ),
        );
        visual.run_until_parked();
        app.read_with(cx, |app, _| {
            assert_eq!(
                app.reply_to.as_ref().map(|d| d.message_id.as_str()),
                Some("m-incoming")
            );
        });

        // Double-clicking the open space in front (left) of an outgoing bubble switches reply.
        let outgoing_row = visual.debug_bounds("row-m-outgoing").expect("outgoing row");
        let outgoing_bubble = visual
            .debug_bounds("msg-m-outgoing")
            .expect("outgoing bubble");
        assert!(outgoing_bubble.left() > outgoing_row.left() + gpui::px(120.));
        simulate_double_click(
            &mut visual,
            gpui::point(outgoing_row.left() + gpui::px(24.), outgoing_row.center().y),
        );
        visual.run_until_parked();
        app.read_with(cx, |app, _| {
            assert_eq!(
                app.reply_to.as_ref().map(|d| d.message_id.as_str()),
                Some("m-outgoing")
            );
        });
    }

    #[gpui::test]
    fn standalone_sticker_renders_compact_without_outer_header_box(cx: &mut gpui::TestAppContext) {
        let mut bytes = Vec::new();
        let image = image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 0]));
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .encode(&image, 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let sticker_bytes = Arc::new(bytes);

        let (mut visual, app) = connected_app_fixture(cx);
        app.update(cx, |app, cx| {
            let mut standalone =
                velo_core::ChatMessage::new_outgoing("st-plain".into(), String::new());
            standalone.media = Some(velo_core::MediaContent::sticker(
                Arc::clone(&sticker_bytes),
                "image/webp".into(),
                false,
                false,
            ));

            let mut quoted_sticker = velo_core::ChatMessage::new_incoming(
                "st-quoted".into(),
                "peer@example.invalid".into(),
                String::new(),
            );
            quoted_sticker.media = Some(velo_core::MediaContent::sticker(
                sticker_bytes,
                "image/webp".into(),
                false,
                false,
            ));
            quoted_sticker.quoted = Some(velo_core::QuotedMessage {
                message_id: "prior-1".into(),
                sender: "1@s.whatsapp.net".into(),
                sender_name: "Account owner".into(),
                preview: "Quoted prompt".into(),
                kind: None,
                from_status: false,
                from_chat: None,
            });

            app.find_chat_mut("peer@example.invalid")
                .unwrap()
                .messages
                .extend([standalone, quoted_sticker]);
            app.invalidate_message_cache("peer@example.invalid", cx);
            cx.notify();
        });
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));

        let sticker_bounds = visual.debug_bounds("sticker-image").expect("sticker image");
        assert!(
            f32::from(sticker_bounds.size.width) <= 165.0
                && f32::from(sticker_bounds.size.height) <= 165.0,
            "sticker rendered too large: {:?}",
            sticker_bounds.size
        );
        assert!(visual.debug_bounds("sticker-header-st-plain").is_none());
        assert!(visual.debug_bounds("sticker-meta-st-plain").is_some());
        assert!(visual.debug_bounds("sticker-header-st-quoted").is_some());
        assert!(visual.debug_bounds("sticker-meta-st-quoted").is_some());
    }
}
