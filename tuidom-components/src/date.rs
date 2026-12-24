//! A calendar date with no time zone, for [`Calendar`](crate::Calendar) and
//! [`DatePicker`](crate::DatePicker).

use std::fmt;
use std::str::FromStr;

/// A day in the proleptic Gregorian calendar: a year, a month from 1 to 12 and a day of that
/// month. It has no time or time zone, so which day is today is up to the app.
///
/// Dates order by year, then month, then day. With the `time` or `chrono` feature, it converts
/// from `time::Date` or `chrono::NaiveDate`, and back with `TryFrom`, since its year range is
/// wider than theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

/// 1970-01-01, the day the date arithmetic counts from.
impl Default for Date {
    fn default() -> Date {
        Date {
            year: 1970,
            month: 1,
            day: 1,
        }
    }
}

/// A day of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Weekday {
    /// Monday.
    #[default]
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
    /// Sunday.
    Sunday,
}

impl Weekday {
    const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];

    /// Days from Monday: 0 for Monday, 6 for Sunday.
    pub fn number_from_monday(self) -> u8 {
        self as u8
    }

    /// The day `days` after this one, wrapping around the week.
    pub fn plus(self, days: u8) -> Weekday {
        Weekday::ALL[usize::from((self as u8 + days % 7) % 7)]
    }

    /// The first two letters of its English name, as a calendar's header shows it.
    pub fn short(self) -> &'static str {
        match self {
            Weekday::Monday => "Mo",
            Weekday::Tuesday => "Tu",
            Weekday::Wednesday => "We",
            Weekday::Thursday => "Th",
            Weekday::Friday => "Fr",
            Weekday::Saturday => "Sa",
            Weekday::Sunday => "Su",
        }
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl Date {
    /// The date, or `None` when `month` is not 1 to 12 or `day` is not a day of that month.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        let valid = (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month);
        valid.then_some(Date { year, month, day })
    }

    /// The year.
    pub fn year(self) -> i32 {
        self.year
    }

    /// The month, 1 for January.
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day of the month, from 1.
    pub fn day(self) -> u8 {
        self.day
    }

    /// The month's English name.
    pub fn month_name(self) -> &'static str {
        MONTHS[usize::from(self.month - 1)]
    }

    /// How many days the date's month has.
    pub fn days_in_month(self) -> u8 {
        days_in_month(self.year, self.month)
    }

    /// The first day of the date's month.
    pub fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }

    /// The day of the week it falls on.
    pub fn weekday(self) -> Weekday {
        // Day 0 of the count, 1970-01-01, was a Thursday.
        let from_monday = (self.days_since_epoch() + 3).rem_euclid(7);
        Weekday::ALL[from_monday as usize]
    }

    /// The date `days` later, or earlier for a negative count. Saturates at the ends of the
    /// year range rather than wrapping.
    pub fn add_days(self, days: i64) -> Date {
        from_days(self.days_since_epoch().saturating_add(days))
    }

    /// The same day `months` later, or earlier for a negative count, moved back to the last day
    /// of a month too short for it: January 31 plus one month is the last day of February.
    pub fn add_months(self, months: i32) -> Date {
        let index = i64::from(self.year) * 12 + i64::from(self.month - 1) + i64::from(months);
        let year = clamp_year(index.div_euclid(12));
        let month = index.rem_euclid(12) as u8 + 1;
        Date {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }

    /// Days since 1970-01-01, negative before it.
    fn days_since_epoch(self) -> i64 {
        // Howard Hinnant's `days_from_civil`, in years starting March 1 so the leap day ends one.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let month = i64::from(self.month);
        let day_of_year =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }
}

fn from_days(days: i64) -> Date {
    // Hinnant's `civil_from_days`, the inverse of `days_since_epoch`.
    let days = days.saturating_add(719_468);
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u8;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u8;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    if year > i64::from(i32::MAX) {
        return Date {
            year: i32::MAX,
            month: 12,
            day: 31,
        };
    }
    if year < i64::from(i32::MIN) {
        return Date {
            year: i32::MIN,
            month: 1,
            day: 1,
        };
    }
    Date {
        year: year as i32,
        month,
        day,
    }
}

