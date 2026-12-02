//! Fractional sort keys: strings that sort with plain byte comparison (SQLite's default `BINARY` collation)
//! and always have room between two neighbours, so moving an item rewrites only that item's row.
//!
//! A key is a base-62 fraction (`0-9A-Za-z`, in ASCII order) without trailing `0`. [`between`] returns the
//! midpoint of two keys. Keys grow by roughly one character per five inserts at the same spot; when one gets
//! longer than [`MAX_LEN`], the caller re-spreads the whole list with [`spread`] (rare, one transaction).

use crate::{Error, Result};

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = 62;

/// Keys longer than this trigger a re-spread of their list.
pub const MAX_LEN: usize = 24;

fn digit(c: u8) -> Option<usize> {
    DIGITS.iter().position(|&d| d == c)
}

/// Whether `key` is a well-formed sort key.
pub fn is_valid(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|c| digit(c).is_some()) && !key.ends_with('0')
}

/// A key strictly between `before` and `after` (`None` = open end).
pub fn between(before: Option<&str>, after: Option<&str>) -> Result<String> {
    let a = before.unwrap_or("");
    for k in [before, after].into_iter().flatten() {
        if !is_valid(k) {
            return Err(Error::Invalid(format!("invalid sort key {k:?}")));
        }
    }
    if let Some(b) = after {
        if a >= b {
            return Err(Error::Invalid(format!(
                "sort keys out of order: {a:?} >= {b:?}"
            )));
        }
    }
    let out = midpoint(a.as_bytes(), after.map(str::as_bytes));
    Ok(String::from_utf8(out).expect("base-62 digits are ASCII"))
}

fn midpoint(a: &[u8], b: Option<&[u8]>) -> Vec<u8> {
    if let Some(b) = b {
        // Skip the common prefix (`a` is padded with zeros).
        let mut n = 0;
        while n < b.len() && a.get(n).copied().unwrap_or(b'0') == b[n] {
            n += 1;
        }
        if n > 0 {
            let rest_a = if n <= a.len() { &a[n..] } else { &[][..] };
            let mut out = b[..n].to_vec();
            out.extend(midpoint(rest_a, Some(&b[n..])));
            return out;
        }
    }
    let da = a.first().and_then(|&c| digit(c)).unwrap_or(0);
    let db = b
        .and_then(|b| b.first())
        .and_then(|&c| digit(c))
        .unwrap_or(BASE);
    if db - da > 1 {
        vec![DIGITS[(da + db).div_ceil(2)]]
    } else if let Some(b) = b.filter(|b| b.len() > 1) {
        b[..1].to_vec()
    } else {
        let rest_a = if a.is_empty() { a } else { &a[1..] };
        let mut out = vec![DIGITS[da]];
        out.extend(midpoint(rest_a, None));
        out
    }
}

/// `n` short, evenly spaced keys in ascending order (used to re-spread a list).
pub fn spread(n: usize) -> Vec<String> {
    let mut width = 1u32;
    while (BASE as u128).pow(width) < 4 * (n as u128 + 1) {
        width += 1;
    }
    let span = (BASE as u128).pow(width);
    let step = span / (n as u128 + 1);
    (1..=n as u128)
        .map(|i| {
            let mut v = i * step;
            let mut digits = vec![b'0'; width as usize];
            for slot in digits.iter_mut().rev() {
                *slot = DIGITS[(v % BASE as u128) as usize];
                v /= BASE as u128;
            }
            while digits.last() == Some(&b'0') {
                digits.pop();
            }
            String::from_utf8(digits).expect("ASCII")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midpoints_sort_between_their_neighbours() {
        let m = between(None, None).unwrap();
        assert_eq!(m, "V");
        let lo = between(None, Some(&m)).unwrap();
        let hi = between(Some(&m), None).unwrap();
        assert!(lo < m && m < hi, "{lo} {m} {hi}");
        assert_eq!(between(None, Some("1")).unwrap(), "0V");
        assert_eq!(between(Some("1"), Some("2")).unwrap(), "1V");
        assert_eq!(between(Some("z"), None).unwrap(), "zV");
        assert!(between(Some("b"), Some("a")).is_err());
        assert!(between(Some("a0"), None).is_err());
    }

    #[test]
    fn repeated_inserts_stay_ordered_and_valid() {
        // Always insert at the top, at the bottom and right after the first item.
        let mut keys: Vec<String> = vec![between(None, None).unwrap()];
        for i in 0..300 {
            let k = match i % 3 {
                0 => between(None, Some(&keys[0])).unwrap(),
                1 => between(Some(keys.last().unwrap()), None).unwrap(),
                _ => between(Some(&keys[0]), Some(&keys[1])).unwrap(),
            };
            assert!(is_valid(&k), "{k}");
            keys.push(k);
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), i + 2, "duplicate key generated");
        }
    }

    #[test]
    fn spread_is_ascending_and_valid() {
        for n in [0, 1, 2, 5, 61, 62, 500, 5000] {
            let keys = spread(n);
            assert_eq!(keys.len(), n);
            assert!(keys.iter().all(|k| is_valid(k)), "{keys:?}");
            assert!(keys.windows(2).all(|w| w[0] < w[1]), "n={n}");
            // There is room around every key.
            if let (Some(first), Some(last)) = (keys.first(), keys.last()) {
                assert!(between(None, Some(first)).is_ok());
                assert!(between(Some(last), None).is_ok());
            }
        }
    }
}
