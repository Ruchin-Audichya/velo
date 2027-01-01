//! One searchable catalog for composing messages and choosing reactions.
use crate::i18n::TextKey;
use crate::theme::Metrics;
use gpui::{
    App, Entity, EntityInputHandler as _, Focusable as _, Window, div, prelude::*, uniform_list,
};
use gpui_component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants},
    input::InputState,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::OnceLock};

#[derive(serde::Deserialize)]
struct Emoji {
    emoji: String,
    name: String,
    #[serde(skip)]
    key: String,
    #[serde(skip)]
    tags: &'static str,
}

fn catalog() -> &'static [Emoji] {
    static TABLE: OnceLock<Vec<Emoji>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut items: Vec<Emoji> = serde_json::from_str(include_str!("../../assets/emoji.json"))
            .expect("bundled Unicode data");
        let keywords: HashMap<_, _> = include_str!("../../assets/emoji_keywords.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        for item in &mut items {
            item.tags = keywords
                .get(item.emoji.replace('\u{fe0f}', "").as_str())
                .copied()
                .unwrap_or_default();
            item.key = normalize(&item.name);
        }
        items
    })
}

/// All that the panel offers.
#[cfg(all(test, windows))]
pub(crate) fn every_emoji() -> impl Iterator<Item = &'static str> {
    catalog().iter().map(|item| item.emoji.as_str())
}

pub(super) fn glyph_index(text: &str) -> Option<usize> {
    static MAP: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    if text.is_ascii() || text.len() > 64 {
        return None;
    }
    MAP.get_or_init(|| {
        catalog()
            .iter()
            .enumerate()
            .map(|(i, e)| (e.emoji.as_str(), i))
            .collect()
    })
    .get(text)
    .copied()
}

/// As [`glyph_index`], whichever way the sender's keyboard wrote the marks
/// that ask for a picture: "❤" and "❤\u{fe0f}" are the same heart.
pub(super) fn glyph_index_in_any_style(text: &str) -> Option<usize> {
    const PICTURE: char = '\u{fe0f}';
    glyph_index(text).or_else(|| {
        let bare = text.replace(PICTURE, "");
        glyph_index(&bare)
            .or_else(|| {
                let first = bare.chars().next()?;
                let (first, rest) = bare.split_at(first.len_utf8());
                glyph_index(&format!("{first}{PICTURE}{rest}"))
            })
            .or_else(|| {
                // A joined emoji may have the mark in several places.
                bare.contains('\u{200d}').then_some(())?;
                catalog().iter().position(|item| {
                    item.emoji
                        .chars()
                        .filter(|c| *c != PICTURE)
                        .eq(bare.chars())
                })
            })
    })
}

/// `text` as the catalog spells it, when it is one emoji this can draw.
pub(crate) fn known(text: &str) -> Option<&'static str> {
    glyph_index(text).map(|index| catalog()[index].emoji.as_str())
}

// Group boundaries in the bundled Unicode keyboard order.
const GROUPS: [(&str, &str, usize); 12] = [
    ("All", "All", 0),
    ("Recent", "Recent", 0),
    ("Top", "Frequent", 0),
    ("🙂", "Faces", 0),
    ("👋", "People", 172),
    ("🐾", "Nature", 2602),
    ("🍎", "Food", 2763),
    ("🚲", "Travel", 2895),
    ("⚽", "Activities", 3116),
    ("💡", "Objects", 3201),
    ("🔣", "Symbols", 3469),
    ("🏁", "Flags", 3693),
];

/// What a shelf is called in the language of the window.
fn shelf_name(id: &str) -> &'static str {
    match id {
        "Recent" => crate::tr!(Recent),
        "Frequent" => crate::tr!(EmojiFrequent),
        "Faces" => crate::tr!(EmojiFaces),
        "People" => crate::tr!(EmojiPeople),
        "Nature" => crate::tr!(EmojiNature),
        "Food" => crate::tr!(EmojiFood),
        "Travel" => crate::tr!(EmojiTravel),
        "Activities" => crate::tr!(EmojiActivities),
        "Objects" => crate::tr!(EmojiObjects),
        "Symbols" => crate::tr!(EmojiSymbols),
        "Flags" => crate::tr!(EmojiFlags),
        _ => crate::tr!(All),
    }
}

/// A shelf asked for by its name in the window's language, by its own name.
fn asked_shelf(query: &str) -> Option<String> {
    let name = query.strip_prefix('#')?;
    GROUPS
        .iter()
        .find(|(_, id, _)| shelf_name(id) == name)
        .map(|(_, id, _)| format!("#{id}"))
}

