//! The wall clock the bar draws, in the OS time zone.

#[cfg(test)]
use std::cell::Cell;
use std::time::UNIX_EPOCH;

use rune::time::LocalTime;

use crate::i18n;

#[cfg(test)]
std::thread_local! {
    /// A pinned [`epoch_ms`] for this test thread; the harness reuses threads, so a test always
    /// takes a [`freeze`] guard and the drop restores whatever was there before.
    static FROZEN: Cell<Option<i64>> = const { Cell::new(None) };
}

pub(crate) fn epoch_ms() -> i64 {
    #[cfg(test)]
    if let Some(ms) = FROZEN.with(|frozen| frozen.get()) {
        return ms;
    }
    rune::time::system_now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Pins [`epoch_ms`] for this test thread until the guard drops, so a test never races a real
/// minute change. [`Freeze::set`] moves the pin; the guard restores the previous value on drop.
#[cfg(test)]
pub(crate) fn freeze(ms: i64) -> Freeze {
    Freeze(FROZEN.with(|frozen| frozen.replace(Some(ms))))
}

#[cfg(test)]
pub(crate) struct Freeze(Option<i64>);

#[cfg(test)]
impl Freeze {
    pub(crate) fn set(&mut self, ms: i64) {
        FROZEN.with(|frozen| frozen.set(Some(ms)));
    }
}

#[cfg(test)]
impl Drop for Freeze {
    fn drop(&mut self) {
        FROZEN.with(|frozen| frozen.set(self.0));
    }
}

/// The wall clock as the OS time zone reads it, kept as the strings the bar draws.
pub(crate) struct Clock {
    /// Whether a scene fixed these strings, rather than a reading of the wall clock. [`crate::bar::poll`]
    /// leaves a pinned clock alone, so a capture never races a real minute.
    pub(crate) pinned: bool,
    pub(crate) minute: i64,
    /// `11:41`, in the right region and in the centre pill.
    pub(crate) time: String,
    /// `TUE`, in the centre group: three uppercase letters, the usual short name.
    pub(crate) weekday: String,
    /// `DEC`, above the weekday in the centre group, in the same three-letter style.
    pub(crate) month: String,
    /// `01`, in the centre group.
    pub(crate) day: String,
}

impl Clock {
    pub(crate) fn now() -> Clock {
        Clock::at(epoch_ms().div_euclid(60_000))
    }

    pub(crate) fn at(minute: i64) -> Clock {
        Clock::from(minute, LocalTime::at(minute * 60_000))
    }

    pub(crate) fn from(minute: i64, local: LocalTime) -> Clock {
        let weekday_idx = weekday(&local);
        Clock {
            pinned: false,
            minute,
            time: format!("{:02}:{:02}", local.hour, local.minute),
            weekday: i18n::short_weekday(weekday_idx),
            month: i18n::short_month(local.month as usize - 1),
            day: format!("{:02}", local.day),
        }
    }

    /// Re-reads the date names in the active language, keeping the same minute.
    pub(crate) fn relabel(&mut self) {
        let local = LocalTime::at(self.minute * 60_000);
        self.weekday = i18n::short_weekday(weekday(&local));
        self.month = i18n::short_month(local.month as usize - 1);
    }
}

/// 0 = Sunday, from the date alone (1970-01-01 was a Thursday).
pub(crate) fn weekday(local: &LocalTime) -> i64 {
    let (mut year, month, day) = (local.year as i64, local.month as i64, local.day as i64);
    if month <= 2 {
        year -= 1;
    }
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468 + 4).rem_euclid(7)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::time::LocalTime;

    #[test]
    fn production_constructors_do_not_pin_the_clock() {
        let ms = 1_796_118_060_000;
        assert!(!Clock::now().pinned, "the wall clock is never pinned");
        assert!(!Clock::at(29_935_301).pinned, "a real minute is never pinned");
        assert!(
            !Clock::from(29_935_301, LocalTime::at_offset(ms, 7_200)).pinned,
            "a formatted real minute is never pinned"
        );
    }

    #[test]
    fn the_clock_reads_the_zone_offset_it_is_given() {
        // 2026-12-01T09:41:00Z read two hours east.
        let clock = Clock::from(29_935_301, LocalTime::at_offset(1_796_118_060_000, 7_200));
        assert_eq!(clock.time, "11:41");
        assert_eq!(clock.weekday, "TUE");
        assert_eq!(clock.month, "DEC");
        assert_eq!(clock.day, "01");
    }

    #[test]
    fn the_weekday_is_a_three_letter_uppercase_abbreviation() {
        // 2026-11-29T00:00:00Z was a Sunday; walk one week from there.
        let sunday = 1_795_910_400_000_i64;
        let expected = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
        for (index, name) in expected.iter().enumerate() {
            let ms = sunday + index as i64 * 86_400_000;
            let clock = Clock::from(ms / 60_000, LocalTime::at_offset(ms, 0));
            assert_eq!(&clock.weekday, name, "day {index}");
        }
    }

    #[test]
    fn the_month_is_a_three_letter_uppercase_abbreviation() {
        // The first of each month in 2026, at 00:00 UTC.
        let starts = [
            (1_767_225_600_000_i64, "JAN"),
            (1_769_904_000_000, "FEB"),
            (1_772_323_200_000, "MAR"),
            (1_775_001_600_000, "APR"),
            (1_777_593_600_000, "MAY"),
            (1_780_272_000_000, "JUN"),
            (1_782_864_000_000, "JUL"),
            (1_785_542_400_000, "AUG"),
            (1_788_220_800_000, "SEP"),
            (1_790_812_800_000, "OCT"),
            (1_793_491_200_000, "NOV"),
            (1_796_083_200_000, "DEC"),
        ];
        for (ms, month) in starts {
            let clock = Clock::from(ms / 60_000, LocalTime::at_offset(ms, 0));
            assert_eq!(clock.month, month, "{month}");
        }
    }

    #[test]
    fn weekday_matches_known_dates() {
        let weekday_of = |ms| weekday(&LocalTime::at_offset(ms, 0));
        assert_eq!(weekday_of(0), 4, "1970-01-01 was a Thursday");
        assert_eq!(weekday_of(1_796_083_200_000), 2, "2026-12-01 was a Tuesday");
        assert_eq!(weekday_of(951_782_400_000), 2, "2000-02-29 was a Tuesday");
        assert_eq!(weekday_of(1_709_251_200_000), 5, "2024-03-01 was a Friday");
    }
}
