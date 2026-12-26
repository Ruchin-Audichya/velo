//! What kind of app a message was sent from.

use crate::{ChatMessage, MessageStatus};

/// The kind of app that sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderDevice {
    Android,
    /// An iPhone, or another Apple device whose app makes the same ids.
    Apple,
    /// WhatsApp Web, a desktop app, or a linked client such as Velo.
    Computer,
}

impl SenderDevice {
    /// Read off the shape of the message's id: each family of apps makes its
    /// ids its own way. Nothing in the protocol promises this, so any other
    /// shape is `None` rather than a guess.
    #[must_use]
    pub fn of(message: &ChatMessage) -> Option<Self> {
        if message.revoked || message.system.is_some() || message.is_failed() {
            return None;
        }
        Self::of_id(&message.id).or_else(|| {
            // Still under its local id, so it is leaving from here. Saying so
            // already keeps the bubble's width when the real id arrives.
            (message.is_from_me && message.status == MessageStatus::Pending)
                .then_some(Self::Computer)
        })
    }

    fn of_id(id: &str) -> Option<Self> {
        if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match id.len() {
            20 | 22 if id.starts_with("3EB0") => Some(Self::Computer),
            20 if id.starts_with("3A") => Some(Self::Apple),
            32 if id.starts_with('A') => Some(Self::Android),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn each_family_of_apps_is_told_by_its_ids() {
        for (id, device) in [
            (
                "AC00112233445566778899AABBCCDDEE",
                Some(SenderDevice::Android),
            ),
            ("3A00112233445566778A", Some(SenderDevice::Apple)),
            ("3EB000112233445566AA", Some(SenderDevice::Computer)),
            ("3EB000112233445566AABB", Some(SenderDevice::Computer)),
            // The right start on the wrong length, and the other way round.
            ("3A0011", None),
            ("AC001122", None),
            ("BC00112233445566778899AABBCCDDEE", None),
            ("3EB0-not-hexadecimal", None),
            ("", None),
        ] {
            let message = fixtures::message(id, fixtures::PEER, "hi");
            assert_eq!(SenderDevice::of(&message), device, "{id}");
        }
    }

    #[test]
    fn a_message_on_its_way_out_is_from_this_computer() {
        let mut message = fixtures::outgoing("local_1", "hi");
        assert_eq!(SenderDevice::of(&message), Some(SenderDevice::Computer));
        message.status = MessageStatus::Failed;
        assert_eq!(SenderDevice::of(&message), None);
        // One of ours, sent from the phone.
        let mut message = fixtures::outgoing("3A00112233445566778A", "hi");
        message.status = MessageStatus::Sent;
        assert_eq!(SenderDevice::of(&message), Some(SenderDevice::Apple));
    }

    #[test]
    fn a_deleted_message_names_no_device() {
        let mut message = fixtures::message("3A00112233445566778A", fixtures::PEER, "hi");
        message.revoked = true;
        assert_eq!(SenderDevice::of(&message), None);
    }
}