fn clamp_year(year: i64) -> i32 {
    year.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `YYYY-MM-DD`, with a sign and more digits for years outside 0 to 9999.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if (0..=9999).contains(&self.year) {
            write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
        } else {
            write!(f, "{:+05}-{:02}-{:02}", self.year, self.month, self.day)
        }
    }
}

/// Why a string is not a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseDateError;

impl fmt::Display for ParseDateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a YYYY-MM-DD date")
    }
}

impl std::error::Error for ParseDateError {}

/// Reads `YYYY-MM-DD`, as [`Display`](fmt::Display) writes it.
impl FromStr for Date {
    type Err = ParseDateError;

    fn from_str(text: &str) -> Result<Date, ParseDateError> {
        let (sign, rest) = match text.strip_prefix('-') {
            Some(rest) => (-1, rest),
            None => (1, text.strip_prefix('+').unwrap_or(text)),
        };
        let mut parts = rest.splitn(3, '-');
        let mut part = || parts.next().ok_or(ParseDateError);
        let year: i32 = part()?.parse().map_err(|_| ParseDateError)?;
        let month: u8 = part()?.parse().map_err(|_| ParseDateError)?;
        let day: u8 = part()?.parse().map_err(|_| ParseDateError)?;
        Date::new(sign * year, month, day).ok_or(ParseDateError)
    }
}

#[cfg(feature = "time")]
mod time_conversions {
    use super::Date;

    impl From<time::Date> for Date {
        fn from(date: time::Date) -> Date {
            Date {
                year: date.year(),
                month: u8::from(date.month()),
                day: date.day(),
            }
        }
    }

    /// Fails for a year outside the `time` crate's range.
    impl TryFrom<Date> for time::Date {
        type Error = time::error::ComponentRange;

        fn try_from(date: Date) -> Result<time::Date, Self::Error> {
            let month = time::Month::try_from(date.month)?;
            time::Date::from_calendar_date(date.year, month, date.day)
        }
    }
}

#[cfg(feature = "chrono")]
mod chrono_conversions {
    use chrono::Datelike;

    use super::Date;

    impl From<chrono::NaiveDate> for Date {
        fn from(date: chrono::NaiveDate) -> Date {
            Date {
                year: date.year(),
                month: date.month() as u8,
                day: date.day() as u8,
            }
        }
    }

    /// A [`Date`] outside the years `chrono` can hold.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DateOutOfRange;

    impl std::fmt::Display for DateOutOfRange {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("date out of chrono's range")
        }
    }

    impl std::error::Error for DateOutOfRange {}

    /// Fails for a year outside `chrono`'s range.
    impl TryFrom<Date> for chrono::NaiveDate {
        type Error = DateOutOfRange;

        fn try_from(date: Date) -> Result<chrono::NaiveDate, DateOutOfRange> {
            chrono::NaiveDate::from_ymd_opt(date.year, u32::from(date.month), u32::from(date.day))
                .ok_or(DateOutOfRange)
        }
    }
}

