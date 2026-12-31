//! The command palette (Ctrl+Shift+P, ⌘⇧P on a Mac): one search box for
//! everything Velo can do. Chats, settings, themes, and the Labs switches
//! people reach for in a hurry. Ctrl+K stays the chat search it always was.

use super::*;
use crate::theme::{Metrics, Preset};
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::input::{InputEvent, InputState};

actions!(
    velo,
    [
        /// Open the command palette.
        OpenCommandPalette
    ]
);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum PaletteCommand {
    OpenChat(String),
    Settings(SettingsSection),
    Theme(Preset),
    FocusMode(bool),
    GhostForAnHour,
    NewChat,
    MediaHub,
    ToggleSidebar,
    News,
    Account(velo_core::AccountId),
    AllAccounts,
    AddAccount,
}

pub(super) struct CommandPalette {
    input: Entity<InputState>,
    highlight: usize,
    scroll: gpui::ScrollHandle,
    /// What the rows on screen run, in their order, for Enter.
    shown: std::cell::RefCell<Vec<PaletteCommand>>,
}

/// Whether every character of `query` appears in `text`, in order: "vo"
/// finds "Velo Original", "dkm" finds "Dark mode".
fn fuzzy(text: &str, query: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace())
        .all(|wanted| chars.any(|c| c == wanted))
}

fn visible_chat(labs: &crate::labs::Labs, jid: &str) -> bool {
    jid != "status@broadcast" && !labs.is_hidden(jid)
}

