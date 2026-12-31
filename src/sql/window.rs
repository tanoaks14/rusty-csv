//! Arithmetic expression evaluator and `OVER (...)` window function engine.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::AppResult;
use crate::formula::{SheetResolver, format_value};
use crate::sql::exec::{read_val, resolve_col, val_num, val_text};
use crate::sql::{ArithOp, WinFunc, WindowSpec};

/// Evaluate a binary arithmetic expression between column names or float literals.
pub(super) fn eval_arith_expr(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    row: usize,
    expr: (&str, ArithOp, &str),
) -> Option<f64> {
    let (lhs, op, rhs) = expr;
    let a = resolve_operand(sheet, resolver, row, lhs)?;
    let b = resolve_operand(sheet, resolver, row, rhs)?;
    let out = match op {
        ArithOp::Add => a + b,
        ArithOp::Sub => a - b,
        ArithOp::Mul => a * b,
        ArithOp::Div if b != 0.0 => a / b,
        ArithOp::Div => return None,
    };
    out.is_finite().then_some(out)
}

fn resolve_operand(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    row: usize,
    tok: &str,
) -> Option<f64> {
    if let Ok(n) = tok.parse::<f64>()
        && n.is_finite()
    {
        return Some(n);
    }
    let col = resolve_col(sheet, tok).ok()?;
    val_num(read_val(sheet, resolver, col, row).as_ref())
}

/// Compute one window-function column aligned to the original `matching` row order.
pub(super) fn compute_window_col(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    spec: &WindowSpec,
) -> AppResult<Vec<CellEntry>> {
    let part_cols: Vec<usize> = spec
        .partition_by
        .iter()
        .map(|c| resolve_col(sheet, c))
        .collect::<AppResult<_>>()?;
    let order_col = spec
        .order_by
        .as_ref()
        .map(|(c, asc)| resolve_col(sheet, c).map(|idx| (idx, *asc)))
        .transpose()?;
    let arg_col = spec
        .col
        .as_deref()
        .map(|c| resolve_col(sheet, c))
        .transpose()?;

    let mut groups: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    for (pos, &row_idx) in matching.iter().enumerate() {
        let key: Vec<String> = part_cols
            .iter()
            .map(|&c| val_text(read_val(sheet, resolver, c, row_idx).as_ref()))
            .collect();
        groups.entry(key).or_default().push(pos);
    }

    let mut out = vec![CellEntry::Empty; matching.len()];
    for mut positions in groups.into_values() {
        if let Some((ord_c, asc)) = order_col {
            positions.sort_by(|&pa, &pb| {
                let va = read_val(sheet, resolver, ord_c, matching[pa]);
                let vb = read_val(sheet, resolver, ord_c, matching[pb]);
                let ord = cmp_opt_val(va.as_ref(), vb.as_ref());
                if asc { ord } else { ord.reverse() }
            });
        }
        fill_partition(
            sheet, resolver, matching, &positions, spec.func, order_col, arg_col, &mut out,
        );
    }
    Ok(out)
}

// ALLOW: internal partition helper keeping window state flat without wrapper struct overhead.
#[allow(clippy::too_many_arguments)]
fn fill_partition(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    positions: &[usize],
    func: WinFunc,
    order_col: Option<(usize, bool)>,
    arg_col: Option<usize>,
    out: &mut [CellEntry],
) {
    let mut running_sum = 0.0_f64;
    let mut running_cnt = 0_usize;
    let mut last_rank = 1_usize;
    let mut prev_ord: Option<Value> = None;
    for (i, &pos) in positions.iter().enumerate() {
        let row_idx = matching[pos];
        let entry = match func {
            WinFunc::RowNumber => num_entry(usize_f64(i + 1)),
            WinFunc::Rank => {
                let cur = order_col.and_then(|(c, _)| read_val(sheet, resolver, c, row_idx));
                if i > 0 && cmp_opt_val(cur.as_ref(), prev_ord.as_ref()) != Ordering::Equal {
                    last_rank = i + 1;
                }
                prev_ord = cur;
                num_entry(usize_f64(last_rank))
            }
            WinFunc::Lag => i
                .checked_sub(1)
                .zip(arg_col)
                .and_then(|(pi, c)| read_val(sheet, resolver, c, matching[positions[pi]]))
                .map_or(CellEntry::Empty, CellEntry::Value),
            WinFunc::Lead => arg_col
                .filter(|_| i + 1 < positions.len())
                .and_then(|c| read_val(sheet, resolver, c, matching[positions[i + 1]]))
                .map_or(CellEntry::Empty, CellEntry::Value),
            WinFunc::RunSum | WinFunc::RunAvg => {
                if let Some(c) = arg_col
                    && let Some(n) = val_num(read_val(sheet, resolver, c, row_idx).as_ref())
                {
                    running_sum += n;
                    running_cnt += 1;
                }
                if func == WinFunc::RunSum {
                    num_entry(running_sum)
                } else if running_cnt > 0 {
                    num_entry(running_sum / usize_f64(running_cnt))
                } else {
                    CellEntry::Empty
                }
            }
        };
        out[pos] = entry;
    }
}

fn num_entry(n: f64) -> CellEntry {
    CellEntry::Value(Value::Number(n))
}

fn cmp_opt_val(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.total_cmp(y),
        (Some(x), Some(y)) => format_value(x)
            .to_lowercase()
            .cmp(&format_value(y).to_lowercase()),
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
    }
}

fn usize_f64(n: usize) -> f64 {
    // ALLOW: row counts fit cleanly in f64 mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}
