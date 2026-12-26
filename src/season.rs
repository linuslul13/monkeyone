//! Which edition of the logo fits today: seasons, holidays and a few fun days.

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use iced::{color, Color};

use crate::lang::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Original,
    NewYear,
    Winter,
    Valentine,
    StPatrick,
    Spring,
    Easter,
    Summer,
    Pride,
    Oktoberfest,
    Germany,
    Autumn,
    Halloween,
    HalloweenNight,
    BlackFriday,
    Cyber,
    Christmas,
    MonkeyDay,
}

/// Single days win over holiday weeks, those win over seasons. The rest of the
/// year belongs to the original logo.
pub fn edition(day: NaiveDate) -> Edition {
    let date = (day.month(), day.day());
    let from_easter = easter(day.year()).map_or(i64::MAX, |e| (day - e).num_days());
    let black_friday = nth_weekday(day.year(), 11, Weekday::Thu, 4) + Duration::days(1);
    let oktoberfest_start = NaiveDate::from_ymd_opt(day.year(), 9, 16).map(|d| on_or_after(d, Weekday::Sat));
    let oktoberfest_end = nth_weekday(day.year(), 10, Weekday::Sun, 1);

    match date {
        (12, 14) => Edition::MonkeyDay,
        (10, 3) => Edition::Germany,
        (10, 31) => Edition::HalloweenNight,
        (3, 17) => Edition::StPatrick,
        // Good Friday's eve to Easter Monday
        _ if (-3..=1).contains(&from_easter) => Edition::Easter,
        _ if day == black_friday => Edition::BlackFriday,
        _ if day == black_friday + Duration::days(3) => Edition::Cyber,
        (12, 31) | (1, 1..=2) => Edition::NewYear,
        (2, 12..=14) => Edition::Valentine,
        (6, 24..=30) => Edition::Pride,
        (10, 25..=30) => Edition::Halloween,
        (12, 1..=27) => Edition::Christmas,
        _ if oktoberfest_start.is_some_and(|s| day >= s) && day <= oktoberfest_end => Edition::Oktoberfest,
        (12, _) | (1, _) => Edition::Winter,
        (3, 20..) | (4, 1..=20) => Edition::Spring,
        (6, 21..) | (7, _) => Edition::Summer,
        (10, _) | (11, 1..=15) => Edition::Autumn,
        _ => Edition::Original,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Snow,
    Heart,
    Star,
    Leaf,
    Dot,
}

/// What falls through the window.
#[derive(Debug, Clone, Copy)]
pub struct Party {
    pub shape: Shape,
    pub colors: &'static [Color],
}

impl Edition {
    pub fn party(self) -> Option<Party> {
        let (shape, colors): (Shape, &'static [Color]) = match self {
            Edition::Original | Edition::Cyber => return None,
            Edition::Christmas => (Shape::Snow, &const { [color!(0x9adcf4), color!(0x5db8f0), color!(0xffffff)] }),
            Edition::NewYear => (Shape::Star, &const { [color!(0xffb900), color!(0x8d6ff0), color!(0xe85d9e)] }),
            Edition::Valentine => (Shape::Heart, &const { [color!(0xf0467a), color!(0xff9dbb), color!(0xd8376f)] }),
            Edition::StPatrick => (Shape::Leaf, &const { [color!(0x1f9d50), color!(0x5cc47f), color!(0xffb900)] }),
            Edition::Easter => (Shape::Dot, &const { [color!(0xf2a7c8), color!(0xa5d8a0), color!(0xffd45e), color!(0xa98be0)] }),
            Edition::Pride => (Shape::Heart, &const { [color!(0xe40303), color!(0xff8c00), color!(0xffd400), color!(0x12a14b), color!(0x4a6fe0), color!(0x9b45ae)] }),
            Edition::Oktoberfest => (Shape::Dot, &const { [color!(0x2f7dff), color!(0xc3d5fb), color!(0xffb900)] }),
            Edition::Germany => (Shape::Star, &const { [color!(0x6b6b70), color!(0xdd0000), color!(0xffce00)] }),
            Edition::Halloween => (Shape::Leaf, &const { [color!(0xff7a1a), color!(0x8d55dd), color!(0xffb900)] }),
            Edition::HalloweenNight => (Shape::Star, &const { [color!(0xffb900), color!(0x8d55dd), color!(0xff7a1a)] }),
            Edition::BlackFriday => (Shape::Star, &const { [color!(0xffb900), color!(0x2f7dff)] }),
            Edition::MonkeyDay => (Shape::Leaf, &const { [color!(0xffb900), color!(0x1f9d50), color!(0x5cc47f)] }),
            Edition::Winter => (Shape::Snow, &const { [color!(0x9adcf4), color!(0x5db8f0)] }),
            Edition::Spring => (Shape::Leaf, &const { [color!(0xf2a7c8), color!(0x5cc47f)] }),
            Edition::Summer => (Shape::Dot, &const { [color!(0xffb900), color!(0x0f8fb0)] }),
            Edition::Autumn => (Shape::Leaf, &const { [color!(0xd9822b), color!(0xb5541c), color!(0xffb900)] }),
        };
        Some(Party { shape, colors })
    }
}

/// The words of the day and the colour behind them, on holidays only.
pub fn greeting(day: NaiveDate) -> Option<(&'static str, Color)> {
    Some(match edition(day) {
        Edition::Christmas if day.day() < 24 => (tr("Schöne Adventszeit!", "Happy holidays!"), color!(0xba1e3d)),
        Edition::Christmas => (tr("Frohe Weihnachten!", "Merry Christmas!"), color!(0xba1e3d)),
        Edition::NewYear if day.month() == 12 => (tr("Guten Rutsch!", "Have a great New Year’s Eve!"), color!(0x5b3cc4)),
        Edition::NewYear => (tr("Frohes neues Jahr!", "Happy New Year!"), color!(0x5b3cc4)),
        Edition::Valentine => (tr("Schönen Valentinstag!", "Happy Valentine’s Day!"), color!(0xb8245c)),
        Edition::StPatrick => ("Happy St. Patrick’s Day!", color!(0x14733a)),
        Edition::Easter => (tr("Frohe Ostern!", "Happy Easter!"), color!(0x7a3b99)),
        Edition::Pride => ("Happy Pride!", color!(0x6b2fb5)),
        Edition::Oktoberfest => ("O’zapft is!", color!(0x3f6148)),
        Edition::Germany => (tr("Schönen Tag der Deutschen Einheit!", "Happy German Unity Day!"), color!(0x141414)),
        Edition::Halloween => ("Happy Halloween!", color!(0xb84a00)),
        Edition::HalloweenNight => ("Happy Halloween!", color!(0x5a3796)),
        Edition::BlackFriday => (tr("Black Friday: 100 % Rabatt, wie jeden Tag.", "Black Friday: 100% off, like every day."), color!(0x1c2f5c)),
        Edition::MonkeyDay => (tr("Alles Gute zum Tag des Affen!", "Happy Monkey Day!"), color!(0x14704a)),
        _ => return None,
    })
}

fn on_or_after(day: NaiveDate, weekday: Weekday) -> NaiveDate {
    let ahead = (7 + weekday.num_days_from_monday() - day.weekday().num_days_from_monday()) % 7;
    day + Duration::days(ahead.into())
}

fn nth_weekday(year: i32, month: u32, weekday: Weekday, n: i64) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
    on_or_after(first, weekday) + Duration::weeks(n - 1)
}

