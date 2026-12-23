//! How a group member is named in a mention, and how names become addresses.
//!
//! The composer's picker holds its choices as tokens; see
//! `input_area_view::mentions`. This is the half that has only text to go on:
//! a failed message kept the names people read, and sending it again has to
//! find the members behind them.

use velo_core::GroupMember;

/// One member, and the name a mention of them shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    pub jid: String,
    pub label: String,
}

/// Display label for a roster row: the name if anyone has one, then their
/// number. Only somebody whose number WhatsApp hides falls back to the address,
/// which keeps two such people apart when a mention is sent.
pub fn member_label(member: &GroupMember) -> String {
    member
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            let digits = match member.phone.as_deref() {
                Some(phone) => phone,
                None if member.jid.ends_with("@s.whatsapp.net") => jid_user(&member.jid),
                None => return None,
            };
            let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
            (!digits.is_empty()).then(|| format!("+{digits}"))
        })
        .unwrap_or_else(|| jid_user(&member.jid).to_string())
}

/// Rewrite chosen `@Name` tokens to `@user` and collect the JIDs that remain.
pub fn rewrite_chosen(text: &str, chosen: &[(String, String)]) -> (String, Vec<String>) {
    let mut ordered = chosen.to_vec();
    ordered.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
    ordered.dedup_by(|a, b| a.1 == b.1);

    let mut out = text.to_string();
    let mut mentions = Vec::new();
    for (label, jid) in ordered {
        if label.is_empty() {
            continue;
        }
        let token = format!("@{label}");
        if !contains_token(&out, &token) {
            continue;
        }
        let user = jid_user(&jid);
        out = replace_token(&out, &token, &format!("@{user}"));
        if !mentions.iter().any(|known| known == &jid) {
            mentions.push(jid);
        }
    }
    (out, mentions)
}

/// Retry path: a failed bubble kept the visible `@Name`, so match those names
/// against the roster the window still has.
pub fn rewrite_from_roster(text: &str, members: &[MentionCandidate]) -> (String, Vec<String>) {
    let chosen: Vec<(String, String)> = members
        .iter()
        .map(|member| (member.label.clone(), member.jid.clone()))
        .collect();
    rewrite_chosen(text, &chosen)
}

pub fn candidates_from_members(members: &[GroupMember]) -> Vec<MentionCandidate> {
    members
        .iter()
        .map(|member| MentionCandidate {
            jid: member.jid.clone(),
            label: member_label(member),
        })
        .collect()
}

/// The part of an address a mention is written with, without the device.
pub fn jid_user(jid: &str) -> &str {
    jid.split('@')
        .next()
        .unwrap_or(jid)
        .split([':', '.'])
        .next()
        .unwrap_or(jid)
}

fn contains_token(text: &str, token: &str) -> bool {
    token_ranges(text, token).next().is_some()
}

fn replace_token(text: &str, token: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    for range in token_ranges(text, token) {
        out.push_str(&text[rest..range.start]);
        out.push_str(replacement);
        rest = range.end;
    }
    out.push_str(&text[rest..]);
    out
}

fn token_ranges<'a>(
    text: &'a str,
    token: &'a str,
) -> impl Iterator<Item = std::ops::Range<usize>> + 'a {
    let mut from = 0;
    std::iter::from_fn(move || {
        while from < text.len() {
            let slice = &text[from..];
            let rel = slice.find(token)?;
            let start = from + rel;
            let end = start + token.len();
            from = end;
            let before_ok = start == 0
                || !text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|ch| ch.is_alphanumeric());
            let after_ok = end == text.len()
                || !text[end..]
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_alphanumeric());
            if before_ok && after_ok {
                return Some(start..end);
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsaved_member_is_offered_by_number() {
        let member = |jid: &str, phone: Option<&str>| GroupMember {
            jid: jid.into(),
            name: None,
            phone: phone.map(Into::into),
            is_admin: false,
            is_self: false,
        };
        let known = member("100200300@lid", Some("+15550001234"));
        assert_eq!(member_label(&known), "+15550001234");
        let addressed = member("15550005678@s.whatsapp.net", None);
        assert_eq!(member_label(&addressed), "+15550005678");
        let hidden = member("100200301@lid", None);
        assert_eq!(member_label(&hidden), "100200301");

        let offered = candidates_from_members(&[known, addressed, hidden]);
        assert_eq!(
            rewrite_from_roster("ask @+15550001234", &offered),
            (
                "ask @100200300".to_string(),
                vec!["100200300@lid".to_string()]
            )
        );
    }

    #[test]
    fn chosen_names_rewrite_to_user_parts() {
        let (wire, mentions) = rewrite_chosen(
            "see @Ana Silva and @Beto",
            &[
                ("Ana Silva".into(), "559900000002@s.whatsapp.net".into()),
                ("Beto".into(), "559900000003:12@s.whatsapp.net".into()),
            ],
        );
        assert_eq!(wire, "see @559900000002 and @559900000003");
        assert_eq!(
            mentions,
            vec![
                "559900000002@s.whatsapp.net".to_string(),
                "559900000003:12@s.whatsapp.net".to_string()
            ]
        );
    }

    #[test]
    fn a_deleted_choice_is_not_mentioned() {
        let (wire, mentions) = rewrite_chosen(
            "hello",
            &[("Ana".into(), "559900000002@s.whatsapp.net".into())],
        );
        assert_eq!(wire, "hello");
        assert!(mentions.is_empty());
    }
}
