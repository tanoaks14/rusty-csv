//! Wave 8 inverse distributions, hypothesis tests, and extended stats (+16):
//! `PHI`, `GAUSS`, `SKEW.P`, `STDEVA`, `STDEVPA`, `VARA`, `VARPA`, `MODE.MULT`,
//! `PERCENTRANK.EXC`, `Z.TEST`, `T.TEST`, `CHISQ.INV`, `CHISQ.INV.RT`,
//! `T.INV`, `T.INV.2T`, `GAMMA.INV`.

use std::collections::BTreeMap;

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::collect_items;
use crate::formula::wave5_dist::norm_cdf;
use crate::formula::wave6_cont::{gammainc_p, t_cdf};

/// Intercept Wave 8 extended statistical & inverse distribution functions.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "PHI" => Some(eval_phi(args, resolver)),
        "GAUSS" => Some(eval_gauss(args, resolver)),
        "SKEW.P" => Some(eval_skew_p(args, resolver)),
        "VARA" => Some(eval_vara(args, resolver, true)),
        "VARPA" => Some(eval_vara(args, resolver, false)),
        "STDEVA" => Some(eval_stdeva(args, resolver, true)),
        "STDEVPA" => Some(eval_stdeva(args, resolver, false)),
        "MODE.MULT" => Some(eval_mode_mult(args, resolver)),
        "PERCENTRANK.EXC" => Some(eval_percentrank_exc(args, resolver)),
        "Z.TEST" => Some(eval_z_test(args, resolver)),
        "T.TEST" => Some(eval_t_test(args, resolver)),
        "CHISQ.INV" => Some(eval_chisq_inv(args, resolver, false)),
        "CHISQ.INV.RT" => Some(eval_chisq_inv(args, resolver, true)),
        "T.INV" => Some(eval_t_inv(args, resolver, false)),
        "T.INV.2T" => Some(eval_t_inv(args, resolver, true)),
        "GAMMA.INV" => Some(eval_gamma_inv(args, resolver)),
        _ => None,
    }
}

