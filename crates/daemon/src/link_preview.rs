//! What a page says about itself, for a link somebody is about to send.
//!
//! Asked only for an address the person typed. A preview that arrives with a
//! message is drawn from the message, because fetching it would tell the site
//! that its link was read, and from where.

#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(not(target_family = "wasm"))]
mod page;

#[cfg(not(target_family = "wasm"))]
pub(crate) async fn fetch(url: String) -> Option<velo_core::LinkPreview> {
    velo_session::unblock(move || native::fetch(&url))
        .await
        .ok()
        .flatten()
}

/// A page may not read another site, so a link sent from one goes out without
/// a preview.
#[cfg(target_family = "wasm")]
pub(crate) async fn fetch(_url: String) -> Option<velo_core::LinkPreview> {
    None
}
