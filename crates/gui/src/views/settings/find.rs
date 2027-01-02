//! Searching Settings, and pointing at what was found.
//!
//! An entry names a setting by the very words its page shows, in the language
//! in use, plus the English words somebody may type instead. Choosing one
//! opens the page, brings the row into view and marks it for a moment.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, Div, Global, IntoElement as _, ParentElement as _,
    ScrollHandle, Styled as _, div, point,
};
use gpui_component::{ActiveTheme as _, ElementExt as _};

use crate::app::SettingsSection;
use crate::app::SettingsSection as S;
use crate::labs::Trial;
use crate::theme::Metrics;

/// How long a found setting stays marked.
const MARKED: Duration = Duration::from_millis(1800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub section: SettingsSection,
    /// The setting's own title, or `None` for the page itself.
    pub title: Option<&'static str>,
}

/// Every setting that can be searched for: its page, its title and the other
/// words for it.
fn entries() -> Vec<(S, &'static str, &'static str)> {
    use crate::tr;
    let mut entries = vec![
        (
            S::General,
            tr!(StartAtSignIn),
            "startup login autostart boot launch",
        ),
        (S::General, tr!(OpenWindowAtSignIn), "startup login window"),
        (
            S::General,
            tr!(SidebarLabels),
            "rail navigation icons names menu",
        ),
        (
            S::Account,
            tr!(Accounts),
            "add account switch rename remove number link qr",
        ),
        (
            S::Appearance,
            tr!(ThemePreset),
            "colour color dark light mode theme",
        ),
        (S::Appearance, tr!(AccentColour), "color highlight tint"),
        (
            S::Appearance,
            tr!(ChatWallpaper),
            "background picture doodle",
        ),
        (
            S::Appearance,
            tr!(WindowMaterialTitle),
            "mica acrylic glass blur transparent",
        ),
        (
            S::Language,
            tr!(Language),
            "hindi arabic french spanish polish polski translate locale",
        ),
        (
            S::Language,
            tr!(BaseFontSize),
            "zoom scale text bigger smaller font",
        ),
        (S::Language, tr!(MotionTitle), "animation reduce motion"),
        (
            S::Language,
            tr!(ReduceTransparency),
            "glass blur opaque contrast",
        ),
        (S::Chats, tr!(MessageTextSize), "font bigger smaller read"),
        (S::Chats, tr!(Density), "spacing compact comfortable rows"),
        (
            S::Chats,
            tr!(QuickReactions),
            "emoji react favourites favorites",
        ),
        (S::Chats, tr!(LabsQuick), "shortcuts templates canned slash"),
        (S::Chats, tr!(LabsReminders), "remind me later"),
        (
            S::Chats,
            tr!(LabsScheduled),
            "send later schedule automation",
        ),
        (
            S::Notifications,
            tr!(MessageSounds),
            "chime tone alert mute ringtone",
        ),
        (
            S::Privacy,
            tr!(HelpImproveSwitch),
            "diagnostics report problem crash telemetry",
        ),
        (S::Notifications, tr!(SoundVolume), "loud quiet chime"),
        (
            S::Notifications,
            tr!(SoundVoice),
            "sound tone soft glass pluck drop",
        ),
        (
            S::Notifications,
            tr!(TestNotification),
            "alert check pop-up banner",
        ),
        (S::AudioVideo, tr!(Microphone), "mic input headset"),
        (S::AudioVideo, tr!(Speaker), "output headphones audio"),
        (S::AudioVideo, tr!(Camera), "webcam video call"),
        (
            S::AudioVideo,
            tr!(VoiceTyping),
            "dictation speech transcribe model",
        ),
        (
            S::Storage,
            tr!(AutoDownloadMedia),
            "photos videos documents save automatically",
        ),
        (S::Storage, tr!(OnDisk), "space size database"),
        (S::Storage, tr!(MediaCache), "clear free space delete"),
        (S::Privacy, tr!(Encryption), "end-to-end keys security"),
        (S::Privacy, tr!(LinkPreviewsWhileTyping), "url website card"),
        (
            S::Privacy,
            tr!(StartOver),
            "log out unlink pair again erase reset",
        ),
        (
            S::Shortcuts,
            tr!(SettingsShortcuts),
            "hotkeys keys ctrl command",
        ),
        (S::Labs, tr!(LabsRead), "ghost blue ticks privacy"),
        (S::Labs, tr!(LabsOnline), "ghost presence invisible"),
        (S::Labs, tr!(LabsLast), "ghost last seen"),
        (S::Labs, tr!(LabsTyping), "ghost typing recording"),
        (S::Labs, tr!(LabsView), "deleted messages recall"),
        (S::Labs, tr!(LabsFocus), "do not disturb silence dnd"),
        (S::Labs, tr!(LabsQuiet), "do not disturb night dnd schedule"),
        (S::Labs, tr!(LabsPlugins), "add-ons extensions"),
        (S::About, tr!(ReportABug), "problem issue help feedback"),
        (
            S::About,
            tr!(SupportVelo),
            "donate sponsor thanks funding buy me a coffee upi",
        ),
        (
            S::About,
            tr!(ContributorsTitle),
            "credits people maker author",
        ),
        (S::Advanced, tr!(LogLevel), "logs diagnostics debug trace"),
        (
            S::Advanced,
            tr!(ThemeFile),
            "json export import custom theme",
        ),
    ];
    entries.extend(
        Trial::ALL
            .into_iter()
            .filter(|trial| trial.offered())
            .map(|trial| {
                (
                    S::Labs,
                    super::labs::trial_text(trial).0,
                    "new try experiment",
                )
            }),
    );
    if crate::updates::SUPPORTED {
        entries.extend([
            (
                S::Updates,
                tr!(SettingsUpdates),
                "upgrade new version release",
            ),
            (S::Updates, tr!(UpdateChecks), "automatic automatically"),
            (
                S::Updates,
                if crate::updates::installs_by_itself() {
                    tr!(UpdateByItself)
                } else {
                    tr!(UpdateDownloads)
                },
                "automatic automatically",
            ),
        ]);
    }
    if S::Developer.offered() {
        entries.push((
            S::Developer,
            S::Developer.label(),
            "mcp qa testing assistant codex claude opencode",
        ));
    }
    if crate::winter::season() {
        entries.push((
            S::Appearance,
            tr!(WinterSnow),
            "snow holiday christmas new year taskbar festive flakes",
        ));
    }
    entries
}

