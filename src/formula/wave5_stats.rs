//! Wave 5 paired regression/correlation (`CORREL`, `COVARIANCE.P/S`, `SLOPE`,
//! `INTERCEPT`, `RSQ`, `FORECAST`, `FORECAST.LINEAR`, `STEYX`) and percentile/
//! z-score functions (`PERCENTILE.INC/EXC`, `QUARTILE.EXC`, `PERCENTRANK`,
//! `PERCENTRANK.INC`, `STANDARDIZE`, `FISHER`, `FISHERINV`).

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::collect_items;

/// Intercept Wave 5 paired-range and percentile functions.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "COVARIANCE.P" => Some(eval_paired(args, resolver, PairOp::CovP)),
        "COVARIANCE.S" => Some(eval_paired(args, resolver, PairOp::CovS)),
        "CORREL" => Some(eval_paired(args, resolver, PairOp::Correl)),
        "SLOPE" => Some(eval_paired(args, resolver, PairOp::Slope)),
        "INTERCEPT" => Some(eval_paired(args, resolver, PairOp::Intercept)),
        "RSQ" => Some(eval_paired(args, resolver, PairOp::Rsq)),
        "STEYX" => Some(eval_paired(args, resolver, PairOp::Steyx)),
        "FORECAST" | "FORECAST.LINEAR" => Some(eval_forecast(args, resolver)),
        "PERCENTILE.INC" => Some(eval_percentile(args, resolver, true)),
        "PERCENTILE.EXC" => Some(eval_percentile(args, resolver, false)),
        "QUARTILE.EXC" => Some(eval_quartile_exc(args, resolver)),
        "PERCENTRANK" | "PERCENTRANK.INC" => Some(eval_percentrank(args, resolver)),
        "STANDARDIZE" => Some(eval_standardize(args, resolver)),
        "FISHER" => Some(eval_fisher(args, resolver, false)),
        "FISHERINV" => Some(eval_fisher(args, resolver, true)),
        _ => crate::formula::wave5_dist::try_eval(name, args, resolver),
    }
}

#[derive(Clone, Copy)]
enum PairOp {
    CovP,
    CovS,
    Correl,
    Slope,
    Intercept,
    Rsq,
    Steyx,
}

fn paired_nums(
    y_expr: &Expr,
    x_expr: &Expr,
    resolver: &dyn Resolver,
) -> Result<(Vec<f64>, Vec<f64>), FormulaError> {
    let ys = collect_items(y_expr, resolver)?;
    let xs = collect_items(x_expr, resolver)?;
    if ys.len() != xs.len() {
        return Err(FormulaError::NotAvailable);
    }
    let mut py = Vec::with_capacity(ys.len());
    let mut px = Vec::with_capacity(xs.len());
    for (yv, xv) in ys.iter().zip(xs.iter()) {
        if let (Value::Number(y), Value::Number(x)) = (yv, xv) {
            py.push(*y);
            px.push(*x);
        }
    }
    Ok((py, px))
}

fn pair_moments(ys: &[f64], xs: &[f64]) -> (f64, f64, f64, f64, f64, f64) {
    let n = f64::from(u32::try_from(ys.len()).unwrap_or(u32::MAX));
    let my = ys.iter().copied().sum::<f64>() / n;
    let mx = xs.iter().copied().sum::<f64>() / n;
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for (&y, &x) in ys.iter().zip(xs.iter()) {
        let dy = y - my;
        let dx = x - mx;
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    (n, mx, my, sxy, sxx, syy)
}

fn eval_paired(args: &[Expr], resolver: &dyn Resolver, op: PairOp) -> Value {
    let [y_expr, x_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (ys, xs) = match paired_nums(y_expr, x_expr, resolver) {
        Ok(p) => p,
        Err(e) => return Value::Error(e),
    };
    if ys.is_empty() || (!matches!(op, PairOp::CovP) && ys.len() < 2) {
        return Value::Error(FormulaError::DivByZero);
    }
    let (n, mx, my, sxy, sxx, syy) = pair_moments(&ys, &xs);
    let res = match op {
        PairOp::CovP => sxy / n,
        PairOp::CovS => sxy / (n - 1.0),
        PairOp::Correl if sxx > 0.0 && syy > 0.0 => sxy / (sxx * syy).sqrt(),
        PairOp::Slope if sxx > 0.0 => sxy / sxx,
        PairOp::Intercept if sxx > 0.0 => my - (sxy / sxx) * mx,
        PairOp::Rsq if sxx > 0.0 && syy > 0.0 => (sxy * sxy) / (sxx * syy),
        PairOp::Steyx if sxx > 0.0 && ys.len() > 2 => {
            let sse = (syy - (sxy * sxy) / sxx).max(0.0);
            (sse / (n - 2.0)).sqrt()
        }
        _ => return Value::Error(FormulaError::DivByZero),
    };
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::DivByZero)
    }
}

