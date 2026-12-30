//! Predicate-driven column scans with zone-map chunk skipping.
//!
//! [`filter_i64`], [`sum_where_i64`], and [`count_where_i64`] apply a
//! [`Predicate`] to an integer column, using the column's zone maps to skip
//! whole chunks that cannot contain a match — the end-to-end payoff of the
//! slice-2 zone maps and the slice-5 pruning logic. The `*_where` kernels fuse
//! the filter with an aggregate (the SUMIF / COUNTIF shape) so a scan never
//! materializes the matching row indices.

use crate::domain::predicate::{Predicate, prune_chunks};
use crate::domain::table::ColumnData;
use crate::domain::zone::{chunk_ranges, compute_zone_map};
use crate::error::{AppError, AppResult};

/// Filter an integer column by `pred`, skipping chunks whose zone map cannot
/// match. Returns the row indices (into the column) whose value satisfies `pred`.
///
/// A non-`Int` column never matches an i64 predicate, so it yields an empty result.
pub fn filter_i64(column: &ColumnData, pred: &Predicate, chunk_size: usize) -> Vec<usize> {
    let ColumnData::Int(values) = column else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (start, len) in surviving_ranges(column, pred, chunk_size) {
        for (offset, &value) in values[start..start + len].iter().enumerate() {
            if pred.matches(value) {
                out.push(start + offset);
            }
        }
    }
    out
}

/// Sum the values in an integer column that satisfy `pred`, skipping chunks
/// whose zone map cannot match. Overflow (beyond `i64`) is reported as
/// [`AppError::Overflow`]. A non-`Int` column sums to `0`.
pub fn sum_where_i64(column: &ColumnData, pred: &Predicate, chunk_size: usize) -> AppResult<i64> {
    let ColumnData::Int(values) = column else {
        return Ok(0);
    };
    let mut total: i128 = 0;
    for (start, len) in surviving_ranges(column, pred, chunk_size) {
        for &value in &values[start..start + len] {
            if pred.matches(value) {
                total += i128::from(value);
            }
        }
    }
    i64::try_from(total)
        .map_err(|_| AppError::Overflow("filtered sum exceeds i64 range".to_owned()))
}

/// Count the values in an integer column that satisfy `pred`, skipping chunks
/// whose zone map cannot match. A non-`Int` column counts `0`.
pub fn count_where_i64(column: &ColumnData, pred: &Predicate, chunk_size: usize) -> usize {
    let ColumnData::Int(values) = column else {
        return 0;
    };
    let mut count = 0usize;
    for (start, len) in surviving_ranges(column, pred, chunk_size) {
        for &value in &values[start..start + len] {
            if pred.matches(value) {
                count += 1;
            }
        }
    }
    count
}

/// The `(start, len)` ranges of chunks whose zone map may match `pred` — the
/// chunks a scan must visit. A chunk is pruned only when both its bounds are
/// Int; any other zone is conservatively kept.
fn surviving_ranges(
    column: &ColumnData,
    pred: &Predicate,
    chunk_size: usize,
) -> Vec<(usize, usize)> {
    let ranges = chunk_ranges(column.len(), chunk_size);
    let zones: Vec<_> = ranges
        .iter()
        .map(|&(start, len)| compute_zone_map(column, start, len))
        .collect();
    prune_chunks(&zones, pred)
        .into_iter()
        .map(|idx| ranges[idx])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{count_where_i64, filter_i64, sum_where_i64};
    use crate::domain::predicate::Predicate;
    use crate::domain::table::ColumnData;
    use crate::error::{AppError, AppResult};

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

    #[test]
    fn sum_where_matches_filter() -> AppResult<()> {
        let col = ColumnData::Int(vec![5, 3, 5, 8, 5]);
        // Eq(5) matches rows 0, 2, 4 -> 5 + 5 + 5 = 15.
        assert_eq!(sum_where_i64(&col, &Predicate::Eq(5), 65_536)?, 15);
        Ok(())
    }

    #[test]
    fn sum_where_skips_pruned_chunks() -> AppResult<()> {
        let col = ColumnData::Int(vec![1, 2, 3, 4, 6, 7, 8]);
        // chunk_size 4 -> Between { 6, 7 } lives only in chunk1 -> 6 + 7 = 13.
        assert_eq!(
            sum_where_i64(&col, &Predicate::Between { lo: 6, hi: 7 }, 4)?,
            13
        );
        Ok(())
    }

    #[test]
    fn sum_where_non_int_is_zero() -> AppResult<()> {
        let col = ColumnData::Float(vec![1.0, 2.0]);
        assert_eq!(sum_where_i64(&col, &Predicate::Eq(1), 65_536)?, 0);
        Ok(())
    }

    #[test]
    fn sum_where_detects_overflow() {
        let col = ColumnData::Int(vec![i64::MAX, 1]);
        assert!(matches!(
            sum_where_i64(&col, &Predicate::Gt(-1), 65_536),
            Err(AppError::Overflow(_))
        ));
    }

    #[test]
    fn count_where_counts_matches() {
        let col = ColumnData::Int(vec![5, 3, 5, 8, 5]);
        assert_eq!(count_where_i64(&col, &Predicate::Eq(5), 65_536), 3);
        assert_eq!(count_where_i64(&col, &Predicate::Gt(5), 65_536), 1);
    }

    #[test]
    fn count_where_non_int_is_zero() {
        let col = ColumnData::Float(vec![1.0, 2.0]);
        assert_eq!(count_where_i64(&col, &Predicate::Eq(1), 65_536), 0);
    }
}