/// What `query` finds, the best first. Nothing for an empty one.
pub fn search(query: &str) -> Vec<Found> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    // How well a title answers: it starts with what was typed, a word of it
    // does, it has it somewhere, or only one of the other words for it does.
    let rank = |title: &str, other: &str| {
        let title = title.to_lowercase();
        let all = format!("{title} {}", other.to_lowercase());
        words.iter().all(|word| all.contains(word)).then(|| {
            if title.starts_with(&query) {
                0
            } else if title
                .split_whitespace()
                .any(|word| word.starts_with(&query))
            {
                1
            } else if title.contains(&query) {
                2
            } else {
                3
            }
        })
    };
    let entries = entries();
    let pages = SettingsSection::all().filter_map(|section| {
        let found = Found {
            section,
            title: None,
        };
        // The id is the page's English name, and an entry under the page's
        // own title holds the other words for it.
        let own = entries
            .iter()
            .find(|(_, title, _)| *title == section.label())
            .map_or("", |(_, _, other)| other);
        rank(section.label(), &format!("{} {own}", section.id())).map(|rank| (rank, found))
    });
    let settings = entries.iter().filter_map(|&(section, title, other)| {
        let found = Found {
            section,
            title: Some(title),
        };
        // A page is a result of its own, so its name does not bring its rows.
        (title != section.label())
            .then(|| rank(title, other))
            .flatten()
            .map(|rank| (rank, found))
    });
    let mut found: Vec<_> = pages.chain(settings).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, found)| found).collect()
}