fn eval_phi(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(z) = eval_with(e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number((-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt())
}

fn eval_gauss(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(z) = eval_with(e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number(norm_cdf(z) - 0.5)
}

fn flatten_vals(args: &[Expr], resolver: &dyn Resolver) -> Result<Vec<Value>, FormulaError> {
    let mut out = Vec::new();
    for a in args {
        out.extend(collect_items(a, resolver)?);
    }
    Ok(out)
}

fn nums_only(args: &[Expr], resolver: &dyn Resolver) -> Result<Vec<f64>, FormulaError> {
    Ok(flatten_vals(args, resolver)?
        .into_iter()
        .filter_map(|v| match v {
            Value::Number(n) => Some(n),
            _ => None,
        })
        .collect())
}

fn nums_a(args: &[Expr], resolver: &dyn Resolver) -> Result<Vec<f64>, FormulaError> {
    Ok(flatten_vals(args, resolver)?
        .into_iter()
        .filter_map(|v| match v {
            Value::Number(n) => Some(n),
            Value::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
            Value::Text(_) => Some(0.0),
            _ => None,
        })
        .collect())
}

fn eval_skew_p(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let Ok(nums) = nums_only(args, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nums.len() < 3 {
        return Value::Error(FormulaError::DivByZero);
    }
    let n = f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX));
    let mean = nums.iter().copied().sum::<f64>() / n;
    let m2 = nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    if m2 == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let m3 = nums.iter().map(|x| (x - mean).powi(3)).sum::<f64>() / n;
    Value::Number(m3 / m2.powf(1.5))
}

fn eval_vara(args: &[Expr], resolver: &dyn Resolver, sample: bool) -> Value {
    let Ok(nums) = nums_a(args, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let min_len = if sample { 2 } else { 1 };
    if nums.len() < min_len {
        return Value::Error(FormulaError::DivByZero);
    }
    let n = f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX));
    let mean = nums.iter().copied().sum::<f64>() / n;
    let den = if sample { n - 1.0 } else { n };
    Value::Number(nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / den)
}

fn eval_stdeva(args: &[Expr], resolver: &dyn Resolver, sample: bool) -> Value {
    match eval_vara(args, resolver, sample) {
        Value::Number(v) => Value::Number(v.sqrt()),
        other => other,
    }
}

fn eval_mode_mult(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let Ok(nums) = nums_only(args, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut counts: BTreeMap<u64, (f64, usize)> = BTreeMap::new();
    for x in nums {
        let entry = counts.entry(x.to_bits()).or_insert((x, 0));
        entry.1 += 1;
    }
    let max_c = counts.values().map(|&(_, c)| c).max().unwrap_or(0);
    if max_c < 2 {
        return Value::Error(FormulaError::NotAvailable);
    }
    let modes: Vec<Value> = counts
        .values()
        .filter(|&&(_, c)| c == max_c)
        .map(|&(x, _)| Value::Number(x))
        .collect();
    Value::Array(modes)
}

fn eval_percentrank_exc(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let Ok(nums) = nums_only(&args[..1], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(x) = eval_with(&args[1], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nums.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    let less = nums.iter().filter(|&&v| v < x).count();
    let num = f64::from(u32::try_from(less + 1).unwrap_or(u32::MAX));
    let den = f64::from(u32::try_from(nums.len() + 1).unwrap_or(u32::MAX));
    Value::Number(num / den)
}

fn eval_z_test(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let Ok(nums) = nums_only(&args[..1], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(x0) = eval_with(&args[1], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nums.len() < 2 {
        return Value::Error(FormulaError::DivByZero);
    }
    let n = f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX));
    let mean = nums.iter().copied().sum::<f64>() / n;
    let sd = match args.get(2) {
        Some(e) => match eval_with(e, resolver) {
            Value::Number(s) if s > 0.0 => s,
            _ => return Value::Error(FormulaError::ValueError),
        },
        None => (nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt(),
    };
    if sd == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let z = (mean - x0) / (sd / n.sqrt());
    Value::Number(1.0 - norm_cdf(z))
}

fn eval_t_test(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [a1, a2, tails_e, _kind_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(xs), Ok(ys)) = (
        nums_only(std::slice::from_ref(a1), resolver),
        nums_only(std::slice::from_ref(a2), resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(tails) = eval_with(tails_e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if xs.len() < 2 || ys.len() < 2 {
        return Value::Error(FormulaError::DivByZero);
    }
    let n1 = f64::from(u32::try_from(xs.len()).unwrap_or(u32::MAX));
    let n2 = f64::from(u32::try_from(ys.len()).unwrap_or(u32::MAX));
    let m1 = xs.iter().copied().sum::<f64>() / n1;
    let m2 = ys.iter().copied().sum::<f64>() / n2;
    let v1 = xs.iter().map(|x| (x - m1).powi(2)).sum::<f64>() / (n1 - 1.0);
    let v2 = ys.iter().map(|y| (y - m2).powi(2)).sum::<f64>() / (n2 - 1.0);
    let se = (v1 / n1 + v2 / n2).sqrt();
    if se == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let tstat = (m1 - m2).abs() / se;
    let df = (n1 + n2 - 2.0).max(1.0);
    let p_one = (1.0 - t_cdf(tstat, df)).clamp(0.0, 1.0);
    Value::Number(if (tails - 2.0).abs() == 0.0 {
        (2.0 * p_one).min(1.0)
    } else {
        p_one
    })
}

pub(crate) fn bisect(target: f64, mut lo: f64, mut hi: f64, f: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..80 {
        let mid = f64::midpoint(lo, hi);
        if f(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f64::midpoint(lo, hi)
}

fn eval_chisq_inv(args: &[Expr], resolver: &dyn Resolver, right_tail: bool) -> Value {
    let [p_e, df_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Value::Number(p), Value::Number(df)) =
        (eval_with(p_e, resolver), eval_with(df_e, resolver))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if p <= 0.0 || p >= 1.0 || df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let target = if right_tail { 1.0 - p } else { p };
    let mut hi = df * 4.0 + 20.0;
    while gammainc_p(df / 2.0, hi / 2.0) < target && hi < 1e6 {
        hi *= 2.0;
    }
    Value::Number(bisect(target, 0.0, hi, |x| gammainc_p(df / 2.0, x / 2.0)))
}

fn eval_t_inv(args: &[Expr], resolver: &dyn Resolver, two_tail: bool) -> Value {
    let [p_e, df_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Value::Number(p), Value::Number(df)) =
        (eval_with(p_e, resolver), eval_with(df_e, resolver))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if p <= 0.0 || p >= 1.0 || df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let target = if two_tail { 1.0 - p / 2.0 } else { p };
    Value::Number(bisect(target, -1000.0, 1000.0, |x| t_cdf(x, df)))
}

fn eval_gamma_inv(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [p_e, a_e, b_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Value::Number(p), Value::Number(alpha), Value::Number(beta)) = (
        eval_with(p_e, resolver),
        eval_with(a_e, resolver),
        eval_with(b_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if p <= 0.0 || p >= 1.0 || alpha <= 0.0 || beta <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut hi = (alpha * beta * 4.0).max(20.0);
    while gammainc_p(alpha, hi / beta) < p && hi < 1e9 {
        hi *= 2.0;
    }
    Value::Number(bisect(p, 0.0, hi, |x| gammainc_p(alpha, x / beta)))
}
