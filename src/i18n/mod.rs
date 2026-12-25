/// One row per text keeps both languages in step.
/// A table of its own for one area is reached through a field of another.
macro_rules! texts {
    ($Table:ident $(, $part:ident: $Part:ident)*; $($key:ident: $en:literal, $tr:literal;)*) => {
        pub struct $Table { $(pub $key: &'static str,)* $(pub $part: &'static super::$part::$Part,)* }
        pub(super) static EN: $Table = $Table { $($key: $en,)* $($part: &super::$part::EN,)* };
        pub(super) static TR: $Table = $Table { $($key: $tr,)* $($part: &super::$part::TR,)* };
        #[cfg(test)]
        pub(super) const PAIRS: &[(&str, &str, &str)] = &[$((stringify!($key), $en, $tr),)*];
    };
}

mod far;
mod secret;
mod texts;

pub use far::FarTexts;
pub use secret::SecretTexts;
pub use texts::Texts;

use std::cmp::Ordering;
use std::ptr;

use serde::{Deserialize, Serialize};
use texts::{EN, TR};
use windows_sys::Win32::Globalization::{
    CSTR_GREATER_THAN, CSTR_LESS_THAN, CompareStringEx, FIND_FROMSTART, FindNLSStringEx,
    GetUserDefaultUILanguage, LINGUISTIC_IGNORECASE, LINGUISTIC_IGNOREDIACRITIC,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    pub fn of_windows() -> Lang {
        const TURKISH: u16 = 0x1f;
        // SAFETY: takes nothing and only returns a number.
        let id = unsafe { GetUserDefaultUILanguage() };
        if id & 0x3ff == TURKISH {
            Lang::Tr
        } else {
            Lang::En
        }
    }

    pub fn texts(self) -> &'static Texts {
        match self {
            Lang::En => &EN,
            Lang::Tr => &TR,
        }
    }

    pub(crate) fn locale(self) -> PCWSTR {
        match self {
            Lang::En => w!("en-GB"),
            Lang::Tr => w!("tr-TR"),
        }
    }

    /// Whether `name` contains `wanted`, apart from case and accents.
    pub fn finds(self, wanted: &str, name: &str) -> bool {
        // In Turkish ş is no accented s, but many people leave the marks out. In English
        // I is not the capital of ı.
        wanted.is_empty() || self.contains(wanted, name) || Lang::En.contains(wanted, name)
    }

    fn contains(self, wanted: &str, name: &str) -> bool {
        let [wanted, name] = [wanted, name].map(wide);
        // SAFETY: the pointers are valid for the lengths given with them, the others may
        // be null.
        let place = unsafe {
            FindNLSStringEx(
                self.locale(),
                FIND_FROMSTART | LINGUISTIC_IGNORECASE | LINGUISTIC_IGNOREDIACRITIC,
                name.as_ptr(),
                name.len() as i32,
                wanted.as_ptr(),
                wanted.len() as i32,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                0,
            )
        };
        place >= 0
    }

    /// The order of the alphabet, apart from case.
    pub fn order(self, a: &str, b: &str) -> Ordering {
        let [a, b] = [a, b].map(wide);
        // SAFETY: as above.
        let order = unsafe {
            CompareStringEx(
                self.locale(),
                LINGUISTIC_IGNORECASE,
                a.as_ptr(),
                a.len() as i32,
                b.as_ptr(),
                b.len() as i32,
                ptr::null(),
                ptr::null(),
                0,
            )
        };
        match order {
            CSTR_LESS_THAN => Ordering::Less,
            CSTR_GREATER_THAN => Ordering::Greater,
            _ => Ordering::Equal,
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[cfg(test)]
mod tests;
