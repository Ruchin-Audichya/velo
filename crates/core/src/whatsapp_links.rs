//! WhatsApp channel and group invite links, as parsed values.
//!
//! One parser for every entry point: a link clicked inside a chat, a
//! command-line argument handed over by the operating system, and a
//! `whatsapp://` link delivered by the daemon relay. Matching is exact on
//! scheme and host, so a lookalike domain never routes into Velo.

/// What a WhatsApp invite link points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhatsAppInvite {
    /// `https://www.whatsapp.com/channel/<code>`
    Channel(String),
    /// `https://chat.whatsapp.com/<code>`
    Group(String),
}

impl WhatsAppInvite {
    /// The invite code.
    pub fn code(&self) -> &str {
        match self {
            Self::Channel(code) | Self::Group(code) => code,
        }
    }

    pub fn is_channel(&self) -> bool {
        matches!(self, Self::Channel(_))
    }
}

/// Strip `prefix` from `text` when it matches ignoring ASCII case.
fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then_some(&text[prefix.len()..])
}

fn valid_code(code: &str) -> Option<String> {
    let code = code.split(['?', '#', '/']).next().unwrap_or(code);
    if code.is_empty()
        || code.len() > 128
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(code.to_string())
}

fn query_code(input: &str) -> Option<String> {
    let query = input.split('?').nth(1)?;
    for pair in query.split('&') {
        if let Some(value) = strip_prefix_ci(pair, "code=") {
            return valid_code(value);
        }
    }
    None
}

/// Parse `input` as a WhatsApp channel or group invite link.
///
/// Accepts the web forms and the `whatsapp://` deep-link forms. Anything
/// else, including a code with characters outside the invite alphabet,
/// returns `None`, and the caller treats the text as an ordinary link.
pub fn parse_whatsapp_invite(input: &str) -> Option<WhatsAppInvite> {
    let input = input.trim();

    if let Some(rest) = strip_prefix_ci(input, "whatsapp://") {
        if let Some(code) = strip_prefix_ci(rest, "channel/") {
            return valid_code(code).map(WhatsAppInvite::Channel);
        }
        if strip_prefix_ci(rest, "chat").is_some() {
            return query_code(input).map(WhatsAppInvite::Group);
        }
        if strip_prefix_ci(rest, "channel").is_some() {
            return query_code(input).map(WhatsAppInvite::Channel);
        }
        return None;
    }

    let after_scheme =
        strip_prefix_ci(input, "https://").or_else(|| strip_prefix_ci(input, "http://"))?;
    let scheme_len = input.len() - after_scheme.len();
    let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    let host = &after_scheme[..host_end];
    let path = &after_scheme[host_end..];
    let _ = scheme_len;

    if host.eq_ignore_ascii_case("www.whatsapp.com") || host.eq_ignore_ascii_case("whatsapp.com") {
        let code = strip_prefix_ci(path, "/channel/")?;
        return valid_code(code).map(WhatsAppInvite::Channel);
    }
    if host.eq_ignore_ascii_case("chat.whatsapp.com") {
        let raw = path.trim_start_matches('/');
        let raw = strip_prefix_ci(raw, "invite/").unwrap_or(raw);
        return valid_code(raw).map(WhatsAppInvite::Group);
    }
    if host.eq_ignore_ascii_case("web.whatsapp.com") && path.starts_with("/accept") {
        return query_code(input).map(WhatsAppInvite::Group);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_web_link() {
        assert_eq!(
            parse_whatsapp_invite("https://www.whatsapp.com/channel/0029VafKUnuGehEPil8lh71x"),
            Some(WhatsAppInvite::Channel("0029VafKUnuGehEPil8lh71x".into()))
        );
    }

    #[test]
    fn group_web_links() {
        assert_eq!(
            parse_whatsapp_invite("https://chat.whatsapp.com/AbC123_-x"),
            Some(WhatsAppInvite::Group("AbC123_-x".into()))
        );
        assert_eq!(
            parse_whatsapp_invite("https://chat.whatsapp.com/invite/AbC123"),
            Some(WhatsAppInvite::Group("AbC123".into()))
        );
        assert_eq!(
            parse_whatsapp_invite("https://web.whatsapp.com/accept?code=AbC123"),
            Some(WhatsAppInvite::Group("AbC123".into()))
        );
    }

    #[test]
    fn deep_links() {
        assert_eq!(
            parse_whatsapp_invite("whatsapp://chat?code=AbC123"),
            Some(WhatsAppInvite::Group("AbC123".into()))
        );
        assert_eq!(
            parse_whatsapp_invite("whatsapp://channel/0029VaBc"),
            Some(WhatsAppInvite::Channel("0029VaBc".into()))
        );
        assert_eq!(
            parse_whatsapp_invite("whatsapp://channel?code=0029VaBc"),
            Some(WhatsAppInvite::Channel("0029VaBc".into()))
        );
    }

    #[test]
    fn lookalikes_and_junk_are_rejected() {
        for input in [
            "https://www.whatsapp.com.evil.example/channel/AbC123",
            "https://whatsapp.com@evil.example/channel/AbC123",
            "https://www.whatsapp.com/channel/",
            "https://www.whatsapp.com/channel/bad code!",
            "https://example.com/channel/AbC123",
            "whatsapp://send?phone=12345",
            "https://chat.whatsapp.com/",
        ] {
            assert_eq!(parse_whatsapp_invite(input), None, "{input}");
        }
    }
}
