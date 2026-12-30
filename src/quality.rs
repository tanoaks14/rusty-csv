//! Automatic data-quality profiler: empty counts, duplicates, mixed-type drift,
//! and IQR 1.5x outlier detection.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::domain::address::index_to_col;
use crate::domain::formula::Value;
use crate::domain::sheet::Sheet;
use crate::domain::table::{ColumnData, Table};
use crate::formula::{eval_sheet_all, format_value};

/// Quality metrics computed for a single column.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnProfile {
    pub letter: String,
    pub name: String,
    pub empty_count: usize,
    pub distinct_count: usize,
    pub duplicate_count: usize,
    pub outlier_indices: Vec<usize>,
    pub has_type_drift: bool,
}

/// Profile every column of a columnar [`Table`] without materializing a `Sheet`.
pub fn profile_table(table: &Table) -> Vec<ColumnProfile> {
    let schema_cols = table.schema().columns();
    table
        .columns()
        .iter()
        .enumerate()
        .map(|(c, col)| profile_table_col(c, &schema_cols[c].name, col))
        .collect()
}

fn profile_table_col(col_idx: usize, name: &str, col: &ColumnData) -> ColumnProfile {
    let (empty_count, distinct_count, outlier_indices) = match col {
        ColumnData::Int(vals) => profile_ints(vals),
        ColumnData::Float(vals) => profile_floats(vals),
        ColumnData::Text(vals) => profile_texts(vals),
        ColumnData::Bool(vals) => (
            0,
            vals.iter().copied().collect::<HashSet<_>>().len(),
            Vec::new(),
        ),
        ColumnData::Date(vals) => (
            0,
            vals.iter().copied().collect::<HashSet<_>>().len(),
            Vec::new(),
        ),
    };
    let non_empty = col.len().saturating_sub(empty_count);
    ColumnProfile {
        letter: index_to_col(col_idx),
        name: name.to_owned(),
        empty_count,
        distinct_count,
        duplicate_count: non_empty.saturating_sub(distinct_count),
        outlier_indices,
        has_type_drift: false,
    }
}

fn profile_ints(vals: &[i64]) -> (usize, usize, Vec<usize>) {
    let mut seen = HashSet::new();
    let mut indexed = Vec::with_capacity(vals.len());
    for (r, &v) in vals.iter().enumerate() {
        seen.insert(v);
        // ALLOW: spreadsheet Value::Number is f64.
        #[allow(clippy::cast_precision_loss)]
        indexed.push((r, v as f64));
    }
    (0, seen.len(), iqr_outliers(&indexed))
}

fn profile_floats(vals: &[f64]) -> (usize, usize, Vec<usize>) {
    let mut seen = HashSet::new();
    let mut indexed = Vec::with_capacity(vals.len());
    let mut empties = 0usize;
    for (r, &v) in vals.iter().enumerate() {
        if v.is_finite() {
            seen.insert(v.to_bits());
            indexed.push((r, v));
        } else {
            empties += 1;
        }
    }
    (empties, seen.len(), iqr_outliers(&indexed))
}

fn profile_texts(vals: &[String]) -> (usize, usize, Vec<usize>) {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut empties = 0usize;
    for s in vals {
        if s.trim().is_empty() {
            empties += 1;
        } else {
            seen.insert(s.as_str());
        }
    }
    (empties, seen.len(), Vec::new())
}

/// Profile every column of `sheet` without mutating it.
pub fn profile_sheet(sheet: &Sheet) -> Vec<ColumnProfile> {
    let matrix = eval_sheet_all(sheet);
    (0..sheet.ncols())
        .map(|c| profile_col(sheet, &matrix, c))
        .collect()
}

