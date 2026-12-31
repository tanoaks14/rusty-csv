//! P6 analytics helpers: Unicode sparklines, `PivotTable` group-by aggregation,
//! and zero-dependency TSV/JSON export.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};

const SPARK_BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// Default maximum sparkline width (buckets larger series to stay compact).
pub const DEFAULT_SPARK_WIDTH: usize = 64;

/// Render a numeric slice as a compact Unicode sparkline (e.g. `▁▂▄▆█`),
/// downsampled to at most [`DEFAULT_SPARK_WIDTH`] characters.
pub fn sparkline(values: &[f64]) -> String {
    sparkline_width(values, DEFAULT_SPARK_WIDTH)
}

/// Render a numeric slice as a Unicode sparkline capped at `max_width` chars.
/// Zero per-element heap allocations; slices longer than `max_width` are
/// averaged across contiguous buckets.
pub fn sparkline_width(values: &[f64], max_width: usize) -> String {
    if max_width == 0 || values.is_empty() {
        return String::new();
    }
    let Some((min, max)) = finite_bounds(values) else {
        return String::new();
    };
    let span = max - min;
    let out_len = values.len().min(max_width);
    let mut out = String::with_capacity(out_len * 3);
    if values.len() <= max_width {
        for &v in values {
            out.push(bar_char(v, min, span));
        }
    } else {
        let len = values.len();
        for b in 0..max_width {
            let start =
                usize::try_from((b as u128) * (len as u128) / (max_width as u128)).unwrap_or(0);
            let end = usize::try_from(((b + 1) as u128) * (len as u128) / (max_width as u128))
                .unwrap_or(len);
            let avg = bucket_mean(&values[start..end]);
            out.push(bar_char(avg, min, span));
        }
    }
    out
}

fn finite_bounds(values: &[f64]) -> Option<(f64, f64)> {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut seen = false;
    for &v in values {
        if v.is_finite() {
            min = min.min(v);
            max = max.max(v);
            seen = true;
        }
    }
    seen.then_some((min, max))
}

fn bucket_mean(slice: &[f64]) -> f64 {
    let mut sum = 0.0;
    let mut count = 0_u32;
    for &v in slice {
        if v.is_finite() {
            sum += v;
            count = count.saturating_add(1);
        }
    }
    if count == 0 {
        f64::NAN
    } else {
        sum / f64::from(count)
    }
}

fn bar_char(v: f64, min: f64, span: f64) -> char {
    if !v.is_finite() {
        return ' ';
    }
    if span == 0.0 {
        return SPARK_BARS[3];
    }
    let scaled = ((v - min) / span).clamp(0.0, 1.0) * 7.0;
    let idx = [0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5]
        .iter()
        .filter(|&&t| scaled >= t)
        .count();
    SPARK_BARS[idx.min(7)]
}

/// Build a PivotTable-style summary sheet grouping by `group_col` and summing
/// numeric values + counting rows from `value_col`.
pub fn pivot_sum(sheet: &Sheet, group_col: &str, value_col: &str) -> AppResult<Sheet> {
    let g_idx = sheet.find_column(group_col)?;
    let v_idx = sheet.find_column(value_col)?;
    let matrix = eval_sheet_all(sheet);
    let mut groups: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    for row in &matrix {
        let key = format_value(&row[g_idx]);
        let entry = groups.entry(key).or_insert((0.0, 0));
        if let Value::Number(n) = row[v_idx]
            && n.is_finite()
        {
            entry.0 += n;
        }
        entry.1 += 1;
    }
    let headers = vec![
        sheet.headers()[g_idx].clone(),
        format!("sum_{}", sheet.headers()[v_idx]),
        "count".to_owned(),
    ];
    let rows: Vec<Vec<CellEntry>> = groups
        .into_iter()
        .map(|(k, (sum, count))| {
            vec![
                CellEntry::Value(Value::Text(k)),
                CellEntry::Value(Value::Number(sum)),
                CellEntry::Value(Value::Number(f64::from(
                    u32::try_from(count).unwrap_or(u32::MAX),
                ))),
            ]
        })
        .collect();
    Ok(Sheet::new(headers, rows))
}

