//! Zone maps and chunk planning — pure data and logic, no I/O.
//!
//! A zone map summarizes one chunk of one column (comparable extremes plus a
//! reserved null count). Scans consult zone maps to skip chunks whose range
//! cannot satisfy a predicate — the core of "fast on huge data".

use crate::domain::table::ColumnData;

/// One end (min or max) of a chunk's value range.
///
/// [`Bound::Empty`] means the chunk holds no comparable values (empty slice,
/// all-null, or — for floats — all-NaN).
// ALLOW: Bound contains f64, which cannot implement Eq.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq)]
pub enum Bound {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    /// Days since the Unix epoch.
    Date(i32),
    /// No comparable values in the chunk.
    Empty,
}

/// Metadata summarizing one chunk of one column.
// ALLOW: ZoneMap contains Bound (f64), which cannot implement Eq.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneMap {
    pub min: Bound,
    pub max: Bound,
    /// Reserved: v1 columns are null-free, so this is always 0 until
    /// nullable-column support lands.
    pub null_count: u64,
}

const fn empty_zone() -> ZoneMap {
    ZoneMap {
        min: Bound::Empty,
        max: Bound::Empty,
        null_count: 0,
    }
}

/// Split `total` rows into `(start, len)` ranges of at most `chunk_size` rows.
///
/// Zero rows yield no ranges. Callers pass the fixed
/// [`crate::storage::CHUNK_SIZE`] (> 0).
pub fn chunk_ranges(total: usize, chunk_size: usize) -> Vec<(usize, usize)> {
    if total == 0 || chunk_size == 0 {
        return Vec::new();
    }
    let mut ranges = Vec::with_capacity(total.div_ceil(chunk_size));
    let mut start = 0;
    while start < total {
        let len = chunk_size.min(total - start);
        ranges.push((start, len));
        start += len;
    }
    ranges
}

/// Zone map for rows `[start, start + len)` of `column`.
///
/// Float NaN is unordered: excluded from min/max and not counted as null.
/// v1 columns are null-free, so `null_count` is 0.
pub fn compute_zone_map(column: &ColumnData, start: usize, len: usize) -> ZoneMap {
    let end = start.saturating_add(len);
    match column {
        ColumnData::Bool(v) => zone_bool(v.get(start..end).unwrap_or(&[])),
        ColumnData::Int(v) => zone_int(v.get(start..end).unwrap_or(&[])),
        ColumnData::Float(v) => zone_float(v.get(start..end).unwrap_or(&[])),
        ColumnData::Text(v) => zone_text(v.get(start..end).unwrap_or(&[])),
        ColumnData::Date(v) => zone_date(v.get(start..end).unwrap_or(&[])),
    }
}

fn zone_bool(slice: &[bool]) -> ZoneMap {
    let Some((&first, rest)) = slice.split_first() else {
        return empty_zone();
    };
    let (mut min, mut max) = (first, first);
    for &b in rest {
        if !b {
            min = false;
        }
        if b {
            max = true;
        }
    }
    ZoneMap {
        min: Bound::Bool(min),
        max: Bound::Bool(max),
        null_count: 0,
    }
}

fn zone_int(slice: &[i64]) -> ZoneMap {
    let Some((&first, rest)) = slice.split_first() else {
        return empty_zone();
    };
    let (mut min, mut max) = (first, first);
    for &x in rest {
        if x < min {
            min = x;
        }
        if x > max {
            max = x;
        }
    }
    ZoneMap {
        min: Bound::Int(min),
        max: Bound::Int(max),
        null_count: 0,
    }
}

fn zone_float(slice: &[f64]) -> ZoneMap {
    let mut min: Option<f64> = None;
    let mut max: Option<f64> = None;
    for &x in slice {
        if x.is_nan() {
            continue;
        }
        min = Some(min.map_or(x, |m| m.min(x)));
        max = Some(max.map_or(x, |m| m.max(x)));
    }
    let (Some(mn), Some(mx)) = (min, max) else {
        return empty_zone();
    };
    ZoneMap {
        min: Bound::Float(mn),
        max: Bound::Float(mx),
        null_count: 0,
    }
}

fn zone_text(slice: &[String]) -> ZoneMap {
    let Some((first, rest)) = slice.split_first() else {
        return empty_zone();
    };
    let (mut min, mut max) = (first, first);
    for x in rest {
        if x < min {
            min = x;
        }
        if x > max {
            max = x;
        }
    }
    ZoneMap {
        min: Bound::Text(min.clone()),
        max: Bound::Text(max.clone()),
        null_count: 0,
    }
}

fn zone_date(slice: &[i32]) -> ZoneMap {
    let Some((&first, rest)) = slice.split_first() else {
        return empty_zone();
    };
    let (mut min, mut max) = (first, first);
    for &x in rest {
        if x < min {
            min = x;
        }
        if x > max {
            max = x;
        }
    }
    ZoneMap {
        min: Bound::Date(min),
        max: Bound::Date(max),
        null_count: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_ranges_splits_at_chunk_size() {
        assert_eq!(
            chunk_ranges(100_000, 65_536),
            vec![(0, 65_536), (65_536, 34_464)]
        );
    }

    #[test]
    fn chunk_ranges_exact_multiple_is_one_chunk() {
        assert_eq!(chunk_ranges(65_536, 65_536), vec![(0, 65_536)]);
    }

    #[test]
    fn chunk_ranges_partial_tail() {
        assert_eq!(chunk_ranges(10, 65_536), vec![(0, 10)]);
    }

    #[test]
    fn chunk_ranges_zero_rows_is_empty() {
        assert_eq!(chunk_ranges(0, 65_536), vec![]);
    }

    #[test]
    fn zone_int_min_max_over_slice() {
        let col = ColumnData::Int(vec![3, 1, 4, 1, 5]);
        let zm = compute_zone_map(&col, 2, 3); // [4, 1, 5]
        assert_eq!(zm.min, Bound::Int(1));
        assert_eq!(zm.max, Bound::Int(5));
        assert_eq!(zm.null_count, 0);
    }

    #[test]
    fn zone_float_ignores_nan() {
        let col = ColumnData::Float(vec![f64::NAN, 2.0, 1.0, 3.0]);
        let zm = compute_zone_map(&col, 0, 4);
        assert_eq!(zm.min, Bound::Float(1.0));
        assert_eq!(zm.max, Bound::Float(3.0));
    }

    #[test]
    fn zone_text_lexicographic() {
        let col = ColumnData::Text(vec![
            "banana".to_owned(),
            "apple".to_owned(),
            "cherry".to_owned(),
        ]);
        let zm = compute_zone_map(&col, 0, 3);
        assert_eq!(zm.min, Bound::Text("apple".to_owned()));
        assert_eq!(zm.max, Bound::Text("cherry".to_owned()));
    }

    #[test]
    fn zone_empty_slice_yields_empty_bound() {
        let col = ColumnData::Int(vec![]);
        let zm = compute_zone_map(&col, 0, 0);
        assert_eq!(zm.min, Bound::Empty);
        assert_eq!(zm.max, Bound::Empty);
    }
}
