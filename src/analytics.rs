//! P6 analytics helpers: Unicode sparklines, `PivotTable` group-by aggregation,
//! and zero-dependency TSV/JSON export.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};

const SPARK_BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Render a numeric slice as a compact Unicode sparkline (e.g. `▁▂▄▆█`).
pub fn sparkline(values: &[f64]) -> String {
    let finite: Vec<f64> = values.iter().copied().filter(|n| n.is_finite()).collect();
    let (Some(min), Some(max)) = (
        finite.iter().copied().reduce(f64::min),
        finite.iter().copied().reduce(f64::max),
    ) else {
        return String::new();
    };
    let span = max - min;
    values
        .iter()
        .map(|&v| {
            if !v.is_finite() {
                return ' ';
            }
            if span == 0.0 {
                return SPARK_BARS[3];
            }
            let ratio = ((v - min) / span).clamp(0.0, 1.0);
            let idx = format!("{:.0}", ratio * 7.0).parse::<usize>().unwrap_or(0);
            SPARK_BARS[idx.min(7)]
        })
        .collect()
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
    let mut out = sheet
        .headers()
        .iter()
        .map(|h| h.replace(['\t', '\r', '\n'], " "))
        .collect::<Vec<_>>()
        .join("\t");
    out.push('\n');
    for row in &matrix {
        let line = row
            .iter()
            .map(|v| format_value(v).replace(['\t', '\r', '\n'], " "))
            .collect::<Vec<_>>()
            .join("\t");
        out.push_str(&line);
        out.push('\n');
    }
    out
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
    use super::{column_numbers, pivot_sum, sheet_to_json, sheet_to_tsv, sparkline};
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
}
