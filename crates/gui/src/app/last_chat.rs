//! The conversation that was open, opened again when Velo starts.
//!
//! Only the chat's ID is kept, for each account, in the window's own settings
//! file. A clicked notification and a chat the reader already opened both win
//! over it.

use super::*;

impl WhatsAppApp {
    /// Keep which conversation is open, or that none is.
    pub(super) fn remember_open_chat(&self, jid: Option<&str>) {
        if cfg!(test) {
            return;
        }
        let account = self.account_selection.active.get();
        if crate::labs::current().last_chat(account) == jid {
            return;
        }
        let jid = jid.map(str::to_owned);
        if let Err(error) = crate::labs::update(|labs| labs.set_last_chat(account, jid)) {
            log::warn!("The open chat could not be kept: {error}");
        }
    }

    /// Open it again, once, when an account's first chats arrive.
    pub(super) fn reopen_last_chat(&mut self, cx: &mut Context<Self>) {
        if self.last_chat_settled || self.chats.is_empty() {
            return;
        }
        self.last_chat_settled = true;
        let labs = crate::labs::current();
        if let Some(jid) = labs.last_chat(self.account_selection.active.get())
            && !labs.is_hidden(jid)
        {
            self.reopen_chat(jid.to_owned(), cx);
        }
    }

    /// Deferred, because the chats arrive in an update that has no window.
    fn reopen_chat(&self, jid: String, cx: &mut Context<Self>) {
        let Some(window) = self.notification_window.or(self.modal_window) else {
            return;
        };
        let account = self.account_selection.active;
        let entity = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = entity.update(cx, |app, cx| {
                    if app.account_selection.active == account && app.may_reopen(&jid, cx) {
                        app.select_chat(jid, ChatOpen::ToPreview, window, cx);
                    }
                });
            });
        });
    }

    fn may_reopen(&self, jid: &str, cx: &App) -> bool {
        self.selected_chat.is_none()
            && self.pending_notification_tags.is_empty()
            && self.pending_invite_chat.is_none()
            && self.destination == Destination::Chats
            && !self.showing_settings(cx)
            && self.has_chat(jid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "peer@example.invalid";

    fn reopened(
        cx: &mut gpui::TestAppContext,
        jid: &str,
        prepare: impl FnOnce(&mut WhatsAppApp),
    ) -> Option<String> {
        let (mut visual, app) = super::super::body::tests::connected_app_fixture(cx);
        visual.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.close_chat(window, cx);
                prepare(app);
                app.reopen_chat(jid.into(), cx);
            });
        });
        visual.run_until_parked();
        visual.update(|_, cx| app.read(cx).selected_chat.clone())
    }

    #[gpui::test]
    fn the_last_chat_opens_again(cx: &mut gpui::TestAppContext) {
        assert_eq!(reopened(cx, CHAT, |_| {}).as_deref(), Some(CHAT));
    }

    #[gpui::test]
    fn a_chat_that_is_gone_is_not_opened(cx: &mut gpui::TestAppContext) {
        assert_eq!(reopened(cx, "gone@example.invalid", |_| {}), None);
    }

    #[gpui::test]
    fn a_clicked_notification_wins(cx: &mut gpui::TestAppContext) {
        let opened = reopened(cx, CHAT, |app| {
            app.pending_notification_tags.push_back("waiting".into());
        });
        assert_eq!(opened, None);
    }

    #[gpui::test]
    fn a_chat_opened_meanwhile_stays(cx: &mut gpui::TestAppContext) {
        let opened = reopened(cx, CHAT, |app| {
            let other = "other@example.invalid";
            app.chats.push(Arc::new(Chat::new(other.into())));
            app.selected_chat = Some(other.into());
        });
        assert_eq!(opened.as_deref(), Some("other@example.invalid"));
    }
}
