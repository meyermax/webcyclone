//! How the windows of git write a date (U58, UI-115): as the person chose for the whole program (`ui.date-format`), else
//! `2026-12-26 14:05`.

use jiff::civil::DateTime;
use webcyclone_view_api::dates::{self, DateFormat};

fn format() -> DateFormat {
    dates::chosen().unwrap_or(DateFormat::YearFirst)
}

/// The time of the day.
pub(crate) fn time(at: DateTime) -> String {
    format().time(
        at.hour().unsigned_abs().into(),
        at.minute().unsigned_abs().into(),
    )
}

/// The day.
pub(crate) fn day(at: DateTime) -> String {
    let (month, day) = (at.month().unsigned_abs(), at.day().unsigned_abs());
    format().day((at.year().into(), month.into(), day.into()))
}

/// The day and the time.
pub(crate) fn whole(at: DateTime) -> String {
    format!("{} {}", day(at), time(at))
}

/// The time of a commit by the clock of the person.
pub(crate) fn of_a_commit(seconds: i64) -> String {
    let at = jiff::Timestamp::from_second(seconds).unwrap_or_default();
    whole(jiff::tz::TimeZone::system().to_datetime(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-115: the windows of git follow the choice; without one they write as they always did.
    #[test]
    fn u58_ui115_the_dates_of_git_follow_the_choice() {
        let at = jiff::civil::date(2026, 1, 2).at(14, 5, 0, 0);
        assert_eq!(whole(at), "2026-01-02 14:05");
        dates::choose("12/26/2026");
        assert_eq!(whole(at), "01/02/2026 2:05 PM");
        assert_eq!(
            (day(at).as_str(), time(at).as_str()),
            ("01/02/2026", "2:05 PM")
        );
        dates::choose("");
        assert_eq!(whole(at), "2026-01-02 14:05");
    }
}
