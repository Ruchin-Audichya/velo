//! Application state management
//!
//! This module contains all state-related structures:
//! - `AppState`: The overall application state machine
//! - `Chat` and `ChatMessage`: Chat data structures
//! - `IncomingCall`, `OutgoingCall`, `OutgoingCallState`: Call state
//! - `MessageStatus`: how far an outgoing message travelled
//! - `PresenceRegistry`: who is typing, and who is around
//! - `GroupRoster`: who is in a group
//! - `CallVideo`, `CallVideoFrame`: which of a call's cameras are on, and the
//!   encoded frames they produce
//! - `PluginSurface`: what a plugin asked to have drawn, and what it may do
//! - `LogLevel`: how much the client says about itself
//! - `UiEvent`: Events for UI updates

pub mod base64;
/// Synthetic chats and messages the tests above this crate share. Off unless
/// asked for, so nothing an embedder links carries it.
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;

mod account;
mod app_state;
mod avatar;
mod call;
mod call_devices;
mod calls;
mod chat;
pub mod clock;
mod events;
mod group;
mod group_membership;
mod link_display;
mod links;
mod log_level;
mod media_budget;
mod mentions;
mod message_status;
mod plugin;
mod presence;
mod quoted;
mod receipts;
mod rich_text;
mod sender_device;
mod status;
mod system_notice;
mod whatsapp_links;
pub use group_membership::{
    GroupMembership, MembershipAction, NoticeParticipant, format_phone_jid,
};
mod video;

/// Maximum plaintext length of a desktop document. Buffered uploads have
/// their own smaller ceiling, including all browser-originated payloads.
pub const MAX_DOCUMENT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub use account::{AccountId, InvalidAccountId};
pub use app_state::{AppState, CachedQrCode, Fault, Issued, Lifetime, Recovery};
pub use avatar::AvatarDemand;
pub use avatar::cache_key as avatar_cache_key;
pub use call::{CallId, IncomingCall, OutgoingCall, OutgoingCallState};
pub use call_devices::*;
pub use calls::{ActiveCall, Admission, CallState, Ending, Stage, WaitingCall};
/// Pin periods accepted by WhatsApp for a message in a conversation.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MessagePinPeriod {
    Hours24,
    Days7,
    Days30,
}

pub use chat::DELETED_PLACEHOLDER;
pub use chat::STATUS_BROADCAST_JID;
pub use chat::{
    Chat, ChatMessage, DownloadableMedia, Forwarded, GroupHierarchy, MAX_PAGE_PICTURE_BYTES,
    MediaContent, MediaType, OutgoingMedia, PollContent, PollVote, ReleasedMedia, Resend,
    SubgroupKind, download_cache_key,
};
pub use chat::{fallback_chat_name, fallback_sender_name, is_phone_label, outranks_label};
pub use chat::{is_sticker_reaction, reaction_text, sticker_reaction};
pub use events::{AvatarOutcome, AvatarResolution, ReceiptType, UiEvent, UploadPhase};
pub use group::{
    GroupApplication, GroupCommand, GroupMember, GroupReply, GroupRoster, GroupSummary,
    ParticipantChange, PostingBlock,
};
pub use link_display::{LinkShape, is_video_link, short_address, shown_site, with_short_addresses};
pub use links::{LinkSpan, find_links as find_message_links, find_links_in};
pub use log_level::{LogLevel, UnknownLogLevel};
pub use media_budget::{
    DECODED_IMAGE_BUDGET_BYTES, MAX_AVATAR_DIMENSION, MAX_AVATAR_PIXELS,
    RETAINED_MEDIA_BUDGET_BYTES, WEB_MEDIA_BUDGET_BYTES,
};
pub use mentions::{
    ForMe, MentionedText, OutgoingMentions, address_mentions, everyone_mentions, find_named,
    format_mentions, guess_mentions, literal_name, name_mentions,
};
pub use message_status::MessageStatus;
pub use plugin::{PluginAction, PluginNode, PluginRoot, PluginSlot, PluginSurface, PluginWidget};
pub use presence::{
    Availability, ChatTyping, ComposingKind, PresenceRegistry, TypingSummary, Typist,
};
pub use quoted::{MAX_QUOTE_THUMBNAIL_BYTES, QuotedKind, QuotedMedia, QuotedMessage};
pub use receipts::{MessageInfo, RecipientReceipt};
pub use rich_text::{
    Emphasis, RichText, Span as TextSpan, parse as parse_rich_text,
    plain_text as plain_message_text,
};
pub use sender_device::SenderDevice;
pub use status::{StatusAuthor, StatusFeed};
mod wrapped;
pub use wrapped::Wrapped;

mod call_history;
pub use call_history::CallHistoryEntry;
pub use system_notice::{CallOutcome, CallRecord, SystemNotice, format_duration};
pub use video::{CallVideo, CallVideoFrame, VideoStream};
pub use whatsapp_links::{WhatsAppInvite, parse_whatsapp_invite};

mod business;
pub use business::{BusinessAction, BusinessButton, BusinessContent, BusinessKind};

mod cards;
pub use cards::{AlbumPart, LinkPreview, LocationContent, MAX_CARD_THUMBNAIL_BYTES, link_host};
