//! Wave 6 probability distributions (discrete, lognormal, exponential, Weibull, gamma):
//! `BINOM.DIST`, `BINOM.DIST.RANGE`, `POISSON.DIST`, `HYPGEOM.DIST`, `NEGBINOM.DIST`,
//! `EXPON.DIST`, `WEIBULL.DIST`, `LOGNORM.DIST`, `LOGNORM.INV`, `GAMMA`, `GAMMALN`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::wave5_dist::{norm_cdf, norm_inv};
use crate::formula::wave6_cont::ln_gamma;

/// Dispatch Wave 6 discrete/lognormal/gamma probability functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "BINOM.DIST" => Some(eval_binom_dist(args)),
        "BINOM.DIST.RANGE" => Some(eval_binom_range(args)),
        "POISSON.DIST" => Some(eval_poisson(args)),
        "HYPGEOM.DIST" => Some(eval_hypgeom(args)),
        "NEGBINOM.DIST" => Some(eval_negbinom(args)),
        "EXPON.DIST" => Some(eval_expon(args)),
        "WEIBULL.DIST" => Some(eval_weibull(args)),
        "LOGNORM.DIST" => Some(eval_lognorm_dist(args)),
        "LOGNORM.INV" => Some(eval_lognorm_inv(args)),
        "GAMMA" => Some(eval_gamma(args)),
        "GAMMALN" => Some(eval_gammaln(args)),
        _ => crate::formula::wave6_cont::call(name, args),
    }
}

fn is_cum(v: &Value) -> bool {
    matches!(v, Value::Bool(true)) || matches!(v, Value::Number(n) if *n != 0.0)
}

fn to_u64(n: f64) -> Option<u64> {
    if !n.is_finite() || n < 0.0 || n > 1e6 {
        return None;
    }
    // ALLOW: finite non-negative float bounded to [0, 1e6].
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(n.trunc() as u64)
}

fn u64_f64(n: u64) -> f64 {
    // ALLOW: discrete counts are bounded to <= 1e6, exact in f64.
    #[allow(clippy::cast_precision_loss)]
    let out = n as f64;
    out
}

fn ln_comb(n: u64, k: u64) -> f64 {
    let nf = u64_f64(n);
    let kf = u64_f64(k);
    ln_gamma(nf + 1.0) - ln_gamma(kf + 1.0) - ln_gamma(nf - kf + 1.0)
}

pub(crate) fn binom_pmf(k: u64, n: u64, p: f64) -> f64 {
    if p == 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    if (p - 1.0).abs() == 0.0 {
        return if k == n { 1.0 } else { 0.0 };
    }
    let kf = u64_f64(k);
    let nf = u64_f64(n);
    (ln_comb(n, k) + kf * p.ln() + (nf - kf) * (1.0 - p).ln()).exp()
}

