//! What the dates of a card allow (devices spec V15). A date never decides
//! that a file is the same: only that reading it again can wait.

use std::collections::HashMap;

const SECOND: i64 = 1_000_000_000;
const QUARTER: i64 = 15 * 60 * SECOND;
const HOUR: i64 = 4 * QUARTER;
/// FAT keeps even seconds.
const STEP: i64 = 2 * SECOND;
/// A file dated this close to its read may have changed again unseen.
const DOUBT: i64 = 4 * SECOND;
/// Files that must share the shift, in percent.
const SHARE: usize = 80;

/// How much the dates of a card moved together (a trip, or a change of
/// season, on a card that keeps the time of the wall), from the dates
/// `(stored, now)` of the files that kept path and size.
pub fn card_shift(pairs: &[(i64, i64)]) -> Option<i64> {
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for (stored, now) in pairs {
        let gap = now.saturating_sub(*stored);
        let shift = gap.saturating_add(QUARTER / 2).div_euclid(QUARTER) * QUARTER;
        if gap.abs_diff(shift) <= STEP.unsigned_abs() {
            *votes.entry(shift).or_default() += 1;
        }
    }
    let (shift, count) = votes.into_iter().max_by_key(|(_, count)| *count)?;
    (count * 100 >= pairs.len() * SHARE).then_some(shift)
}

/// The date `now` is the one `stored`, on a card whose dates moved `shift`:
/// that much, or an hour more or less. Without a shift, only the same date.
pub fn unchanged(stored: i64, now: i64, shift: Option<i64>) -> bool {
    let gap = now.saturating_sub(stored);
    let near = |by: i64| gap.abs_diff(by) <= STEP.unsigned_abs();
    match shift {
        Some(by) => near(by) || near(by - HOUR) || near(by + HOUR),
        None => near(0),
    }
}

/// Whether the file could have changed after it was read, or while it was,
/// and still have this date.
pub fn is_doubtful(mtime_ns: i64, read_at_ns: i64) -> bool {
    mtime_ns > read_at_ns.saturating_sub(DOUBT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60 * SECOND;
    const T: i64 = 1_704_110_400 * SECOND;

    fn moved_by(shift: i64, n: i64) -> Vec<(i64, i64)> {
        (0..n)
            .map(|i| (T + i * MINUTE, T + i * MINUTE + shift))
            .collect()
    }

    fn half_and_half(shift: i64) -> Vec<(i64, i64)> {
        let mut out = moved_by(shift, 50);
        out.extend(moved_by(0, 50));
        out
    }

    #[test]
    fn one_shift_for_the_whole_card() {
        let trip = card_shift(&moved_by(5 * HOUR, 100));
        assert_eq!(trip, Some(5 * HOUR));
        assert!(unchanged(T, T + 5 * HOUR + 2 * SECOND, trip));
        assert!(unchanged(T, T + 6 * HOUR, trip)); // the season changed too
        assert!(!unchanged(T, T + 5 * HOUR + 15 * MINUTE, trip));
        assert!(!unchanged(T, T, trip));
        assert_eq!(card_shift(&half_and_half(5 * HOUR)), None);
        assert!(unchanged(T, T + 2 * SECOND, None) && !unchanged(T, T + HOUR, None));
    }

    #[test]
    fn it_can_go_back_and_be_of_a_quarter() {
        for shift in [-5 * HOUR, 5 * HOUR + 45 * MINUTE] {
            assert_eq!(card_shift(&moved_by(shift, 10)), Some(shift));
            assert_eq!(card_shift(&moved_by(shift + SECOND, 10)), Some(shift));
        }
        // Every file written again is not a trip.
        assert_eq!(card_shift(&moved_by(7 * MINUTE, 10)), None);
    }

    #[test]
    fn no_shift_is_a_shift_of_zero() {
        let mut most = moved_by(0, 80);
        most.extend(moved_by(37 * MINUTE, 20));
        assert_eq!(card_shift(&most), Some(0));
    }

    #[test]
    fn nothing_to_compare_has_no_shift() {
        assert_eq!(card_shift(&[]), None);
    }

    #[test]
    fn just_written_is_doubtful() {
        assert!(is_doubtful(T - SECOND, T) && is_doubtful(T + HOUR, T));
        assert!(!is_doubtful(T - 5 * SECOND, T));
    }
}
