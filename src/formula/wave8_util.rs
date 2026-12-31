//! Wave 8 cell/range reference metadata functions (+5):
//! `ADDRESS`, `ROW`, `COLUMN`, `ROWS`, `COLUMNS`.

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Intercept `ADDRESS`, `ROW`, `COLUMN`, `ROWS`, `COLUMNS` before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "ADDRESS" => Some(eval_address(args, resolver)),
        "ROW" => Some(eval_row(args)),
        "COLUMN" => Some(eval_column(args)),
        "ROWS" => Some(eval_rows_cols(args, true)),
        "COLUMNS" => Some(eval_rows_cols(args, false)),
        _ => None,
    }
}

fn eval_address(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 2 || args.len() > 5 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Value::Number(row_f), Value::Number(col_f)) =
        (eval_with(&args[0], resolver), eval_with(&args[1], resolver))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if !row_f.is_finite() || !col_f.is_finite() || row_f < 1.0 || col_f < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: finite positive indices bounded to spreadsheet dimensions.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (row, col_1) = (row_f.trunc() as u64, (col_f.trunc() as usize).min(16_384));
    let abs_num = args
        .get(2)
        .and_then(|e| match eval_with(e, resolver) {
            Value::Number(n) if n.is_finite() => Some(n.trunc()),
            _ => None,
        })
        .unwrap_or(1.0);
    let col_lbl = index_to_col(col_1.saturating_sub(1));
    let base = if (abs_num - 2.0).abs() == 0.0 {
        format!("{col_lbl}${row}")
    } else if (abs_num - 3.0).abs() == 0.0 {
        format!("${col_lbl}{row}")
    } else if (abs_num - 4.0).abs() == 0.0 {
        format!("{col_lbl}{row}")
    } else {
        format!("${col_lbl}${row}")
    };
    if let Some(sheet_e) = args.get(4)
        && let Value::Text(sheet) = eval_with(sheet_e, resolver)
        && !sheet.is_empty()
    {
        return Value::Text(format!("{sheet}!{base}"));
    }
    Value::Text(base)
}

fn eval_row(args: &[Expr]) -> Value {
    match args {
        [Expr::Cell(c)] => Value::Number(f64::from(c.row)),
        [Expr::Range { start, end }] => Value::Number(f64::from(start.row.min(end.row))),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_column(args: &[Expr]) -> Value {
    let col_opt = match args {
        [Expr::Cell(c)] => col_to_index(&c.column),
        [Expr::Range { start, end }] => col_to_index(&start.column)
            .zip(col_to_index(&end.column))
            .map(|(c1, c2)| c1.min(c2)),
        _ => return Value::Error(FormulaError::ValueError),
    };
    col_opt.map_or(Value::Error(FormulaError::RefError), |i| {
        Value::Number(f64::from(u32::try_from(i + 1).unwrap_or(u32::MAX)))
    })
}

fn eval_rows_cols(args: &[Expr], is_rows: bool) -> Value {
    match args {
        [Expr::Cell(_)] => Value::Number(1.0),
        [Expr::Range { start, end }] if is_rows => {
            let span = start.row.abs_diff(end.row) + 1;
            Value::Number(f64::from(span))
        }
        [Expr::Range { start, end }] => {
            let (Some(c1), Some(c2)) = (col_to_index(&start.column), col_to_index(&end.column))
            else {
                return Value::Error(FormulaError::RefError);
            };
            let span = c1.abs_diff(c2) + 1;
            Value::Number(f64::from(u32::try_from(span).unwrap_or(u32::MAX)))
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}
