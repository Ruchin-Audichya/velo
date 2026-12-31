//! Reusable UI components

mod account_face;
mod artwork;
mod avatar;
mod call_card;
pub(crate) mod call_history;
mod chat_header;
mod chat_item;
mod chat_list;
mod command_button;
pub mod controls;
mod conversation_search;
pub mod count_badge;
pub(crate) mod emoji_art;
pub(crate) mod emoji_grid;
mod emoji_only;
mod empty_state;
pub mod file_badge;
pub mod files_view;
mod icons;
pub(crate) mod input_area_view;
mod media_viewer;
mod mentions;
pub mod message_bubble;
mod message_list;
pub(crate) mod message_pile;
mod nav_rail;
pub mod notice;
pub mod parts;
pub mod photo_edit;
mod picture_view;
pub mod plugin_ui;
mod quoted_line;
mod rich_text;
pub(crate) mod rich_text_selection;
pub(crate) mod run_pictures;
mod status;
mod status_ticks;
pub mod sticker_import;
pub(crate) mod sticker_packs;
pub(crate) mod under_pointer;
pub mod voice_effects;
mod waiting_files;
#[cfg(not(target_family = "wasm"))]
pub mod window_bar;
pub mod window_frame;

/// A field to type into. Its text starts where the window's does.
pub fn text_field(
    state: &gpui::Entity<gpui_component::input::InputState>,
) -> gpui_component::input::Input {
    use gpui::Styled as _;
    let field = gpui_component::input::Input::new(state);
    if gpui::right_to_left() {
        field.text_right()
    } else {
        field
    }
}

pub use account_face::{AccountFace, render_other_accounts};
pub use artwork::Artwork;
pub use avatar::Avatar;
pub use call_card::render_call_card;
pub use chat_header::{render_chat_header, typing_for_header};
pub use chat_item::render_chat_item;
pub(crate) use chat_list::ListModel;
pub use chat_list::{AccountSummary, ChatListProps, ChatListRows, ChatSearch, render_chat_list};
pub use conversation_search::render_conversation_search;
#[cfg(not(target_family = "wasm"))]
pub(crate) use emoji_art::FONT as EMOJI_FONT;
#[cfg(windows)]
pub(crate) use emoji_art::symbol as emoji_symbol;
pub(crate) use emoji_art::wrapped_bitmap;
#[cfg(all(test, windows))]
pub(crate) use emoji_grid::every_emoji;
pub use empty_state::EmptyState;
pub use icons::ProductIcon;
pub use input_area_view::{InputAreaEvent, InputAreaView, PickerMedia, ReplyDraft};
pub use media_viewer::{ViewerProps, ViewerThumbnail, render_media_viewer};
pub(crate) use mentions::{candidates_from_members, jid_user, member_label, rewrite_from_roster};
pub use message_bubble::render_message_bubble;
pub use message_list::{new_timeline_state, render_chat_backdrop, render_message_list};
pub use nav_rail::{RailScreen, render_nav_rail};
pub(crate) use picture_view::{CropDraft, PictureView, PictureViewProps, render_picture_view};
pub use plugin_ui::PluginContext;
pub(crate) use rich_text::render_message_segment;
pub use rich_text::{BubbleText, render_rich_text};
pub(crate) use run_pictures::RunPictures;
pub use status::{
    StatusListProps, StatusSelection, StatusViewProps, render_status_list, render_status_view,
};
pub use status_ticks::{bubble_status_ticks, picture_status_ticks, status_ticks};
pub(crate) use waiting_files::{
    WaitingFile, WaitingFiles, cut, draw, render_waiting_files, turned, waiting_height,
};
#[cfg(not(target_family = "wasm"))]
pub use window_bar::render_window_bar;