#[derive(Default)]
struct History {
    // A session preference shared by the composer and the reaction picker.
    tone: usize,
    recent: Vec<(usize, u32)>,
    cached: Option<(String, Rc<Vec<usize>>)>,
}
thread_local! {static HISTORY:RefCell<History>=RefCell::new(saved::read());}

/// The recent ones and the skin tone, kept between runs. Emoji and counts, and
/// nothing of where they were used.
mod saved {
    use super::{History, glyph_at, glyph_index};

    #[derive(Default, serde::Serialize, serde::Deserialize)]
    #[serde(default)]
    struct Saved {
        tone: usize,
        recent: Vec<(String, u32)>,
    }

    fn file() -> Option<std::path::PathBuf> {
        // A test has no business in the person's own folder.
        if cfg!(test) {
            return None;
        }
        velo_ipc::data_dir().map(|dir| dir.join("emoji.json"))
    }

    pub(super) fn read() -> History {
        let saved: Saved = file()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        restored(saved)
    }

    fn restored(saved: Saved) -> History {
        History {
            tone: if saved.tone < super::TONES.len() {
                saved.tone
            } else {
                0
            },
            recent: saved
                .recent
                .into_iter()
                .filter_map(|(glyph, count)| Some((glyph_index(&glyph)?, count)))
                .take(128)
                .collect(),
            cached: None,
        }
    }

    pub(super) fn write(history: &History) {
        let Some(path) = file() else { return };
        if let Err(error) = std::fs::write(&path, as_json(history)) {
            log::warn!("The recent emoji were not kept: {error}");
        }
    }

    fn as_json(history: &History) -> Vec<u8> {
        let recent = history
            .recent
            .iter()
            .filter_map(|(index, count)| Some((glyph_at(*index)?.to_owned(), *count)))
            .collect();
        serde_json::to_vec(&Saved {
            tone: history.tone,
            recent,
        })
        .unwrap_or_default()
    }

    #[test]
    fn recent_emoji_come_back_and_strange_ones_do_not() {
        let at = glyph_index("🍕").unwrap();
        let history = History {
            tone: 2,
            recent: vec![(at, 4)],
            cached: None,
        };
        let back = restored(serde_json::from_slice(&as_json(&history)).unwrap());
        assert_eq!((back.tone, back.recent), (2, vec![(at, 4)]));
        let odd = restored(Saved {
            tone: 99,
            recent: vec![("hello".into(), 1)],
        });
        assert_eq!((odd.tone, odd.recent.len()), (0, 0));
    }
}

pub(crate) fn record(glyph: &str) {
    if let Some(index) = catalog().iter().position(|item| item.emoji == glyph) {
        HISTORY.with_borrow_mut(|h| {
            let count = h
                .recent
                .iter()
                .position(|(i, _)| *i == index)
                .map_or(0, |p| h.recent.remove(p).1);
            h.recent.insert(0, (index, count.saturating_add(1)));
            h.recent.truncate(128);
            h.cached = None;
            saved::write(h);
        });
    }
}

pub(crate) fn placeholder() -> &'static str {
    crate::tr!(EmojiMood)
}

