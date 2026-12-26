//! How a date is written (U58, UI-115, docs/decisions/0192): the choice of the person, the same for the windows of git and for
//! the annotations beside the code. It is one of the whole program: a view asks while it draws, and the window says it when
//! the setting changes.

use std::sync::atomic::{AtomicU8, Ordering};

/// The setting with one of [`FORMATS`]; empty: the way each place writes it by itself.
pub const SETTING: &str = "ui.date-format";

/// What a person chooses from, as the value of the setting; the names are examples.
pub const FORMATS: [(&str, DateFormat); 5] = [
    ("2026-12-26", DateFormat::YearFirst),
    ("26.12.2026", DateFormat::Dots),
    ("26/12/2026", DateFormat::DayFirst),
    ("12/26/2026", DateFormat::MonthFirst),
    ("26 Dec 2026", DateFormat::Words),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateFormat {
    /// `2026-12-26 14:05`.
    YearFirst,
    /// `26.12.2026 14:05`.
    Dots,
    /// `26/12/2026 14:05`.
    DayFirst,
    /// `12/26/2026 2:05 PM`.
    MonthFirst,
    /// `26 Dec 2026 14:05`.
    Words,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A place in [`FORMATS`] and one more; zero: nothing is chosen.
static CHOSEN: AtomicU8 = AtomicU8::new(0);

/// The window read the setting. Whether it is another one than before: what is drawn has to be drawn again.
pub fn choose(value: &str) -> bool {
    let place = FORMATS.iter().position(|(name, _)| *name == value);
    let chosen = place.map_or(0, |place| place as u8 + 1);
    CHOSEN.swap(chosen, Ordering::Relaxed) != chosen
}

/// The format the person chose; `None`: each place writes the date by itself.
pub fn chosen() -> Option<DateFormat> {
    let place = usize::from(CHOSEN.load(Ordering::Relaxed)).checked_sub(1)?;
    Some(FORMATS.get(place)?.1)
}

impl DateFormat {
    /// A day: the year, the month and the day from 1.
    pub fn day(self, (year, month, day): (i32, u32, u32)) -> String {
        match self {
            Self::YearFirst => format!("{year}-{month:02}-{day:02}"),
            Self::Dots => format!("{day:02}.{month:02}.{year}"),
            Self::DayFirst => format!("{day:02}/{month:02}/{year}"),
            Self::MonthFirst => format!("{month:02}/{day:02}/{year}"),
            Self::Words => {
                let name = MONTHS.get(month.saturating_sub(1) as usize);
                format!("{day} {} {year}", name.copied().unwrap_or_default())
            }
        }
    }

    /// A time of the day.
    pub fn time(self, hour: u32, minute: u32) -> String {
        match self {
            Self::MonthFirst => {
                let half = if hour < 12 { "AM" } else { "PM" };
                let hour = match hour % 12 {
                    0 => 12,
                    hour => hour,
                };
                format!("{hour}:{minute:02} {half}")
            }
            _ => format!("{hour:02}:{minute:02}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-115: every format writes the example that is its name, and the American one has the halves of the day.
    #[test]
    fn u58_ui115_a_date_is_written_as_the_person_chose() {
        for (example, format) in FORMATS {
            assert_eq!(format.day((2026, 12, 26)), example);
        }
        assert_eq!(DateFormat::Dots.day((2026, 1, 2)), "02.01.2026");
        assert_eq!(DateFormat::Words.day((2026, 1, 2)), "2 Jan 2026");
        assert_eq!(DateFormat::Dots.time(9, 5), "09:05");
        let american = [
            (0, "12:05 AM"),
            (9, "9:05 AM"),
            (12, "12:05 PM"),
            (14, "2:05 PM"),
        ];
        for (hour, shown) in american {
            assert_eq!(DateFormat::MonthFirst.time(hour, 5), shown);
        }
    }

    #[test]
    fn u58_ui115_the_choice_is_the_one_of_the_program() {
        assert_eq!(chosen(), None);
        assert!(choose("26.12.2026"));
        assert!(!choose("26.12.2026"));
        assert_eq!(chosen(), Some(DateFormat::Dots));
        assert!(choose("of nobody"));
        assert_eq!(chosen(), None);
    }
}
