//! HTTP-date parsing for the IMF-fixdate form servers send, for example
//! `Fri, 16 Oct 2026 06:30:00 GMT`. Returns seconds since the Unix epoch.
//! Obsolete HTTP-date forms (RFC 850 and asctime) are not accepted; callers
//! treat an unparseable date as absent and fall back to other headers.

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parse an IMF-fixdate HTTP-date into epoch seconds.
pub fn parse_http_date(value: &str) -> Option<u64> {
    let text = value.trim();
    // Drop the weekday: everything up to and including the first comma.
    let rest = match text.split_once(',') {
        Some((_, after)) => after.trim(),
        None => text,
    };
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    // day month year time GMT
    if tokens.len() != 5 || tokens[4] != "GMT" {
        return None;
    }
    let day: u32 = tokens[0].parse().ok()?;
    let month = MONTHS.iter().position(|name| *name == tokens[1])? as u32 + 1;
    let year: i64 = tokens[2].parse().ok()?;
    let mut time_parts = tokens[3].split(':');
    let hour: u32 = time_parts.next()?.parse().ok()?;
    let minute: u32 = time_parts.next()?.parse().ok()?;
    let second: u32 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    if !(1970..=9999).contains(&year) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let epoch = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour * 3600 + minute * 60 + second))?;
    u64::try_from(epoch).ok()
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Days since 1970-01-01 for a civil date. Howard Hinnant's algorithm.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 {
        i64::from(month - 3)
    } else {
        i64::from(month + 9)
    };
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::parse_http_date;

    #[test]
    fn parses_imf_fixdate() {
        // 2026-12-31 15:56:23 GMT, from the live recheck in M2.
        assert_eq!(
            parse_http_date("Thu, 31 Dec 2026 15:56:23 GMT"),
            Some(1_798_732_583)
        );
        assert_eq!(
            parse_http_date("Fri, 16 Oct 2026 06:30:00 GMT"),
            Some(1_792_132_200)
        );
    }

    #[test]
    fn rejects_garbage_and_impossible_dates() {
        assert_eq!(parse_http_date(""), None);
        assert_eq!(parse_http_date("tomorrow"), None);
        assert_eq!(parse_http_date("Thu, 32 Dec 2026 15:56:23 GMT"), None);
        assert_eq!(parse_http_date("Thu, 31 Foo 2026 15:56:23 GMT"), None);
        assert_eq!(parse_http_date("Thu, 31 Dec 2026 25:56:23 GMT"), None);
        assert_eq!(parse_http_date("Thu, 29 Feb 2026 00:00:00 GMT"), None);
        assert_eq!(
            parse_http_date("Tue, 29 Feb 2028 00:00:00 GMT"),
            Some(1_835_395_200)
        );
        assert_eq!(parse_http_date("31 Dec 2026 15:56:23"), None);
        assert_eq!(parse_http_date("31 Dec 2026 15:56:23 PST"), None);
    }
}
