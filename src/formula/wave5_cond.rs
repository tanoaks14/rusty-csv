//! Wave 5 conditional aggregates (`AVERAGEIFS`, `MAXIFS`, `MINIFS`) and
//! lookups (`XMATCH`, `HLOOKUP`).

use std::cmp::Ordering;

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{CellRef, Expr, FormulaError, Value};
use crate::formula::cond_agg::{matches_criteria, resolve_range_slots};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Intercept Wave 5 conditional aggregates and lookups before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "AVERAGEIFS" => Some(eval_agg_ifs(args, resolver, AggIfKind::Avg)),
        "MAXIFS" => Some(eval_agg_ifs(args, resolver, AggIfKind::Max)),
        "MINIFS" => Some(eval_agg_ifs(args, resolver, AggIfKind::Min)),
        "HLOOKUP" => Some(eval_hlookup(args, resolver)),
        "XMATCH" => Some(eval_xmatch(args, resolver)),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum AggIfKind {
    Avg,
    Max,
    Min,
}

fn eval_agg_ifs(args: &[Expr], resolver: &dyn Resolver, kind: AggIfKind) -> Value {
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return Value::Error(FormulaError::ValueError);
    }
    let targets = match resolve_range_slots(&args[0], resolver) {
        Ok(t) => t,
        Err(e) => return Value::Error(e),
    };
    let mut pairs = Vec::with_capacity((args.len() - 1) / 2);
    for [range_expr, crit_expr] in args[1..].as_chunks::<2>().0 {
        let range = match resolve_range_slots(range_expr, resolver) {
            Ok(r) => r,
            Err(e) => return Value::Error(e),
        };
        if range.len() != targets.len() {
            return Value::Error(FormulaError::ValueError);
        }
        let crit = eval_with(crit_expr, resolver);
        if let Value::Error(e) = crit {
            return Value::Error(e);
        }
        pairs.push((range, crit));
    }
    let mut matched = Vec::new();
    for (i, slot) in targets.iter().enumerate() {
        if pairs
            .iter()
            .all(|(r, c)| matches_criteria(r[i].as_ref(), c))
            && let Some(Value::Number(n)) = slot
        {
            matched.push(*n);
        }
    }
    reduce_matched(&matched, kind)
}

fn reduce_matched(matched: &[f64], kind: AggIfKind) -> Value {
    match kind {
        AggIfKind::Avg => {
            if matched.is_empty() {
                Value::Error(FormulaError::DivByZero)
            } else {
                let count = f64::from(u32::try_from(matched.len()).unwrap_or(u32::MAX));
                Value::Number(matched.iter().copied().sum::<f64>() / count)
            }
        }
        AggIfKind::Max => Value::Number(matched.iter().copied().reduce(f64::max).unwrap_or(0.0)),
        AggIfKind::Min => Value::Number(matched.iter().copied().reduce(f64::min).unwrap_or(0.0)),
    }
}

fn eval_hlookup(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 3 && args.len() != 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let Expr::Range { start, end } = &args[1] else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(c1), Some(c2)) = (col_to_index(&start.column), col_to_index(&end.column)) else {
        return Value::Error(FormulaError::RefError);
    };
    let Some(row_off) = to_pos_usize(&eval_with(&args[2], resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let r_lo = start.row.min(end.row);
    let r_hi = start.row.max(end.row);
    let target_row = r_lo.saturating_add(u32::try_from(row_off - 1).unwrap_or(u32::MAX));
    if target_row > r_hi {
        return Value::Error(FormulaError::RefError);
    }
    for col_idx in c1.min(c2)..=c1.max(c2) {
        let col_name = index_to_col(col_idx);
        let probe = CellRef {
            column: col_name.clone(),
            row: r_lo,
        };
        if let Some(val) = resolver.resolve(&probe)
            && values_eq(&val, &needle)
        {
            let out_ref = CellRef {
                column: col_name,
                row: target_row,
            };
            return resolver
                .resolve(&out_ref)
                .unwrap_or_else(|| Value::Text(String::new()));
        }
    }
    Value::Error(FormulaError::NotAvailable)
}

fn eval_xmatch(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let Some(hay_expr) = args.get(1) else {
        return Value::Error(FormulaError::ValueError);
    };
    let hay = match collect_items(hay_expr, resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let mode = args
        .get(2)
        .map_or(0.0, |e| match eval_with(e, resolver) {
            Value::Number(n) => n,
            _ => 0.0,
        })
        .trunc();
    let pos = match_mode(&hay, &needle, mode);
    pos.map_or(Value::Error(FormulaError::NotAvailable), |i| {
        Value::Number(f64::from(u32::try_from(i + 1).unwrap_or(u32::MAX)))
    })
}

fn match_mode(hay: &[Value], needle: &Value, mode: f64) -> Option<usize> {
    if mode < 0.0 {
        hay.iter()
            .enumerate()
            .filter_map(|(i, v)| match (v, needle) {
                (Value::Number(a), Value::Number(b)) if a <= b => Some((i, *a)),
                _ => None,
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    } else if mode > 0.0 {
        hay.iter()
            .enumerate()
            .filter_map(|(i, v)| match (v, needle) {
                (Value::Number(a), Value::Number(b)) if a >= b => Some((i, *a)),
                _ => None,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    } else {
        hay.iter().position(|v| values_eq(v, needle))
    }
}

pub(crate) fn collect_items(
    expr: &Expr,
    resolver: &dyn Resolver,
) -> Result<Vec<Value>, FormulaError> {
    if matches!(expr, Expr::Range { .. }) {
        return Ok(resolve_range_slots(expr, resolver)?
            .into_iter()
            .flatten()
            .collect());
    }
    match eval_with(expr, resolver) {
        Value::Array(items) => Ok(items),
        Value::Error(e) => Err(e),
        other => Ok(vec![other]),
    }
}

pub(crate) fn to_pos_usize(value: &Value) -> Option<usize> {
    match value {
        Value::Number(n) if n.is_finite() && *n >= 1.0 && *n <= 4_503_599_627_370_496.0 => {
            // ALLOW: finite float explicitly bounded to [1, 2^52].
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            usize::try_from(n.trunc() as u64).ok()
        }
        _ => None,
    }
}

fn values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => {
            x.total_cmp(y) == Ordering::Equal
        }
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x.eq_ignore_ascii_case(y),
        _ => false,
    }
}
