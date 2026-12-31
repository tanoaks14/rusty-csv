//! Wave 10 Excel 365 array helpers (+3):
//! `RANDARRAY`, `TRIMRANGE`, `PERCENTOF`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::{collect_items, to_pos_usize};
use crate::formula::wave9_365::next_rand_unit;

const MAX_ARRAY_LEN: usize = 10_000;

/// Intercept `RANDARRAY`, `TRIMRANGE`, and `PERCENTOF` before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "RANDARRAY" => Some(eval_randarray(args, resolver)),
        "TRIMRANGE" => Some(eval_trimrange(args, resolver)),
        "PERCENTOF" => Some(eval_percentof(args, resolver)),
        _ => None,
    }
}

fn num_opt(expr: &Expr, resolver: &dyn Resolver) -> Option<f64> {
    match eval_with(expr, resolver) {
        Value::Number(n) if n.is_finite() => Some(n),
        _ => None,
    }
}

fn eval_randarray(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() > 5 {
        return Value::Error(FormulaError::ValueError);
    }
    let rows = args
        .first()
        .map_or(Some(1), |e| to_pos_usize(&eval_with(e, resolver)))
        .unwrap_or(0);
    let cols = args
        .get(1)
        .map_or(Some(1), |e| to_pos_usize(&eval_with(e, resolver)))
        .unwrap_or(0);
    let total = rows.saturating_mul(cols);
    if total == 0 || total > MAX_ARRAY_LEN {
        return Value::Error(FormulaError::ValueError);
    }
    let min_v = args.get(2).map_or(Some(0.0), |e| num_opt(e, resolver));
    let max_v = args.get(3).map_or(Some(1.0), |e| num_opt(e, resolver));
    let (Some(lo), Some(hi)) = (min_v, max_v) else {
        return Value::Error(FormulaError::ValueError);
    };
    if lo > hi {
        return Value::Error(FormulaError::ValueError);
    }
    let whole = args.get(4).is_some_and(|e| {
        matches!(
            eval_with(e, resolver),
            Value::Bool(true) | Value::Number(1.0)
        )
    });
    let mut out = Vec::with_capacity(total);
    for _ in 0..total {
        let u = next_rand_unit();
        let val = if whole {
            let span = (hi.floor() - lo.ceil() + 1.0).max(1.0);
            (lo.ceil() + (u * span).floor()).min(hi.floor())
        } else {
            lo + u * (hi - lo)
        };
        out.push(Value::Number(val));
    }
    Value::Array(out)
}

fn eval_trimrange(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let Ok(items) = collect_items(&args[0], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let is_blank = |v: &Value| matches!(v, Value::Text(s) if s.is_empty());
    let start = items.iter().position(|v| !is_blank(v)).unwrap_or(0);
    let end = items
        .iter()
        .rposition(|v| !is_blank(v))
        .map_or(0, |idx| idx + 1);
    if start >= end {
        return Value::Array(vec![]);
    }
    Value::Array(items[start..end].to_vec())
}

fn eval_percentof(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [sub_e, all_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(sub), Ok(all)) = (
        collect_items(sub_e, resolver),
        collect_items(all_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let sum_num = |vals: &[Value]| -> f64 {
        vals.iter()
            .filter_map(|v| match v {
                Value::Number(n) => Some(*n),
                _ => None,
            })
            .sum()
    };
    let denom = sum_num(&all);
    if denom == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Number(sum_num(&sub) / denom)
}
