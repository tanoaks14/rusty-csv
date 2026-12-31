//! Wave 8 Excel database functions:
//! `DSUM`, `DAVERAGE`, `DCOUNT`, `DCOUNTA`, `DMIN`, `DMAX`, `DPRODUCT`, `DGET`,
//! `DVAR`, `DVARP`, `DSTDEV`, `DSTDEVP`.

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{CellRef, Expr, FormulaError, Value};
use crate::formula::cond_agg::matches_criteria;
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Intercept Excel database functions (`D*`) before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    let op = match name {
        "DSUM" => DbOp::Sum,
        "DAVERAGE" => DbOp::Avg,
        "DCOUNT" => DbOp::Count,
        "DCOUNTA" => DbOp::CountA,
        "DMIN" => DbOp::Min,
        "DMAX" => DbOp::Max,
        "DPRODUCT" => DbOp::Product,
        "DGET" => DbOp::Get,
        "DVAR" => DbOp::Var,
        "DVARP" => DbOp::VarP,
        "DSTDEV" => DbOp::Stdev,
        "DSTDEVP" => DbOp::StdevP,
        _ => return None,
    };
    Some(eval_db(args, resolver, op))
}

#[derive(Clone, Copy)]
enum DbOp {
    Sum,
    Avg,
    Count,
    CountA,
    Min,
    Max,
    Product,
    Get,
    Var,
    VarP,
    Stdev,
    StdevP,
}

struct Rect {
    c_lo: usize,
    c_hi: usize,
    r_lo: u32,
    r_hi: u32,
}

impl Rect {
    fn from_expr(expr: &Expr) -> Option<Self> {
        let Expr::Range { start, end } = expr else {
            return None;
        };
        let (c1, c2) = (col_to_index(&start.column)?, col_to_index(&end.column)?);
        Some(Self {
            c_lo: c1.min(c2),
            c_hi: c1.max(c2),
            r_lo: start.row.min(end.row),
            r_hi: start.row.max(end.row),
        })
    }

    fn header_col(&self, field: &str, resolver: &dyn Resolver) -> Option<usize> {
        (self.c_lo..=self.c_hi).find(|&c| {
            matches!(resolve_cell(c, self.r_lo, resolver), Some(Value::Text(ref h)) if h.eq_ignore_ascii_case(field))
        })
    }
}

fn resolve_cell(col: usize, row: u32, resolver: &dyn Resolver) -> Option<Value> {
    resolver.resolve(&CellRef {
        column: index_to_col(col),
        row,
    })
}

fn resolve_target_col(db: &Rect, field_expr: &Expr, resolver: &dyn Resolver) -> Option<usize> {
    match eval_with(field_expr, resolver) {
        Value::Text(name) => db.header_col(name.trim(), resolver),
        Value::Number(idx) if idx.is_finite() && idx >= 1.0 => {
            // ALLOW: positive finite column offset bounded to db width.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let col = db.c_lo + (idx.trunc() as usize) - 1;
            (col <= db.c_hi).then_some(col)
        }
        _ => None,
    }
}

fn eval_db(args: &[Expr], resolver: &dyn Resolver, op: DbOp) -> Value {
    let [db_e, field_e, crit_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(db), Some(crit)) = (Rect::from_expr(db_e), Rect::from_expr(crit_e)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if db.r_hi <= db.r_lo || crit.r_hi <= crit.r_lo {
        return Value::Error(FormulaError::ValueError);
    }
    let Some(target_col) = resolve_target_col(&db, field_e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let crit_cols: Vec<(usize, Option<usize>)> = (crit.c_lo..=crit.c_hi)
        .map(|cc| {
            let db_col = match resolve_cell(cc, crit.r_lo, resolver) {
                Some(Value::Text(h)) => db.header_col(h.trim(), resolver),
                _ => None,
            };
            (cc, db_col)
        })
        .collect();

    let mut matched = Vec::new();
    for row in (db.r_lo + 1)..=db.r_hi {
        if row_matches(row, &crit, &crit_cols, resolver) {
            matched.push(resolve_cell(target_col, row, resolver));
        }
    }
    reduce_db(&matched, op)
}

fn row_matches(
    db_row: u32,
    crit: &Rect,
    crit_cols: &[(usize, Option<usize>)],
    resolver: &dyn Resolver,
) -> bool {
    for cr in (crit.r_lo + 1)..=crit.r_hi {
        let mut has_cond = false;
        let mut ok = true;
        for &(cc, db_col_opt) in crit_cols {
            let Some(cval) = resolve_cell(cc, cr, resolver) else {
                continue;
            };
            if matches!(cval, Value::Text(ref s) if s.is_empty()) {
                continue;
            }
            has_cond = true;
            let Some(db_col) = db_col_opt else {
                ok = false;
                break;
            };
            let cell = resolve_cell(db_col, db_row, resolver);
            if !matches_criteria(cell.as_ref(), &cval) {
                ok = false;
                break;
            }
        }
        if has_cond && ok {
            return true;
        }
    }
    false
}

fn reduce_db(matched: &[Option<Value>], op: DbOp) -> Value {
    let nums: Vec<f64> = matched
        .iter()
        .filter_map(|v| match v {
            Some(Value::Number(n)) => Some(*n),
            _ => None,
        })
        .collect();
    match op {
        DbOp::Sum => Value::Number(nums.iter().copied().sum()),
        DbOp::Avg if nums.is_empty() => Value::Error(FormulaError::DivByZero),
        DbOp::Avg => {
            let cnt = f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX));
            Value::Number(nums.iter().copied().sum::<f64>() / cnt)
        }
        DbOp::Count => Value::Number(f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX))),
        DbOp::CountA => {
            let cnt = matched
                .iter()
                .filter(|v| v.is_some() && !matches!(v, Some(Value::Text(s)) if s.is_empty()))
                .count();
            Value::Number(f64::from(u32::try_from(cnt).unwrap_or(u32::MAX)))
        }
        DbOp::Min => Value::Number(nums.iter().copied().reduce(f64::min).unwrap_or(0.0)),
        DbOp::Max => Value::Number(nums.iter().copied().reduce(f64::max).unwrap_or(0.0)),
        DbOp::Product => Value::Number(nums.iter().copied().product()),
        DbOp::Get => match matched {
            [Some(v)] => v.clone(),
            _ => Value::Error(FormulaError::ValueError),
        },
        DbOp::Var => var_of(&nums, true),
        DbOp::VarP => var_of(&nums, false),
        DbOp::Stdev => sqrt_val(var_of(&nums, true)),
        DbOp::StdevP => sqrt_val(var_of(&nums, false)),
    }
}

fn var_of(nums: &[f64], sample: bool) -> Value {
    let min_len = if sample { 2 } else { 1 };
    if nums.len() < min_len {
        return Value::Error(FormulaError::DivByZero);
    }
    let cnt = f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX));
    let mean = nums.iter().copied().sum::<f64>() / cnt;
    let ss: f64 = nums.iter().map(|v| (v - mean) * (v - mean)).sum();
    let denom = if sample { cnt - 1.0 } else { cnt };
    Value::Number(ss / denom)
}

fn sqrt_val(v: Value) -> Value {
    match v {
        Value::Number(n) => Value::Number(n.sqrt()),
        other => other,
    }
}