impl WhatsAppApp {
    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(crate::tr!(QuickHint)));
        cx.subscribe_in(
            &input,
            window,
            |app, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if let Some(palette) = app.command_palette.as_mut() {
                        palette.highlight = 0;
                        palette.scroll.scroll_to_item(0);
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => app.run_highlighted_command(window, cx),
                _ => {}
            },
        )
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.command_palette = Some(CommandPalette {
            input,
            highlight: 0,
            scroll: gpui::ScrollHandle::new(),
            shown: std::cell::RefCell::new(Vec::new()),
        });
        cx.notify();
    }

    pub(super) fn command_palette_input(&self) -> Option<Entity<InputState>> {
        self.command_palette
            .as_ref()
            .map(|palette| palette.input.clone())
    }

    pub(super) fn close_command_palette(&mut self, cx: &mut Context<Self>) -> bool {
        if self.command_palette.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(super) fn move_palette_highlight(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(palette) = self.command_palette.as_mut() {
            let len = palette.shown.borrow().len().max(1) as isize;
            palette.highlight = ((palette.highlight as isize + step).rem_euclid(len)) as usize;
            palette.scroll.scroll_to_item(palette.highlight);
            cx.notify();
        }
    }

    fn run_highlighted_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self
            .command_palette
            .as_ref()
            .and_then(|palette| palette.shown.borrow().get(palette.highlight).cloned())
        else {
            return;
        };
        self.run_palette_command(command, window, cx);
    }

    pub(super) fn run_palette_command(
        &mut self,
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command_palette = None;
        if matches!(
            command,
            PaletteCommand::FocusMode(true) | PaletteCommand::GhostForAnHour
        ) && !crate::labs::current().enabled
        {
            self.ask_labs(
                super::labs_confirm::Prompt::Enable,
                move |app, window, cx| app.apply_palette_command(command, window, cx),
                cx,
            );
            return;
        }
        self.apply_palette_command(command, window, cx);
    }

    fn apply_palette_command(
        &mut self,
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            PaletteCommand::OpenChat(jid) => {
                // A row can outlive a change to the local privacy settings.
                if visible_chat(&crate::labs::current(), &jid) && self.chat_named(&jid).is_some() {
                    self.message_person(jid, None, window, cx);
                }
            }
            PaletteCommand::Settings(section) => {
                self.open_settings(window, cx);
                self.set_settings_section(section, cx);
            }
            PaletteCommand::Theme(preset) => {
                if self.showing_settings(cx) {
                    self.set_theme_preset(preset, window, cx);
                    self.save_theme(cx);
                } else {
                    // Settings edits a draft that only exists while it is
                    // open; from the palette the theme is changed and kept
                    // directly, or the choice was silently dropped.
                    let mut theme = cx.product().settings();
                    theme.choose_preset(preset);
                    theme.remember_preset();
                    if let Err(error) = crate::theme::config::save(&theme) {
                        self.notify_user(
                            crate::tr!(theme_not_saved, error),
                            notices::Tone::Problem,
                            cx,
                        );
                    } else {
                        crate::theme::install(theme, cx);
                        cx.refresh_windows();
                    }
                }
            }
            PaletteCommand::FocusMode(on) => {
                self.change_labs(
                    move |labs| {
                        labs.focus = on;
                        if on {
                            labs.enabled = true;
                        }
                    },
                    cx,
                );
                self.notify_user(
                    if on {
                        crate::tr!(FocusIsOn)
                    } else {
                        crate::tr!(FocusIsOff)
                    },
                    notices::Tone::Info,
                    cx,
                );
            }
            PaletteCommand::GhostForAnHour => {
                self.change_labs(
                    |labs| {
                        labs.enabled = true;
                        labs.ghost_until_ms = Some(wacore::time::now_millis() + 3_600_000);
                    },
                    cx,
                );
                self.notify_user(crate::tr!(GhostHourStarted), notices::Tone::Info, cx);
            }
            PaletteCommand::News => self.open_news(cx),
            PaletteCommand::Account(id) => self.show_account(id, window, cx),
            PaletteCommand::AllAccounts => self.show_all_accounts(window, cx),
            PaletteCommand::AddAccount => self.request_new_account(window, cx),
            PaletteCommand::NewChat => self.open_new_chat(window, cx),
            PaletteCommand::MediaHub => {
                self.calls_open = false;
                self.files_open = true;
                if let Some(view) = &self.files_view {
                    view.update(cx, |view, cx| view.refresh(cx));
                }
            }
            PaletteCommand::ToggleSidebar => window.dispatch_action(Box::new(ToggleRail), cx),
        }
        cx.notify();
    }

    /// Every command that matches `query`, best first, at most 40.
    pub(super) fn palette_commands(
        &self,
        query: &str,
    ) -> Vec<(String, &'static str, PaletteCommand)> {
        let query = query.trim();
        // Scoped searches bypass the other index entirely. Keep the chat
        // limit even for a bare prefix so opening recent chats stays cheap.
        if let Some(name) = query.strip_prefix('@') {
            return self.palette_chats(name.trim_start(), false).collect();
        }
        if let Some(name) = query.strip_prefix('#') {
            return self.palette_chats(name.trim_start(), true).collect();
        }
        let commands_only = query.starts_with('>');
        let query = query.strip_prefix('>').unwrap_or(query).trim_start();
        let mut out: Vec<(String, &'static str, PaletteCommand)> = Vec::new();
        let fixed: [(String, &'static str, PaletteCommand); 6] = [
            (
                crate::tr!(StartNewConversation).into(),
                crate::tr!(PaletteAction),
                PaletteCommand::NewChat,
            ),
            (
                crate::tr!(MediaHub).into(),
                crate::tr!(PaletteGoTo),
                PaletteCommand::MediaHub,
            ),
            (
                crate::tr!(FocusTurnOn).into(),
                "Velo Labs",
                PaletteCommand::FocusMode(true),
            ),
            (
                crate::tr!(FocusTurnOff).into(),
                "Velo Labs",
                PaletteCommand::FocusMode(false),
            ),
            (
                crate::tr!(GhostHour).into(),
                "Velo Labs",
                PaletteCommand::GhostForAnHour,
            ),
            (
                crate::tr!(ToggleSidebarLabels).into(),
                crate::tr!(PaletteView),
                PaletteCommand::ToggleSidebar,
            ),
        ];
        out.extend(fixed);
        if !cfg!(target_family = "wasm") {
            out.push((crate::tr!(NewsTitle).into(), "Velo", PaletteCommand::News));
        }
        let accounts = self.switchable_accounts();
        if self.can_show_all_accounts() {
            out.push((
                crate::tr!(AllAccounts).into(),
                crate::tr!(Accounts),
                PaletteCommand::AllAccounts,
            ));
        }
        for account in accounts {
            if !account.shown {
                out.push((
                    crate::tr!(switch_account_title, account.name),
                    crate::tr!(Accounts),
                    PaletteCommand::Account(account.id),
                ));
            }
        }
        if self.may_add_account() {
            out.push((
                crate::tr!(AddAccount).into(),
                crate::tr!(Accounts),
                PaletteCommand::AddAccount,
            ));
        }
        for section in SettingsSection::all() {
            out.push((
                crate::tr!(palette_settings, section.label()),
                crate::tr!(Settings),
                PaletteCommand::Settings(section),
            ));
        }
        for preset in Preset::ALL {
            out.push((
                crate::tr!(palette_theme, preset.label()),
                crate::tr!(ThemeWord),
                PaletteCommand::Theme(preset),
            ));
        }
        let mut matched: Vec<_> = out
            .into_iter()
            .filter(|(text, _, _)| fuzzy(text, query))
            .collect();
        // Whole words first, then a word that starts with what was typed,
        // then letters scattered in order: "labs" finds Velo Labs before
        // "Toggle sidebar labels".
        let lower = query.to_lowercase();
        let rank = |text: &str| {
            let text = text.to_lowercase();
            let mut words = text.split(|c: char| !c.is_alphanumeric());
            if lower.is_empty() || words.clone().any(|word| word == lower) {
                0
            } else if words.any(|word| word.starts_with(&lower)) {
                1
            } else if text.contains(&lower) {
                2
            } else {
                3
            }
        };
        if !query.is_empty() {
            matched.sort_by_cached_key(|(text, _, _)| rank(text));
        }
        // Chats last, and only once something is typed: the list of every
        // chat is what the chat list already is.
        if !commands_only && !query.is_empty() && matched.len() < 40 {
            matched.extend(self.palette_chats(query, false).take(40 - matched.len()));
        }
        matched.truncate(40);
        matched
    }

    fn palette_chats<'a>(
        &'a self,
        query: &'a str,
        unread: bool,
    ) -> impl Iterator<Item = (String, &'static str, PaletteCommand)> + 'a {
        let labs = crate::labs::current();
        self.chats
            .iter()
            .filter(move |chat| {
                (!unread || chat.unread_count > 0) && visible_chat(&labs, &chat.jid)
            })
            .filter(move |chat| fuzzy(&chat.name, query))
            .take(15)
            .map(|chat| {
                (
                    chat.name.clone(),
                    if chat.is_group {
                        crate::tr!(Group)
                    } else {
                        crate::tr!(ChatWord)
                    },
                    PaletteCommand::OpenChat(chat.jid.clone()),
                )
            })
    }
}

pub(super) fn render_command_palette(
    palette: &CommandPalette,
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let query = palette.input.read(cx).value().to_string();
    let commands = app.palette_commands(&query);
    *palette.shown.borrow_mut() = commands.iter().map(|(_, _, c)| c.clone()).collect();
    let highlight = palette.highlight.min(commands.len().saturating_sub(1));
    let hover = cx.theme().list_hover;
    let active = cx.theme().list_active;
    let muted = cx.theme().muted_foreground;
    let close = entity.clone();
    let up = entity.clone();
    let down = entity.clone();
    div()
        .id("command-palette-modal")
        .debug_selector(|| "command-palette".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        // As tall as what it lists. Stretched, a short list sat on top of an
        // empty card that ran to the foot of the window.
        .items_start()
        .justify_center()
        .pt(metrics.scaled(90.))
        .bg(crate::components::parts::scrim(cx).opacity(0.55))
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            close.update(cx, |app, cx| {
                app.close_command_palette(cx);
            });
        })
        .on_key_down(move |event, _, cx| match event.keystroke.key.as_str() {
            "up" => up.update(cx, |app, cx| app.move_palette_highlight(-1, cx)),
            "down" => down.update(cx, |app, cx| app.move_palette_highlight(1, cx)),
            _ => {}
        })
        .child(crate::motion::rise_in(
            div()
                .id("command-palette-card")
                .w(metrics.bubble_max_width())
                .max_h_full()
                .flex()
                .flex_col()
                .rounded(metrics.radius_xl())
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().border)
                .shadow_2xl()
                .overflow_hidden()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .p(metrics.space_md())
                        .child(crate::components::text_field(&palette.input)),
                )
                .child(
                    div()
                        .id("command-palette-list")
                        .track_scroll(&palette.scroll)
                        .max_h(metrics.scaled(390.))
                        .overflow_y_scroll()
                        .pb(metrics.space_sm())
                        .when(commands.is_empty(), |list| {
                            list.child(
                                div()
                                    .px(metrics.space_xl())
                                    .py(metrics.space_lg())
                                    .text_color(muted)
                                    .child(crate::tr!(NothingMatches)),
                            )
                        })
                        .children(commands.into_iter().enumerate().map(
                            |(index, (text, kind, command))| {
                                let run = entity.clone();
                                div()
                                    .id(("palette-row", index))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .mx(metrics.space_sm())
                                    .px(metrics.space_lg())
                                    .py(metrics.space_sm())
                                    .rounded(metrics.radius_md())
                                    .cursor_pointer()
                                    .when(index == highlight, |row| row.bg(active))
                                    .hover(move |row| row.bg(hover))
                                    .child(
                                        div().text_size(metrics.text_body()).truncate().child(text),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(metrics.text_small())
                                            .text_color(muted)
                                            .child(kind),
                                    )
                                    .on_click(move |_, window, cx| {
                                        let command = command.clone();
                                        run.update(cx, |app, cx| {
                                            app.run_palette_command(command, window, cx)
                                        });
                                    })
                            },
                        )),
                ),
            "command-palette-in",
            metrics.space_md(),
        ))
        .focus_trap("command-palette-trap", focus)
}

