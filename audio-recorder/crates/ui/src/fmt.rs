pub fn clock(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

pub fn size(bytes: u64) -> String {
    let mib = bytes as f64 / 1_048_576.0;
    if mib >= 1024.0 { format!("{:.1} GiB", mib / 1024.0) } else { format!("{mib:.1} MiB") }
}

pub fn local_time(rfc3339: &str) -> String {
    let date = js_sys::Date::new(&without_fraction(rfc3339).into());
    let utc_ms = date.get_time();
    if utc_ms.is_nan() {
        return rfc3339.to_string();
    }
    let behind_utc = date.get_timezone_offset();
    let shifted = js_sys::Date::new(&(utc_ms - behind_utc * 60_000.0).into());
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}",
        shifted.get_utc_full_year(),
        shifted.get_utc_month() + 1,
        shifted.get_utc_date(),
        shifted.get_utc_hours(),
        shifted.get_utc_minutes(),
        shifted.get_utc_seconds(),
        offset_suffix(behind_utc as i32),
    )
}

pub fn session_time(name: &str) -> String {
    match parse_session_name(name) {
        Some((utc, None)) => local_time(&utc),
        Some((utc, Some(n))) => format!("{} ({n})", local_time(&utc)),
        None => name.to_string(),
    }
}

fn without_fraction(rfc3339: &str) -> String {
    match rfc3339.split_once('.') {
        Some((whole, rest)) => format!("{whole}{}", rest.trim_start_matches(|c: char| c.is_ascii_digit())),
        None => rfc3339.to_string(),
    }
}

fn parse_session_name(name: &str) -> Option<(String, Option<u32>)> {
    const SHAPE: &[u8] = b"0000-00-00T00-00-00";
    let stamp = name.get(..SHAPE.len())?;
    let shaped = stamp.bytes().zip(SHAPE).all(|(c, &s)| if s == b'0' { c.is_ascii_digit() } else { c == s });
    if !shaped {
        return None;
    }
    let suffix = match &name[SHAPE.len()..] {
        "" => None,
        rest => Some(rest.strip_prefix('-')?.parse().ok()?),
    };
    let (date, time) = stamp.split_once('T')?;
    Some((format!("{date}T{}Z", time.replace('-', ":")), suffix))
}

fn offset_suffix(minutes_behind_utc: i32) -> String {
    let sign = if minutes_behind_utc > 0 { '-' } else { '+' };
    let minutes = minutes_behind_utc.unsigned_abs();
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_names() {
        let utc = "2026-12-27T01:05:50Z".to_string();
        assert_eq!(parse_session_name("2026-12-27T01-05-50"), Some((utc.clone(), None)));
        assert_eq!(parse_session_name("2026-12-27T01-05-50-1"), Some((utc, Some(1))));
        for other in ["", "meeting", "2026-12-27T01-05-50-copy", "2026-12-27T01-05-501", "2026-12-27T01-05-5é"] {
            assert_eq!(parse_session_name(other), None, "{other}");
        }
    }

    #[test]
    fn offsets() {
        assert_eq!(offset_suffix(300), "-05:00");
        assert_eq!(offset_suffix(-330), "+05:30");
        assert_eq!(offset_suffix(0), "+00:00");
    }

    #[test]
    fn fractions() {
        assert_eq!(without_fraction("2026-12-27T01:05:50.123456789Z"), "2026-12-27T01:05:50Z");
        assert_eq!(without_fraction("2026-12-27T01:05:50Z"), "2026-12-27T01:05:50Z");
    }
}
