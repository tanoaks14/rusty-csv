//! Wave 9 Excel 365 array/lookup helpers, discount/coupon bond functions,
//! and volatile random generators (+11; `BYCOL`/`MAKEARRAY` are in `lambda.rs`):
//! `LOOKUP`, `SORTBY`, `EXPAND`, `WRAPROWS`, `WRAPCOLS`,
//! `PRICEDISC`, `YIELDDISC`, `COUPNUM`, `COUPDAYS`, `RAND`, `RANDBETWEEN`.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::{collect_items, to_pos_usize};

const MAX_ARRAY_LEN: usize = 10_000;
static RNG_STATE: AtomicU64 = AtomicU64::new(0);

/// Intercept Wave 9 range/array functions before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "LOOKUP" => Some(eval_lookup(args, resolver)),
        "SORTBY" => Some(eval_sortby(args, resolver)),
        "EXPAND" => Some(eval_expand(args, resolver)),
        "WRAPROWS" | "WRAPCOLS" => Some(eval_wrap(args, resolver)),
        _ => None,
    }
}

/// Dispatch Wave 9 flattened discount/coupon bond and random functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "PRICEDISC" => Some(eval_pricedisc(args)),
        "YIELDDISC" => Some(eval_yielddisc(args)),
        "COUPNUM" => Some(eval_coupnum(args)),
        "COUPDAYS" => Some(eval_coupdays(args)),
        "RAND" => Some(eval_rand(args)),
        "RANDBETWEEN" => Some(eval_randbetween(args)),
        _ => None,
    }
}

fn cmp_values(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => x.total_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        _ => Ordering::Equal,
    }
}

fn eval_lookup(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let Ok(lookup) = collect_items(&args[1], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let result = match args.get(2) {
        Some(expr) => match collect_items(expr, resolver) {
            Ok(v) => v,
            Err(e) => return Value::Error(e),
        },
        None => lookup.clone(),
    };
    if lookup.is_empty() || lookup.len() != result.len() {
        return Value::Error(FormulaError::NotAvailable);
    }
    let mut best: Option<usize> = None;
    for (idx, val) in lookup.iter().enumerate() {
        let ord = cmp_values(val, &needle);
        if ord == Ordering::Equal {
            return result[idx].clone();
        }
        if ord == Ordering::Less
            && best.is_none_or(|b| cmp_values(val, &lookup[b]) != Ordering::Less)
        {
            best = Some(idx);
        }
    }
    best.map_or(Value::Error(FormulaError::NotAvailable), |i| {
        result[i].clone()
    })
}

fn eval_sortby(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Ok(data), Ok(keys)) = (
        collect_items(&args[0], resolver),
        collect_items(&args[1], resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if data.len() != keys.len() {
        return Value::Error(FormulaError::ValueError);
    }
    let asc = match args.get(2) {
        Some(e) => match eval_with(e, resolver) {
            Value::Number(n) if n < 0.0 => false,
            Value::Number(_) => true,
            Value::Error(err) => return Value::Error(err),
            _ => return Value::Error(FormulaError::ValueError),
        },
        None => true,
    };
    let mut paired: Vec<(Value, Value)> = data.into_iter().zip(keys).collect();
    paired.sort_by(|(_, ka), (_, kb)| {
        let ord = cmp_values(ka, kb);
        if asc { ord } else { ord.reverse() }
    });
    Value::Array(paired.into_iter().map(|(v, _)| v).collect())
}

fn eval_expand(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 2 || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let Ok(mut items) = collect_items(&args[0], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(rows) = to_pos_usize(&eval_with(&args[1], resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let cols = args
        .get(2)
        .map_or(Some(1), |e| to_pos_usize(&eval_with(e, resolver)))
        .unwrap_or(0);
    let target = rows.saturating_mul(cols);
    if target == 0 || target > MAX_ARRAY_LEN || target < items.len() {
        return Value::Error(FormulaError::ValueError);
    }
    let pad = args
        .get(3)
        .map_or(Value::Error(FormulaError::NotAvailable), |e| {
            eval_with(e, resolver)
        });
    items.resize(target, pad);
    Value::Array(items)
}

fn eval_wrap(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let Ok(mut items) = collect_items(&args[0], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(wrap_count) = to_pos_usize(&eval_with(&args[1], resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let rem = items.len() % wrap_count;
    let target = if rem == 0 {
        items.len()
    } else {
        items.len().saturating_add(wrap_count - rem)
    };
    if target > MAX_ARRAY_LEN {
        return Value::Error(FormulaError::ValueError);
    }
    let pad = args
        .get(2)
        .map_or(Value::Error(FormulaError::NotAvailable), |e| {
            eval_with(e, resolver)
        });
    items.resize(target, pad);
    Value::Array(items)
}

fn num_at(args: &[Value], idx: usize) -> Option<f64> {
    match args.get(idx)? {
        Value::Number(n) | Value::Date(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn valid_freq(freq: f64) -> Option<f64> {
    let f = freq.trunc();
    if (f - 1.0).abs() == 0.0 || (f - 2.0).abs() == 0.0 || (f - 4.0).abs() == 0.0 {
        Some(f)
    } else {
        None
    }
}

fn eval_pricedisc(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(disc), Some(red)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat || disc <= 0.0 || red <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(red * (1.0 - disc * (mat - settle) / 365.0))
}

fn eval_yielddisc(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(pr), Some(red)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat || pr <= 0.0 || red <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(((red - pr) / pr) * (365.0 / (mat - settle)))
}

fn eval_coupnum(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(((mat - settle) / (365.0 / freq)).ceil().max(1.0))
}

fn eval_coupdays(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat {
        return Value::Error(FormulaError::ValueError);
    }
    let basis = num_at(args, 3).map_or(0.0, f64::trunc);
    let year_days = if (basis - 3.0).abs() == 0.0 {
        365.0
    } else {
        360.0
    };
    Value::Number(year_days / freq)
}

pub(crate) fn next_rand_unit() -> f64 {
    let mut cur = RNG_STATE.load(AtomicOrdering::Relaxed);
    if cur == 0 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0x9E37_79B9_7F4A_7C15, |d| {
                u64::try_from(d.as_nanos()).unwrap_or(0xD1B5_4A32_D192_ED03)
            });
        cur = nanos | 1;
    }
    let mut x = cur;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    RNG_STATE.store(x, AtomicOrdering::Relaxed);
    let bits = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
    // ALLOW: top 53 bits fit exactly in IEEE-754 f64 mantissa.
    #[allow(clippy::cast_precision_loss)]
    let out = (bits as f64) * (1.0 / ((1_u64 << 53) as f64));
    out
}

fn eval_rand(args: &[Value]) -> Value {
    if args.is_empty() {
        Value::Number(next_rand_unit())
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn eval_randbetween(args: &[Value]) -> Value {
    let [Value::Number(bot), Value::Number(top)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if !bot.is_finite() || !top.is_finite() || bot > top {
        return Value::Error(FormulaError::ValueError);
    }
    let lo = bot.ceil();
    let hi = top.floor();
    if lo > hi {
        return Value::Error(FormulaError::ValueError);
    }
    let span = hi - lo + 1.0;
    let pick = (lo + (next_rand_unit() * span).floor()).min(hi);
    Value::Number(pick)
}
