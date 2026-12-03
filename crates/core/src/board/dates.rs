//! A task's start and due dates: calendar dates without time or zone, stored and synced as ISO `YYYY-MM-DD`.

use crate::{Error, Result};

/// An example in the format, for error messages.
const EXAMPLE: &str = "2026-03-14";

fn is_leap(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Parses a date given by a person or Claude: `""` (after trimming) = not set (`None`); otherwise exactly `YYYY-MM-DD`
/// naming a real calendar day (year 0001–9999). `field` names it in the error, e.g. "Due date".
pub(crate) fn parse(field: &str, value: &str) -> Result<Option<String>> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(None);
    }
    let b = v.as_bytes();
    let shaped = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !shaped {
        return Err(Error::Invalid(format!(
            "{field} \"{v}\" is not a date in the format YYYY-MM-DD (e.g. {EXAMPLE}): a calendar day, without a time."
        )));
    }
    let num = |r: std::ops::Range<usize>| v[r].parse::<u32>().unwrap_or(0);
    let (year, month, day) = (num(0..4), num(5..7), num(8..10));
    if year == 0 || !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return Err(Error::Invalid(format!(
            "{field} \"{v}\" is not a real day. Use the format YYYY-MM-DD (e.g. {EXAMPLE})."
        )));
    }
    Ok(Some(v.to_string()))
}

/// Checks that a start date is not after a due date (both set).
pub(crate) fn check_order(start: Option<&str>, due: Option<&str>) -> Result<()> {
    if let (Some(s), Some(d)) = (start, due) {
        // Same fixed-width format: string order is date order.
        if s > d {
            return Err(Error::Invalid(format!(
                "The start date ({s}) is after the due date ({d}). Pick a start date on or before the due date, or \
                 a later due date."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_real_days_only() {
        assert_eq!(
            parse("Due date", " 2026-03-14 ").unwrap().as_deref(),
            Some("2026-03-14")
        );
        assert_eq!(parse("Due date", "  ").unwrap(), None);
        assert_eq!(
            parse("Due date", "2024-02-29").unwrap().as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(
            parse("Due date", "2000-02-29").unwrap().as_deref(),
            Some("2000-02-29")
        );
        for bad in [
            "2026-02-30",
            "2026-02-29",
            "1900-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-04-31",
            "0000-01-01",
        ] {
            let e = parse("Due date", bad).unwrap_err().to_string();
            assert!(
                e.contains("not a real day") && e.contains("YYYY-MM-DD"),
                "{bad}: {e}"
            );
        }
        for bad in [
            "2026-2-3",
            "2026/03/14",
            "14-03-2026",
            "2026-03-14T10:00",
            "2026-03-14 10:00",
            "20260314",
            "２０２６-03-14",
            "+026-03-14",
            "tomorrow",
        ] {
            let e = parse("Start date", bad).unwrap_err().to_string();
            assert!(
                e.starts_with("Start date") && e.contains("YYYY-MM-DD (e.g. 2026-03-14)"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn start_must_not_be_after_due() {
        check_order(Some("2026-03-14"), Some("2026-03-14")).unwrap();
        check_order(Some("2026-03-01"), Some("2026-03-14")).unwrap();
        check_order(Some("2026-03-20"), None).unwrap();
        let e = check_order(Some("2026-03-20"), Some("2026-03-14"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("2026-03-20") && e.contains("2026-03-14"), "{e}");
    }
}