#[cfg(feature = "chrono")]
pub use chrono_conversions::DateOutOfRange;

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        text.parse().unwrap()
    }

    #[test]
    fn invalid_days_and_months_are_refused() {
        assert!(Date::new(2024, 2, 29).is_some());
        assert!(Date::new(2023, 2, 29).is_none());
        assert!(Date::new(1900, 2, 29).is_none());
        assert!(Date::new(2000, 2, 29).is_some());
        assert!(Date::new(2024, 13, 1).is_none());
        assert!(Date::new(2024, 4, 31).is_none());
        assert!(Date::new(2024, 4, 0).is_none());
    }

    #[test]
    fn weekdays_match_known_dates() {
        assert_eq!(date("1970-01-01").weekday(), Weekday::Thursday);
        assert_eq!(date("2000-01-01").weekday(), Weekday::Saturday);
        assert_eq!(date("2026-11-29").weekday(), Weekday::Sunday);
        assert_eq!(date("1969-12-31").weekday(), Weekday::Wednesday);
    }

    #[test]
    fn adding_days_crosses_months_years_and_leap_days() {
        assert_eq!(date("2024-02-28").add_days(1), date("2024-02-29"));
        assert_eq!(date("2024-02-29").add_days(1), date("2024-03-01"));
        assert_eq!(date("2023-12-31").add_days(1), date("2024-01-01"));
        assert_eq!(date("2024-01-01").add_days(-1), date("2023-12-31"));
        assert_eq!(date("1970-01-01").add_days(-1), date("1969-12-31"));
        assert_eq!(date("2000-01-01").add_days(366), date("2001-01-01"));
    }

    #[test]
    fn adding_more_days_than_a_date_holds_stops_at_the_last_or_first() {
        let last = Date::new(i32::MAX, 12, 31).unwrap();
        let first = Date::new(i32::MIN, 1, 1).unwrap();
        for from in ["1969-12-31", "1970-01-01", "1970-01-02"] {
            assert_eq!(date(from).add_days(i64::MAX), last);
            assert_eq!(date(from).add_days(i64::MIN), first);
        }
    }

    #[test]
    fn every_day_over_four_centuries_round_trips() {
        let mut day = date("1800-01-01");
        let mut count = day.days_since_epoch();
        while day < date("2200-01-01") {
            assert_eq!(from_days(count), day);
            let next = day.add_days(1);
            assert_eq!(next.days_since_epoch(), count + 1);
            day = next;
            count += 1;
        }
    }

    #[test]
    fn adding_months_keeps_the_day_where_the_month_has_it() {
        assert_eq!(date("2024-01-31").add_months(1), date("2024-02-29"));
        assert_eq!(date("2023-01-31").add_months(1), date("2023-02-28"));
        assert_eq!(date("2024-11-15").add_months(2), date("2025-01-15"));
        assert_eq!(date("2024-01-15").add_months(-1), date("2023-12-15"));
        assert_eq!(date("2024-03-31").add_months(-13), date("2023-02-28"));
    }

    #[test]
    fn display_and_parse_round_trip() {
        assert_eq!(date("2026-11-29").to_string(), "2026-11-29");
        assert_eq!(Date::new(-44, 3, 15).unwrap().to_string(), "-0044-03-15");
        assert_eq!(date("-0044-03-15"), Date::new(-44, 3, 15).unwrap());
        assert!("2026-02-30".parse::<Date>().is_err());
        assert!("2026-11".parse::<Date>().is_err());
        assert!("tomorrow".parse::<Date>().is_err());
    }

    #[cfg(feature = "time")]
    #[test]
    fn converts_to_and_from_time() {
        let theirs = time::Date::from_calendar_date(2024, time::Month::February, 29).unwrap();
        let ours = Date::from(theirs);
        assert_eq!(ours, date("2024-02-29"));
        assert_eq!(time::Date::try_from(ours), Ok(theirs));
        assert!(time::Date::try_from(Date::new(i32::MAX, 1, 1).unwrap()).is_err());
    }

    #[cfg(feature = "chrono")]
    #[test]
    fn converts_to_and_from_chrono() {
        let theirs = chrono::NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let ours = Date::from(theirs);
        assert_eq!(ours, date("2024-02-29"));
        assert_eq!(chrono::NaiveDate::try_from(ours), Ok(theirs));
        assert_eq!(
            chrono::NaiveDate::try_from(Date::new(i32::MAX, 1, 1).unwrap()),
            Err(DateOutOfRange)
        );
    }

    #[test]
    fn weekdays_wrap_around_the_week() {
        assert_eq!(Weekday::Saturday.plus(2), Weekday::Monday);
        assert_eq!(Weekday::Monday.plus(6), Weekday::Sunday);
        assert_eq!(Weekday::Sunday.number_from_monday(), 6);
    }
}