// An exact conversational phrase gets a small ranked shortlist before
// ordinary name and CLDR matches. Keep catalog order for all other results.
const MOODS: &[(&str, &str)] = &[
    (
        "happy|yay|happiness|joy|joyful|cheerful|glad|khush|khushi|खुश|खुशी|feliz|alegria",
        "😄 😊 🥳 😁 😀 🤩",
    ),
    (
        "sad|sadness|low|down|upset|unhappy|udas|udaas|dukh|उदास|दुखी|triste|tristeza",
        "😢 😔 😞 🥺 😭 💔",
    ),
    (
        "depressed|depression|lonely|alone|akela|अकेला|sozinho|solidao",
        "😔 😞 🫂 💙 🥺",
    ),
    (
        "angry|anger|mad|furious|annoyed|irritated|rage|gussa|गुस्सा|raiva|bravo",
        "😡 😠 🤬 😤 💢",
    ),
    (
        "love|romantic|pyar|pyaar|प्यार|amor|te amo|in love",
        "❤️ 🥰 😍 😘 💕 🫶",
    ),
    (
        "heartbroken|breakup|broken heart|dil toota|saudade|miss you|i miss you",
        "💔 ❤️‍🩹 🥺 😭 🫂",
    ),
    (
        "nervous|anxious|anxiety|worried|stress|stressed|tension|चिंता|ansioso|ansiedade",
        "😰 😬 😟 🫨 😥",
    ),
    (
        "excited|hyped|excite|pumped|josh|उत्साहित|animado",
        "🤩 🥳 😆 🙌 🔥",
    ),
    (
        "lol|lmao|rofl|haha|funny|laugh|laughing|laughter|hasi|hansi|हंसी|kkkk|rsrs|risos",
        "😂 🤣 😆 😹",
    ),
    (
        "sleepy|tired|exhausted|burnout|neend|thak gaya|थका|नींद|sono|cansado",
        "😴 🥱 😪 🫩 😮‍💨",
    ),
    (
        "awkward|oops|embarrassed|shy|sharam|शर्म|vergonha",
        "😅 🫣 😳 🙈 🫠",
    ),
    (
        "thanks|thank you|grateful|namaste|shukriya|dhanyavad|धन्यवाद|नमस्ते|obrigado|obrigada",
        "🙏 🫶 💐 😊",
    ),
    ("sorry|apology|maaf|माफ|desculpa", "🥺 🙏 😔 🫂"),
    ("hug|hugs|comfort|support|jhappi|गले|abraco", "🫂 🤗 ❤️‍🩹"),
    ("confused|confusion|idk|huh|confuso|उलझन", "😕 🤔 🤷 🫤"),
    ("scared|afraid|fear|dar|डर|medo", "😱 😨 🫣 😰"),
    ("shocked|surprised|wow|omg|surpresa|हैरान", "😲 😮 🤯 😱"),
    ("bored|boredom|meh|tedio|बोर", "🥱 😑 😒 🙄"),
    ("proud|pride|garv|गर्व|orgulho", "🥹 😌 💪 👏"),
    (
        "peaceful|calm|relaxed|relieved|sukoon|शांति|calmo|paz",
        "😌 😮‍💨 🧘 🕊️",
    ),
    (
        "celebrate|celebration|celebrating|congrats|congratulations|badhai|बधाई|parabens",
        "🎉 🥳 🎊 👏 🥂",
    ),
    ("sick|ill|unwell|bimar|बीमार|doente", "🤒 🤧 🤢 😷"),
    ("hungry|bhook|भूख|fome", "😋 🤤 🍽️"),
    ("cool|awesome|mast|मस्त|legal", "😎 🔥 🤘"),
    ("cry|crying|rona|रोना|chorar", "😭 😢 🥲"),
    (
        "overwhelmed|breaking down|stressed out|pressure|दबाव|estresse|sobrecarregado",
        "🫫 😵‍💫 🫠 😩",
    ),
    ("relief|finally|sigh|rahat|राहत|alivio", "😮‍💨 😌 🙏"),
    ("jealous|envy|jalan|जलन|inveja", "😒 👀 💚"),
    (
        "surprised happy|happy tears|moved|emotional|emocionado|भावुक",
        "🥹 🥲 🫶",
    ),
    ("sarcasm|sarcastic|irony|ironia", "🙃 🙄 😏"),
    ("frustrated|frustration|fed up|irritado", "😤 😩 🤦 😫"),
    ("cute|adorable|fofo|pyara|प्यारा", "🥰 🥺 🤗 😍"),
];

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'ã' | 'â' | 'à' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'õ' | 'ô' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            _ => c,
        })
        .collect()
}

fn mood_match(lower: &str) -> Option<(&'static str, &'static str)> {
    let phrase = [
        "i am feeling ",
        "i'm feeling ",
        "i feel ",
        "feeling ",
        "i am ",
        "i'm ",
        "estou ",
        "to ",
    ]
    .iter()
    .find_map(|prefix| lower.strip_prefix(prefix))
    .unwrap_or(lower)
    .trim();
    let mut completion = None;
    for &(aliases, glyphs) in MOODS {
        for word in aliases.split('|') {
            if word == phrase {
                return Some((word, glyphs));
            }
            if completion.is_none() && phrase.chars().nth(1).is_some() && word.starts_with(phrase) {
                completion = Some((word, glyphs));
            }
        }
    }
    completion
}

