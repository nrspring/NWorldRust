//! How days are counted. A month has 20 days and a year has 10 months, and all three begin at 1.

use std::fmt;

use serde::{Deserialize, Serialize};

pub const DAYS_PER_MONTH: u32 = 20;
pub const MONTHS_PER_YEAR: u32 = 10;

/// A day of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Date {
    pub year: u32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    /// The day that every game begins with.
    pub const FIRST: Self = Self {
        year: 1,
        month: 1,
        day: 1,
    };

    /// Whether there is such a day.
    pub fn is_valid(self) -> bool {
        self.year >= 1
            && (1..=MONTHS_PER_YEAR).contains(&self.month)
            && (1..=DAYS_PER_MONTH).contains(&self.day)
    }

    /// The day after this one.
    pub fn next(self) -> Self {
        if self.day < DAYS_PER_MONTH {
            Self {
                day: self.day + 1,
                ..self
            }
        } else if self.month < MONTHS_PER_YEAR {
            Self {
                month: self.month + 1,
                day: 1,
                ..self
            }
        } else {
            Self {
                year: self.year.saturating_add(1),
                ..Self::FIRST
            }
        }
    }

    /// The day that comes this many days after it.
    pub fn later(self, days: u32) -> Self {
        (0..days).fold(self, |date, _| date.next())
    }

    /// How many days it is until another one. That is 0 if it isn't after this one.
    pub fn days_until(self, other: Self) -> u32 {
        let number = |date: Self| {
            let months = u64::from(date.year) * u64::from(MONTHS_PER_YEAR) + u64::from(date.month);
            months * u64::from(DAYS_PER_MONTH) + u64::from(date.day)
        };
        let days = number(other).saturating_sub(number(self));
        days.try_into().unwrap_or(u32::MAX)
    }

    /// What the file of this day is called. In the order of their names, files are in the order of
    /// their days.
    pub fn file_name(self) -> String {
        let Self { year, month, day } = self;
        format!("year-{year:04}_month-{month:02}_day-{day:02}.json")
    }
}

impl fmt::Display for Date {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let Self { year, month, day } = self;
        write!(formatter, "year {year}, month {month}, day {day}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: u32, month: u32, day: u32) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn days_go_on_through_the_months_and_years() {
        assert_eq!(Date::FIRST.next(), date(1, 1, 2));
        assert_eq!(date(1, 1, 20).next(), date(1, 2, 1));
        assert_eq!(date(1, 10, 19).next(), date(1, 10, 20));
        assert_eq!(date(1, 10, 20).next(), date(2, 1, 1));
        // A year has 200 days.
        let mut today = Date::FIRST;
        for _ in 0..2000 {
            let tomorrow = today.next();
            assert!(tomorrow.is_valid() && tomorrow > today);
            assert!(tomorrow.file_name() > today.file_name());
            today = tomorrow;
        }
        assert_eq!(today, date(11, 1, 1));
    }

    #[test]
    fn some_days_do_not_exist() {
        assert!(Date::FIRST.is_valid() && date(3, 10, 20).is_valid());
        for impossible in [
            date(0, 1, 1),
            date(1, 0, 1),
            date(1, 11, 1),
            date(1, 1, 0),
            date(1, 1, 21),
        ] {
            assert!(!impossible.is_valid());
        }
    }
}
