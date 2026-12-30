//! The product's own icons.
//!
//! gpui-component ships a general-purpose set; a messaging client needs a
//! call, a paperclip, a double tick. Those live in `assets/icons` and are
//! embedded at build time by [`crate::assets`].
//!
//! They are addressed through this enum rather than by path string so a
//! renamed or deleted file is a compile error at every call site instead of a
//! blank square at runtime — the same guarantee `IconName` gives for the
//! library's own set. `icons_all_resolve` holds the two halves together.

use gpui_component::Icon;

/// An icon this product ships itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductIcon {
    Phone,
    PhoneOff,
    /// A call nobody here picked up.
    CallMissed,
    Video,
    VideoOff,
    Mic,
    MicOff,
    /// Voice typing: sound going in, a text cursor coming out.
    VoiceTyping,
    Play,
    Pause,
    Stop,
    CheckCheck,
    Clock,
    TransferRing,
    Paperclip,
    Smile,
    Users,
    UserPlus,
    Reply,
    Image,
    Film,
    FileText,
    Sticker,
    Trash,
    Volume,
    VolumeOff,
    /// Full screen, and out of it again.
    Maximize,
    Minimize,
    Shield,
    Key,
    Lock,
    Grid,
    MessageSquare,
    Messages,
    MessageDot,
    Person,
    WifiOff,
    MinimizeCard,
    /// The status ring: a circle drawn as segments, one per update.
    CircleDashed,
    Channels,
    /// Something in a group that tags or answers this account.
    At,
    /// A pinned chat, at the end of its row.
    Pin,
    /// The same in the list of Chats, which has only a small one.
    PinFilled,
    Archive,
    ArchiveRestore,
    /// Starting a new chat.
    SquarePen,
    /// A muted chat, at the end of its row.
    BellOff,
    /// Velo's own mark in one colour, for the window's title strip.
    VeloMark,
    /// The picture of a person who has not set one.
    AvatarPerson,
    /// The picture of a group that has not set one.
    AvatarGroup,
    AttachDocument,
    AttachPhotos,
    AttachCamera,
    AttachAudio,
    AttachContact,
    AttachPoll,
    AttachSticker,
    RotateCw,
    Crop,
    /// Opening a picture at its large size.
    Expand,
    Download,
    CalendarClock,
    Import,
    Flask,
    /// Editing one of your own messages, in its context menu.
    Pencil,
    /// Handing a message on to another conversation.
    Forward,
    /// Picking messages out for a bulk action, in the context menu.
    SelectBox,
    /// What a message was sent from, beside its time. Velo's own drawings,
    /// not the makers' logos.
    DeviceAndroid,
    DeviceApple,
    DeviceComputer,
    /// The title row's own buttons.
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
    Heart,
    Coffee,
    Snowflake,
    Keyboard,
    Globe,
    Sparkle,
    Sliders,
    Bug,
    Bulb,
    Code,
    Refresh,
    LinkOut,
    Translate,
    Question,
}