fn search(data: &[Emoji], query: &str) -> Vec<usize> {
    let lower = normalize(query);
    let mut hits = Vec::new();
    if let Some((_, glyphs)) = mood_match(&lower) {
        for glyph in glyphs.split_whitespace() {
            if let Some(index) = data.iter().position(|item| item.emoji == glyph) {
                hits.push(index);
            }
        }
    }
    let ranked = hits.len();
    let words: Vec<_> = lower.split_whitespace().collect();
    for (index, item) in data.iter().enumerate() {
        if (item.emoji.contains(query)
            || words
                .iter()
                .all(|&word| item.key.contains(word) || item.tags.contains(word)))
            && !hits[..ranked].contains(&index)
        {
            hits.push(index);
        }
    }
    hits
}

/// The emoji for a name as it is typed, best first, as places in the catalog.
///
/// Stricter than [`search`]: only the start of a word counts, or `:la` would
/// offer every flag. Somebody's own emoji come before others that fit as well.
pub(crate) fn by_name(typed: &str, most: usize) -> Vec<usize> {
    let data = catalog();
    let typed = normalize(&typed.replace(['_', '-'], " "));
    let words: Vec<_> = typed.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mood = mood_match(&typed);
    // Half a word may be the start of another one: `:heart` is no heartbreak.
    let first_mood = if mood.is_some_and(|(word, _)| word == typed) {
        1
    } else {
        30
    };
    let mood: Vec<_> = mood
        .into_iter()
        .flat_map(|(_, glyphs)| glyphs.split_whitespace())
        .collect();
    HISTORY.with_borrow(|h| {
        let mut found: Vec<_> = data
            .iter()
            .enumerate()
            // Tones are chosen in the panel, not among the names.
            .filter(|(_, item)| {
                !item
                    .emoji
                    .contains(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c))
            })
            .filter_map(|(index, item)| {
                let in_name = |fits: fn(&str, &str) -> bool| {
                    words
                        .iter()
                        .all(|word| item.key.split([' ', '-', ':']).any(|w| fits(w, word)))
                };
                let tagged = |fits: fn(&str, &str) -> bool| {
                    words
                        .iter()
                        .all(|word| item.tags.split(' ').any(|w| fits(w, word)))
                };
                let same = |w: &str, word: &str| w == word;
                let starts = |w: &str, word: &str| w.starts_with(word);
                let in_mood = mood
                    .iter()
                    .position(|glyph| *glyph == item.emoji)
                    .map(|at| first_mood + at);
                // Among the names with the whole word the shortest is the
                // plain one: a red heart before a heart with an arrow.
                let (rank, long) = if item.key == typed {
                    (0, 0)
                } else if let Some(rank) = in_mood.filter(|rank| *rank < 20) {
                    (rank, 0)
                } else if in_name(same) {
                    (20, item.key.len())
                } else if let Some(rank) = in_mood {
                    (rank, 0)
                } else if in_name(starts) {
                    (40, 0)
                } else if tagged(same) {
                    (41, 0)
                } else if tagged(starts) {
                    (42, 0)
                } else {
                    return None;
                };
                let used = h.recent.iter().find(|(i, _)| *i == index);
                let used = std::cmp::Reverse(used.map_or(0, |(_, n)| *n));
                Some((rank, used, long, index))
            })
            .collect();
        found.sort_unstable();
        let mut ids: Vec<_> = found.into_iter().map(|(.., i)| i).take(most).collect();
        if h.tone != 0 {
            // The chosen tone stands in for the plain one it puts it before.
            for id in &mut ids {
                let mut one = vec![*id];
                prefer_tone(data, &mut one, h.tone);
                *id = one[0];
            }
        }
        ids
    })
}

pub(crate) fn glyph_at(index: usize) -> Option<&'static str> {
    catalog().get(index).map(|item| item.emoji.as_str())
}

const TONES: [(&str, TextKey); 6] = [
    ("👋", TextKey::ToneDefault),
    ("👋🏻", TextKey::ToneLight),
    ("👋🏼", TextKey::ToneMediumLight),
    ("👋🏽", TextKey::ToneMedium),
    ("👋🏾", TextKey::ToneMediumDark),
    ("👋🏿", TextKey::ToneDark),
];