#[cfg(test)]
mod tests {
    #[test]
    fn hidden_conversations_are_not_palette_targets() {
        let mut labs = crate::labs::Labs {
            enabled: true,
            hidden_chats: vec!["vault@example.invalid".into()],
            ..Default::default()
        };
        assert!(!super::visible_chat(&labs, "vault@example.invalid"));
        assert!(!super::visible_chat(&labs, "status@broadcast"));
        assert!(super::visible_chat(&labs, "visible@example.invalid"));
        labs.enabled = false;
        assert!(super::visible_chat(&labs, "vault@example.invalid"));
    }

    #[gpui::test]
    fn scoped_search_keeps_chats_and_actions_separate(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(cx);
        cx.update(|_, cx| {
            app.update(cx, |app, _| {
                let mut chat = velo_core::Chat::new("studio@example.invalid".into());
                chat.name = "Studio Eight".into();
                chat.unread_count = 2;
                app.chats.push(std::sync::Arc::new(chat));
                assert_eq!(app.palette_commands("@std eig").len(), 1);
                assert_eq!(app.palette_commands("#studio")[0].0, "Studio Eight");
                assert!(app.palette_commands(">studio eight").is_empty());
                assert!(
                    app.palette_commands(">media hub")
                        .iter()
                        .any(|(_, _, action)| matches!(action, super::PaletteCommand::MediaHub))
                );
                assert!(app.palette_commands("#media hub").is_empty());
            })
        });
    }

    #[test]
    fn letters_in_order_find_a_command() {
        assert!(super::fuzzy("Theme: Velo Original", "vo"));
        assert!(super::fuzzy("Theme: Catppuccin Mocha", "cat moc"));
        assert!(!super::fuzzy("Theme: Nord", "dron"));
        assert!(super::fuzzy("anything", ""));
    }
}
