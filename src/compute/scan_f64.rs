//! Float predicate scans and fused `*_where` kernels with zone-map pruning.

use std::cmp::Ordering;

use crate::domain::table::ColumnData;
use crate::domain::zone::{Bound, ZoneMap, chunk_ranges, compute_zone_map};

/// Predicate evaluated over `f64` columns (NaN never matches).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FloatPredicate {
    Eq(f64),
    Gt(f64),
    Lt(f64),
    Between { lo: f64, hi: f64 },
}

impl FloatPredicate {
    pub fn matches(self, x: f64) -> bool {
        if x.is_nan() {
            return false;
        }
        match self {
            Self::Eq(v) => !v.is_nan() && x.total_cmp(&v) == Ordering::Equal,
            Self::Gt(v) => x > v,
            Self::Lt(v) => x < v,
            Self::Between { lo, hi } => x >= lo && x <= hi,
        }
    }

    fn zone_may_match(self, zone: &ZoneMap) -> bool {
        let (Bound::Float(min), Bound::Float(max)) = (&zone.min, &zone.max) else {
            return true;
        };
        match self {
            Self::Eq(v) => v >= *min && v <= *max,
            Self::Gt(v) => *max > v,
            Self::Lt(v) => *min < v,
            Self::Between { lo, hi } => *max >= lo && *min <= hi,
        }
    }
}

/// Filter a float column by `pred`, skipping chunks pruned by zone maps.
pub fn filter_f64(column: &ColumnData, pred: FloatPredicate, chunk_size: usize) -> Vec<usize> {
    let ColumnData::Float(values) = column else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (start, len) in surviving_f64_ranges(column, pred, chunk_size) {
        for (offset, &val) in values[start..start + len].iter().enumerate() {
            if pred.matches(val) {
                out.push(start + offset);
            }
        }
    }
    out
}

/// Sum float values satisfying `pred` with zone-map chunk skipping.
pub fn sum_where_f64(column: &ColumnData, pred: FloatPredicate, chunk_size: usize) -> f64 {
    let ColumnData::Float(values) = column else {
        return 0.0;
    };
    let mut total = 0.0_f64;
    for (start, len) in surviving_f64_ranges(column, pred, chunk_size) {
        for &val in &values[start..start + len] {
            if pred.matches(val) {
                total += val;
            }
        }
    }
    total
}

/// Count float values satisfying `pred` with zone-map chunk skipping.
pub fn count_where_f64(column: &ColumnData, pred: FloatPredicate, chunk_size: usize) -> usize {
    let ColumnData::Float(values) = column else {
        return 0;
    };
    let mut count = 0usize;
    for (start, len) in surviving_f64_ranges(column, pred, chunk_size) {
        for &val in &values[start..start + len] {
            if pred.matches(val) {
                count += 1;
            }
        }
    }
    count
}

fn surviving_f64_ranges(
    column: &ColumnData,
    pred: FloatPredicate,
    chunk_size: usize,
) -> Vec<(usize, usize)> {
    let ranges = chunk_ranges(column.len(), chunk_size);
    ranges
        .into_iter()
        .filter(|&(start, len)| {
            let zone = compute_zone_map(column, start, len);
            pred.zone_may_match(&zone)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{FloatPredicate, count_where_f64, filter_f64, sum_where_f64};
    use crate::domain::table::ColumnData;

    #[test]
    fn filters_sums_and_counts_f64_with_pruning() {
        let col = ColumnData::Float(vec![1.0, 2.5, 3.0, 10.0, 12.5, f64::NAN]);
        let pred = FloatPredicate::Between { lo: 2.0, hi: 10.0 };
        assert_eq!(filter_f64(&col, pred, 2), vec![1, 2, 3]);
        assert!((sum_where_f64(&col, pred, 2) - 15.5).abs() < 1e-12);
        assert_eq!(count_where_f64(&col, pred, 2), 3);
    }
}