// In Unicode keyboard order, the five individual variants follow their
// unmodified glyph. Check the sequence as well so an update cannot substitute
// a different gesture, or alter a mixed-tone couple or an explicit tone query.
fn prefer_tone(data: &[Emoji], ids: &mut Vec<usize>, tone: usize) {
    if tone == 0 {
        return;
    }
    let Some(modifier) = TONES.get(tone).and_then(|t| t.0.chars().nth(1)) else {
        return;
    };
    let mut shown = vec![false; data.len()];
    let mut ordered = Vec::with_capacity(ids.len());
    for &index in ids.iter() {
        if shown[index] {
            continue;
        }
        // Couples use a 5x5 matrix. Only the diagonal carries a single tone.
        for target in [index + tone, index + 1 + 6 * (tone - 1)] {
            if let Some(item) = data.get(target)
                && !shown[target]
                && item.emoji.contains(modifier)
                && item
                    .emoji
                    .chars()
                    .filter(|&c| c != modifier && c != '\u{fe0f}')
                    .eq(data[index].emoji.chars().filter(|&c| c != '\u{fe0f}'))
            {
                ordered.push(target);
                shown[target] = true;
                break;
            }
        }
        ordered.push(index);
        shown[index] = true;
    }
    *ids = ordered;
}

fn results(query: &str) -> Rc<Vec<usize>> {
    HISTORY.with_borrow_mut(|h| {
        if let Some((key, items)) = &h.cached
            && key == query
        {
            return items.clone();
        }
        let data = catalog();
        let mut ids: Vec<usize> = match query {
            "#Recent" | "#Frequent" => {
                let mut history = h.recent.clone();
                if query == "#Frequent" {
                    history.sort_by_key(|x| std::cmp::Reverse(x.1));
                }
                history.into_iter().map(|x| x.0).collect()
            }
            "" => (0..data.len()).collect(),
            _ => {
                if let Some(group) = GROUPS
                    .iter()
                    .position(|(_, name, _)| query.strip_prefix('#') == Some(*name))
                {
                    (GROUPS[group].2..GROUPS.get(group + 1).map_or(data.len(), |g| g.2)).collect()
                } else {
                    search(data, query)
                }
            }
        };
        if !matches!(query, "#Recent" | "#Frequent") {
            prefer_tone(data, &mut ids, h.tone);
        }
        let ids = Rc::new(ids);
        h.cached = Some((query.to_owned(), ids.clone()));
        ids
    })
}

#[derive(Default)]
struct Cursor {
    key: Option<(gpui::EntityId, String)>,
    index: Option<usize>,
    scroll: gpui::UniformListScrollHandle,
}
// Only one search box can have keyboard focus. Never retain the input entity.
thread_local! {static CURSOR:RefCell<Cursor>=RefCell::default();}
pub(crate) fn clear_session() {
    HISTORY.with_borrow_mut(|h| {
        *h = History::default();
        saved::write(h);
    });
    reset_cursor();
}

pub(crate) fn reset_cursor() {
    CURSOR.with_borrow_mut(|c| *c = Cursor::default());
}

/// The fewest columns a grid is drawn with, and what it starts from.
const MIN_COLUMNS: usize = 6;
const MAX_COLUMNS: usize = 18;

