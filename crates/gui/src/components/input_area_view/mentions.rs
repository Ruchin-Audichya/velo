use super::*;
use crate::components::{jid_user, member_label};
use gpui_component::input::{InlineToken, InputContent};
use std::collections::HashMap;
use std::ops::Range;
use velo_core::{GroupMember, GroupRoster, OutgoingMentions};

/// The most people the picker lists at once. It draws every row it holds, and
/// a community can have thousands of members.
const MAX_MATCHES: usize = 50;
/// The most rows its height shows, a cut one at either end included.
const ROWS_IN_SIGHT: usize = 8;

gpui::actions!(velo, [NextMention, PreviousMention]);

pub(super) fn init_bindings(cx: &mut App) {
    let context = Some("MentionPicker > Input");
    cx.bind_keys([
        gpui::KeyBinding::new("down", NextMention, context),
        gpui::KeyBinding::new("up", PreviousMention, context),
    ]);
}

#[derive(Default)]
pub(super) struct Picker {
    group: Option<String>,
    members: Vec<GroupMember>,
    matches: Vec<InlineToken>,
    selected: usize,
    scroll: gpui::ScrollHandle,
    /// The people in sight, as the app last heard, and the avatar cache keys
    /// it answered with.
    in_sight: Vec<String>,
    pictures: HashMap<String, String>,
}

impl Picker {
    pub(super) fn visible(&self) -> bool {
        !self.matches.is_empty()
    }

    fn people_in_sight(&self) -> Vec<String> {
        self.matches
            .iter()
            .skip(self.scroll.top_item())
            .take(ROWS_IN_SIGHT)
            .map(|token| token.id().as_str())
            .filter(|id| *id != "@all")
            .map(str::to_owned)
            .collect()
    }

    fn can_mention_all(&self) -> bool {
        self.group.is_some()
            && (self.members.len() <= 32 || self.members.iter().any(|m| m.is_self && m.is_admin))
    }

    fn allows(&self, id: &str) -> bool {
        if id == "@all" {
            self.can_mention_all()
        } else {
            self.group.is_some() && self.members.iter().any(|m| !m.is_self && m.jid == id)
        }
    }

    fn search(&self, query: &str) -> Vec<InlineToken> {
        let query = query.to_lowercase();
        // A number is typed with whatever spacing its owner likes.
        let compact: String = query.split_whitespace().collect();
        let mut matches = Vec::new();
        if self.can_mention_all() && "all".starts_with(&query) {
            matches.push(InlineToken::new("@all", "@all"));
        }
        // Names that start with what was typed come first: "@an" is far more
        // often Ana than Johanna.
        let mut people: Vec<_> = self
            .members
            .iter()
            .filter(|m| !m.is_self)
            .filter_map(|member| {
                let name = member_label(member);
                let lower = name.to_lowercase();
                let rank = if lower.starts_with(&query) {
                    0
                } else if lower.split_whitespace().any(|w| w.starts_with(&query)) {
                    1
                } else if lower.contains(&query)
                    || (!compact.is_empty()
                        && velo_core::is_phone_label(&name)
                        && name.contains(&compact))
                {
                    2
                } else {
                    return None;
                };
                Some((rank, lower, member.jid.clone(), name))
            })
            .collect();
        people.sort();
        matches.extend(
            people
                .into_iter()
                .take(MAX_MATCHES)
                .map(|(_, _, jid, name)| InlineToken::new(jid, format!("@{name}"))),
        );
        matches
    }

    fn encode(&self, content: &InputContent, text: &mut String) -> OutgoingMentions {
        let mut targets = OutgoingMentions::default();
        if text.as_str() != content.text().as_str() {
            return targets;
        }
        for span in content.tokens().iter().rev() {
            let id = span.token().id().as_str();
            if !self.allows(id) {
                continue;
            }
            if id == "@all" {
                targets.everyone = true;
            } else {
                text.replace_range(span.range(), &format!("@{}", jid_user(id)));
                if !targets.members.iter().any(|jid| jid == id) {
                    targets.members.push(id.to_owned());
                }
            }
        }
        targets
    }
}

fn trigger(text: &str, cursor: usize) -> Option<Range<usize>> {
    let prefix = text.get(..cursor)?;
    let start = prefix.rfind('@')?;
    if prefix[..start].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '@'))
        // Spaces stay part of the query, so a full name can be typed out.
        // Nobody being called that is what closes the picker.
        || prefix[start + 1..].contains('\n')
        || prefix[start + 1..].starts_with(' ')
    {
        return None;
    }
    Some(start..cursor)
}

