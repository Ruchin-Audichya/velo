//! What a background banner says about a message that is for this account.
//!
//! The window has a catalog for all of its text. A banner raised while no
//! window is open has only these two sentences to translate, and the menu of
//! the icon beside the clock six words, so they are kept here, and match the
//! window's word for word.

use std::path::PathBuf;

use velo_core::{ChatMessage, ForMe};

/// The body of the banner for `message`.
///
/// Reads the language only for a message that needs a sentence of its own.
pub(crate) fn body(message: &ChatMessage, sender_name: Option<&str>) -> String {
    let text = message.preview_text();
    let Some(kind) = message.for_me else {
        return text;
    };
    let label = message.author_label();
    let name = sender_name.unwrap_or(&label);
    sentence(kind, &language().unwrap_or_default(), name, &text)
}

fn sentence(kind: ForMe, language: &str, name: &str, text: &str) -> String {
    match (kind, language) {
        (ForMe::Mention, "pt") => format!("{name} mencionou você: {text}"),
        (ForMe::Mention, "hi") => format!("{name} ने आपका ज़िक्र किया: {text}"),
        (ForMe::Mention, "ar") => format!("أشار إليك {name}: {text}"),
        (ForMe::Mention, "fr") => format!("{name} vous a mentionné : {text}"),
        (ForMe::Mention, "it") => format!("{name} ti ha menzionato: {text}"),
        (ForMe::Mention, "es") => format!("{name} te mencionó: {text}"),
        (ForMe::Mention, "de") => format!("{name} hat dich erwähnt: {text}"),
        (ForMe::Mention, "ja") => format!("{name}さんがあなたをメンションしました: {text}"),
        (ForMe::Mention, "zh") => format!("{name} 提到了你：{text}"),
        (ForMe::Mention, "pl") => format!("{name} wspomina o Tobie: {text}"),
        (ForMe::Mention, "id") => format!("{name} menyebut Anda: {text}"),
        (ForMe::Mention, _) => format!("{name} mentioned you: {text}"),
        (ForMe::Reply, "pt") => format!("{name} respondeu a você: {text}"),
        (ForMe::Reply, "hi") => format!("{name} ने आपको जवाब दिया: {text}"),
        (ForMe::Reply, "ar") => format!("ردّ عليك {name}: {text}"),
        (ForMe::Reply, "fr") => format!("{name} vous a répondu : {text}"),
        (ForMe::Reply, "it") => format!("{name} ti ha risposto: {text}"),
        (ForMe::Reply, "es") => format!("{name} te respondió: {text}"),
        (ForMe::Reply, "de") => format!("{name} hat dir geantwortet: {text}"),
        (ForMe::Reply, "ja") => format!("{name}さんがあなたに返信しました: {text}"),
        (ForMe::Reply, "zh") => format!("{name} 回复了你：{text}"),
        (ForMe::Reply, "pl") => format!("{name} odpowiada Ci: {text}"),
        (ForMe::Reply, "id") => format!("{name} membalas Anda: {text}"),
        (ForMe::Reply, _) => format!("{name} replied to you: {text}"),
    }
}