impl ProductIcon {
    /// Every icon, so a test can prove each one actually loads.
    pub const ALL: [Self; 88] = [
        Self::Phone,
        Self::PhoneOff,
        Self::CallMissed,
        Self::Video,
        Self::VideoOff,
        Self::Mic,
        Self::MicOff,
        Self::VoiceTyping,
        Self::Play,
        Self::Pause,
        Self::Stop,
        Self::CheckCheck,
        Self::Clock,
        Self::TransferRing,
        Self::Paperclip,
        Self::Smile,
        Self::Users,
        Self::UserPlus,
        Self::Reply,
        Self::Image,
        Self::Film,
        Self::FileText,
        Self::Sticker,
        Self::Trash,
        Self::Volume,
        Self::VolumeOff,
        Self::Maximize,
        Self::Minimize,
        Self::Shield,
        Self::Key,
        Self::Lock,
        Self::Grid,
        Self::MessageSquare,
        Self::Messages,
        Self::MessageDot,
        Self::Person,
        Self::WifiOff,
        Self::MinimizeCard,
        Self::CircleDashed,
        Self::Channels,
        Self::At,
        Self::Pin,
        Self::PinFilled,
        Self::Archive,
        Self::ArchiveRestore,
        Self::SquarePen,
        Self::BellOff,
        Self::VeloMark,
        Self::AvatarPerson,
        Self::AvatarGroup,
        Self::AttachDocument,
        Self::AttachPhotos,
        Self::AttachCamera,
        Self::AttachAudio,
        Self::AttachContact,
        Self::AttachPoll,
        Self::AttachSticker,
        Self::RotateCw,
        Self::Crop,
        Self::Expand,
        Self::Download,
        Self::CalendarClock,
        Self::Import,
        Self::Flask,
        Self::Pencil,
        Self::Forward,
        Self::SelectBox,
        Self::DeviceAndroid,
        Self::DeviceApple,
        Self::DeviceComputer,
        Self::WindowMinimize,
        Self::WindowMaximize,
        Self::WindowRestore,
        Self::WindowClose,
        Self::Heart,
        Self::Coffee,
        Self::Snowflake,
        Self::Keyboard,
        Self::Globe,
        Self::Sparkle,
        Self::Sliders,
        Self::Bug,
        Self::Bulb,
        Self::Code,
        Self::Refresh,
        Self::LinkOut,
        Self::Translate,
        Self::Question,
    ];

