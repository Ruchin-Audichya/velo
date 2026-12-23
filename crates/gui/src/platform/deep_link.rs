//! Invite links that arrive from the operating system.
//!
//! Two doors, one queue: a desktop launch carries its link in its
//! arguments (Windows protocol command, Linux `%u`), and macOS delivers
//! one to a running app as an Apple Event instead. Both land here, and
//! the app drains the queue through the same prompt a clicked link
//! opens. Only text the shared parser accepts is ever queued.

use std::sync::Mutex;

static QUEUED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The first command-line argument that is a WhatsApp invite link.
pub fn startup_link() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|arg| velo_core::parse_whatsapp_invite(arg).is_some())
}

/// Queue `url` for the prompt when it parses as a WhatsApp invite.
pub fn queue(url: &str) {
    if velo_core::parse_whatsapp_invite(url).is_some()
        && let Ok(mut queued) = QUEUED.lock()
    {
        queued.push(url.to_string());
    }
}

/// Every queued link, leaving the queue empty.
pub fn take_queued() -> Vec<String> {
    QUEUED
        .lock()
        .map_or_else(|_| Vec::new(), |mut queued| std::mem::take(&mut *queued))
}

/// Receive `whatsapp://` links sent to the running app, where the
/// platform delivers them that way (macOS Apple Events). Everywhere
/// else a link arrives as a launch argument instead, and takes the
/// startup path.
pub fn install_url_handler() {
    imp::install_url_handler();
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::AllocAnyThread as _;
    use objc2::define_class;
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::sel;
    use objc2_foundation::{NSAppleEventManager, NSString};

    use super::queue;

    /// 'GURL': both the event class and the keyword carrying the URL.
    const GET_URL: u32 = u32::from_be_bytes(*b"GURL");

    define_class!(
        #[unsafe(super(NSObject))]
        struct VeloUrlHandler;

        impl VeloUrlHandler {
            #[unsafe(method(handleGetURLEvent:withReplyEvent:))]
            fn handle_get_url(&self, event: &AnyObject, _reply: &AnyObject) {
                let descriptor: &AnyObject =
                    unsafe { msg_send![event, paramDescriptorForKeyword: GET_URL] };
                let text: &NSString = unsafe { msg_send![descriptor, stringValue] };
                queue(&text.to_string());
            }
        }
    );

    pub(super) fn install_url_handler() {
        static HANDLER: std::sync::OnceLock<objc2::rc::Retained<VeloUrlHandler>> =
            std::sync::OnceLock::new();
        let handler = HANDLER.get_or_init(|| -> objc2::rc::Retained<VeloUrlHandler> {
            // SAFETY: `VeloUrlHandler` inherits `NSObject` and has no ivars,
            // so the inherited `init` returns a valid instance of `Self`.
            unsafe { msg_send![VeloUrlHandler::alloc(), init] }
        });
        let manager = NSAppleEventManager::sharedAppleEventManager();
        let handler_ref: &AnyObject = (&**handler).as_ref();
        let selector = sel!(handleGetURLEvent:withReplyEvent:);
        unsafe {
            let _: () = msg_send![
                &*manager,
                setEventHandler: handler_ref,
                andSelector: selector,
                forEventClass: GET_URL,
                andEventID: GET_URL
            ];
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub(super) fn install_url_handler() {}
}
