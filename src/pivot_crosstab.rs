//! 2D cross-tab `PivotTable` (`row_col x col_col`) with row totals, column
//! totals, and a grand-total corner cell.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::pivot::PivotAgg;

/// Build a 2D cross-tab [`Sheet`] grouping rows by `row_col`, columns by
/// `col_col`, aggregating `val_col` with `agg`, and appending `Total` margins.
pub fn pivot_crosstab_table(
    table: &Table,
    row_col: &str,
    col_col: &str,
    val_col: &str,
    agg: PivotAgg,
) -> AppResult<Sheet> {
    let r_idx = find_col(table, row_col)?;
    let c_idx = find_col(table, col_col)?;
    let v_idx = find_col(table, val_col)?;
    let cols = table.columns();

    let mut row_keys: BTreeSet<String> = BTreeSet::new();
    let mut col_keys: BTreeSet<String> = BTreeSet::new();
    let mut cells: BTreeMap<(String, String), (f64, usize)> = BTreeMap::new();
    for i in 0..table.nrows() {
        let rk = cell_key(&cols[r_idx], i);
        let ck = cell_key(&cols[c_idx], i);
        row_keys.insert(rk.clone());
        col_keys.insert(ck.clone());
        let entry = cells.entry((rk, ck)).or_insert((0.0, 0));
        entry.1 += 1;
        if let Some(n) = cell_num(&cols[v_idx], i) {
            entry.0 += n;
        }
    }

    let col_list: Vec<String> = col_keys.into_iter().collect();
    let mut headers = Vec::with_capacity(col_list.len() + 2);
    headers.push(table.schema().columns()[r_idx].name.clone());
    headers.extend(col_list.iter().cloned());
    headers.push("Total".to_owned());

    let mut col_totals = vec![(0.0_f64, 0_usize); col_list.len()];
    let mut grand = (0.0_f64, 0_usize);
    let mut rows = Vec::with_capacity(row_keys.len() + 1);
    for rk in row_keys {
        let mut row = Vec::with_capacity(headers.len());
        row.push(CellEntry::Value(Value::Text(rk.clone())));
        let mut r_tot = (0.0_f64, 0_usize);
        for (ci, ck) in col_list.iter().enumerate() {
            let acc = cells
                .get(&(rk.clone(), ck.clone()))
                .copied()
                .unwrap_or((0.0, 0));
            r_tot.0 += acc.0;
            r_tot.1 += acc.1;
            col_totals[ci].0 += acc.0;
            col_totals[ci].1 += acc.1;
            grand.0 += acc.0;
            grand.1 += acc.1;
            row.push(CellEntry::Value(Value::Number(finish(acc, agg))));
        }
        row.push(CellEntry::Value(Value::Number(finish(r_tot, agg))));
        rows.push(row);
    }

    let total_row = build_total_row(headers.len(), col_totals, grand, agg);
    rows.push(total_row);
    Ok(Sheet::new(headers, rows))
}

fn build_total_row(
    len: usize,
    col_totals: Vec<(f64, usize)>,
    grand: (f64, usize),
    agg: PivotAgg,
) -> Vec<CellEntry> {
    let mut total_row = Vec::with_capacity(len);
    total_row.push(CellEntry::Value(Value::Text("Total".to_owned())));
    for acc in col_totals {
        total_row.push(CellEntry::Value(Value::Number(finish(acc, agg))));
    }
    total_row.push(CellEntry::Value(Value::Number(finish(grand, agg))));
    total_row
}

fn finish(acc: (f64, usize), agg: PivotAgg) -> f64 {
    match agg {
        PivotAgg::Count => f64::from(u32::try_from(acc.1).unwrap_or(u32::MAX)),
        PivotAgg::Avg => {
            if acc.1 == 0 {
                0.0
            } else {
                acc.0 / f64::from(u32::try_from(acc.1).unwrap_or(u32::MAX))
            }
        }
        _ => acc.0,
    }
}

fn cell_key(col: &ColumnData, row: usize) -> String {
    match col {
        ColumnData::Text(v) => v[row].clone(),
        ColumnData::Int(v) => v[row].to_string(),
        ColumnData::Float(v) => v[row].to_string(),
        ColumnData::Bool(v) => if v[row] { "TRUE" } else { "FALSE" }.to_owned(),
        ColumnData::Date(v) => v[row].to_string(),
    }
}

fn cell_num(col: &ColumnData, row: usize) -> Option<f64> {
    match col {
        ColumnData::Int(v) => {
            // ALLOW: spreadsheet Value::Number is f64.
            #[allow(clippy::cast_precision_loss)]
            Some(v[row] as f64)
        }
        ColumnData::Float(v) => v[row].is_finite().then_some(v[row]),
        _ => None,
    }
}

fn find_col(table: &Table, selector: &str) -> AppResult<usize> {
    let cols = table.schema().columns();
    cols.iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
        .or_else(|| col_to_index(selector).filter(|&i| i < cols.len()))
        .ok_or_else(|| AppError::InvalidInput(format!("unknown column '{selector}'")))
}

#[cfg(test)]
mod tests {
    use super::pivot_crosstab_table;
    use crate::domain::cell::ColumnType;
    use crate::domain::formula::Value;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;
    use crate::pivot::PivotAgg;

    #[test]
    fn builds_2d_crosstab_with_grand_totals() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "region".into(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "cat".into(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "qty".into(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec!["East".into(), "East".into(), "West".into()]),
                ColumnData::Text(vec!["A".into(), "B".into(), "A".into()]),
                ColumnData::Int(vec![10, 5, 20]),
            ],
        )?;
        let ct = pivot_crosstab_table(&table, "region", "cat", "qty", PivotAgg::Sum)?;
        assert_eq!(ct.headers(), &["region", "A", "B", "Total"]);
        let vals = eval_sheet_all(&ct);
        assert_eq!(vals[0][3], Value::Number(15.0)); // East total
        assert_eq!(vals[2][1], Value::Number(30.0)); // A total
        assert_eq!(vals[2][3], Value::Number(35.0)); // Grand total
        Ok(())
    }
}