/// Format quality profiles as a compact aligned report.
pub fn format_profile(profiles: &[ColumnProfile], nrows: usize) -> String {
    let mut out = format!("Data Quality Report ({nrows} rows)\n");
    out.push_str("Col  Name                 Empty  Distinct  Dups  Outliers  Drift\n");
    for p in profiles {
        let _ = writeln!(
            out,
            "{:<4} {:<20} {:<6} {:<9} {:<5} {:<9} {}",
            p.letter,
            p.name.chars().take(20).collect::<String>(),
            p.empty_count,
            p.distinct_count,
            p.duplicate_count,
            p.outlier_indices.len(),
            if p.has_type_drift { "MIXED" } else { "ok" }
        );
    }
    out
}

/// Return 0-based row indices of IQR 1.5x outliers in a numeric sample.
pub fn iqr_outliers(indexed: &[(usize, f64)]) -> Vec<usize> {
    if indexed.len() < 4 {
        return Vec::new();
    }
    let mut vals: Vec<f64> = indexed.iter().map(|&(_, v)| v).collect();
    vals.sort_by(f64::total_cmp);
    let q1 = percentile_sorted(&vals, 0.25);
    let q3 = percentile_sorted(&vals, 0.75);
    let iqr = q3 - q1;
    let lo = q1 - 1.5 * iqr;
    let hi = q3 + 1.5 * iqr;
    indexed
        .iter()
        .filter_map(|&(row, v)| if v < lo || v > hi { Some(row) } else { None })
        .collect()
}

fn profile_col(sheet: &Sheet, matrix: &[Vec<Value>], col: usize) -> ColumnProfile {
    let mut empty_count = 0usize;
    let mut seen = HashSet::new();
    let mut nums = Vec::new();
    let (mut has_num, mut has_text, mut has_bool) = (false, false, false);

    for (r, row) in matrix.iter().enumerate() {
        let val = &row[col];
        let text = format_value(val);
        if text.trim().is_empty() {
            empty_count += 1;
            continue;
        }
        seen.insert(text);
        match val {
            Value::Number(n) if n.is_finite() => {
                has_num = true;
                nums.push((r, *n));
            }
            Value::Bool(_) => has_bool = true,
            Value::Text(_) => has_text = true,
            _ => {}
        }
    }
    let non_empty = matrix.len().saturating_sub(empty_count);
    let distinct_count = seen.len();
    let duplicate_count = non_empty.saturating_sub(distinct_count);
    let kind_count = usize::from(has_num) + usize::from(has_text) + usize::from(has_bool);
    ColumnProfile {
        letter: index_to_col(col),
        name: sheet.headers()[col].clone(),
        empty_count,
        distinct_count,
        duplicate_count,
        outlier_indices: iqr_outliers(&nums),
        has_type_drift: kind_count > 1,
    }
}

fn percentile_sorted(sorted: &[f64], k: f64) -> f64 {
    let max_idx = f64::from(u32::try_from(sorted.len() - 1).unwrap_or(0));
    let pos = k * max_idx;
    let lo_f = pos.floor();
    // ALLOW: pos is bounded within [0, sorted.len()-1].
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let lo = (lo_f as usize).min(sorted.len() - 1);
    let hi = (lo + 1).min(sorted.len() - 1);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo_f)
}

#[cfg(test)]
mod tests {
    use super::{iqr_outliers, profile_sheet};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn detects_outliers_duplicates_and_drift() -> AppResult<()> {
        let mut s = Sheet::new(vec!["vals".to_owned(), "mixed".to_owned()], vec![]);
        for (i, v) in [10, 11, 12, 11, 10, 12, 1000].iter().enumerate() {
            s.set_input(&format!("A{}", i + 1), &v.to_string())?;
            s.set_input(&format!("B{}", i + 1), if i == 0 { "abc" } else { "5" })?;
        }
        let prof = profile_sheet(&s);
        assert_eq!(prof[0].outlier_indices, vec![6]);
        assert!(prof[0].duplicate_count >= 3);
        assert!(prof[1].has_type_drift);
        assert_eq!(iqr_outliers(&[(0, 1.0), (1, 2.0)]), Vec::<usize>::new());
        Ok(())
    }
}
