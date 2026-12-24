//! Stata stores a date as a count from the start of 1960, and the variable's
//! display format says what it counts. The rows show the date, as Stata does.

use chrono::{Duration, NaiveDate};

/// `stored` as a date under a format such as `%td` or `%tmCCYY-NN`, or `None`
/// for a format that shows the number itself. What follows the kind of date
/// is left out: every date is written the way Stata writes it by default.
/// `%tC` counts leap seconds, which this does not know.
pub(super) fn date_text(format: &str, stored: &str) -> Option<String> {
    let format = format.strip_prefix('%')?;
    let format = format.strip_prefix('-').unwrap_or(format);
    let kind = match format.strip_prefix('t') {
        Some(rest) => rest.chars().next()?,
        // `%d` is how releases before Stata 10 wrote `%td`.
        None if format.starts_with('d') => 'd',
        None => return None,
    };
    let count = stored
        .parse::<f64>()
        .ok()
        .filter(|count| count.is_finite() && count.abs() < 1e15)?
        .floor() as i64;
    let start = NaiveDate::from_ymd_opt(1960, 1, 1)?.and_hms_opt(0, 0, 0)?;
    // Periods of a year, counted from its first.
    let period = |of_year: i64, letter: char| {
        let year = 1960 + count.div_euclid(of_year);
        (100..10_000)
            .contains(&year)
            .then(|| format!("{year}{letter}{}", count.rem_euclid(of_year) + 1))
    };
    let written = match kind {
        'd' => start
            .checked_add_signed(Duration::try_days(count)?)?
            .format("%d%b%Y")
            .to_string(),
        'c' => start
            .checked_add_signed(Duration::try_milliseconds(count)?)?
            .format("%d%b%Y %H:%M:%S")
            .to_string(),
        'w' => return period(52, 'w'),
        'm' => return period(12, 'm'),
        'q' => return period(4, 'q'),
        'h' => return period(2, 'h'),
        _ => return None,
    };
    Some(written.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::date_text;

    #[test]
    fn dates_read_as_stata_writes_them() {
        for (format, stored, shown) in [
            ("%td", "21915", "01jan2020"),
            ("%-tdCCYY-NN-DD", "-1", "31dec1959"),
            ("%d", "0", "01jan1960"),
            ("%tc", "1893456000000", "01jan2020 00:00:00"),
            ("%tm", "720", "2020m1"),
            ("%tm", "-1", "1959m12"),
            ("%tq", "243", "2020q4"),
            ("%tw", "3120", "2020w1"),
            ("%th", "121", "2020h2"),
        ] {
            assert_eq!(
                date_text(format, stored).as_deref(),
                Some(shown),
                "{format}"
            );
        }
        for (format, stored) in [
            ("%9.0g", "21915"),
            ("%ty", "2020"),
            ("%tC", "1893456000000"),
            ("%td", "text"),
            ("%td", "1e14"),
            ("", "1"),
        ] {
            assert_eq!(date_text(format, stored), None, "{format}");
        }
    }
}