/// The setting to mark, by its title, until another page is opened.
struct Spotlight {
    title: &'static str,
    scroll: ScrollHandle,
    /// Whether the page has been scrolled to it.
    reached: Rc<Cell<bool>>,
}

impl Global for Spotlight {}

pub fn point_at(title: &'static str, scroll: ScrollHandle, cx: &mut App) {
    cx.set_global(Spotlight {
        title,
        scroll,
        reached: Rc::default(),
    });
}

pub fn forget(cx: &mut App) {
    if cx.has_global::<Spotlight>() {
        cx.remove_global::<Spotlight>();
    }
}

/// `row`, marked if it is the setting that was looked for.
pub fn lit(row: Div, title: &'static str, metrics: Metrics, cx: &App) -> Div {
    let Some(spotlight) = cx
        .try_global::<Spotlight>()
        .filter(|spotlight| spotlight.title == title)
    else {
        return row;
    };
    let scroll = spotlight.scroll.clone();
    let reached = spotlight.reached.clone();
    let tint = cx.theme().primary;
    let mark = div()
        .absolute()
        .inset_0()
        .rounded(metrics.radius_md())
        .bg(tint.opacity(0.16));
    let still = cx.reduce_motion() || crate::motion::level() == crate::motion::MotionLevel::Off;
    let mark = if still {
        // Nothing fades, so the mark stays for as long as the page does.
        mark.into_any_element()
    } else {
        mark.with_animation(title, Animation::new(MARKED), |mark, t| {
            mark.opacity(1. - ((t - 0.5) * 2.).max(0.))
        })
        .into_any_element()
    };
    row.relative()
        .on_prepaint(move |bounds, window, _| {
            if reached.get() {
                return;
            }
            let page = scroll.bounds();
            if page.size.height <= gpui::px(0.) {
                // The page has not been laid out yet.
                window.request_animation_frame();
                return;
            }
            reached.set(true);
            // A quarter down the page, where the eye already is, and not past
            // either end of it.
            let above = bounds.top() - page.top() - page.size.height * 0.25;
            let offset = scroll.offset();
            let y = (offset.y - above).clamp(-scroll.max_offset().y, gpui::px(0.));
            if y != offset.y {
                scroll.set_offset(point(offset.x, y));
                window.request_animation_frame();
            }
        })
        .child(mark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    fn titles(query: &str) -> Vec<Found> {
        search(query)
    }

    #[test]
    fn developer_tools_are_hidden_on_a_normal_launch() {
        assert!(!SettingsSection::Developer.offered());
        assert!(search("mcp").is_empty());
    }

    #[test]
    fn a_setting_is_found_by_its_title_and_by_other_words_for_it() {
        assert!(titles("").is_empty() && titles("   ").is_empty());
        assert!(titles("zzzz").is_empty());
        for (query, section) in [
            ("wallpaper", S::Appearance),
            ("ringtone", S::Notifications),
            ("dictation", S::AudioVideo),
            ("blue ticks", S::Labs),
            ("donate", S::About),
            ("json", S::Advanced),
        ] {
            assert_eq!(titles(query)[0].section, section, "{query}");
        }
    }

    #[test]
    fn a_page_comes_before_the_rows_that_only_mention_it() {
        let found = titles("priv");
        assert_eq!(
            found[0],
            Found {
                section: S::Privacy,
                title: None
            }
        );
    }

    #[test]
    fn titles_are_searched_in_the_language_shown_and_in_english() {
        Language::Portuguese.activate();
        let title = crate::tr!(MediaCache);
        assert_eq!(titles(title)[0].title, Some(title));
        assert_eq!(titles("free space")[0].section, S::Storage);
        Language::English.activate();
    }
}
