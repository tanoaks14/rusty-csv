//! Predicate-driven column scans with zone-map chunk skipping.
//!
//! [`filter_i64`] applies a [`Predicate`] to an integer column, using the
//! column's zone maps to skip whole chunks that cannot contain a match — the
//! end-to-end payoff of the slice-2 zone maps and the slice-5 pruning logic.

use crate::domain::predicate::{Predicate, prune_chunks};
use crate::domain::table::ColumnData;
use crate::domain::zone::{chunk_ranges, compute_zone_map};

/// Filter an integer column by `pred`, skipping chunks whose zone map cannot
/// match. Returns the row indices (into the column) whose value satisfies `pred`.
///
/// A non-`Int` column never matches an i64 predicate, so it yields an empty result.
pub fn filter_i64(column: &ColumnData, pred: &Predicate, chunk_size: usize) -> Vec<usize> {
    let ColumnData::Int(values) = column else {
        return Vec::new();
    };
    let ranges = chunk_ranges(values.len(), chunk_size);
    let zones = ranges
        .iter()
        .map(|&(start, len)| compute_zone_map(column, start, len))
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    for chunk in prune_chunks(&zones, pred) {
        let (start, len) = ranges[chunk];
        for (offset, &value) in values[start..start + len].iter().enumerate() {
            if pred.matches(value) {
                out.push(start + offset);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::filter_i64;
    use crate::domain::predicate::Predicate;
    use crate::domain::table::ColumnData;

    #[test]
    fn eq_finds_matching_rows() {
        let col = ColumnData::Int(vec![5, 3, 5, 8, 5]);
        assert_eq!(filter_i64(&col, &Predicate::Eq(5), 65_536), vec![0, 2, 4]);
    }

    #[test]
    fn skips_pruned_chunks() {
        let col = ColumnData::Int(vec![1, 2, 3, 4, 6, 7, 8]);
        // chunk_size 4 -> chunk0 [1,2,3,4], chunk1 [6,7,8]; Eq(6) lives only in chunk1.
        assert_eq!(filter_i64(&col, &Predicate::Eq(6), 4), vec![4]);
    }

    #[test]
    fn range_predicate_spans_chunks() {
        let col = ColumnData::Int(vec![1, 5, 9, 13, 17]);
        assert_eq!(
            filter_i64(&col, &Predicate::Between { lo: 4, hi: 14 }, 2),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn gt_and_lt() {
        let col = ColumnData::Int(vec![1, 2, 3, 4]);
        assert_eq!(filter_i64(&col, &Predicate::Gt(2), 65_536), vec![2, 3]);
        assert_eq!(filter_i64(&col, &Predicate::Lt(3), 65_536), vec![0, 1]);
    }

    #[test]
    fn non_int_column_is_empty() {
        let col = ColumnData::Float(vec![1.0, 2.0]);
        assert_eq!(filter_i64(&col, &Predicate::Eq(1), 65_536), vec![]);
    }
}
