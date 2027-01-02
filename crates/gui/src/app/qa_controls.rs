//! QA-only semantic actions over the same entities used by the desktop UI.
use serde_json::{Value, json};

use super::*;

const SECTIONS: [SettingsSection; 4] = [
    SettingsSection::General,
    SettingsSection::Appearance,
    SettingsSection::Chats,
    SettingsSection::Shortcuts,
];

impl WhatsAppApp {
    pub(crate) fn qa_snapshot(&self, fault: &str, cx: &App) -> Value {
        let settings = self.settings.read(cx).state();
        let selected = self.selected_chat_data();
        let mut controls = vec![json!({"id":"settings","role":"navigation"})];
        if settings.is_some() {
            controls.push(json!({"id":"close_settings","role":"button"}));
            for section in SECTIONS {
                controls.push(json!({"id":section.id(),"label":section.label(),"role":"tab"}));
            }
            if settings.is_some_and(|s| s.section == SettingsSection::Appearance) {
                controls.push(json!({"id":"follow_system","role":"switch"}));
            }
        } else {
            for chat in &self.chats {
                controls.push(json!({
                    "id":chat.jid,"label":chat.name,"role":"chat","archived":chat.archived,
                    "messages":chat.messages.len(),"unread":chat.unread_count
                }));
            }
            if let Some(chat) = selected {
                controls.push(json!({"id":"timeline","role":"list"}));
                if self.input_area.is_some() {
                    controls.push(json!({"id":"composer","role":"textbox"}));
                }
                for msg in chat.messages.iter().rev().take(12) {
                    controls.push(json!({
                        "id":msg.id,"role":"message","failed":msg.is_failed(),
                        "media":msg.media.is_some(),"outgoing":msg.is_from_me
                    }));
                }
            }
        }
        let loaded = self
            .chat_named("fixture8@qa.invalid")
            .and_then(|chat| chat.messages.iter().find(|m| m.id == "qa-8-1"))
            .and_then(|m| m.media.as_ref())
            .is_some_and(|media| !media.data.is_empty());
        let view = self.message_list.viewport_bounds();
        let top = self.message_list.logical_scroll_top().item_ix;
        let count = self.message_list.item_count();
        let mut rows = Vec::new();
        for ix in top..count.min(top.saturating_add(32)) {
            let Some(bounds) = self.message_list.bounds_for_item(ix) else {
                break;
            };
            if bounds.origin.y >= view.bottom() {
                break;
            }
            rows.push(json!({
                "index":ix,"x":f32::from(bounds.origin.x),"y":f32::from(bounds.origin.y),
                "width":f32::from(bounds.size.width),"height":f32::from(bounds.size.height)
            }));
        }
        let draft = self
            .input_area
            .as_ref()
            .map(|input| input.read(cx).content(cx).text().chars().count());
        json!({
            "source":"semantic_controls","controls":controls,"fault":fault,
            "document_loaded":loaded,
            "screen":if settings.is_some() {"settings"} else {"chats"},
            "section":settings.map(|s| s.section.id()),
            "follow_system":settings.map(|s| s.draft.follow_system),
            "selected_chat":self.selected_chat,"draft_chars":draft,
            "selected_messages":self.message_selection.len(),
            "menu_open":self.message_menu.is_some(),
            "connected":matches!(self.app_state, AppState::Connected),
            "message_count":selected.map(|chat| chat.messages.len()),
            "timeline":{"top":top,"count":count,"rows":rows,
                "width":f32::from(view.size.width),"height":f32::from(view.size.height)}
        })
    }

