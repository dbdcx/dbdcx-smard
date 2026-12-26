//! Dates and times of ISO 8601.

/// The days since 1970 of a text that begins with `YYYY-MM-DD`.
fn date(text: &str) -> Option<i32> {
    let (date, rest) = text.trim().split_at_checked(10)?;
    if !(rest.is_empty() || rest.starts_with(['T', ' ', 'Z'])) {
        return None;
    }
    let mut parts = date.split('-').map(str::parse::<i32>);
    let (year, month, day) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + i32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=days).contains(&day) || parts.next().is_some() {
        return None;
    }
    // Years that begin in March, so that the leap day is the last one
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let day_of_year = (153 * month + 2) / 5 + day - 1;
    Some(365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + day_of_year - 719_468)
}

/// The microseconds since 1970 of a date, which can have a time and an offset. Without an offset it is UTC.
pub fn timestamp(text: &str) -> Option<i64> {
    let (day, rest) = text.trim().split_at_checked(10)?;
    let days = i64::from(date(day)?);
    let (time, offset) = match rest.find(['Z', '+', '-']) {
        Some(at) => (&rest[..at], offset(&rest[at..])?),
        None => (rest, 0),
    };
    let time = match time {
        "" => 0,
        time => clock(time.strip_prefix(['T', ' '])?)?,
    };
    Some((days * 86_400 - offset) * 1_000_000 + time)
}

/// The seconds of `Z` or `+hh:mm`.
fn offset(text: &str) -> Option<i64> {
    if text == "Z" {
        return Some(0);
    }
    let seconds = clock(&text[1..])? / 1_000_000;
    Some(if text.starts_with('-') { -seconds } else { seconds })
}

/// The microseconds of `hh:mm`, `hh:mm:ss` or `hh:mm:ss.fff`.
fn clock(text: &str) -> Option<i64> {
    let (time, fraction) = text.split_once('.').unwrap_or((text, ""));
    let parts: Option<Vec<i64>> = time.split(':').map(|part| part.parse().ok()).collect();
    let (hours, minutes, seconds) = match parts?[..] {
        [hours, minutes] => (hours, minutes, 0),
        [hours, minutes, seconds] => (hours, minutes, seconds),
        _ => return None,
    };
    if !(0..=24).contains(&hours) || !(0..60).contains(&minutes) || !(0..=60).contains(&seconds) {
        return None;
    }
    if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let digits: String = fraction.chars().chain("000000".chars()).take(6).collect();
    Some(((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + digits.parse::<i64>().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_days_since_1970() {
        for (text, days) in [
            ("1970-01-01", Some(0)),
            ("1969-12-31", Some(-1)),
            ("2000-02-29", Some(11_016)),
            ("2026-12-25T10:00:00", Some(20_812)),
            ("2026-12-25Z", Some(20_812)),
            ("2023-02-29", None),
            ("2023-13-01", None),
            ("2023-01-01x", None),
            ("25.12.2026", None),
        ] {
            assert_eq!(date(text), days, "{text}");
        }
    }

    #[test]
    fn timestamps_are_microseconds_since_1970() {
        for (text, seconds) in [
            ("1970-01-02", Some(86_400.0)),
            ("1970-01-02Z", Some(86_400.0)),
            ("1970-01-01T01:00:00Z", Some(3_600.0)),
            ("1970-01-01T01:00:00+01:00", Some(0.0)),
            ("1970-01-01 00:00:01.25-01:30", Some(5_401.25)),
            ("1970-01-01T00:01", Some(60.0)),
            ("1970-01-01T25:00:00Z", None),
            ("1970-01-01T01:00:00+x", None),
            ("1970-01-01T", None),
            ("30.03.2026", None),
        ] {
            assert_eq!(timestamp(text), seconds.map(|s: f64| (s * 1e6) as i64), "{text}");
        }
    }
}