impl InputAreaView {
    pub(crate) fn set_mention_group(
        &mut self,
        group: Option<&str>,
        roster: Option<&GroupRoster>,
        cx: &mut Context<Self>,
    ) {
        let members = group
            .and(roster)
            .map_or(&[][..], |roster| roster.members.as_slice());
        if self.mentions.group.as_deref() != group || self.mentions.members != members {
            self.dismiss_mentions(cx);
            self.mentions.group = group.map(str::to_owned);
            self.mentions.members = members.to_vec();
        }
    }

    /// Whose pictures the open list needs.
    pub(crate) fn mentions_in_sight(&self) -> &[String] {
        &self.mentions.in_sight
    }

    pub(crate) fn set_mention_pictures(
        &mut self,
        pictures: HashMap<String, String>,
        cx: &mut Context<Self>,
    ) {
        if self.mentions.pictures != pictures {
            self.mentions.pictures = pictures;
            cx.notify();
        }
    }

    pub(super) fn dismiss_mentions(&mut self, cx: &mut Context<Self>) {
        if self.mentions.visible() {
            self.mentions.matches.clear();
            self.mentions.in_sight.clear();
            cx.notify();
        }
    }

    fn mention_range(&self, cx: &App) -> Option<Range<usize>> {
        let field = self.input.read(cx);
        if self.editing || self.mentions.group.is_none() || !field.selected_range().is_empty() {
            return None;
        }
        let range = trigger(&field.text().to_string(), field.cursor())?;
        if field
            .tokens()
            .iter()
            .any(|s| s.range().contains(&range.start))
        {
            return None;
        }
        Some(range)
    }

    pub(super) fn refresh_mentions(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.mention_range(cx) else {
            self.dismiss_mentions(cx);
            return;
        };
        let text = self.input.read(cx).text().to_string();
        self.mentions.matches = self.mentions.search(&text[range.start + 1..range.end]);
        self.mentions.selected = 0;
        self.mentions.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn move_mention(&mut self, forward: bool, cx: &mut Context<Self>) {
        let picker = &mut self.mentions;
        let len = picker.matches.len();
        if len == 0 {
            return;
        }
        let step = if forward { 1 } else { len - 1 };
        picker.selected = (picker.selected + step) % len;
        picker.scroll.scroll_to_item(picker.selected);
        cx.notify();
    }

    pub(super) fn accept_mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_mention(self.mentions.selected, window, cx);
    }

    fn pick_mention(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.mentions.matches.get(index).cloned();
        self.dismiss_mentions(cx);
        let (Some(token), Some(range)) = (token, self.mention_range(cx)) else {
            return;
        };
        self.input.update(cx, |field, cx| {
            if field
                .replace_range_with_token(range, token, window, cx)
                .is_ok()
            {
                field.replace_text_in_range(None, " ", window, cx);
            }
        });
        window.focus(&self.focus_handle(cx), cx);
    }

    pub(super) fn encode_mentions(&self, text: &mut String, cx: &App) -> OutgoingMentions {
        self.mentions.encode(&self.input.read(cx).content(), text)
    }