    fn qa_open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if id == "settings" {
            self.open_settings(window, cx);
        } else if id == "close_settings" {
            return self.close_settings(cx);
        } else if let Some(section) = SECTIONS.into_iter().find(|s| s.id() == id) {
            self.open_settings(window, cx);
            self.set_settings_section(section, cx);
        } else if id == "follow_system" {
            let Some(state) = self.settings.read(cx).state() else {
                return false;
            };
            if state.section != SettingsSection::Appearance {
                return false;
            }
            let on = !state.draft.follow_system;
            self.set_follow_system(on, window, cx);
        } else if id.ends_with("@qa.invalid") && self.has_chat(id) {
            self.close_settings(cx);
            self.select_chat(id.into(), ChatOpen::ToCompose, window, cx);
        } else if id == "composer" && !self.showing_settings(cx) {
            let Some(input) = &self.input_area else {
                return false;
            };
            let handle = input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        } else {
            return false;
        }
        true
    }

    pub(crate) fn qa_action(
        &mut self,
        verb: &str,
        value: &str,
        fault: &mut String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.client.is_some() || self.account_jid.as_deref() != Some("self@qa.invalid") {
            return Err("not_fixture");
        }
        match verb {
            "click_element" | "navigate_to" => {
                if !self.qa_open(value, window, cx) {
                    return Err("unknown_control");
                }
            }
            "load_scenario" => {
                let index = match value {
                    "personal" => 0,
                    "group" => 1,
                    "unread" => 2,
                    "large_history" => 3,
                    "unicode" => 4,
                    "empty" => 5,
                    "archived" => 6,
                    "long_messages" => 7,
                    "media" => 8,
                    _ => return Err("unknown_scenario"),
                };
                let jid = format!("fixture{index}@qa.invalid");
                if index == 3
                    && let Some(chat) = self.find_chat_mut(&jid)
                {
                    for n in chat.messages.len()..1000 {
                        let id = format!("qa-history-{n}");
                        let body = format!("History row {}", n + 1);
                        let message = ChatMessage::new_incoming(id, jid.clone(), body);
                        chat.messages.push(message);
                    }
                    self.invalidate_message_cache(&jid, cx);
                }
                if !self.qa_open(&jid, window, cx) {
                    return Err("missing_fixture");
                }
            }
            "set_test_fault" => {
                if !matches!(
                    value,
                    "offline" | "none" | "send_failed" | "download_failed"
                ) {
                    return Err("invalid_fault");
                }
                if value == "offline" {
                    self.handle_event(UiEvent::Disconnected("QA offline".into()), cx);
                } else if fault == "offline" {
                    self.handle_event(UiEvent::Connected, cx);
                }
                *fault = value.to_owned();
            }
            _ if self.showing_settings(cx) => return Err("chat_required"),
            "open_context_menu" => {
                self.open_message_menu_by_key(0, window, cx);
                if self.message_menu.is_none() {
                    return Err("menu_unavailable");
                }
            }
            "select_message" => {
                let chat = self.selected_chat_data().ok_or("chat_required")?;
                if !chat.messages.iter().any(|m| m.id == value) {
                    return Err("unknown_message");
                }
                let jid = chat.jid.clone();
                self.toggle_selection(&jid, value, cx);
            }
            "scroll_view" if self.message_list.item_count() == 0 => return Err("empty_list"),
            "scroll_view" => match value {
                "top" => self.message_list.scroll_to_reveal_item(0),
                "bottom" => self.jump_to_latest(cx),
                "up" => self.message_list.scroll_by(gpui::px(-300.)),
                "down" => self.message_list.scroll_by(gpui::px(300.)),
                _ => return Err("invalid_direction"),
            },
            "drag_element" => {
                let pct = value.parse::<u8>().map_err(|_| "invalid_percent")?;
                let count = self.message_list.item_count();
                if pct > 100 || count == 0 {
                    return Err("invalid_scroll_target");
                }
                let row = (count - 1) * usize::from(pct) / 100;
                self.message_list.scroll_to_reveal_item(row);
            }
            "simulate_download" => {
                let jid = "fixture8@qa.invalid";
                if self.selected_chat.as_deref() != Some(jid) {
                    return Err("media_scenario_required");
                }
                let media = self
                    .find_chat_mut(jid)
                    .and_then(|chat| chat.messages.iter_mut().find(|m| m.id == "qa-8-1"))
                    .and_then(|m| m.media.as_mut())
                    .ok_or("missing_document")?;
                if !matches!(fault.as_str(), "offline" | "download_failed") {
                    media.data = Arc::new(b"Demo".to_vec());
                    self.invalidate_message_cache(jid, cx);
                }
            }
            "type_text" | "simulate_send" => {
                let jid = self.selected_chat.clone().ok_or("chat_required")?;
                let input = self.input_area.clone().ok_or("composer_missing")?;
                if value.len() > 512 || value.contains("://") {
                    return Err("invalid_draft");
                }
                let text = input.update(cx, |input, cx| input.swap_text(value, window, cx));
                if verb == "simulate_send" {
                    if text.trim().is_empty() {
                        return Err("empty_draft");
                    }
                    let chat = self.chat_named(&jid).ok_or("chat_required")?;
                    let id = format!("qa-local-{}", chat.messages.len());
                    let mut msg = ChatMessage::new_outgoing(id.clone(), text);
                    let failed = matches!(fault.as_str(), "offline" | "send_failed");
                    if !failed {
                        msg.status = MessageStatus::Sent;
                    }
                    self.add_message_to_chat(&jid, msg, cx);
                    if failed {
                        self.handle_event(
                            UiEvent::SendFailed {
                                chat_jid: jid,
                                message_id: id,
                                reason: "Simulated failure".into(),
                            },
                            cx,
                        );
                    }
                    self.jump_to_latest(cx);
                }
            }
            _ => return Err("unsupported_action"),
        }
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
#[gpui::test]
fn qa_actions_require_fixtures(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::theme::init(cx);
        init_app_bindings(cx);
    });
    let _window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let mut fault = String::from("none");
            let verb = "simulate_download";
            assert!(app.qa_action(verb, "", &mut fault, window, cx).is_err());
            app.load_qa_chats(cx);
            assert!(app.qa_action(verb, "", &mut fault, window, cx).is_err());
            app.selected_chat = Some("fixture8@qa.invalid".into());
            fault = "download_failed".into();
            app.qa_action(verb, "", &mut fault, window, cx).unwrap();
            assert_eq!(app.qa_snapshot(&fault, cx)["document_loaded"], false);
            fault = "none".into();
            app.qa_action(verb, "", &mut fault, window, cx).unwrap();
            assert_eq!(app.qa_snapshot(&fault, cx)["document_loaded"], true);
        });
        gpui_component::Root::new(app, window, cx)
    });
}