/// Export an evaluated `sheet` as tab-separated values (TSV).
pub fn sheet_to_tsv(sheet: &Sheet) -> String {
    let matrix = eval_sheet_all(sheet);
    let mut out = String::new();
    for (idx, h) in sheet.headers().iter().enumerate() {
        if idx > 0 {
            out.push('\t');
        }
        push_tsv_field(&mut out, h);
    }
    out.push('\n');
    for row in &matrix {
        for (idx, val) in row.iter().enumerate() {
            if idx > 0 {
                out.push('\t');
            }
            push_tsv_field(&mut out, &format_value(val));
        }
        out.push('\n');
    }
    out
}

fn push_tsv_field(out: &mut String, s: &str) {
    for ch in s.chars() {
        out.push(if matches!(ch, '\t' | '\r' | '\n') {
            ' '
        } else {
            ch
        });
    }
}

/// Export an evaluated `sheet` as a formatted JSON array of row objects.
pub fn sheet_to_json(sheet: &Sheet) -> String {
    let matrix = eval_sheet_all(sheet);
    let mut out = String::from("[\n");
    for (r_idx, row) in matrix.iter().enumerate() {
        out.push_str("  {");
        for (c_idx, val) in row.iter().enumerate() {
            if c_idx > 0 {
                out.push_str(", ");
            }
            let key = json_escape(&sheet.headers()[c_idx]);
            let encoded = match val {
                Value::Number(n) if n.is_finite() => format_value(val),
                Value::Bool(true) => "true".to_owned(),
                Value::Bool(false) => "false".to_owned(),
                _ => format!("\"{}\"", json_escape(&format_value(val))),
            };
            let _ = write!(out, "\"{key}\": {encoded}");
        }
        out.push('}');
        if r_idx + 1 < matrix.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

/// Extract finite numeric values from a column for sparkline rendering.
pub fn column_numbers(sheet: &Sheet, col_selector: &str) -> AppResult<Vec<f64>> {
    let idx = sheet.find_column(col_selector)?;
    let matrix = eval_sheet_all(sheet);
    let nums: Vec<f64> = matrix
        .iter()
        .filter_map(|row| match row[idx] {
            Value::Number(n) if n.is_finite() => Some(n),
            _ => None,
        })
        .collect();
    if nums.is_empty() {
        return Err(AppError::InvalidInput(format!(
            "column '{col_selector}' has no numeric values"
        )));
    }
    Ok(nums)
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_SPARK_WIDTH, column_numbers, pivot_sum, sheet_to_json, sheet_to_tsv, sparkline,
        sparkline_width,
    };
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn sparkline_pivot_tsv_and_json_work() -> AppResult<()> {
        let s = sparkline(&[0.0, 5.0, 10.0]);
        assert_eq!(s.chars().count(), 3);
        assert_eq!(s, "▁▅█");

        let mut sheet = Sheet::new(vec!["region".to_owned(), "qty".to_owned()], vec![]);
        sheet.set_input("A1", "North")?;
        sheet.set_input("B1", "10")?;
        sheet.set_input("A2", "South")?;
        sheet.set_input("B2", "5")?;
        sheet.set_input("A3", "North")?;
        sheet.set_input("B3", "20")?;

        let pivot = pivot_sum(&sheet, "region", "qty")?;
        assert_eq!(pivot.nrows(), 2);
        assert_eq!(column_numbers(&sheet, "qty")?, vec![10.0, 5.0, 20.0]);
        assert!(sheet_to_tsv(&sheet).contains("North\t10"));
        assert!(sheet_to_json(&sheet).contains("\"qty\": 10"));
        Ok(())
    }

    #[test]
    fn sparkline_downsamples_and_handles_edge_cases() {
        let big: Vec<f64> = (0..100_000_i32).map(f64::from).collect();
        let rendered = sparkline(&big);
        assert_eq!(rendered.chars().count(), DEFAULT_SPARK_WIDTH);
        assert!(rendered.starts_with('▁') && rendered.ends_with('█'));
        assert_eq!(sparkline_width(&big, 0), "");
        assert_eq!(sparkline_width(&[], 10), "");
        assert_eq!(sparkline_width(&[5.0, 5.0, 5.0], 10), "▄▄▄");
        assert_eq!(sparkline_width(&[f64::NAN, 0.0, 10.0], 10), " ▁█");
    }
}