    /// Path inside the embedded asset bundle.
    pub fn path(self) -> &'static str {
        match self {
            Self::Phone => "icons/phone.svg",
            Self::PhoneOff => "icons/phone-off.svg",
            Self::CallMissed => "icons/call-missed.svg",
            Self::Video => "icons/video.svg",
            Self::VideoOff => "icons/video-off.svg",
            Self::Mic => "icons/mic.svg",
            Self::MicOff => "icons/mic-off.svg",
            Self::VoiceTyping => "icons/voice-typing.svg",
            Self::Play => "icons/play.svg",
            Self::Pause => "icons/pause.svg",
            Self::Stop => "icons/stop.svg",
            Self::CheckCheck => "icons/check-check.svg",
            Self::Clock => "icons/clock.svg",
            Self::TransferRing => "icons/transfer-ring.svg",
            Self::Paperclip => "icons/paperclip.svg",
            Self::Smile => "icons/smile.svg",
            Self::Users => "icons/users.svg",
            Self::UserPlus => "icons/user-plus.svg",
            Self::Reply => "icons/reply.svg",
            Self::Image => "icons/image.svg",
            Self::Film => "icons/film.svg",
            Self::FileText => "icons/file-text.svg",
            Self::Sticker => "icons/sticker.svg",
            Self::Trash => "icons/trash.svg",
            Self::Volume => "icons/volume.svg",
            Self::VolumeOff => "icons/volume-off.svg",
            Self::Maximize => "icons/maximize.svg",
            Self::Minimize => "icons/minimize.svg",
            Self::Shield => "icons/shield.svg",
            Self::Key => "icons/key.svg",
            Self::Lock => "icons/lock.svg",
            Self::At => "icons/at.svg",
            Self::Pin => "icons/pin.svg",
            Self::PinFilled => "icons/pin-filled.svg",
            Self::Archive => "icons/archive.svg",
            Self::ArchiveRestore => "icons/archive-restore.svg",
            Self::SquarePen => "icons/square-pen.svg",
            Self::BellOff => "icons/bell-off.svg",
            Self::Grid => "icons/grid.svg",
            Self::MessageSquare => "icons/message-square.svg",
            Self::Messages => "icons/messages.svg",
            Self::MessageDot => "icons/message-dot.svg",
            Self::Person => "icons/person.svg",
            Self::WifiOff => "icons/wifi-off.svg",
            Self::MinimizeCard => "icons/minimize-card.svg",
            Self::CircleDashed => "icons/circle-dashed.svg",
            Self::Channels => "icons/channels.svg",
            Self::VeloMark => "icons/velo-mark.svg",
            Self::AvatarPerson => "icons/avatar-person.svg",
            Self::AvatarGroup => "icons/avatar-group.svg",
            Self::AttachDocument => "icons/attach-document.svg",
            Self::AttachPhotos => "icons/attach-photos.svg",
            Self::AttachCamera => "icons/attach-camera.svg",
            Self::AttachAudio => "icons/attach-audio.svg",
            Self::AttachContact => "icons/attach-contact.svg",
            Self::AttachPoll => "icons/attach-poll.svg",
            Self::AttachSticker => "icons/attach-sticker.svg",
            Self::RotateCw => "icons/rotate-cw.svg",
            Self::Crop => "icons/crop.svg",
            Self::Expand => "icons/expand.svg",
            Self::Download => "icons/download.svg",
            Self::CalendarClock => "icons/calendar-clock.svg",
            Self::Import => "icons/import.svg",
            Self::Flask => "icons/flask.svg",
            Self::Pencil => "icons/pencil.svg",
            Self::Forward => "icons/forward.svg",
            Self::SelectBox => "icons/select-box.svg",
            Self::DeviceAndroid => "icons/device-android.svg",
            Self::DeviceApple => "icons/device-apple.svg",
            Self::DeviceComputer => "icons/device-computer.svg",
            Self::WindowMinimize => "icons/window-minimize.svg",
            Self::WindowMaximize => "icons/window-maximize.svg",
            Self::WindowRestore => "icons/window-restore.svg",
            Self::WindowClose => "icons/window-close.svg",
            Self::Heart => "icons/heart.svg",
            Self::Coffee => "icons/coffee.svg",
            Self::Snowflake => "icons/snowflake.svg",
            Self::Keyboard => "icons/keyboard.svg",
            Self::Globe => "icons/globe.svg",
            Self::Sparkle => "icons/sparkle.svg",
            Self::Sliders => "icons/sliders.svg",
            Self::Bug => "icons/bug.svg",
            Self::Bulb => "icons/bulb.svg",
            Self::Code => "icons/code.svg",
            Self::Refresh => "icons/refresh.svg",
            Self::LinkOut => "icons/link-out.svg",
            Self::Translate => "icons/translate.svg",
            Self::Question => "icons/question.svg",
        }
    }
}

impl From<ProductIcon> for Icon {
    fn from(icon: ProductIcon) -> Self {
        Icon::default().path(icon.path())
    }
}

#[cfg(test)]
mod tests {
    use super::ProductIcon;
    use crate::assets::CustomIcons;

    /// The enum and the asset folder are two halves of one thing; this is what
    /// keeps a renamed file from becoming a blank square in a toolbar.
    #[test]
    fn every_icon_resolves_to_an_embedded_asset() {
        for icon in ProductIcon::ALL {
            let asset = CustomIcons::get(icon.path())
                .unwrap_or_else(|| panic!("{icon:?} has no asset at {}", icon.path()));
            assert!(
                asset.data.starts_with(b"<svg"),
                "{icon:?} does not look like an SVG"
            );
        }
    }

    /// And the other direction: an icon added to the folder but never wired
    /// into the enum is dead weight in the binary.
    #[test]
    fn every_embedded_asset_is_reachable_from_the_enum() {
        let known: Vec<&str> = ProductIcon::ALL.iter().map(|i| i.path()).collect();
        for path in CustomIcons::iter() {
            // The drawings are named, and checked, in artwork.rs.
            if path.starts_with("icons/art/") {
                continue;
            }
            assert!(
                known.contains(&path.as_ref()),
                "{path} is embedded but no ProductIcon names it"
            );
        }
    }
}
