//! Compiled UI messages. No parsing, allocation or I/O for static text.
//!
//! Complete language translations (e.g. Indonesian) generate match statements
//! with unreachable wildcard arms. Allow this lint at the module level.
#![allow(
    clippy::unreachable_patterns,
    reason = "complete translations cover all keys"
)]

#[cfg(not(test))]
use std::sync::atomic::{AtomicU8, Ordering};

// Each parallel UI fixture owns a different application. Changing the
// language in one must not change strings midway through another test.
#[cfg(test)]
thread_local! {
    static TEST_LANGUAGE: std::cell::Cell<Language> = const {std::cell::Cell::new(Language::English)};
}

#[cfg(not(test))]
static LANGUAGE: AtomicU8 = AtomicU8::new(Language::English as u8);

/// English and Portuguese are whole and live in `catalog.rs`. Every other
/// language is one file under `languages/` and one line in the list below.
/// What a file does not translate is shown in English.
macro_rules! languages {
    ($($language:ident($module:ident, $file:literal), $code:literal, $name:literal;)*) => {
        #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Language {
            #[default]
            English,
            Portuguese,
            $($language,)*
        }

        $(#[path = $file] mod $module;)*

        impl Language {
            pub const ALL: &'static [Self] = &[Self::English, $(Self::$language,)* Self::Portuguese];

            pub fn parse(code: &str) -> Self {
                Self::known(code).unwrap_or_default()
            }

            /// The language of a tag such as `pt-BR`, when Velo has it.
            pub fn known(code: &str) -> Option<Self> {
                Some(match code
                    .split(['-', '_'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "en" => Self::English,
                    "pt" => Self::Portuguese,
                    $($code => Self::$language,)*
                    _ => return None,
                })
            }

            pub const fn code(self) -> &'static str {
                match self {
                    Self::English => "en",
                    Self::Portuguese => "pt",
                    $(Self::$language => $code,)*
                }
            }

            pub const fn name(self) -> &'static str {
                match self {
                    Self::English => "English",
                    Self::Portuguese => "Português",
                    $(Self::$language => $name,)*
                }
            }

            #[cfg(not(test))]
            const fn from_stored(stored: u8) -> Self {
                $(if stored == Self::$language as u8 { return Self::$language; })*
                if stored == Self::Portuguese as u8 { Self::Portuguese } else { Self::English }
            }

            /// What this language's own file says for a label.
            const fn translated(self, message: TextKey) -> Option<&'static str> {
                match self {
                    Self::English | Self::Portuguese => None,
                    $(Self::$language => $module::text(message),)*
                }
            }

            /// The same, for a sentence with places to fill in.
            const fn translated_sentence(self, sentence: Sentence) -> Option<&'static str> {
                match self {
                    Self::English | Self::Portuguese => None,
                    $(Self::$language => $module::sentence(sentence),)*
                }
            }
        }
    };
}

/// The labels of one language file.
macro_rules! translation {
    ($($key:ident => $text:literal;)*) => {
        #[allow(unreachable_patterns, reason = "complete languages cover all keys")]
        pub(super) const fn text(message: super::TextKey) -> Option<&'static str> {
            match message {
                $(super::TextKey::$key => Some($text),)*
                _ => None,
            }
        }
    };
}

/// The sentences of one language file, with their `{places}` to fill in.
macro_rules! sentences {
    ($($key:ident => $text:literal;)*) => {
        #[allow(unreachable_patterns, reason = "complete languages cover all keys")]
        pub(super) const fn sentence(sentence: super::Sentence) -> Option<&'static str> {
            match sentence {
                $(super::Sentence::$key => Some($text),)*
                _ => None,
            }
        }
    };
}

