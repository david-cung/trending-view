use chrono::{DateTime, Utc};

/// Current UTC time as unix seconds. All persisted timestamps use this unit.
pub fn now_ts() -> i64 {
    Utc::now().timestamp()
}

/// Parses an RFC 3339 timestamp (as returned by the YouTube Data API) into unix seconds.
pub fn parse_rfc3339(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.with_timezone(&Utc).timestamp())
}

/// Formats unix seconds as RFC 3339 (UTC, `Z` suffix).
pub fn to_rfc3339(ts: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Parses an ISO 8601 duration such as `PT1H2M3S` or `P1DT2H` into seconds.
///
/// YouTube returns `P0D` for live streams that have not ended; that yields `Some(0)`.
pub fn parse_iso8601_duration(value: &str) -> Option<i64> {
    let rest = value.strip_prefix('P')?;
    let mut total: i64 = 0;
    let mut in_time = false;
    let mut number = String::new();
    let mut saw_component = false;
    for ch in rest.chars() {
        match ch {
            'T' => {
                if !number.is_empty() {
                    return None;
                }
                in_time = true;
            }
            '0'..='9' => number.push(ch),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                saw_component = true;
                let factor = match (unit, in_time) {
                    ('W', false) => 7 * 86_400,
                    ('D', false) => 86_400,
                    ('H', true) => 3_600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
                total = total.checked_add(n.checked_mul(factor)?)?;
            }
        }
    }
    if !number.is_empty() || !saw_component {
        return None;
    }
    Some(total)
}

/// The YouTube Data API daily quota resets at midnight Pacific Time. We approximate
/// Pacific Time as UTC-8 (ignoring DST) which errs on the side of resetting late.
pub fn quota_day(ts: i64) -> String {
    let shifted = ts - 8 * 3600;
    DateTime::<Utc>::from_timestamp(shifted, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Unix timestamp at which the quota day containing `ts` started.
pub fn quota_day_start(ts: i64) -> i64 {
    let shifted = ts - 8 * 3600;
    shifted - shifted.rem_euclid(86_400) + 8 * 3600
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_durations() {
        assert_eq!(parse_iso8601_duration("PT1H2M3S"), Some(3723));
        assert_eq!(parse_iso8601_duration("PT45S"), Some(45));
        assert_eq!(parse_iso8601_duration("P1DT1S"), Some(86_401));
        assert_eq!(parse_iso8601_duration("P0D"), Some(0));
        assert_eq!(parse_iso8601_duration("PT"), None);
        assert_eq!(parse_iso8601_duration("garbage"), None);
        assert_eq!(parse_iso8601_duration("PT5X"), None);
    }

    #[test]
    fn parses_rfc3339() {
        assert_eq!(parse_rfc3339("1970-01-01T00:01:00Z"), Some(60));
        assert_eq!(parse_rfc3339("not a date"), None);
        assert_eq!(to_rfc3339(60).as_deref(), Some("1970-01-01T00:01:00Z"));
    }

    #[test]
    fn quota_day_boundaries() {
        // 2024-01-02T07:59:59Z is still 2024-01-01 in UTC-8.
        let ts = parse_rfc3339("2024-01-02T07:59:59Z").unwrap();
        assert_eq!(quota_day(ts), "2024-01-01");
        assert_eq!(quota_day(ts + 1), "2024-01-02");
        assert_eq!(quota_day_start(ts + 1), ts + 1);
        assert_eq!(quota_day_start(ts), ts + 1 - 86_400);
    }
}
