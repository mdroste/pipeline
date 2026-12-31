//! Excel stores a date as a count of days, and only the cell's number format
//! says that the count is one. The value alone never makes a number a date.

use chrono::{Datelike, Duration, NaiveDate};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// The day after 31 December 9999, the last date Excel shows.
const DAYS_END: f64 = 2_958_466.0;

/// Stands in for a built-in format with no universal code. Those IDs depend on
/// the workbook's locale, so only their reserved date ranges say what they are.
const UNNAMED_BUILTIN: &str = "built-in format ";
pub(super) fn unnamed(id: u32) -> String {
    format!("{UNNAMED_BUILTIN}{id}")
}
fn builtin_date(id: u32) -> bool {
    matches!(id, 27..=36 | 50..=58 | 71..=81)
}

/// One of the parts between semicolons, which show positive numbers, negative
/// numbers, zero and text.
#[derive(Default)]
struct Section {
    /// Its characters in lower case, without quoted text, escaped characters,
    /// spacing, and the colour or locale in brackets.
    letters: String,
    /// A duration, such as `[h]:mm`, which can pass 24 hours.
    elapsed: bool,
    /// Used only for some numbers, such as `[<1]h:mm`.
    conditional: bool,
}
impl Section {
    fn time(&self) -> bool {
        self.elapsed || self.letters.contains(['h', 's'])
    }
    /// `m` is a minute beside hours or seconds, and a month otherwise.
    fn date(&self) -> bool {
        self.letters.contains(['y', 'd']) || (!self.time() && self.letters.contains('m'))
    }
}
fn sections(code: &str) -> Vec<Section> {
    let mut found = vec![Section::default()];
    if code.eq_ignore_ascii_case("general") {
        return found;
    }
    let (mut quoted, mut skip) = (false, false);
    let mut bracket: Option<String> = None;
    for c in code.chars() {
        let Some(section) = found.last_mut() else {
            break;
        };
        if skip {
            skip = false;
        } else if quoted {
            quoted = c != '"';
        } else if let Some(inside) = bracket.as_mut() {
            if c != ']' {
                inside.push(c.to_ascii_lowercase());
                continue;
            }
            section.elapsed |= matches!(inside.as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss");
            section.conditional |= inside.starts_with(['<', '>', '=']);
            bracket = None;
        } else {
            match c {
                '"' => quoted = true,
                // The next character is shown, left as a space, or repeated.
                '\\' | '_' | '*' => skip = true,
                '[' => bracket = Some(String::new()),
                ';' => found.push(Section::default()),
                c => section.letters.push(c.to_ascii_lowercase()),
            }
        }
    }
    found
}
/// Whether a number format renders dates or times.
pub(in crate::workbench::data) fn is_date_format(code: &str) -> bool {
    match code.strip_prefix(UNNAMED_BUILTIN) {
        Some(id) => id.parse().is_ok_and(builtin_date),
        None => sections(code).iter().any(|s| s.date() || s.time()),
    }
}

/// `stored` as the date, time or duration that `format` says it is, or `None`
/// where the format shows a number, or the file does not say which it shows.
/// Dates are written year first, whatever order the format has.
pub(super) fn date_text(format: &str, stored: &str, date1904: bool) -> Option<String> {
    // Such a format may be a date or a time, depending on the locale.
    if format.starts_with(UNNAMED_BUILTIN) {
        return None;
    }
    let sections = sections(format);
    let shown = sections.first()?;
    let (date, time) = (shown.date(), shown.time());
    if !(date || time) || sections.iter().any(|s| s.conditional) {
        return None;
    }
    let count = stored
        .parse::<f64>()
        .ok()
        .filter(|count| (0.0..DAYS_END).contains(count))?;
    // Excel counts in binary fractions of a day, so 14:30 can be a hair short.
    let ms = (count * DAY_MS as f64).round() as i64;
    let clock = |ms: i64| {
        let s = ms / 1000;
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    };
    if shown.elapsed {
        return Some(clock(ms));
    }
    let (day, clock) = (ms.div_euclid(DAY_MS), clock(ms.rem_euclid(DAY_MS)));
    if !date {
        return Some(clock);
    }
    // The 1900 system starts at day 1, and has a 29 February 1900 as day 60.
    let first = match day {
        _ if date1904 => (1904, 1, 1),
        0 | 60 => return None,
        1..=59 => (1899, 12, 31),
        _ => (1899, 12, 30),
    };
    let day = NaiveDate::from_ymd_opt(first.0, first.1, first.2)?
        .checked_add_signed(Duration::try_days(day)?)
        .filter(|day| day.year() < 10_000)?;
    Some(if time {
        format!("{day} {clock}")
    } else {
        day.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::{date_text, is_date_format, unnamed};

    #[test]
    fn dates_follow_the_format_and_the_date_system() {
        for (format, stored, shown) in [
            ("mm-dd-yy", "45291", "2023-12-31"),
            ("yyyy-mm-dd;@", "45291.75", "2023-12-31"),
            ("mmm", "45291", "2023-12-31"),
            ("[$-409]d mmm yyyy", "45291", "2023-12-31"),
            ("m/d/yy h:mm", "45291.604166666664", "2023-12-31 14:30:00"),
            ("h:mm AM/PM", "45291.604166666664", "14:30:00"),
            ("[h]:mm:ss", "1.5", "36:00:00"),
            ("mm:ss.0", "0.0006944444444444445", "00:01:00"),
            // Excel's own calendar at the turn of March 1900.
            ("yyyy-mm-dd", "1", "1900-01-01"),
            ("yyyy-mm-dd", "59", "1900-02-28"),
            ("yyyy-mm-dd", "61", "1900-03-01"),
            ("yyyy-mm-dd", "2958465", "9999-12-31"),
        ] {
            assert_eq!(
                date_text(format, stored, false).as_deref(),
                Some(shown),
                "{format} {stored}"
            );
        }
        for (stored, shown) in [("0", "1904-01-01"), ("43829", "2023-12-31")] {
            let found = date_text("yyyy-mm-dd", stored, true);
            assert_eq!(found.as_deref(), Some(shown), "{stored}");
        }
    }

    #[test]
    fn numbers_and_unclear_formats_are_left_alone() {
        for (format, stored) in [
            ("General", "45291"),
            ("0", "45291"),
            ("#,##0.00 \"days\"", "45291"),
            ("[Red]0.00;yyyy", "45291"),
            // Spacing as wide as the letters of an old currency sign.
            ("_-* #,##0.00\\ _D_M_-", "45291"),
            ("[<1]h:mm;yyyy-mm-dd", "45291"),
            ("yyyy-mm-dd", "0"),
            ("yyyy-mm-dd", "60"),
            ("yyyy-mm-dd", "-1"),
            ("yyyy-mm-dd", "2958466"),
            ("yyyy-mm-dd", "1e300"),
            ("yyyy-mm-dd", "text"),
        ] {
            assert_eq!(date_text(format, stored, false), None, "{format} {stored}");
        }
        assert_eq!(date_text("yyyy-mm-dd", "2958465", true), None);
        assert_eq!(date_text(&unnamed(31), "45291", false), None);
        assert!(is_date_format(&unnamed(31)) && !is_date_format("_-* #,##0.00\\ _D_M_-"));
    }
}