    pub(super) fn with_mention_picker(
        &self,
        el: gpui::Div,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let in_sight = self.mentions.people_in_sight();
        if in_sight != self.mentions.in_sight {
            let entity = cx.entity();
            cx.defer(move |cx| {
                entity.update(cx, |view, cx| {
                    view.mentions.in_sight = in_sight;
                    cx.emit(InputAreaEvent::MentionsInSight);
                });
            });
        }
        let hover = cx.theme().secondary;
        let primary = cx.theme().primary;
        let rows = self.mentions.matches.iter().enumerate().map(|(i, token)| {
            let entity = cx.entity();
            let everyone = token.id().as_str() == "@all";
            let avatar = crate::components::Avatar::new(
                token.id().clone(),
                token.label(),
                metrics.avatar_inline(),
            )
            .group(everyone)
            .picture(
                self.mentions.pictures.get(token.id().as_str()).cloned(),
                None,
            )
            .on(cx.theme().popover);
            div()
                .id(("mention", i))
                .flex()
                .items_center()
                .gap(metrics.space_sm())
                .flex_shrink_0()
                .px(metrics.space_md())
                .py(metrics.space_xs())
                .rounded(metrics.radius_md())
                .cursor_pointer()
                .when(i == self.mentions.selected, |row| row.bg(hover))
                .hover(move |row| row.bg(hover))
                .when(everyone, |row| row.text_color(primary))
                .child(avatar)
                .child(div().truncate().child(token.label().clone()))
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    entity.update(cx, |view, cx| view.pick_mention(i, window, cx));
                })
        });
        let popup = div()
            .absolute()
            .bottom(gpui::relative(1.))
            .left(metrics.space_md())
            .mb(metrics.space_xs())
            .w(metrics.scaled(300.))
            .max_w_full()
            .flex()
            .flex_col()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(metrics.radius_lg())
            .shadow_lg()
            .p(metrics.space_xs())
            .occlude()
            .child(
                div()
                    .px(metrics.space_md())
                    .py(metrics.space_xs())
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(MentionSomeone)),
            )
            .child(
                div()
                    .id("group-mentions")
                    .flex()
                    .flex_col()
                    .max_h(metrics.scaled(240.))
                    .track_scroll(&self.mentions.scroll)
                    .overflow_y_scroll()
                    .children(rows),
            );
        let entity = cx.entity();
        el.relative()
            .child(popup)
            .on_action(cx.listener(|view, _: &NextMention, _, cx| {
                view.move_mention(true, cx);
            }))
            .on_action(cx.listener(|view, _: &PreviousMention, _, cx| {
                view.move_mention(false, cx);
            }))
            .capture_key_down(move |event, window, cx| {
                let key = event.keystroke.key.as_str();
                if event.keystroke.modifiers != gpui::Modifiers::default() {
                    return;
                }
                entity.update(cx, |view, cx| {
                    if !view.mentions.visible() {
                        return;
                    }
                    match key {
                        "escape" => view.dismiss_mentions(cx),
                        "tab" => view.accept_mention(window, cx),
                        "left" | "right" | "home" | "end" => {
                            view.dismiss_mentions(cx);
                            return;
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                    window.prevent_default();
                });
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(size: usize) -> Picker {
        Picker {
            group: Some("123@g.us".into()),
            members: (0..size)
                .map(|i| GroupMember {
                    jid: format!("{i}@lid"),
                    name: Some(format!("Yug {i}")),
                    phone: None,
                    is_self: i == 0,
                    is_admin: false,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn trigger_uses_the_cursor_and_ignores_email() {
        assert_eq!(trigger("hi @yu later", 6), Some(3..6));
        assert_eq!(trigger("🙂 @", 6), Some(5..6));
        assert_eq!(trigger("a@b", 3), None);
        assert_eq!(trigger("@yu ", 4), Some(0..4));
        assert_eq!(trigger("@ yu", 4), None);
        assert_eq!(trigger("@yu\nhi", 6), None);
    }

    #[test]
    fn filters_members_and_checks_the_admin_boundary() {
        let mut picker = group(32);
        assert_eq!(picker.search("yU").len(), 31);
        assert!(picker.search("yug ").len() == 31);
        assert!(picker.search("hello ").is_empty());
        assert_eq!(picker.search("all").len(), 1);
        picker = group(33);
        assert!(picker.search("all").is_empty());
        assert!(!picker.allows("@all"));
        picker.members[0].is_admin = true;
        assert!(picker.allows("@all"));
        assert_eq!(picker.search("all").len(), 1);
    }

    #[test]
    fn only_selected_tokens_notify_even_with_identical_display_names() {
        let mut picker = group(3);
        let mut text = String::from("@Yu @Yu @Yu @all");
        let content = InputContent::new(text.clone())
            .with_token(0..3, InlineToken::new("1@lid", "@Yu"))
            .unwrap()
            .with_token(4..7, InlineToken::new("2@lid", "@Yu"))
            .unwrap()
            .with_token(12..16, InlineToken::new("@all", "@all"))
            .unwrap();
        let targets = picker.encode(&content, &mut text);
        assert_eq!(text, "@1 @2 @Yu @all");
        assert!(targets.everyone);
        assert_eq!(targets.members.len(), 2);
        picker.members.pop();
        let mut text = content.text().to_string();
        assert_eq!(picker.encode(&content, &mut text).members, ["1@lid"]);
        assert_eq!(text, "@1 @Yu @Yu @all");
    }
}
