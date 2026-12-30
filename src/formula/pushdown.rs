//! Fast-path formula pushdown routing single-range aggregates directly into
//! contiguous [`crate::compute::agg`] kernels (zero per-cell `Value` boxing).

use crate::compute::agg;
use crate::domain::address::col_to_index;
use crate::domain::formula::{Expr, FormulaError, Value};
use crate::domain::table::{ColumnData, Table};
use crate::error::AppResult;
use crate::formula::{lexer, parser};

/// Evaluate `src` directly via `compute::agg` when it is a single same-column
/// aggregate (`SUM`/`MIN`/`MAX`/`COUNT`/`AVERAGE`) over an `Int` or `Float`
/// column slice. Returns `Ok(None)` when the formula must use the general AST
/// evaluator.
pub fn try_eval_table_fast(table: &Table, src: &str) -> AppResult<Option<Value>> {
    let trimmed = src.trim().strip_prefix('=').unwrap_or(src.trim());
    let tokens = lexer::lex(trimmed)?;
    let expr = parser::parse(&tokens)?;
    let Expr::Call { name, args } = expr else {
        return Ok(None);
    };
    if let Some(cond) = super::pushdown_cond::try_eval_cond(table, &name, &args) {
        return Ok(Some(cond));
    }
    let [Expr::Range { start, end }] = args.as_slice() else {
        return Ok(None);
    };
    if start.column != end.column {
        return Ok(None);
    }
    let Some(col_idx) = col_to_index(&start.column) else {
        return Ok(None);
    };
    let Some(column) = table.columns().get(col_idx) else {
        return Ok(None);
    };
    let lo_1 = start.row.min(end.row);
    let hi_1 = start.row.max(end.row);
    let Some((lo, hi)) = slice_bounds(lo_1, hi_1, column.len()) else {
        return Ok(None);
    };
    Ok(dispatch_column(&name, column, lo, hi))
}

fn slice_bounds(lo_1: u32, hi_1: u32, len: usize) -> Option<(usize, usize)> {
    let lo = usize::try_from(lo_1.checked_sub(1)?).ok()?;
    let hi_excl = usize::try_from(hi_1).ok()?.min(len);
    if lo >= hi_excl {
        return Some((0, 0));
    }
    Some((lo, hi_excl))
}

fn dispatch_column(name: &str, column: &ColumnData, lo: usize, hi: usize) -> Option<Value> {
    match column {
        ColumnData::Int(vals) => dispatch_i64(name, &vals[lo..hi]),
        ColumnData::Float(vals) => dispatch_f64(name, &vals[lo..hi]),
        _ => None,
    }
}

fn dispatch_i64(name: &str, slice: &[i64]) -> Option<Value> {
    let count = f64::from(u32::try_from(slice.len()).unwrap_or(u32::MAX));
    match name {
        "COUNT" => Some(Value::Number(count)),
        "SUM" => {
            let sum = agg::sum_i64(slice).ok()?;
            Some(Value::Number(i64_to_f64(sum)))
        }
        "MIN" => Some(Value::Number(agg::min_i64(slice).map_or(0.0, i64_to_f64))),
        "MAX" => Some(Value::Number(agg::max_i64(slice).map_or(0.0, i64_to_f64))),
        "AVERAGE" => {
            if slice.is_empty() {
                return Some(Value::Error(FormulaError::DivByZero));
            }
            let sum = agg::sum_i64(slice).ok()?;
            Some(Value::Number(i64_to_f64(sum) / count))
        }
        _ => None,
    }
}

fn dispatch_f64(name: &str, slice: &[f64]) -> Option<Value> {
    let count = f64::from(u32::try_from(slice.len()).unwrap_or(u32::MAX));
    match name {
        "COUNT" => Some(Value::Number(count)),
        "SUM" => Some(Value::Number(agg::sum_f64(slice))),
        "MIN" => Some(Value::Number(agg::min_f64(slice).unwrap_or(0.0))),
        "MAX" => Some(Value::Number(agg::max_f64(slice).unwrap_or(0.0))),
        "AVERAGE" => {
            if slice.is_empty() {
                return Some(Value::Error(FormulaError::DivByZero));
            }
            Some(Value::Number(agg::sum_f64(slice) / count))
        }
        _ => None,
    }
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
    use super::try_eval_table_fast;
    use crate::domain::cell::ColumnType;
    use crate::domain::formula::Value;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::formula::{TableResolver, evaluate_with};

    fn sample_table() -> AppResult<Table> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "ints".to_owned(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "floats".to_owned(),
                kind: ColumnType::Float,
            },
            ColumnDef {
                name: "labels".to_owned(),
                kind: ColumnType::Text,
            },
        ])?;
        Table::new(
            schema,
            vec![
                ColumnData::Int(vec![10, 20, 30, 40]),
                ColumnData::Float(vec![1.5, 2.5, 3.5, 4.5]),
                ColumnData::Text(vec![
                    "a".to_owned(),
                    "b".to_owned(),
                    "c".to_owned(),
                    "d".to_owned(),
                ]),
            ],
        )
    }

    #[test]
    fn pushdown_matches_scalar_evaluator_on_int_and_float() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        for formula in [
            "SUM(A1:A4)",
            "MIN(A2:A4)",
            "MAX(A4:A1)",
            "COUNT(A1:A3)",
            "AVERAGE(A1:A4)",
            "SUM(B1:B4)",
            "MIN(B1:B4)",
            "MAX(B1:B4)",
            "AVERAGE(B1:B4)",
        ] {
            let fast = try_eval_table_fast(&table, formula)?;
            let slow = evaluate_with(formula, &resolver)?;
            assert_eq!(fast, Some(slow), "mismatch for {formula}");
        }
        assert_eq!(try_eval_table_fast(&table, "SUM(A1:A4) + 1")?, None);
        assert_eq!(try_eval_table_fast(&table, "COUNTA(C1:C4)")?, None);
        assert_eq!(
            try_eval_table_fast(&table, "SUM(C1:C4)")?,
            None,
            "text column falls back"
        );
        Ok(())
    }

    #[test]
    fn pushdown_handles_empty_subrange_and_leading_equals() -> AppResult<()> {
        let table = sample_table()?;
        assert_eq!(
            try_eval_table_fast(&table, "=SUM(A10:A20)")?,
            Some(Value::Number(0.0))
        );
        Ok(())
    }
}
