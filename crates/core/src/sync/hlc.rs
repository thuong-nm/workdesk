//! Hybrid logical clock (HLC).
//!
//! Wire format `"{wall_ms:015}-{counter:05}"` (`docs/sync-protocol.md` → HLC and conflicts). The fixed width makes
//! string comparison equal to clock order, so SQL `max(hlc)` / `ORDER BY hlc` work directly.

use std::fmt;
use std::sync::Mutex;

/// Largest counter value that fits the 5-digit field.
pub const MAX_COUNTER: u32 = 99_999;
/// Largest wall-clock value that fits the 15-digit field.
pub const MAX_WALL_MS: u64 = 999_999_999_999_999;

/// One HLC timestamp. Ordering = (wall_ms, counter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Hlc {
    pub wall_ms: u64,
    pub counter: u32,
}

impl Hlc {
    /// The smallest HLC (`000000000000000-00000`): placeholders that any real version beats.
    pub const ZERO: Hlc = Hlc {
        wall_ms: 0,
        counter: 0,
    };

    pub fn new(wall_ms: u64, counter: u32) -> Self {
        Self {
            wall_ms: wall_ms.min(MAX_WALL_MS),
            counter: counter.min(MAX_COUNTER),
        }
    }

    /// Parses the exact wire format (`^\d{15}-\d{5}$`).
    pub fn parse(s: &str) -> Option<Hlc> {
        let b = s.as_bytes();
        if b.len() != 21 || b[15] != b'-' {
            return None;
        }
        if !b[..15].iter().all(u8::is_ascii_digit) || !b[16..].iter().all(u8::is_ascii_digit) {
            return None;
        }
        Some(Hlc {
            wall_ms: s[..15].parse().ok()?,
            counter: s[16..].parse().ok()?,
        })
    }

    /// `true` when `s` is a well-formed HLC string.
    pub fn is_valid(s: &str) -> bool {
        Self::parse(s).is_some()
    }

    /// The timestamp that follows `self` for a local event at wall time `now_ms`: `(max(now, wall), counter + 1
    /// if the wall part did not move else 0)`; a counter overflow moves the wall part on by one millisecond. The
    /// greatest HLC (reachable only by observing a bogus far-future value) is followed by itself: the clock never
    /// goes backwards.
    pub fn next(self, now_ms: u64) -> Hlc {
        let now_ms = now_ms.min(MAX_WALL_MS);
        if now_ms > self.wall_ms {
            Hlc {
                wall_ms: now_ms,
                counter: 0,
            }
        } else if self.counter < MAX_COUNTER {
            Hlc {
                wall_ms: self.wall_ms,
                counter: self.counter + 1,
            }
        } else if self.wall_ms < MAX_WALL_MS {
            Hlc {
                wall_ms: self.wall_ms + 1,
                counter: 0,
            }
        } else {
            self
        }
    }
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:015}-{:05}", self.wall_ms, self.counter)
    }
}

type TimeSource = Box<dyn Fn() -> u64 + Send + Sync>;

/// Thread-safe, monotonic HLC generator. Never goes backwards, even if the wall clock does.
pub struct HlcClock {
    last: Mutex<Hlc>,
    time: TimeSource,
}

impl Default for HlcClock {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for HlcClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HlcClock")
            .field("last", &self.last())
            .finish()
    }
}

fn system_ms() -> u64 {
    crate::now_ms().max(0) as u64
}

impl HlcClock {
    /// A clock driven by the system wall clock.
    pub fn new() -> Self {
        Self::with_time_source(system_ms)
    }

    /// A clock driven by a custom time source (tests).
    pub fn with_time_source(time: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self {
            last: Mutex::new(Hlc::ZERO),
            time: Box::new(time),
        }
    }

    /// The next timestamp for a local event.
    pub fn tick(&self) -> Hlc {
        let now = (self.time)();
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        *last = last.next(now);
        *last
    }

