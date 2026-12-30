//! Filter predicates and zone-map chunk pruning.
//!
//! A [`Predicate`] is a pure filter condition over i64 (numeric) columns.
//! [`zone_may_match`] reports whether a chunk's zone map could possibly contain
//! a matching value; [`prune_chunks`] turns that into the chunk indices a scan
//! must visit, letting callers skip every chunk whose `[min, max]` cannot match.

use crate::domain::zone::{Bound, ZoneMap};

/// A simple filter predicate over i64 (numeric) columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Predicate {
    /// `x == v`
    Eq(i64),
    /// `lo <= x <= hi` (inclusive range)
    Between { lo: i64, hi: i64 },
    /// `x > v`
    Gt(i64),
    /// `x < v`
    Lt(i64),
}

impl Predicate {
    /// True when value `x` satisfies this predicate.
    pub fn matches(&self, x: i64) -> bool {
        match self {
            Predicate::Eq(v) => x == *v,
            Predicate::Between { lo, hi } => *lo <= x && x <= *hi,
            Predicate::Gt(v) => x > *v,
            Predicate::Lt(v) => x < *v,
        }
    }
}

/// True when `zone` could contain a value satisfying `pred`.
///
/// Returns `false` only when the chunk is provably irrelevant (safe to skip).
/// Non-integer zones (float/text/bool/date) are never pruned.
pub fn zone_may_match(zone: &ZoneMap, pred: &Predicate) -> bool {
    let (min, max) = match (&zone.min, &zone.max) {
        (Bound::Int(lo), Bound::Int(hi)) => (*lo, *hi),
        _ => return true,
    };
    match pred {
        Predicate::Eq(v) => min <= *v && *v <= max,
        Predicate::Between { lo, hi } => min <= *hi && max >= *lo,
        Predicate::Gt(v) => max > *v,
        Predicate::Lt(v) => min < *v,
    }
}

/// Indices of the chunks that may contain a match for `pred`.
pub fn prune_chunks(zones: &[ZoneMap], pred: &Predicate) -> Vec<usize> {
    let mut kept = Vec::new();
    for (idx, zone) in zones.iter().enumerate() {
        if zone_may_match(zone, pred) {
            kept.push(idx);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::{Predicate, prune_chunks, zone_may_match};
    use crate::domain::zone::{Bound, ZoneMap};

    fn int_zone(min: i64, max: i64) -> ZoneMap {
        ZoneMap {
            min: Bound::Int(min),
            max: Bound::Int(max),
            null_count: 0,
        }
    }

    #[test]
    fn value_matches_predicate() {
        assert!(Predicate::Eq(5).matches(5));
        assert!(!Predicate::Eq(5).matches(6));
        assert!(Predicate::Gt(3).matches(4));
        assert!(!Predicate::Gt(3).matches(3));
        assert!(Predicate::Lt(3).matches(2));
        assert!(Predicate::Between { lo: 1, hi: 5 }.matches(3));
        assert!(!Predicate::Between { lo: 1, hi: 5 }.matches(6));
    }

    #[test]
    fn eq_prunes_out_of_range() {
        let z = int_zone(10, 20);
        assert!(!zone_may_match(&z, &Predicate::Eq(5)));
        assert!(!zone_may_match(&z, &Predicate::Eq(25)));
        assert!(zone_may_match(&z, &Predicate::Eq(15)));
    }

    #[test]
    fn between_prunes_non_overlapping() {
        let z = int_zone(10, 20);
        assert!(!zone_may_match(&z, &Predicate::Between { lo: 30, hi: 40 }));
        assert!(zone_may_match(&z, &Predicate::Between { lo: 15, hi: 25 }));
    }

    #[test]
    fn gt_prunes_when_max_below() {
        let z = int_zone(10, 20);
        assert!(!zone_may_match(&z, &Predicate::Gt(20)));
        assert!(zone_may_match(&z, &Predicate::Gt(15)));
    }

    #[test]
    fn lt_prunes_when_min_above() {
        let z = int_zone(10, 20);
        assert!(!zone_may_match(&z, &Predicate::Lt(10)));
        assert!(zone_may_match(&z, &Predicate::Lt(15)));
    }

    #[test]
    fn non_int_zone_never_pruned() {
        let z = ZoneMap {
            min: Bound::Text("a".to_owned()),
            max: Bound::Text("z".to_owned()),
            null_count: 0,
        };
        assert!(zone_may_match(&z, &Predicate::Eq(5)));
    }

    #[test]
    fn prune_chunks_selects_relevant_indices() {
        let zones = vec![int_zone(0, 9), int_zone(10, 19), int_zone(20, 29)];
        assert_eq!(prune_chunks(&zones, &Predicate::Eq(15)), vec![1]);
        assert_eq!(prune_chunks(&zones, &Predicate::Gt(5)), vec![0, 1, 2]);
    }
}
