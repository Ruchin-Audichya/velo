//! In-memory rows for the production chat views. No session or account token.
use super::*;

impl WhatsAppApp {
    #[cfg(windows)]
    pub(crate) fn qa_events(&mut self, events: crate::session::Events, cx: &mut Context<Self>) {
        self.event_task = Some(Self::spawn_event_task(events, cx));
        self.watch_theme_file(cx);
    }

    pub(crate) fn load_qa_chats(&mut self, cx: &mut Context<Self>) {
        self.app_state = AppState::Connected;
        self.destination = Destination::Chats;
        self.account_name = Some("Velo QA".into());
        self.account_jid = Some("self@qa.invalid".into());
        self.news = whats_new::State::Hidden;
        for (index, (name, text, count)) in [
            ("QA peer", "Hello from the offline QA account", 1),
            ("QA group", "Welcome to the test group", 3),
            ("QA unread", "This message is unread", 1),
            ("QA history", "Scroll through the conversation", 120),
            ("QA Unicode", "Hello, नमस्ते, こんにちは, مرحبا", 2),
            ("QA empty", "", 0),
            ("QA archived", "Archived test message", 1),
            ("QA wrapping", "A long message for checking line breaks", 1),
            ("QA attachments", "Sample attachment", 2),
        ]
        .into_iter()
        .enumerate()
        {
            let jid = format!("fixture{index}@qa.invalid");
            let mut chat = Chat::with_name_priority(jid.clone(), name.into(), 1);
            chat.is_group = index == 1;
            chat.archived = index == 6;
            chat.unread_count = u32::from(index == 2);
            chat.history_complete = true;
            if index == 0 {
                chat.pinned_at = Some(velo_core::clock::now_utc());
                self.selected_chat = Some(jid.clone());
            }
            for n in 0..count {
                let body = if index == 7 {
                    format!("{text} ").repeat(20)
                } else {
                    format!("{}: {text}", n + 1)
                };
                chat.last_message = Some(body.clone());
                chat.last_message_time = Some(velo_core::clock::now_utc());
                let id = format!("qa-{index}-{n}");
                let mut message = ChatMessage::new_incoming(id, jid.clone(), body);
                if index == 8 {
                    message.media = Some(if n == 0 {
                        let bytes = include_bytes!("../../assets/wallpapers/doodles/ballpoint.png");
                        MediaContent::image(Arc::new(bytes.to_vec()), "image/png".into(), false)
                    } else {
                        let filename = Some("sample.txt".into());
                        MediaContent::document("text/plain".into(), filename)
                    });
                }
                chat.messages.push(message);
            }
            self.chats.push(Arc::new(chat));
        }
        self.invalidate_chat_cache();
        cx.notify();
    }
}

#[cfg(test)]
#[gpui::test]
fn isolated_chats_have_no_client(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::theme::init(cx);
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            app.load_qa_chats(cx);
            assert!(app.client.is_none());
            assert_eq!(app.chats.len(), 9);
            assert!(app.chats.iter().all(|c| c.jid.ends_with("@qa.invalid")));
            assert!(app.chats.iter().any(|c| c.messages.len() == 120));
        });
    });
}