fn eval_binom_dist(args: &[Value]) -> Value {
    let [
        Value::Number(kv),
        Value::Number(nv),
        Value::Number(p),
        cum_v,
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(k), Some(n)) = (to_u64(*kv), to_u64(*nv)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if k > n || !(0.0..=1.0).contains(p) {
        return Value::Error(FormulaError::ValueError);
    }
    if is_cum(cum_v) {
        Value::Number((0..=k).map(|i| binom_pmf(i, n, *p)).sum::<f64>().min(1.0))
    } else {
        Value::Number(binom_pmf(k, n, *p))
    }
}

fn eval_binom_range(args: &[Value]) -> Value {
    let (Some(Value::Number(nv)), Some(Value::Number(p)), Some(Value::Number(sv))) =
        (args.first(), args.get(1), args.get(2))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(n), Some(lo)) = (to_u64(*nv), to_u64(*sv)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(hi) = (match args.get(3) {
        Some(Value::Number(hv)) => to_u64(*hv),
        None => Some(lo),
        _ => None,
    }) else {
        return Value::Error(FormulaError::ValueError);
    };
    if lo > hi || hi > n || !(0.0..=1.0).contains(p) {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((lo..=hi).map(|i| binom_pmf(i, n, *p)).sum::<f64>().min(1.0))
}

fn poisson_pmf(k: u64, mean: f64) -> f64 {
    if mean == 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    let kf = u64_f64(k);
    (kf * mean.ln() - mean - ln_gamma(kf + 1.0)).exp()
}

fn eval_poisson(args: &[Value]) -> Value {
    let [Value::Number(kv), Value::Number(mean), cum_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(k) = to_u64(*kv) else {
        return Value::Error(FormulaError::ValueError);
    };
    if *mean < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    if is_cum(cum_v) {
        Value::Number((0..=k).map(|i| poisson_pmf(i, *mean)).sum::<f64>().min(1.0))
    } else {
        Value::Number(poisson_pmf(k, *mean))
    }
}

fn eval_hypgeom(args: &[Value]) -> Value {
    let [
        Value::Number(kv),
        Value::Number(nv),
        Value::Number(mv),
        Value::Number(popv),
        cum_v,
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(k), Some(n), Some(m), Some(pop)) =
        (to_u64(*kv), to_u64(*nv), to_u64(*mv), to_u64(*popv))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if n > pop || m > pop || k > n || k > m {
        return Value::Error(FormulaError::ValueError);
    }
    let pmf = |i: u64| {
        if i > m || n - i > pop - m {
            0.0
        } else {
            (ln_comb(m, i) + ln_comb(pop - m, n - i) - ln_comb(pop, n)).exp()
        }
    };
    if is_cum(cum_v) {
        let lo = (n + m).saturating_sub(pop);
        Value::Number((lo..=k).map(pmf).sum::<f64>().min(1.0))
    } else {
        Value::Number(pmf(k))
    }
}

fn eval_negbinom(args: &[Value]) -> Value {
    let [
        Value::Number(fv),
        Value::Number(sv),
        Value::Number(p),
        cum_v,
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(f), Some(s)) = (to_u64(*fv), to_u64(*sv)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if s < 1 || !(0.0..=1.0).contains(p) {
        return Value::Error(FormulaError::ValueError);
    }
    let pmf = |k: u64| {
        if *p == 0.0 {
            return 0.0;
        }
        let kf = u64_f64(k);
        let sf = u64_f64(s);
        (ln_comb(k + s - 1, s - 1) + sf * p.ln() + kf * (1.0 - p).ln()).exp()
    };
    if is_cum(cum_v) {
        Value::Number((0..=f).map(pmf).sum::<f64>().min(1.0))
    } else {
        Value::Number(pmf(f))
    }
}

fn eval_expon(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(lam), cum_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *lam <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let res = if is_cum(cum_v) {
        1.0 - (-lam * x).exp()
    } else {
        lam * (-lam * x).exp()
    };
    Value::Number(res)
}

fn eval_weibull(args: &[Value]) -> Value {
    let [
        Value::Number(x),
        Value::Number(alpha),
        Value::Number(beta),
        cum_v,
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *alpha <= 0.0 || *beta <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let ratio = x / beta;
    let res = if is_cum(cum_v) {
        1.0 - (-ratio.powf(*alpha)).exp()
    } else {
        (alpha / beta) * ratio.powf(*alpha - 1.0) * (-ratio.powf(*alpha)).exp()
    };
    Value::Number(res)
}

fn eval_lognorm_dist(args: &[Value]) -> Value {
    let [
        Value::Number(x),
        Value::Number(mean),
        Value::Number(sd),
        cum_v,
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x <= 0.0 || *sd <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let z = (x.ln() - mean) / sd;
    let res = if is_cum(cum_v) {
        norm_cdf(z)
    } else {
        (-0.5 * z * z).exp() / (x * sd * (2.0 * std::f64::consts::PI).sqrt())
    };
    Value::Number(res)
}

fn eval_lognorm_inv(args: &[Value]) -> Value {
    let [Value::Number(p), Value::Number(mean), Value::Number(sd)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *sd <= 0.0 || *p <= 0.0 || *p >= 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((mean + sd * norm_inv(*p)).exp())
}

fn eval_gamma(args: &[Value]) -> Value {
    let [Value::Number(x)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x <= 0.0 && x.fract() == 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    if *x < 0.0 {
        let sin_px = (std::f64::consts::PI * x).sin();
        return if sin_px == 0.0 {
            Value::Error(FormulaError::ValueError)
        } else {
            Value::Number(std::f64::consts::PI / (sin_px * ln_gamma(1.0 - x).exp()))
        };
    }
    if (1.0..=171.0).contains(x) && x.fract() == 0.0 {
        // ALLOW: positive integer bounded to [1, 171].
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = x.trunc() as u32;
        return Value::Number((2..n).fold(1.0, |acc, i| acc * f64::from(i)));
    }
    Value::Number(ln_gamma(*x).exp())
}

fn eval_gammaln(args: &[Value]) -> Value {
    match args {
        [Value::Number(x)] if *x > 0.0 => Value::Number(ln_gamma(*x)),
        _ => Value::Error(FormulaError::ValueError),
    }
}
