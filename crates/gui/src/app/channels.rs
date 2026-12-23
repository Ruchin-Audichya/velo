//! Followed channels: list, details, follow and unfollow.
//!
//! The daemon already talks to WhatsApp for these. This window asks, then
//! draws only what came back.

use super::*;
use gpui_component::input::{InputEvent, InputState};

impl WhatsAppApp {
    pub(crate) fn channel_info(&self, jid: &str) -> Option<&velo_ipc::ChannelInfo> {
        self.channel_details.get(jid)
    }

    pub(crate) fn channel_follow_input(&self) -> Option<&Entity<InputState>> {
        self.channel_follow.as_ref()
    }

    pub(crate) fn ensure_channel_follow_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.channel_follow.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(crate::tr!(FollowChannelPlaceholder))
        });
        cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let jid = input.read(cx).value().to_string();
                this.follow_channel(jid, cx);
            }
        })
        .detach();
        self.channel_follow = Some(input);
    }

    pub(crate) fn refresh_channels(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        if self.channels_listed {
            return;
        }
        self.channels_listed = true;
        let answer = client.list_channels();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer
                .await
                .unwrap_or_else(|_| Err("the channel list never arrived".into()));
            let _ = entity.update(cx, |app, cx| {
                match result {
                    Ok(channels) => {
                        for channel in channels {
                            app.remember_channel(channel);
                        }
                        app.invalidate_chat_cache();
                    }
                    Err(detail) => {
                        app.channels_listed = false;
                        app.notify_user(detail, notices::Tone::Problem, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn request_channel_info(&mut self, jid: &str, cx: &mut Context<Self>) {
        if !jid.ends_with("@newsletter") || self.channel_details_in_flight.contains(jid) {
            return;
        }
        let Some(client) = self.client.as_ref() else {
            return;
        };
        self.channel_details_in_flight.insert(jid.to_string());
        let answer = client.get_channel_info(jid.to_string());
        let want = jid.to_string();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer
                .await
                .unwrap_or_else(|_| Err("the channel details never arrived".into()));
            let _ = entity.update(cx, |app, cx| {
                app.channel_details_in_flight.remove(&want);
                if let Ok(channel) = result {
                    app.remember_channel(channel);
                    app.invalidate_chat_cache();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn follow_channel(&mut self, raw: String, cx: &mut Context<Self>) {
        let Some(jid) = channel_jid(&raw) else {
            self.notify_user(
                crate::tr!(FollowChannelNeedJid).to_string(),
                notices::Tone::Problem,
                cx,
            );
            return;
        };
        let Some(client) = self.client.as_ref() else {
            self.notify_user(
                crate::tr!(TheDaemonSControlConnectionIsUnavailableReopenTheAppToPairAgain)
                    .to_string(),
                notices::Tone::Problem,
                cx,
            );
            return;
        };
        let answer = client.join_channel(jid);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer
                .await
                .unwrap_or_else(|_| Err("the follow never finished".into()));
            let _ = entity.update(cx, |app, cx| match result {
                Ok(channel) => {
                    app.remember_channel(channel);
                    app.channels_listed = false;
                    if let Some(client) = app.client.as_ref() {
                        client.reload_history();
                    }
                    app.invalidate_chat_cache();
                    cx.notify();
                }
                Err(detail) => {
                    app.notify_user(detail, notices::Tone::Problem, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn unfollow_channel(&mut self, jid: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let answer = client.leave_channel(jid.clone());
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer.await.unwrap_or_else(|_| {
                Err(crate::session::Failure::worth_retrying(
                    "the unfollow never finished",
                ))
            });
            let _ = entity.update(cx, |app, cx| match result {
                Ok(()) => {
                    app.channel_details.remove(&jid);
                    app.channels_listed = false;
                    app.contact_info_open = false;
                    if app.selected_chat.as_deref() == Some(jid.as_str()) {
                        app.selected_chat = None;
                    }
                    if let Some(client) = app.client.as_ref() {
                        client.reload_history();
                    }
                    app.invalidate_chat_cache();
                    cx.notify();
                }
                Err(failure) => {
                    app.notify_user(failure.detail, notices::Tone::Problem, cx);
                }
            });
        })
        .detach();
    }

    fn remember_channel(&mut self, channel: velo_ipc::ChannelInfo) {
        if self.find_chat(&channel.jid).is_none() {
            self.chats.push(Arc::new(Chat::with_name(
                channel.jid.clone(),
                channel.name.clone(),
            )));
        } else if let Some(chat) = self.chats.iter_mut().find(|chat| chat.jid == channel.jid)
            && chat.name.trim().is_empty()
        {
            Arc::make_mut(chat).name = channel.name.clone();
        }
        self.channel_details.insert(channel.jid.clone(), channel);
    }
}

fn channel_jid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let candidate = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .trim_end_matches('/');
    candidate
        .ends_with("@newsletter")
        .then(|| candidate.to_string())
}

#[cfg(test)]
mod tests {
    use super::channel_jid;

    #[test]
    fn follow_accepts_a_channel_jid_and_rejects_other_addresses() {
        assert_eq!(
            channel_jid(" 123@newsletter "),
            Some("123@newsletter".into())
        );
        assert_eq!(
            channel_jid("https://example.invalid/123@newsletter"),
            Some("123@newsletter".into())
        );
        assert_eq!(channel_jid("123@g.us"), None);
        assert_eq!(channel_jid("whatsapp.com/channel/abc"), None);
    }
}