    /// Raises the clock to at least `seen` (an HLC from another device, another process or the database).
    pub fn observe(&self, seen: Hlc) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if seen > *last {
            *last = seen;
        }
    }

    /// Like [`HlcClock::observe`] for a wire string; malformed strings are ignored (returns `false`).
    pub fn observe_str(&self, seen: &str) -> bool {
        match Hlc::parse(seen) {
            Some(h) => {
                self.observe(h);
                true
            }
            None => false,
        }
    }

    /// The last timestamp handed out or observed.
    pub fn last(&self) -> Hlc {
        *self.last.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The process-wide clock behind `wd_sync_hlc()`: every connection of this process (the app's, the sync engine's)
/// takes its timestamps from it, so they never go backwards within the process.
pub fn clock() -> &'static HlcClock {
    static CLOCK: std::sync::LazyLock<HlcClock> = std::sync::LazyLock::new(HlcClock::new);
    &CLOCK
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    #[test]
    fn format_and_parse_roundtrip() {
        let h = Hlc::new(1_731_340_800_000, 7);
        assert_eq!(h.to_string(), "001731340800000-00007");
        assert_eq!(Hlc::parse("001731340800000-00007"), Some(h));
        assert_eq!(Hlc::ZERO.to_string(), "000000000000000-00000");
        for bad in [
            "",
            "1731340800000-7",
            "001731340800000_00007",
            "00173134080000a-00007",
            "001731340800000-0000x",
            "0017313408000000-00007",
            "001731340800000-000007",
        ] {
            assert!(Hlc::parse(bad).is_none(), "{bad} should be rejected");
        }
    }

    #[test]
    fn string_order_equals_clock_order() {
        let all = [
            Hlc::new(5, 99_999),
            Hlc::new(6, 0),
            Hlc::new(6, 1),
            Hlc::new(1_000_000_000_000, 0),
        ];
        for x in all {
            for y in all {
                assert_eq!(x.cmp(&y), x.to_string().cmp(&y.to_string()));
            }
        }
    }

    #[test]
    fn clock_is_monotonic_and_follows_observed_values() {
        let now = Arc::new(AtomicU64::new(1_000));
        let t = now.clone();
        let clock = HlcClock::with_time_source(move || t.load(Ordering::SeqCst));
        let a = clock.tick();
        let b = clock.tick();
        assert!(b > a);
        // The wall clock goes backwards: still monotonic.
        now.store(500, Ordering::SeqCst);
        let c = clock.tick();
        assert!(c > b);
        // A value from the future (another device, another process) pulls the clock forward.
        clock.observe(Hlc::new(9_000, 3));
        assert!(clock.tick() > Hlc::new(9_000, 3));
        assert!(!clock.observe_str("garbage"));
    }

    #[test]
    fn counter_overflow_moves_the_wall_part() {
        assert_eq!(Hlc::new(7, MAX_COUNTER).next(7), Hlc::new(8, 0));
    }

    /// Regression (found by crates/e2e): after observing the greatest HLC (a record pushed with
    /// `999999999999999-99999`), the next tick wrapped to `999999999999999-00000`, so the clock went backwards and
    /// a local edit got an older version than the row it replaced (the server then rejected it and the edit was lost).
    #[test]
    fn the_clock_never_goes_backwards_at_its_maximum() {
        let max = Hlc::new(MAX_WALL_MS, MAX_COUNTER);
        assert_eq!(max.next(1_000), max);
        assert_eq!(
            Hlc::new(MAX_WALL_MS, 7).next(1_000),
            Hlc::new(MAX_WALL_MS, 8)
        );
        assert_eq!(
            Hlc::new(MAX_WALL_MS - 1, MAX_COUNTER).next(1_000),
            Hlc::new(MAX_WALL_MS, 0)
        );

        let clock = HlcClock::with_time_source(|| 1_000);
        clock.tick();
        assert!(clock.observe_str("999999999999999-99999"));
        let mut last = clock.last();
        for _ in 0..3 {
            let t = clock.tick();
            assert!(t >= last, "{t} after {last}");
            last = t;
        }
    }
}
