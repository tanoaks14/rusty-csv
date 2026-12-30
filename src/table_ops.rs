//! Columnar fast-path `stats` and `filter` operations over [`Table`] (no full
//! `Sheet` materialization or `eval_sheet_all` clone).

use std::cmp::Ordering;

use crate::compute::agg;
use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::ops::{ColumnSummary, FilterOp};

/// Compute per-column summary statistics directly over contiguous [`ColumnData`].
pub fn summarize_table(table: &Table) -> Vec<ColumnSummary> {
    let schema_cols = table.schema().columns();
    table
        .columns()
        .iter()
        .enumerate()
        .map(|(idx, col)| summarize_col(idx, &schema_cols[idx].name, col))
        .collect()
}

fn summarize_col(idx: usize, name: &str, col: &ColumnData) -> ColumnSummary {
    let (non_empty, numeric_count, sum, min, max) = match col {
        ColumnData::Int(v) => {
            if v.is_empty() {
                (0, 0, None, None, None)
            } else {
                let s = agg::sum_i64(v).map(i64_to_f64).ok();
                let lo = agg::min_i64(v).map(i64_to_f64).ok();
                let hi = agg::max_i64(v).map(i64_to_f64).ok();
                (v.len(), v.len(), s, lo, hi)
            }
        }
        ColumnData::Float(v) => {
            let finite: Vec<f64> = v.iter().copied().filter(|n| n.is_finite()).collect();
            if finite.is_empty() {
                (v.len(), 0, None, None, None)
            } else {
                let s = agg::sum_f64(&finite);
                let lo = agg::min_f64(&finite).ok();
                let hi = agg::max_f64(&finite).ok();
                (v.len(), finite.len(), Some(s), lo, hi)
            }
        }
        ColumnData::Text(v) => (
            v.iter().filter(|s| !s.is_empty()).count(),
            0,
            None,
            None,
            None,
        ),
        ColumnData::Bool(v) => (v.len(), 0, None, None, None),
        ColumnData::Date(v) => (v.len(), 0, None, None, None),
    };
    ColumnSummary {
        letter: index_to_col(idx),
        name: name.to_owned(),
        kind: format!("{:?}", col.kind()),
        non_empty,
        numeric_count,
        sum,
        min,
        max,
    }
}

/// Filter a [`Table`] directly over its target column, returning a [`Sheet`]
/// containing only matching rows (avoids materializing non-matching rows).
pub fn filter_table(
    table: &Table,
    col_selector: &str,
    op: FilterOp,
    target: &str,
) -> AppResult<Sheet> {
    let col_idx = find_table_col(table, col_selector)?;
    let cols = table.columns();
    let target_num = target.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let target_lower = target.to_lowercase();
    let mut keep = Vec::new();
    for r in 0..table.nrows() {
        if col_matches(&cols[col_idx], r, op, target_num, &target_lower) {
            keep.push(r);
        }
    }
    let headers: Vec<String> = table
        .schema()
        .columns()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let mut rows = Vec::with_capacity(keep.len());
    for r in keep {
        let mut row = Vec::with_capacity(cols.len());
        for col in cols {
            row.push(cell_entry_at(col, r));
        }
        rows.push(row);
    }
    Ok(Sheet::new(headers, rows))
}

fn col_matches(
    col: &ColumnData,
    r: usize,
    op: FilterOp,
    target_num: Option<f64>,
    target_lower: &str,
) -> bool {
    if matches!(op, FilterOp::Contains) {
        return match col {
            ColumnData::Text(v) => v[r].to_lowercase().contains(target_lower),
            ColumnData::Int(v) => v[r].to_string().contains(target_lower),
            ColumnData::Float(v) => v[r].to_string().contains(target_lower),
            ColumnData::Bool(v) => (if v[r] { "true" } else { "false" }).contains(target_lower),
            ColumnData::Date(v) => v[r].to_string().contains(target_lower),
        };
    }
    let ord = match (col, target_num) {
        (ColumnData::Int(v), Some(t)) => i64_to_f64(v[r]).total_cmp(&t),
        (ColumnData::Float(v), Some(t)) => v[r].total_cmp(&t),
        (ColumnData::Text(v), _) => v[r].to_lowercase().cmp(&target_lower.to_owned()),
        (ColumnData::Bool(v), _) => (if v[r] { "true" } else { "false" }).cmp(target_lower),
        (ColumnData::Int(v), None) => v[r].to_string().cmp(&target_lower.to_owned()),
        (ColumnData::Float(v), None) => v[r].to_string().cmp(&target_lower.to_owned()),
        (ColumnData::Date(v), _) => v[r].to_string().cmp(&target_lower.to_owned()),
    };
    match op {
        FilterOp::Eq => ord == Ordering::Equal,
        FilterOp::Ne => ord != Ordering::Equal,
        FilterOp::Gt => ord == Ordering::Greater,
        FilterOp::Ge => ord != Ordering::Less,
        FilterOp::Lt => ord == Ordering::Less,
        FilterOp::Le => ord != Ordering::Greater,
        FilterOp::Contains => false,
    }
}

fn cell_entry_at(col: &ColumnData, r: usize) -> CellEntry {
    match col {
        ColumnData::Bool(v) => CellEntry::Value(Value::Bool(v[r])),
        ColumnData::Int(v) => CellEntry::Value(Value::Number(i64_to_f64(v[r]))),
        ColumnData::Float(v) => CellEntry::Value(Value::Number(v[r])),
        ColumnData::Text(v) => CellEntry::Value(Value::Text(v[r].clone())),
        ColumnData::Date(v) => CellEntry::Value(Value::Date(f64::from(v[r]) + 25_569.0)),
    }
}

fn find_table_col(table: &Table, selector: &str) -> AppResult<usize> {
    let cols = table.schema().columns();
    if let Some(pos) = cols
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
    {
        return Ok(pos);
    }
    if let Some(idx) = col_to_index(selector)
        && idx < cols.len()
    {
        return Ok(idx);
    }
    Err(AppError::InvalidInput(format!(
        "unknown column '{selector}'"
    )))
}

fn i64_to_f64(v: i64) -> f64 {
    // ALLOW: spreadsheet Value::Number is f64 (matches TableResolver).
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_table, summarize_table};
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::ops::FilterOp;

    #[test]
    fn summarizes_and_filters_table_directly() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "region".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "qty".to_owned(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec!["East".into(), "South".into(), "West".into()]),
                ColumnData::Int(vec![10, 25, 50]),
            ],
        )?;
        let stats = summarize_table(&table);
        assert_eq!(stats[1].sum, Some(85.0));
        assert_eq!(stats[1].min, Some(10.0));
        assert_eq!(stats[1].max, Some(50.0));
        let filtered = filter_table(&table, "qty", FilterOp::Ge, "25")?;
        assert_eq!(filtered.nrows(), 2);
        let text = filter_table(&table, "region", FilterOp::Contains, "ou")?;
        assert_eq!(text.nrows(), 1);
        Ok(())
    }
}