fn eval_forecast(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [x_expr, y_rng, x_rng] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(x0) = eval_with(x_expr, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (ys, xs) = match paired_nums(y_rng, x_rng, resolver) {
        Ok(p) => p,
        Err(e) => return Value::Error(e),
    };
    if ys.len() < 2 {
        return Value::Error(FormulaError::DivByZero);
    }
    let (_, mx, my, sxy, sxx, _) = pair_moments(&ys, &xs);
    if sxx == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let slope = sxy / sxx;
    Value::Number(my + slope * (x0 - mx))
}

fn eval_percentile(args: &[Expr], resolver: &dyn Resolver, inclusive: bool) -> Value {
    let [rng_expr, k_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(k) = eval_with(k_expr, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut nums = collect_nums(rng_expr, resolver);
    if nums.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    nums.sort_by(f64::total_cmp);
    percentile_calc(&nums, k, inclusive)
}

fn eval_quartile_exc(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [rng_expr, q_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(q) = eval_with(q_expr, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let k = q.trunc() / 4.0;
    if !(1.0..=3.0).contains(&q.trunc()) {
        return Value::Error(FormulaError::ValueError);
    }
    let mut nums = collect_nums(rng_expr, resolver);
    if nums.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    nums.sort_by(f64::total_cmp);
    percentile_calc(&nums, k, false)
}

fn percentile_calc(sorted: &[f64], k: f64, inclusive: bool) -> Value {
    let n = f64::from(u32::try_from(sorted.len()).unwrap_or(u32::MAX));
    let pos = if inclusive {
        if !(0.0..=1.0).contains(&k) {
            return Value::Error(FormulaError::ValueError);
        }
        k * (n - 1.0)
    } else {
        if k <= 0.0 || k >= 1.0 || sorted.len() < 2 {
            return Value::Error(FormulaError::ValueError);
        }
        k * (n + 1.0) - 1.0
    };
    if pos <= 0.0 {
        return Value::Number(sorted[0]);
    }
    if pos >= n - 1.0 {
        return Value::Number(sorted[sorted.len() - 1]);
    }
    // ALLOW: pos is strictly inside (0, sorted.len() - 1).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let lo = pos.floor() as usize;
    let frac = pos - pos.floor();
    Value::Number(sorted[lo] + frac * (sorted[lo + 1] - sorted[lo]))
}

fn eval_percentrank(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let nums = collect_nums(&args[0], resolver);
    let Value::Number(x) = eval_with(&args[1], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nums.len() < 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let less = nums.iter().filter(|&&v| v < x).count();
    let count = f64::from(u32::try_from(nums.len() - 1).unwrap_or(u32::MAX));
    Value::Number(f64::from(u32::try_from(less).unwrap_or(u32::MAX)) / count)
}

fn eval_standardize(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [x_e, m_e, s_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    match (
        eval_with(x_e, resolver),
        eval_with(m_e, resolver),
        eval_with(s_e, resolver),
    ) {
        (Value::Number(x), Value::Number(mean), Value::Number(sd)) if sd > 0.0 => {
            Value::Number((x - mean) / sd)
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_fisher(args: &[Expr], resolver: &dyn Resolver, inv: bool) -> Value {
    let [e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(x) = eval_with(e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if inv {
        Value::Number(x.tanh())
    } else if x > -1.0 && x < 1.0 {
        Value::Number(0.5 * ((1.0 + x) / (1.0 - x)).ln())
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn collect_nums(expr: &Expr, resolver: &dyn Resolver) -> Vec<f64> {
    collect_items(expr, resolver)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| match v {
            Value::Number(n) => Some(n),
            _ => None,
        })
        .collect()
}
