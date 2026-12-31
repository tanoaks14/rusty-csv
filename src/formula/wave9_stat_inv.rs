//! Wave 9 inverse probability distributions and Student-t confidence (+7):
//! `GAMMALN.PRECISE`, `BETA.INV`, `F.INV`, `F.INV.RT`,
//! `BINOM.INV`, `CRITBINOM`, `CONFIDENCE.T`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::wave6_cont::{betai, ln_gamma, t_cdf};
use crate::formula::wave6_dist::binom_pmf;
use crate::formula::wave8_stat2::bisect;

const MAX_BINOM_TRIALS: u64 = 1_000_000;

/// Dispatch Wave 9 flattened inverse-distribution and confidence functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "GAMMALN.PRECISE" => Some(eval_gammaln_precise(args)),
        "BETA.INV" => Some(eval_beta_inv(args)),
        "F.INV" => Some(eval_f_inv(args, false)),
        "F.INV.RT" => Some(eval_f_inv(args, true)),
        "BINOM.INV" | "CRITBINOM" => Some(eval_binom_inv(args)),
        "CONFIDENCE.T" => Some(eval_confidence_t(args)),
        _ => None,
    }
}

fn eval_gammaln_precise(args: &[Value]) -> Value {
    match args {
        [Value::Number(x)] if x.is_finite() && *x > 0.0 => Value::Number(ln_gamma(*x)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_beta_inv(args: &[Value]) -> Value {
    if args.len() < 3 || args.len() > 5 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Value::Number(prob), Value::Number(alpha), Value::Number(beta)) =
        (&args[0], &args[1], &args[2])
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let low = match args.get(3) {
        Some(Value::Number(n)) if n.is_finite() => *n,
        None => 0.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    let high = match args.get(4) {
        Some(Value::Number(n)) if n.is_finite() => *n,
        None => 1.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    if *prob <= 0.0 || *prob >= 1.0 || *alpha <= 0.0 || *beta <= 0.0 || low >= high {
        return Value::Error(FormulaError::ValueError);
    }
    let unit = bisect(*prob, 0.0, 1.0, |u| betai(u, *alpha, *beta));
    Value::Number(low + unit * (high - low))
}

fn eval_f_inv(args: &[Value], right_tail: bool) -> Value {
    let [Value::Number(prob), Value::Number(df1), Value::Number(df2)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *prob <= 0.0 || *prob >= 1.0 || *df1 < 1.0 || *df2 < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let target = if right_tail { 1.0 - prob } else { *prob };
    let cdf = |x: f64| {
        let ratio = (df1 * x) / (df1 * x + df2);
        betai(ratio, df1 / 2.0, df2 / 2.0)
    };
    let mut hi = 10.0;
    while cdf(hi) < target && hi < 1e9 {
        hi *= 2.0;
    }
    Value::Number(bisect(target, 0.0, hi, cdf))
}

fn eval_binom_inv(args: &[Value]) -> Value {
    let [
        Value::Number(trials_f),
        Value::Number(prob_s),
        Value::Number(alpha),
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if !trials_f.is_finite()
        || *trials_f < 0.0
        || !prob_s.is_finite()
        || !(0.0..=1.0).contains(prob_s)
        || !alpha.is_finite()
        || !(0.0..=1.0).contains(alpha)
    {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: finite non-negative float capped by MAX_BINOM_TRIALS.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let trials = trials_f.trunc() as u64;
    if trials > MAX_BINOM_TRIALS {
        return Value::Error(FormulaError::ValueError);
    }
    let mut cum = 0.0;
    for k in 0..=trials {
        cum += binom_pmf(k, trials, *prob_s);
        if cum >= *alpha {
            // ALLOW: k <= MAX_BINOM_TRIALS (1e6), exact in f64.
            #[allow(clippy::cast_precision_loss)]
            return Value::Number(k as f64);
        }
    }
    // ALLOW: trials <= MAX_BINOM_TRIALS (1e6), exact in f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Number(trials as f64)
}

fn eval_confidence_t(args: &[Value]) -> Value {
    let [Value::Number(alpha), Value::Number(sd), Value::Number(size)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *alpha <= 0.0 || *alpha >= 1.0 || *sd <= 0.0 || *size < 2.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let df = size - 1.0;
    let target = 1.0 - alpha / 2.0;
    let t_crit = bisect(target, 0.0, 1000.0, |x| t_cdf(x, df));
    Value::Number(t_crit * sd / size.sqrt())
}
