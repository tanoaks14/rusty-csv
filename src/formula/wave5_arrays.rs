//! Wave 5 Excel 365 dynamic-array shaping functions:
//! `SEQUENCE`, `TAKE`, `DROP`, `VSTACK`, `HSTACK`, `TOCOL`, `TOROW`,
//! `CHOOSEROWS`, `CHOOSECOLS`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::{collect_items, to_pos_usize};

const MAX_SEQUENCE_LEN: usize = 10_000;

/// Intercept Excel 365 array-shaping functions before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "SEQUENCE" => Some(eval_sequence(args, resolver)),
        "TAKE" => Some(eval_take_drop(args, resolver, true)),
        "DROP" => Some(eval_take_drop(args, resolver, false)),
        "VSTACK" | "HSTACK" => Some(eval_stack(args, resolver)),
        "TOCOL" | "TOROW" => Some(eval_tocol_torow(args, resolver)),
        "CHOOSEROWS" | "CHOOSECOLS" => Some(eval_choose_rc(args, resolver)),
        _ => None,
    }
}

fn eval_sequence(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let Some(rows) = to_pos_usize(&eval_with(&args[0], resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let cols = args
        .get(1)
        .map_or(Some(1), |e| to_pos_usize(&eval_with(e, resolver)))
        .unwrap_or(0);
    let total = rows.saturating_mul(cols);
    if total == 0 || total > MAX_SEQUENCE_LEN {
        return Value::Error(FormulaError::ValueError);
    }
    let start = match args.get(2) {
        Some(e) => match eval_with(e, resolver) {
            Value::Number(n) if n.is_finite() => n,
            _ => return Value::Error(FormulaError::ValueError),
        },
        None => 1.0,
    };
    let step = match args.get(3) {
        Some(e) => match eval_with(e, resolver) {
            Value::Number(n) if n.is_finite() => n,
            _ => return Value::Error(FormulaError::ValueError),
        },
        None => 1.0,
    };
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let idx = f64::from(u32::try_from(i).unwrap_or(u32::MAX));
        out.push(Value::Number(start + idx * step));
    }
    Value::Array(out)
}

fn eval_take_drop(args: &[Expr], resolver: &dyn Resolver, is_take: bool) -> Value {
    let [arr_expr, n_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let items = match collect_items(arr_expr, resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let Value::Number(raw_n) = eval_with(n_expr, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !raw_n.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let neg = raw_n < 0.0;
    // ALLOW: finite magnitude clamped to items.len() before usize conversion.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (raw_n.abs().trunc() as usize).min(items.len());
    let slice = match (is_take, neg) {
        (true, false) => &items[..count],
        (true, true) => &items[items.len() - count..],
        (false, false) => &items[count..],
        (false, true) => &items[..items.len() - count],
    };
    Value::Array(slice.to_vec())
}

fn eval_stack(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    let mut out = Vec::new();
    for arg in args {
        match collect_items(arg, resolver) {
            Ok(v) => out.extend(v),
            Err(e) => return Value::Error(e),
        }
    }
    Value::Array(out)
}

fn eval_tocol_torow(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let items = match collect_items(&args[0], resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let ignore = args.get(1).map_or(0, |e| match eval_with(e, resolver) {
        Value::Number(n) if n >= 1.0 => 1,
        _ => 0,
    });
    let filtered = if ignore > 0 {
        items
            .into_iter()
            .filter(|v| !matches!(v, Value::Text(s) if s.is_empty()))
            .collect()
    } else {
        items
    };
    Value::Array(filtered)
}

fn eval_choose_rc(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let items = match collect_items(&args[0], resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let mut out = Vec::with_capacity(args.len() - 1);
    for idx_expr in &args[1..] {
        let Value::Number(raw) = eval_with(idx_expr, resolver) else {
            return Value::Error(FormulaError::ValueError);
        };
        if !raw.is_finite() || raw.trunc() == 0.0 {
            return Value::Error(FormulaError::ValueError);
        }
        // ALLOW: finite non-zero float checked against items.len().
        #[allow(clippy::cast_possible_truncation)]
        let idx = raw.trunc() as isize;
        let len_i = isize::try_from(items.len()).unwrap_or(isize::MAX);
        let mapped = if idx > 0 { idx - 1 } else { len_i + idx };
        let Ok(pos) = usize::try_from(mapped) else {
            return Value::Error(FormulaError::ValueError);
        };
        let Some(val) = items.get(pos) else {
            return Value::Error(FormulaError::ValueError);
        };
        out.push(val.clone());
    }
    Value::Array(out)
}
