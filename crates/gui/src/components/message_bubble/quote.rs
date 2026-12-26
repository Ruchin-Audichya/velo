//! The quote bar inside a reply.

use gpui::{App, Entity, IntoElement, ParentElement, SharedString, Styled};
use gpui_component::button::{Button, ButtonVariants as _};
use velo_core::QuotedMessage;

use crate::app::WhatsAppApp;
use crate::components::quoted_line::quoted_line;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// The message being replied to, drawn inside the replying bubble.
///
/// The bar takes the quoted author's colour — the same hue they carry in the
/// member list and their own bubbles — so who is being answered is legible
/// before the name is read.
pub fn render_quote(
    quoted: &QuotedMessage,
    sender_is_self: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let target = quoted.message_id.clone();
    let hue = cx.product().speaker(&quoted.sender);
    let name: SharedString = crate::i18n::Language::current()
        .quote_author(quoted, sender_is_self)
        .to_owned()
        .into();

    // Jumping to the original is a command, so it is a `Button` — that is
    // what carries focus and keyboard activation. Styled flat and full width,
    // because inside a bubble it has to read as the quote it is, not as a
    // control sitting on top of one.
    Button::new(SharedString::from(format!("quote-{target}")))
        .ghost()
        .w_full()
        .h_auto()
        // The bar stands on the bubble's own text edge.
        .px_0()
        .py(metrics.space_xxs())
        .rounded(metrics.radius_sm())
        .child(
            quoted_line(
                name,
                hue,
                quoted.kind,
                crate::i18n::Language::current().quoted_summary(quoted),
                metrics,
                cx,
            )
            .w_full(),
        )
        .cursor_pointer()
        .on_click(move |_, _window, cx| {
            cx.stop_propagation();
            entity.update(cx, |app, cx| app.jump_to_message(&target, cx));
        })
}
