//! How a workbook shows a stored number. A date is stored as a count of days, which says
//! nothing to a person.

/// The kinds of number that are shown differently from how they are stored.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) enum Format {
    #[default]
    Plain,
    Percent,
    Date,
    Time,
    DateTime,
    /// A length of time, which may be longer than a day.
    Length,
}

/// The first day a workbook cannot name, 1 January 10000.
const LAST_DAY: f64 = 2_958_466.0;
/// From the first day of the 1900 count to that of the 1904 count.
const TO_1904: f64 = 1_462.0;

impl Format {
    /// The format with a number that every program knows.
    pub(crate) fn built_in(id: &str) -> Self {
        match id.parse::<u16>().unwrap_or(0) {
            9 | 10 => Self::Percent,
            14..=17 | 27..=31 | 36 | 50..=58 => Self::Date,
            18..=21 | 32..=35 | 45 | 47 => Self::Time,
            22 => Self::DateTime,
            46 => Self::Length,
            _ => Self::Plain,
        }
    }

    /// The format a workbook spells out, such as `[$-407]dd/mm/yy;@`.
    pub(crate) fn of(code: &str) -> Self {
        let (mut date, mut time, mut month, mut length, mut percent) =
            (false, false, false, false, false);
        let mut chars = code.chars();
        while let Some(char) = chars.next() {
            match char.to_ascii_lowercase() {
                // Words in quotes and a sign after one of these stand for themselves.
                '"' => {
                    chars.by_ref().find(|&end| end == '"');
                }
                '\\' | '_' | '*' => {
                    chars.next();
                }
                // A colour, a language or a condition; or hours, minutes or seconds in all.
                '[' => {
                    let inside: String = chars.by_ref().take_while(|&end| end != ']').collect();
                    length |=
                        !inside.is_empty() && inside.chars().all(|char| "hmsHMS".contains(char));
                }
                // The formats for negative numbers, zero and text.
                ';' => break,
                'y' | 'd' => date = true,
                'h' | 's' => time = true,
                'm' => month = true,
                '%' => percent = true,
                _ => {}
            }
        }
        match (date || (month && !time && !length), time) {
            _ if length => Self::Length,
            (true, true) => Self::DateTime,
            (true, false) => Self::Date,
            (false, true) => Self::Time,
            _ if percent => Self::Percent,
            _ => Self::Plain,
        }
    }

    /// How `stored` is shown; `None` when it is shown as it is stored.
    pub(crate) fn show(self, stored: &str, from_1904: bool) -> Option<String> {
        let number: f64 = stored.trim().parse().ok()?;
        let is_time = !matches!(self, Self::Plain | Self::Percent);
        if is_time && (0.0..LAST_DAY).contains(&number) {
            let number = if from_1904 && self != Self::Length {
                number + TO_1904
            } else {
                number
            };
            return Some(self.show_time(number));
        }
        if self == Self::Percent {
            return Some(format!("{}%", plain(number * 100.0)?));
        }
        plain(number)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the number lies between 0 and the last day a workbook can name"
    )]
    fn show_time(self, number: f64) -> String {
        let seconds = (number * 86_400.0).round() as i64;
        let (hours, minute, second) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
        let clock = |hours: i64| match second {
            0 => format!("{hours:02}:{minute:02}"),
            _ => format!("{hours:02}:{minute:02}:{second:02}"),
        };
        match self {
            Self::Length => clock(hours),
            Self::Time => clock(hours % 24),
            Self::DateTime => format!("{} {}", date(hours / 24), clock(hours % 24)),
            _ => date(number as i64),
        }
    }
}

/// A number as programs show it: with 15 digits, because the last ones are noise of the
/// computer. `None` for one that would be endless.
fn plain(number: f64) -> Option<String> {
    let size = number.abs();
    if !number.is_finite() || size >= 1e15 || (size > 0.0 && size < 1e-9) {
        return None;
    }
    let rounded: f64 = format!("{number:.14e}").parse().ok()?;
    Some(rounded.to_string())
}

/// The date of a day in the 1900 count, in which 1 January 1900 is day 1. The count has a 29
/// February 1900 that never was, so it is one day ahead from there on.
fn date(day: i64) -> String {
    // Days since 1 March of the year 0, so that a leap day ends a year.
    let day = day + if day < 60 { 693_900 } else { 693_899 };
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day_of_month = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    format!(
        "{:04}-{month:02}-{day_of_month:02}",
        era * 400 + year + next
    )
}