// To add a language, add its line here, by its English name, and its file.
languages! {
    Bengali(bengali, "languages/bengali.rs"), "bn", "বাংলা";
    Hindi(hindi, "languages/hindi.rs"), "hi", "हिन्दी";
    Arabic(arabic, "languages/arabic.rs"), "ar", "العربية";
    French(french, "languages/french.rs"), "fr", "Français";
    Italian(italian, "languages/italian.rs"), "it", "Italiano";
    Spanish(spanish, "languages/spanish.rs"), "es", "Español";
    German(german, "languages/german.rs"), "de", "Deutsch";
    Japanese(japanese, "languages/japanese.rs"), "ja", "日本語";
    Chinese(chinese, "languages/chinese.rs"), "zh", "简体中文";
    Polish(polish, "languages/polish.rs"), "pl", "Polski";
    Indonesian(indonesian, "languages/indonesian.rs"), "id", "Bahasa Indonesia";
}

impl Language {
    /// The first of the computer's languages that Velo has, else English.
    pub fn of_system() -> Self {
        #[cfg(test)]
        {
            Self::English
        }
        #[cfg(not(test))]
        sys_locale::get_locales()
            .find_map(|tag| Self::known(&tag))
            .unwrap_or_default()
    }

    /// Whether the window is laid out from right to left in this language.
    pub fn right_to_left(self) -> bool {
        matches!(self.code(), "ar" | "fa" | "he" | "ur")
    }

    pub fn current() -> Self {
        #[cfg(test)]
        {
            TEST_LANGUAGE.get()
        }
        #[cfg(not(test))]
        Self::from_stored(LANGUAGE.load(Ordering::Relaxed))
    }
    pub fn activate(self) {
        #[cfg(test)]
        TEST_LANGUAGE.set(self);
        #[cfg(not(test))]
        LANGUAGE.store(self as u8, Ordering::Relaxed);
    }
}

macro_rules! catalog {
    ($($key:ident => ($en:literal, $pt:literal);)*) => {
        #[derive(Debug, Clone, Copy)]
        #[allow(dead_code, reason = "the shared catalog also includes web-only messages")]
        pub enum TextKey { $($key,)* }
        impl Language {
            pub const fn text(self, message: TextKey) -> &'static str {
                match self {
                    Self::English => match message { $(TextKey::$key => $en,)* },
                    Self::Portuguese => match message { $(TextKey::$key => $pt,)* },
                    _ => match self.translated(message) {
                        Some(text) => text,
                        None => match message { $(TextKey::$key => $en,)* },
                    },
                }
            }
        }
        #[cfg(test)]
        #[test]
        #[allow(clippy::unreachable_patterns, reason = "complete languages call translation functions with unreachable patterns")]
        fn every_message_has_a_translation() {
            for &language in Language::ALL {
                for message in [$(TextKey::$key,)*] {
                    assert!(!language.text(message).is_empty(), "{language:?} {message:?}");
                }
            }
        }
        /// What each language file still shows in English, ready to paste.
        #[cfg(test)]
        #[test]
        #[ignore = "a list for translators, not a check"]
        fn untranslated_labels() {
            for &language in Language::ALL.iter().filter(|l| l.code() != "en" && l.code() != "pt") {
                println!("{} ({}):", language.name(), language.code());
                $(if language.translated(TextKey::$key).is_none() {
                    println!("    {} => {:?};", stringify!($key), $en);
                })*
            }
        }
    }
}

include!("catalog.rs");

/// Put the values in their `{places}`. One pass, so a value that has braces
/// of its own is left as it is.
fn fill(sentence: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    use std::fmt::Write as _;
    let mut filled = String::with_capacity(sentence.len() + 16);
    let mut rest = sentence;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        let value = after
            .split_once('}')
            .and_then(|(name, after)| Some((values.iter().find(|(n, _)| *n == name)?.1, after)));
        rest = match value {
            Some((value, after)) => {
                let _ = write!(filled, "{value}");
                after
            }
            None => {
                filled.push('{');
                after
            }
        };
    }
    filled.push_str(rest);
    filled
}

