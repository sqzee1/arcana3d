//! Interface language: English (default) or Brazilian Portuguese.
//!
//! The current language is a process-wide global so any code can pick the
//! right string with `tr!("English", "Português")` or, for formatted text,
//! `trf!("{n} faces", "{n} faces", ...)`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    PtBr,
}

pub const ALL: [Lang; 2] = [Lang::En, Lang::PtBr];

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Lang {
    /// Stable code stored in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::PtBr => "pt-BR",
        }
    }

    /// Name of the language written in that language (for the picker).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::PtBr => "Português (Brasil)",
        }
    }

    /// Parses a stored code; anything unknown falls back to English.
    pub fn from_code(code: &str) -> Lang {
        match code.trim() {
            "pt" | "pt-BR" | "pt_BR" | "pt-br" | "pt_br" => Lang::PtBr,
            _ => Lang::En,
        }
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn get() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::PtBr,
        _ => Lang::En,
    }
}

/// True when the interface is in Brazilian Portuguese.
pub fn pt() -> bool {
    get() == Lang::PtBr
}

/// Picks the English or Portuguese `&'static str` for the current language.
macro_rules! tr {
    ($en:expr, $pt:expr $(,)?) => {
        if $crate::i18n::pt() { $pt } else { $en }
    };
}

/// Like `format!`, with one literal template per language.
macro_rules! trf {
    ($en:literal, $pt:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::pt() { format!($pt $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
