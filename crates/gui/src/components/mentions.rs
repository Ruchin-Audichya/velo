//! Group `@` mentions in the composer.
//!
//! The picker inserts a visible `@Name`. On send those chosen names are
//! rewritten to `@user` and the member JIDs travel with the message, which is
//! what WhatsApp peers need to treat the token as a mention.

use velo_core::GroupMember;

/// One person the `@` picker can insert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    pub jid: String,
    pub label: String,
}

/// The `@query` the caret is sitting in, if the composer is naming someone.
pub fn mention_query(text: &str, cursor: usize) -> Option<(usize, String)> {
    let cursor = cursor.min(text.len());
    if !text.is_char_boundary(cursor) {
        return None;
    }
    let before = &text[..cursor];
    let at = before.rfind('@')?;
    if at > 0 {
        let prev = before[..at].chars().next_back()?;
        if prev.is_alphanumeric() {
            return None;
        }
    }
    let query = &before[at + 1..];
    if query.contains('\n') {
        return None;
    }
    Some((at, query.to_string()))
}

/// Members whose name or number matches `query`, excluding nobody the roster
/// listed: a group mention is of someone in the group.
pub fn matching_members(members: &[MentionCandidate], query: &str) -> Vec<MentionCandidate> {
    let needle = query.trim().to_lowercase();
    // A number is typed with whatever spacing its owner likes.
    let compact: String = needle.split_whitespace().collect();
    members
        .iter()
        .filter(|member| {
            needle.is_empty()
                || member.label.to_lowercase().contains(&needle)
                || (velo_core::is_phone_label(&member.label) && member.label.contains(&compact))
        })
        .take(8)
        .cloned()
        .collect()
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

fn jid_user(jid: &str) -> &str {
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
        assert_eq!(matching_members(&offered, "+1 555 000 1234").len(), 1);
        assert_eq!(
            rewrite_from_roster("ask @+15550001234", &offered),
            (
                "ask @100200300".to_string(),
                vec!["100200300@lid".to_string()]
            )
        );
    }

    #[test]
    fn an_at_after_a_letter_is_not_a_mention_query() {
        assert_eq!(mention_query("mail@host", 9), None);
        assert_eq!(mention_query("hi @An", 6), Some((3, "An".into())));
        assert_eq!(mention_query("@", 1), Some((0, String::new())));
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
