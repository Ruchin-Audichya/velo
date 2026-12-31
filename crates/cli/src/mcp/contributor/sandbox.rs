//! Process-local wire fixtures. No sockets, files, account handles or URLs.
//! Keep the CLI independent of the full session and GUI dependency graph.
use serde_json::{Value, json};
use velo_wire::{ChatDto, MediaDto, MessageDto};

use super::Result;

pub(super) const FAULTS: [&str; 3] = ["none", "offline", "download_failed"];

#[derive(Default)]
pub(super) struct Session {
    fault: Option<&'static str>,
    downloaded: bool,
}

impl Session {
    pub(super) fn call(&mut self, name: &str, args: &Value) -> Result {
        match name {
            "get_test_state" => {}
            "reset_test_state" => *self = Self::default(),
            "set_test_fault" => {
                let fault = FAULTS
                    .into_iter()
                    .find(|fault| args["fault"].as_str() == Some(*fault))
                    .ok_or("invalid_fault")?;
                self.fault = (fault != "none").then_some(fault);
            }
            "simulate_download" => {
                if !self.downloaded
                    && let Some(fault) = self.fault
                {
                    return Err(fault);
                }
                self.downloaded = true;
            }
            _ => return Err("unsupported_tool"),
        }
        Ok(self.snapshot())
    }

    fn snapshot(&self) -> Value {
        let peer = "peer@qa.invalid";
        let group = "group@qa.invalid";
        let timestamp_ms = 1_700_000_000_000;
        let caption = "Sample image";
        let chats = [
            ChatDto {
                jid: peer.into(),
                name: "QA peer".into(),
                unread_count: 1,
                last_message_ts: Some(timestamp_ms),
                last_message_preview: Some(caption.into()),
                ..Default::default()
            },
            ChatDto {
                jid: group.into(),
                name: "Empty QA group".into(),
                is_group: true,
                ..Default::default()
            },
        ];
        let messages = [
            MessageDto {
                id: "fixture-1".into(),
                chat_jid: peer.into(),
                sender_jid: "self@qa.invalid".into(),
                from_me: true,
                timestamp_ms: timestamp_ms - 1000,
                text: Some("Hello from QA".into()),
                kind: "text".into(),
                status: "read".into(),
                ..Default::default()
            },
            MessageDto {
                id: "fixture-2".into(),
                chat_jid: peer.into(),
                sender_jid: peer.into(),
                timestamp_ms,
                text: Some(caption.into()),
                kind: "image".into(),
                status: "delivered".into(),
                media: Some(MediaDto {
                    filename: Some("fixture.png".into()),
                    mime_type: "image/png".into(),
                    is_downloaded: self.downloaded,
                    ..Default::default()
                }),
                ..Default::default()
            },
        ];
        json!({
            "synthetic":true,"account":"self@qa.invalid",
            "chats":chats,"messages":messages,"fault":self.fault.unwrap_or("none")
        })
    }
}