macro_rules! formatted_catalog {
    ($($key:ident($($arg:ident),*) => ($en:literal, $pt:literal);)*) => {
        /// A sentence with places to fill in, by the name of its method.
        #[derive(Debug, Clone, Copy)]
        #[allow(non_camel_case_types, dead_code, reason = "named after the methods")]
        enum Sentence { $($key,)* }

        #[cfg_attr(
            not(windows),
            allow(dead_code, reason = "the notification Velo draws itself is only on Windows")
        )]
        impl Language {
            $(#[allow(unreachable_patterns, reason = "complete languages cover all keys")]
            pub fn $key(self, $($arg: impl std::fmt::Display),*) -> String {
                match self {
                    Self::English => format!($en, $($arg = $arg),*),
                    Self::Portuguese => format!($pt, $($arg = $arg),*),
                    _ => match self.translated_sentence(Sentence::$key) {
                        Some(sentence) => fill(sentence, &[$((stringify!($arg), &$arg)),*]),
                        None => format!($en, $($arg = $arg),*),
                    },
                }
            })*
        }
        #[cfg(test)]
        #[test]
        #[allow(clippy::unreachable_patterns, reason = "complete languages call formatted methods with unreachable patterns")]
        fn formatted_messages_preserve_each_named_argument() {
            for &language in Language::ALL {
                $(let value = language.$key($(stringify!($arg)),*);
                  $(assert!(value.contains(stringify!($arg)), "{language:?}: {value}");)*
                  assert!(!value.contains(['{', '}']), "{language:?} names a place that is not there: {value}");
                )*
            }
        }
        #[cfg(test)]
        #[test]
        #[ignore = "a list for translators, not a check"]
        fn untranslated_sentences() {
            for &language in Language::ALL.iter().filter(|l| l.code() != "en" && l.code() != "pt") {
                println!("{} ({}):", language.name(), language.code());
                $(if language.translated_sentence(Sentence::$key).is_none() {
                    println!("    {} => {:?};", stringify!($key), $en);
                })*
            }
        }
    }
}

include!("formatted.rs");

#[cfg(test)]
mod tests {
    use super::{Language, TextKey};

    #[test]
    fn language_tags_have_a_deterministic_english_fallback() {
        assert_eq!(Language::default(), Language::English);
        for tag in ["", "en", "EN-us", "nl", "unsupported"] {
            assert_eq!(Language::parse(tag), Language::English, "{tag}");
        }
        for tag in ["pt", "pt-BR", "pt-PT", "PT_br"] {
            assert_eq!(Language::parse(tag), Language::Portuguese, "{tag}");
        }
        for &language in Language::ALL {
            assert_eq!(Language::parse(language.code()), language);
        }
    }

    #[test]
    fn attachment_labels_and_refusals_use_the_same_language() {
        for (language, document, photos) in [
            (Language::English, "Document", "Photos and videos"),
            (Language::Portuguese, "Documento", "Fotos e vídeos"),
        ] {
            assert_eq!(language.text(TextKey::Document), document);
            assert_eq!(language.text(TextKey::PhotosAndVideos), photos);
            for refusal in [
                language.unsupported_media("photo.heic"),
                language.unverified_media("photo.jpg"),
            ] {
                assert!(refusal.contains(document), "{refusal}");
                assert!(refusal.contains("photo."), "{refusal}");
            }
        }
    }

    #[test]
    fn formatted_messages_preserve_values_and_do_not_interpret_them() {
        let name = "Foto {name} <Olá>";
        assert_eq!(
            Language::English.on_call_with(name),
            format!("On call with {name}")
        );
        assert_eq!(
            Language::Portuguese.on_call_with(name),
            format!("Em chamada com {name}")
        );
        assert_eq!(Language::English.match_count(2, 5), "2 of 5");
        assert_eq!(Language::Portuguese.match_count(2, 5), "2 de 5");
        assert_eq!(Language::Portuguese.to_chat("Ana"), "Para Ana");
        assert_eq!(Language::Portuguese.files(0), "0 arquivos");
        assert_eq!(Language::Hindi.to_chat(name), format!("{name} को"));
        // Not translated yet, so in English.
        assert_eq!(Language::Hindi.wants_to("Ana"), "Wants to: Ana");
    }
}