// How many columns each grid was last wide enough for. A grid learns its width
// only once it is laid out, so the first frame uses the minimum.
thread_local! {static COLUMNS:RefCell<Vec<(&'static str,usize)>>=const { RefCell::new(Vec::new()) };}

fn columns_of(id: &str) -> usize {
    COLUMNS.with_borrow(|all| {
        all.iter()
            .find(|(grid, _)| *grid == id)
            .map_or(MIN_COLUMNS, |(_, columns)| *columns)
    })
}

/// As many as fit side by side, so a wide panel holds more emoji rather than
/// the same six with gaps between them.
fn columns_for(width: gpui::Pixels, cell: gpui::Pixels) -> usize {
    ((width / cell) as usize).clamp(MIN_COLUMNS, MAX_COLUMNS)
}

/// Notes the panel's width, and draws again when it holds a different number.
fn measure(id: &'static str, cell: gpui::Pixels) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let columns = columns_for(bounds.size.width, cell);
            if columns != columns_of(id) {
                COLUMNS.with_borrow_mut(|all| {
                    all.retain(|(grid, _)| *grid != id);
                    all.push((id, columns));
                });
                window.request_animation_frame();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

fn step(key: &str, current: Option<usize>, len: usize, columns: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    let index = current.unwrap_or(0).min(last);
    match key {
        "down" => Some(current.map_or(0, |_| (index + columns).min(last))),
        "up" => Some(current.map_or(last, |_| index.saturating_sub(columns))),
        "left" if current.is_some() => Some(index.saturating_sub(1)),
        "right" if current.is_some() => Some((index + 1).min(last)),
        _ => None,
    }
}

fn shelf_icon(icon: impl Into<gpui_component::Icon>, metrics: Metrics) -> gpui::AnyElement {
    icon.into().size(metrics.scaled(16.)).into_any_element()
}

// A partial final row keeps the same column centers as a full one.
fn column(button: impl IntoElement, columns: usize) -> impl IntoElement {
    div()
        .w(gpui::relative(1.0 / columns as f32))
        .flex()
        .justify_center()
        .items_center()
        .child(button)
}

pub(crate) fn grid<
    F: Fn(&str, &mut Window, &mut App) + 'static,
    C: Fn(&mut Window, &mut App) + 'static,
>(
    id: &'static str,
    query: &str,
    search: Entity<InputState>,
    metrics: Metrics,
    cx: &App,
    select: F,
    close: C,
) -> impl IntoElement + use<F, C> {
    let query = query.trim();
    let ids = results(asked_shelf(query).as_deref().unwrap_or(query));
    let select = Rc::new(select);
    let cell = metrics.scaled(44.);
    let columns = columns_of(id);
    let (marked, handle) = CURSOR.with_borrow_mut(|cursor| {
        if !matches!(&cursor.key,Some((id,s)) if *id==search.entity_id() && s==query) {
            *cursor = Cursor {
                key: Some((search.entity_id(), query.to_owned())),
                ..Default::default()
            };
        }
        (
            cursor.index.and_then(|i| ids.get(i).copied()),
            cursor.scroll.clone(),
        )
    });
    let choices = ids.clone();
    let pick = select.clone();
    let field = search.clone();
    let close = Rc::new(close);
    let dismiss = close.clone();
    let mut panel = div()
        .relative()
        .child(measure(id, cell))
        .flex()
        .flex_col()
        .gap(metrics.space_xs())
        .capture_key_down(move |evt, window, cx| {
            let key = evt.keystroke.key.as_str();
            if !matches!(key, "enter" | "up" | "down" | "left" | "right" | "escape")
                || evt.keystroke.modifiers != gpui::Modifiers::default()
                || !field.read(cx).focus_handle(cx).is_focused(window)
                || field.update(cx, |state, cx| {
                    state.marked_text_range(window, cx).is_some()
                })
            {
                return;
            }
            let current = CURSOR.with_borrow(|c| c.index);
            match key {
                "escape" => dismiss(window, cx),
                "enter" => {
                    if let Some(&index) = choices.get(current.unwrap_or(0)) {
                        pick(&catalog()[index].emoji, window, cx);
                    }
                }
                _ => {
                    let Some(index) = step(key, current, choices.len(), columns) else {
                        return;
                    };
                    CURSOR.with_borrow_mut(|cursor| {
                        cursor.index = Some(index);
                        cursor
                            .scroll
                            .scroll_to_item(index / columns, gpui::ScrollStrategy::Center);
                    });
                    window.refresh();
                }
            }
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_sm())
                .child(
                    div()
                        .flex_1()
                        .child(crate::components::controls::search_field_on_page(
                            &search, cx,
                        )),
                )
                .child(
                    Button::new("emoji-close")
                        .icon(gpui_component::IconName::Close)
                        .ghost()
                        .on_click(move |_, window, cx| close(window, cx)),
                ),
        );
    {
        let mut bar = div().flex().w_full();
        for &(label, name, _) in &GROUPS {
            let value = if name == "All" {
                String::new()
            } else {
                format!("#{}", shelf_name(name))
            };
            let input = search.clone();
            bar = bar.child(column(
                Button::new(name)
                    .ghost()
                    .small()
                    .rounded_full()
                    .tooltip(shelf_name(name))
                    .accessibility_label(shelf_name(name))
                    .p_0()
                    .size(metrics.scaled(28.))
                    .child(match name {
                        "All" => shelf_icon(super::ProductIcon::Grid, metrics),
                        "Recent" => shelf_icon(super::ProductIcon::Clock, metrics),
                        "Frequent" => shelf_icon(gpui_component::IconName::Star, metrics),
                        _ => super::emoji_art::symbol(label, metrics.scaled(17.)),
                    })
                    .when(query == value, |b| b.bg(cx.theme().secondary))
                    .on_click(move |_, window, cx| {
                        input.update(cx, |state, cx| {
                            state.set_value(value.clone(), window, cx);
                            state.select_all(window, cx);
                        });
                        window.focus(&input.read(cx).focus_handle(cx), cx);
                    }),
                GROUPS.len(),
            ));
        }
        panel = panel.child(bar);
    }
    let tone = HISTORY.with_borrow(|h| h.tone);
    let mut tones = div()
        .flex()
        .w_full()
        .rounded_full()
        .bg(cx.theme().secondary.opacity(0.45));
    for (index, &(label, tip)) in TONES.iter().enumerate() {
        let field = search.clone();
        tones = tones.child(column(
            Button::new(("emoji-tone", index))
                .small()
                .ghost()
                .rounded_full()
                .tooltip(crate::i18n::Language::current().text(tip))
                .child(if label.is_ascii() {
                    label.into_any_element()
                } else {
                    super::emoji_art::symbol(label, metrics.text_title())
                })
                .when(tone == index, |el| el.bg(cx.theme().primary.opacity(0.22)))
                .on_click(move |_, window, cx| {
                    HISTORY.with_borrow_mut(|h| {
                        h.tone = index;
                        h.cached = None;
                        saved::write(h);
                    });
                    reset_cursor();
                    window.focus(&field.read(cx).focus_handle(cx), cx);
                    window.refresh();
                    cx.stop_propagation();
                }),
            columns,
        ));
    }
    panel = panel.child(tones);
    let normalized = normalize(query);
    if let Some((word, _)) = mood_match(&normalized)
        && word != normalized
        && word.starts_with(&normalized)
    {
        let input = search.clone();
        panel = panel.child(
            div().flex().child(
                Button::new("mood-suggestion")
                    .small()
                    .ghost()
                    .rounded_full()
                    .child(format!("↳ {word}"))
                    .on_click(move |_, window, cx| {
                        input.update(cx, |field, cx| field.set_value(word, window, cx));
                        window.focus(&input.read(cx).focus_handle(cx), cx);
                    }),
            ),
        );
    }
    if ids.is_empty() {
        return panel.child(
            div()
                .p(metrics.space_md())
                .text_color(cx.theme().muted_foreground)
                .child(crate::tr!(NoMatches)),
        );
    }
    let list = uniform_list(
        gpui::SharedString::from(format!("{id}-{query}")),
        ids.len().div_ceil(columns),
        move |range, _, cx| {
            range
                .map(|r| {
                    let mut row = div().flex().w_full().h(cell);
                    for &index in ids.iter().skip(r * columns).take(columns) {
                        let item = &catalog()[index];
                        let pick = select.clone();
                        row = row.child(column(
                            Button::new((id, index))
                                .ghost()
                                .rounded_full()
                                .size(cell)
                                .when(marked == Some(index), |button| {
                                    button.bg(cx.theme().primary.opacity(0.25))
                                })
                                .p_0()
                                .tooltip(item.name.clone())
                                .accessibility_label(item.name.clone())
                                .child(super::emoji_art::glyph(index, cell * 0.66))
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    pick(&item.emoji, window, cx);
                                }),
                            columns,
                        ));
                    }
                    row
                })
                .collect()
        },
    )
    .track_scroll(&handle)
    .h(cell * 5.)
    .w_full();
    // Fade only when changing shelves or tone. Normal typing is immediate.
    let shelf = if query.starts_with('#') { query } else { "" };
    if cx.reduce_motion() {
        return panel.child(list);
    }
    panel.child(crate::motion::pop_in(
        div().w_full().child(list),
        gpui::ElementId::Name(format!("{id}-shelf-{shelf}-{tone}").into()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wide_panel_holds_more_emoji_and_a_narrow_one_keeps_six() {
        let cell = gpui::px(40.);
        assert_eq!(columns_for(gpui::px(120.), cell), MIN_COLUMNS);
        assert_eq!(columns_for(gpui::px(419.), cell), 10);
        assert_eq!(columns_for(gpui::px(4000.), cell), MAX_COLUMNS);
    }

    #[test]
    fn a_typed_name_finds_its_emoji() {
        let found = |typed| -> Vec<&str> {
            let ids = by_name(typed, 24);
            ids.into_iter().filter_map(glyph_at).collect()
        };
        assert_eq!(found("laugh")[..4], ["😂", "🤣", "😆", "😹"]);
        assert_eq!(found("pizza")[0], "🍕");
        assert_eq!(found("heart")[0], "❤️", "the plain one, not a broken one");
        assert_eq!(found("thumbs_up")[0], "👍");
        assert!(found("la").iter().all(|glyph| *glyph != "🇵🇰"));
        assert!(found("thumbs").iter().all(|glyph| !glyph.contains('🏽')));
        assert!(found("zzzz").is_empty());
        HISTORY.with_borrow_mut(|h| h.tone = 3);
        let toned = found("thumbs_up");
        HISTORY.with_borrow_mut(|h| h.tone = 0);
        assert_eq!(toned[0], "👍🏽");
    }

    #[test]
    fn mood_and_language() {
        for (query, first) in [
            ("I feel sad", "😢"),
            ("sad", "😢"),
            ("laughing", "😂"),
            ("celebration", "🎉"),
            ("heartbroken", "💔"),
            ("crying", "😭"),
            ("love", "❤️"),
            ("hApPy", "😄"),
            ("gussa", "😡"),
            ("प्यार", "❤️"),
            ("saudade", "💔"),
            ("abraço", "🫂"),
            ("भारत", "🇮🇳"),
            ("borboleta monarca", "🫌"),
            ("प्रकाशस्तंभ", "🛙"),
            ("feeling low", "😢"),
        ] {
            assert_eq!(catalog()[results(query)[0]].emoji, first, "{query}");
        }
        for &(aliases, glyphs) in MOODS {
            let ids = results(aliases.split('|').next().unwrap());
            for (&index, expected) in ids.iter().zip(glyphs.split_whitespace()) {
                assert_eq!(catalog()[index].emoji, expected, "{aliases}");
            }
        }
        assert_eq!(
            catalog()
                .iter()
                .filter(|item| !item.tags.is_empty())
                .count(),
            3963
        );
    }

    #[test]
    fn tone_order_preserves_the_complete_pack_and_exact_choices() {
        let data = catalog();
        let mut ids: Vec<_> = (0..data.len()).collect();
        prefer_tone(data, &mut ids, 3);
        for (base, preferred) in [("👋", "👋🏽"), ("👩‍💻", "👩🏽‍💻"), ("🙏", "🙏🏽"), ("👭", "👭🏽")]
        {
            let at = ids.iter().position(|&i| data[i].emoji == base).unwrap();
            assert_eq!(data[ids[at - 1]].emoji, preferred);
        }
        ids.sort_unstable();
        assert!(ids.into_iter().eq(0..data.len()));
        let mut exact = search(data, "👍🏻");
        let original = exact.clone();
        prefer_tone(data, &mut exact, 4);
        assert_eq!(exact, original);
        assert_eq!(mood_match("khus").unwrap().0, "khush");
        assert_eq!(mood_match("feeling lone").unwrap().0, "lonely");
        assert_eq!(mood_match("happy tears").unwrap().0, "happy tears");
    }

    #[test]
    fn grid_keys() {
        assert_eq!(step("up", None, 0, 6), None);
        assert_eq!(step("left", None, 9, 6), None);
        assert_eq!(step("down", None, 9, 6), Some(0));
        assert_eq!(step("right", Some(0), 9, 6), Some(1));
        assert_eq!(step("down", Some(1), 9, 6), Some(7));
        assert_eq!(step("down", Some(7), 9, 6), Some(8));
        assert_eq!(step("up", Some(8), 9, 6), Some(2));
        assert_eq!(
            step("down", Some(1), 30, 12),
            Some(13),
            "a wide grid moves by its own row"
        );
    }

    #[test]
    fn search_cost() {
        let _ = catalog();
        let start = wacore::time::Instant::now();
        for _ in 0..20 {
            for q in [
                "joy",
                "h",
                "pyaar",
                "happy",
                "हंसी",
                "Brasil",
                "🇮🇳",
                "woman dark skin tone",
                "cute",
                "food",
            ] {
                std::hint::black_box(results(q));
            }
        }
        eprintln!("200 alternating emoji queries in {:?}", start.elapsed());
    }

    #[test]
    fn complete_grid_and_history() {
        let all = results("");
        assert_eq!(all.len(), 3963);
        let grouped: Vec<_> = GROUPS[3..]
            .iter()
            .flat_map(|g| results(&format!("#{}", g.1)).as_ref().clone())
            .collect();
        assert_eq!(grouped, *all);
        assert!(results("#Flags").contains(&3962));
        assert!(!results("woman dark skin tone").is_empty());
        assert!(!results("👩‍💻").is_empty());
        for s in ["🙂", "🙂", "👋"] {
            record(s);
        }
        assert_eq!(catalog()[results("#Frequent")[0]].emoji, "🙂");
        assert_eq!(catalog()[results("#Recent")[0]].emoji, "👋");
        clear_session();
        assert!(results("#Recent").is_empty());
        assert!(results("#Frequent").is_empty());
    }
}
