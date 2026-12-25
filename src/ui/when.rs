use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::Globalization::GetDateFormatEx;
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

use crate::i18n::Lang;

/// From 1601, where Windows starts to count, to 1970.
const EPOCH: u64 = 11_644_473_600_000;
const TICKS_PER_MILLI: u64 = 10_000;
const TICKS_PER_DAY: u64 = 24 * 60 * 60 * 1000 * TICKS_PER_MILLI;

/// A point in time on the clock of this computer.
pub(crate) struct Moment {
    local: SYSTEMTIME,
    day: u64,
}

impl Moment {
    pub(crate) fn now() -> Option<Moment> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        Moment::of(since.as_millis() as u64)
    }

    /// `None` if Windows cannot represent it. The clock of a sender may show anything.
    pub(crate) fn of(millis: u64) -> Option<Moment> {
        let ticks = millis.checked_add(EPOCH)?.checked_mul(TICKS_PER_MILLI)?;
        let point = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        let mut shifted = FILETIME::default();
        // SAFETY: only reads and fills the structures; no time zone means the current one.
        let done = unsafe {
            FileTimeToSystemTime(&point, &mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(ptr::null(), &utc, &mut local) != 0
                && SystemTimeToFileTime(&local, &mut shifted) != 0
        };
        let ticks = u64::from(shifted.dwHighDateTime) << 32 | u64::from(shifted.dwLowDateTime);
        done.then_some(Moment {
            local,
            day: ticks / TICKS_PER_DAY,
        })
    }

    pub(crate) fn is_same_day(&self, other: &Moment) -> bool {
        self.day == other.day
    }

    pub(crate) fn clock(&self) -> String {
        format!("{:02}:{:02}", self.local.wHour, self.local.wMinute)
    }

    /// Above the messages of a day.
    pub(crate) fn day(&self, now: &Moment, lang: Lang) -> String {
        match now.day.checked_sub(self.day) {
            Some(0) => lang.texts().today.into(),
            Some(1) => lang.texts().yesterday.into(),
            _ => self.date(lang, w!("d MMMM yyyy")),
        }
    }

    /// Beside a name in the list.
    pub(crate) fn short(&self, now: &Moment, lang: Lang) -> String {
        match now.day.checked_sub(self.day) {
            Some(0) => self.clock(),
            Some(1) => lang.texts().yesterday.into(),
            Some(2..=6) => self.date(lang, w!("ddd")),
            _ => self.date(lang, w!("dd.MM.yyyy")),
        }
    }

    fn date(&self, lang: Lang, format: PCWSTR) -> String {
        let mut text = [0; 64];
        // SAFETY: the strings are static and terminated, the length is that of the buffer.
        let length = unsafe {
            GetDateFormatEx(
                lang.locale(),
                0,
                &self.local,
                format,
                text.as_mut_ptr(),
                text.len() as i32,
                ptr::null(),
            )
        };
        // The length counts the zero at the end.
        String::from_utf16_lossy(&text[..(length.max(1) - 1) as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60 * 1000;
    /// Thursday, 24.12.2026, noon in London.
    const NOON: u64 = 1_798_113_600_000;

    #[test]
    fn days_are_named() {
        let now = Moment::of(NOON).unwrap();
        let ago = |days: u64| Moment::of(NOON - days * DAY).unwrap();
        assert_eq!(ago(0).day(&now, Lang::Tr), "Bugün");
        assert_eq!(ago(0).short(&now, Lang::Tr), now.clock());
        assert_eq!(ago(1).short(&now, Lang::Tr), "Dün");
        assert_eq!(ago(3).short(&now, Lang::Tr), "Pzt");
        assert_eq!(ago(3).short(&now, Lang::En), "Mon");
        assert_eq!(ago(30).short(&now, Lang::En), "24.11.2026");
        assert_eq!(ago(30).day(&now, Lang::Tr), "24 Kasım 2026");
        // The clock of the sender is ahead.
        assert_eq!(now.day(&ago(1), Lang::En), "24 December 2026");
    }

    #[test]
    fn impossible_times_are_refused() {
        assert!(Moment::of(u64::MAX).is_none());
        assert!(Moment::of(u64::MAX / TICKS_PER_MILLI - EPOCH).is_none());
        assert!(Moment::of(0).is_some());
    }
}
