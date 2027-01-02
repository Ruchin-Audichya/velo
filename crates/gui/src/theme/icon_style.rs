//! Which drawings the icons use.
//!
//! A style is a folder in `assets/icons/styles`, named by its id. It holds
//! other drawings under the names of the usual ones and need not have them
//! all: what is missing stays Velo's. To add one, add its folder and a variant
//! here, and Settings lists it.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconStyle {
    #[default]
    Velo,
    /// Rounder, in the shapes people know from WhatsApp.
    WhatsApp,
}

impl IconStyle {
    pub const ALL: [Self; 2] = [Self::Velo, Self::WhatsApp];

    pub fn id(self) -> &'static str {
        match self {
            Self::Velo => "velo",
            Self::WhatsApp => "whatsapp",
        }
    }

    /// Names, so the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Self::Velo => "Velo",
            Self::WhatsApp => "WhatsApp",
        }
    }
}

impl FromStr for IconStyle {
    type Err = UnknownIconStyleError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|style| style.id() == s)
            .ok_or_else(|| UnknownIconStyleError(s.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownIconStyleError(String);

impl fmt::Display for UnknownIconStyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let known = IconStyle::ALL.map(IconStyle::id).join(", ");
        write!(f, "icon style {:?} is not one of {known}", self.0)
    }
}

impl std::error::Error for UnknownIconStyleError {}