/// Easter Sunday in the Gregorian calendar (Meeus/Jones/Butcher).
fn easter(year: i32) -> Option<NaiveDate> {
    let a = year % 19;
    let (b, c) = (year / 100, year % 100);
    let g = (8 * b + 13) / 25;
    let h = (19 * a + b - b / 4 - g + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    NaiveDate::from_ymd_opt(year, (n / 31) as u32, (n % 31 + 1) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editions_follow_the_calendar() {
        for (y, m, d, want) in [
            (2026, 12, 26, Edition::Christmas),
            (2026, 12, 14, Edition::MonkeyDay),
            (2026, 12, 29, Edition::Winter),
            (2026, 12, 31, Edition::NewYear),
            (2027, 1, 2, Edition::NewYear),
            (2027, 1, 3, Edition::Winter),
            (2027, 2, 1, Edition::Original),
            (2027, 2, 14, Edition::Valentine),
            (2027, 3, 17, Edition::StPatrick),
            (2027, 3, 25, Edition::Easter), // Easter Sunday: 28 March
            (2027, 3, 29, Edition::Easter),
            (2027, 3, 30, Edition::Spring),
            (2027, 5, 20, Edition::Original),
            (2027, 6, 28, Edition::Pride),
            (2027, 7, 15, Edition::Summer),
            (2027, 9, 17, Edition::Original),
            (2027, 9, 18, Edition::Oktoberfest),
            (2027, 10, 2, Edition::Oktoberfest),
            (2027, 10, 3, Edition::Germany),
            (2027, 10, 10, Edition::Autumn),
            (2027, 10, 30, Edition::Halloween),
            (2027, 10, 31, Edition::HalloweenNight),
            (2027, 11, 26, Edition::BlackFriday),
            (2027, 11, 29, Edition::Cyber),
            (2028, 4, 16, Edition::Easter),
        ] {
            assert_eq!(edition(NaiveDate::from_ymd_opt(y, m, d).unwrap()), want, "{y}-{m}-{d}");
        }
    }

    #[test]
    fn greetings_come_on_holidays_only() {
        let day = |m, d| NaiveDate::from_ymd_opt(2027, m, d).unwrap();
        assert!(greeting(day(12, 25)).is_some());
        assert_ne!(greeting(day(12, 20)).map(|g| g.0), greeting(day(12, 25)).map(|g| g.0));
        assert_ne!(greeting(day(12, 31)).map(|g| g.0), greeting(day(1, 1)).map(|g| g.0));
        assert!(greeting(day(1, 15)).is_none());
        assert!(greeting(day(7, 15)).is_none());
    }
}
