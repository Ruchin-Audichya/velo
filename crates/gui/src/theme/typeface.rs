//! The face the interface is set in: the system's own, Roboto, or one of a few
//! that are on most computers.
//!
//! A few, not all of them: a computer has hundreds, and most are signs,
//! handwriting or for one script. These are the ones made for reading on a
//! screen, and those people ask for by name.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Typeface {
    /// The one the rest of the desktop is set in.
    #[default]
    System,
    /// The one WhatsApp Web is set in, which comes with Velo.
    Roboto,
    Inter,
    Arial,
    Verdana,
    Calibri,
    Trebuchet,
    Georgia,
    ComicSans,
    HelveticaNeue,
    AvenirNext,
    NotoSans,
    Ubuntu,
    Cantarell,
    /// Drawn for people with low vision.
    Atkinson,
    /// Drawn for people with dyslexia.
    OpenDyslexic,
}

impl Typeface {
    /// In the order they are offered.
    pub const ALL: [Self; 16] = [
        Self::System,
        Self::Roboto,
        Self::Inter,
        Self::HelveticaNeue,
        Self::Arial,
        Self::Verdana,
        Self::Calibri,
        Self::Trebuchet,
        Self::AvenirNext,
        Self::NotoSans,
        Self::Ubuntu,
        Self::Cantarell,
        Self::Georgia,
        Self::ComicSans,
        Self::Atkinson,
        Self::OpenDyslexic,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Roboto => "roboto",
            Self::Inter => "inter",
            Self::Arial => "arial",
            Self::Verdana => "verdana",
            Self::Calibri => "calibri",
            Self::Trebuchet => "trebuchet",
            Self::Georgia => "georgia",
            Self::ComicSans => "comic-sans",
            Self::HelveticaNeue => "helvetica-neue",
            Self::AvenirNext => "avenir-next",
            Self::NotoSans => "noto-sans",
            Self::Ubuntu => "ubuntu",
            Self::Cantarell => "cantarell",
            Self::Atkinson => "atkinson",
            Self::OpenDyslexic => "opendyslexic",
        }
    }

    /// The family's name on a computer that has it. The system's own has a
    /// different one on each; see `platform::fonts::ui_family`.
    pub fn family(self) -> Option<&'static str> {
        Some(match self {
            Self::System => return None,
            // Named apart from a Roboto that is installed.
            Self::Roboto => "Velo Roboto",
            Self::Inter => "Inter",
            Self::Arial => "Arial",
            Self::Verdana => "Verdana",
            Self::Calibri => "Calibri",
            Self::Trebuchet => "Trebuchet MS",
            Self::Georgia => "Georgia",
            Self::ComicSans => "Comic Sans MS",
            Self::HelveticaNeue => "Helvetica Neue",
            Self::AvenirNext => "Avenir Next",
            Self::NotoSans => "Noto Sans",
            Self::Ubuntu => "Ubuntu",
            Self::Cantarell => "Cantarell",
            Self::Atkinson => "Atkinson Hyperlegible",
            Self::OpenDyslexic => "OpenDyslexic",
        })
    }

    /// Names are the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => crate::tr!(SystemDefault),
            Self::Roboto => "Roboto",
            Self::Trebuchet => "Trebuchet",
            Self::ComicSans => "Comic Sans",
            other => other.family().unwrap_or_default(),
        }
    }

    /// Those that can be drawn with the families there are.
    pub fn offered(families: &[String]) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|face| {
                face.family()
                    .is_none_or(|family| families.iter().any(|name| name == family))
            })
            .collect()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct UnknownTypefaceError(String);

impl fmt::Display for UnknownTypefaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "typeface {:?} is not one of {}",
            self.0,
            Typeface::ALL.map(Typeface::id).join(", ")
        )
    }
}

impl std::error::Error for UnknownTypefaceError {}

impl FromStr for Typeface {
    type Err = UnknownTypefaceError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|face| face.id() == s)
            .ok_or_else(|| UnknownTypefaceError(s.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_typeface_is_read_back_by_its_id() {
        for face in Typeface::ALL {
            assert_eq!(face.id().parse(), Ok(face));
        }
    }

    #[test]
    fn only_what_the_computer_has_is_offered() {
        assert_eq!(Typeface::offered(&[]), [Typeface::System]);
        let there = ["Wingdings", "Georgia", "Velo Roboto"].map(str::to_owned);
        assert_eq!(
            Typeface::offered(&there),
            [Typeface::System, Typeface::Roboto, Typeface::Georgia]
        );
    }
}
