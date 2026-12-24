//! Voice typing: what is said into the microphone, as text, on this computer.
//!
//! Nothing spoken leaves the machine. The one network request this crate can
//! make is the download of the voice model, once, after somebody asked for it.
//!
//! The engine never runs inside the window. [`Dictation`] starts a second copy
//! of the program that is already installed, which becomes the engine in
//! [`worker`], reads audio from a pipe and answers with text. That is what
//! keeps voice typing free while it is not being used: the model and
//! everything the engine allocated go back to the system with the process,
//! where a library inside the window would leave its heap behind. It also
//! means a fault in the engine ends a dictation rather than the window.
//!
//! On the web there is no such process, so [`supported`] answers no and the
//! window does not draw the control.

#[cfg(not(target_family = "wasm"))]
mod dictation;
#[cfg(not(target_family = "wasm"))]
mod model;
#[cfg(not(target_family = "wasm"))]
mod worker;

#[cfg(not(target_family = "wasm"))]
pub use native::*;
#[cfg(target_family = "wasm")]
pub use web::*;

/// What a dictation says back while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(target_family = "wasm"),
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Event {
    /// The model is loaded. Everything said since the microphone opened has
    /// been kept and is being caught up on.
    Ready,
    /// Everything heard so far. Each one replaces the last.
    Text(String),
    /// The dictation is over, and this is all of it.
    Done(String),
    /// It ended without finishing. For the log; the words so far stand.
    Failed(String),
}

/// The spoken languages offered by name, as the engine's codes. Anything else
/// is left to detection.
///
/// These are the ones the model's authors call ready for transcription. The
/// names are written in their own language, so the list reads the same
/// whatever language the interface is in.
pub const LANGUAGES: [(&str, &str); 19] = [
    ("en-US", "English"),
    ("hi-IN", "हिन्दी"),
    ("ar-AR", "العربية"),
    ("es-ES", "Español"),
    ("pt-BR", "Português"),
    ("fr-FR", "Français"),
    ("de-DE", "Deutsch"),
    ("it-IT", "Italiano"),
    ("nl-NL", "Nederlands"),
    ("tr-TR", "Türkçe"),
    ("ru-RU", "Русский"),
    ("uk-UA", "Українська"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
    ("vi-VN", "Tiếng Việt"),
    ("en-GB", "English (UK)"),
    ("es-US", "Español (Latinoamérica)"),
    ("fr-CA", "Français (Canada)"),
    ("pt-PT", "Português (Portugal)"),
];

#[cfg(not(target_family = "wasm"))]
mod native {
    pub use crate::dictation::{Dictation, Helper, Speech};
    pub use crate::model::{DOWNLOAD_BYTES, Download, Voice};
    pub use crate::worker::worker;

    /// Whether this computer can run the engine.
    ///
    /// ggml is compiled once for everybody, against the instructions every
    /// x86 processor since about 2015 has. An older one would not run it
    /// slowly, it would stop at the first such instruction, so it is asked
    /// before anything is offered.
    #[must_use]
    pub fn supported() -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("fma")
                && std::arch::is_x86_feature_detected!("f16c")
                && std::arch::is_x86_feature_detected!("bmi2")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            cfg!(target_arch = "aarch64")
        }
    }
}

/// The same names with nothing behind them, so the window is written once.
///
/// None of it can be reached: [`supported`] answers no, and the window asks
/// that before it draws the control.
#[cfg(target_family = "wasm")]
mod web {
    use std::path::{Path, PathBuf};

    pub const DOWNLOAD_BYTES: u64 = 0;

    #[must_use]
    pub fn supported() -> bool {
        false
    }

    #[must_use]
    pub fn worker() -> bool {
        false
    }

    pub struct Voice;

    impl Voice {
        #[must_use]
        pub fn at(_folder: PathBuf) -> Self {
            Self
        }
        #[must_use]
        pub fn installed(&self) -> bool {
            false
        }
        #[must_use]
        pub fn path(&self) -> &Path {
            Path::new("")
        }
        pub fn remove(&self) -> std::io::Result<()> {
            Ok(())
        }
        #[must_use]
        pub fn download(&self) -> Download {
            Download
        }
    }

    pub struct Download;

    impl Download {
        #[must_use]
        pub fn fetched(&self) -> u64 {
            0
        }
        #[must_use]
        pub fn finished(&self) -> async_channel::Receiver<Result<(), String>> {
            async_channel::bounded(1).1
        }
    }

    pub struct Dictation;

    impl Dictation {
        pub fn start(_voice: &Path, _language: Option<&str>) -> Result<Self, String> {
            Err(String::new())
        }
        #[must_use]
        pub fn events(&self) -> async_channel::Receiver<super::Event> {
            async_channel::bounded(1).1
        }
        #[must_use]
        pub fn level(&self) -> f32 {
            0.
        }
        pub fn finish(&mut self) {}
    }
}