/// What the menu of the icon beside the clock says.
pub(crate) struct MenuWords {
    pub open: &'static str,
    pub hide: &'static str,
    pub quit: &'static str,
    /// Named in the order of `super::DESTINATIONS`.
    pub places: [&'static str; 3],
}

pub(crate) fn menu() -> MenuWords {
    menu_in(&language().unwrap_or_default())
}

fn menu_in(language: &str) -> MenuWords {
    let [open, hide, quit, chats, calls, status] = match language {
        "pt" => [
            "Abrir",
            "Ocultar",
            "Sair",
            "Conversas",
            "Ligações",
            "Status",
        ],
        "hi" => ["खोलें", "छिपाएँ", "बंद करें", "चैट", "कॉल", "स्टेटस"],
        "ar" => ["فتح", "إخفاء", "إنهاء", "الدردشات", "المكالمات", "الحالة"],
        "fr" => [
            "Ouvrir",
            "Masquer",
            "Quitter",
            "Discussions",
            "Appels",
            "Statuts",
        ],
        "it" => ["Apri", "Nascondi", "Esci", "Chat", "Chiamate", "Stato"],
        "es" => ["Abrir", "Ocultar", "Salir", "Chats", "Llamadas", "Estados"],
        "de" => [
            "Öffnen",
            "Ausblenden",
            "Beenden",
            "Chats",
            "Anrufe",
            "Status",
        ],
        "ja" => ["開く", "隠す", "終了", "チャット", "通話", "ステータス"],
        "zh" => ["打开", "隐藏", "退出", "聊天", "通话", "动态"],
        "pl" => [
            "Otwórz",
            "Ukryj",
            "Zakończ",
            "Czaty",
            "Połączenia",
            "Status",
        ],
        "id" => [
            "Buka",
            "Sembunyikan",
            "Keluar",
            "Percakapan",
            "Panggilan",
            "Status",
        ],
        _ => ["Open", "Hide", "Quit", "Chats", "Calls", "Status"],
    };
    MenuWords {
        open,
        hide,
        quit,
        places: [chats, calls, status],
    }
}

/// The language chosen in the window, from the settings file it keeps, or the
/// computer's when nobody chose one: only its first part, such as `pt`.
fn language() -> Option<String> {
    let chosen = settings_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("theme.json")).ok())
        .and_then(|text| language_in(&text));
    // The window looks through the computer's languages the same way.
    let known = |tag: String| {
        let code = tag.split(['-', '_']).next()?.to_ascii_lowercase();
        KNOWN.contains(&code.as_str()).then_some(code)
    };
    match chosen {
        Some(tag) => known(tag),
        None => sys_locale::get_locales().find_map(known),
    }
}

/// The languages the window has a file for.
const KNOWN: &[&str] = &[
    "en", "pt", "hi", "ar", "fr", "it", "es", "de", "ja", "zh", "pl", "id",
];

fn language_in(settings: &str) -> Option<String> {
    let settings: serde_json::Value = serde_json::from_str(settings).ok()?;
    settings
        .get("language")?
        .as_str()
        .filter(|tag| *tag != "auto")
        .map(str::to_owned)
}

/// Where the window keeps its appearance settings.
fn settings_dir() -> Option<PathBuf> {
    let folder = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        folder("LOCALAPPDATA")?
    } else {
        folder("XDG_CONFIG_HOME").or_else(|| folder("HOME").map(|home| home.join(".config")))?
    };
    Some(base.join("velo"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_says_who_tagged_or_answered() {
        for (language, mention, reply) in [
            ("en", "Mira mentioned you: hi", "Mira replied to you: hi"),
            ("pt", "Mira mencionou você: hi", "Mira respondeu a você: hi"),
            (
                "hi",
                "Mira ने आपका ज़िक्र किया: hi",
                "Mira ने आपको जवाब दिया: hi",
            ),
            ("", "Mira mentioned you: hi", "Mira replied to you: hi"),
        ] {
            assert_eq!(sentence(ForMe::Mention, language, "Mira", "hi"), mention);
            assert_eq!(sentence(ForMe::Reply, language, "Mira", "hi"), reply);
        }
    }

    #[test]
    fn an_ordinary_message_keeps_its_plain_text() {
        let message = ChatMessage::new_incoming(
            "PLAIN".into(),
            "559900000002@s.whatsapp.net".into(),
            "hi".into(),
        );
        assert_eq!(body(&message, Some("Mira")), "hi");
    }

    #[test]
    fn the_language_comes_from_the_windows_settings() {
        assert_eq!(
            language_in(r#"{"preset":"x","language":"pt"}"#).as_deref(),
            Some("pt")
        );
        assert_eq!(language_in("{}"), None);
        assert_eq!(language_in(r#"{"language":"auto"}"#), None);
        assert_eq!(language_in("not json"), None);
    }
}
