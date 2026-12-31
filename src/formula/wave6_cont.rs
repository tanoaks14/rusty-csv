//! Wave 6 continuous distributions built on Lanczos `ln_gamma`, regularized
//! incomplete gamma, and regularized incomplete beta:
//! `GAMMA.DIST`, `CHISQ.DIST`, `CHISQ.DIST.RT`, `T.DIST`, `T.DIST.2T`,
//! `T.DIST.RT`, `F.DIST`, `F.DIST.RT`, `BETA.DIST`.

use crate::domain::formula::{FormulaError, Value};

/// Dispatch Wave 6 continuous probability distribution functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "GAMMA.DIST" => Some(eval_gamma_dist(args)),
        "CHISQ.DIST" => Some(eval_chisq_dist(args)),
        "CHISQ.DIST.RT" => Some(eval_chisq_rt(args)),
        "T.DIST" => Some(eval_t_dist(args)),
        "T.DIST.2T" => Some(eval_t_2t(args)),
        "T.DIST.RT" => Some(eval_t_rt(args)),
        "F.DIST" => Some(eval_f_dist(args)),
        "F.DIST.RT" => Some(eval_f_rt(args)),
        "BETA.DIST" => Some(eval_beta_dist(args)),
        _ => None,
    }
}

fn is_cum(v: &Value) -> bool {
    matches!(v, Value::Bool(true)) || matches!(v, Value::Number(n) if *n != 0.0)
}

fn eval_gamma_dist(args: &[Value]) -> Value {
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
    if is_cum(cum_v) {
        Value::Number(gammainc_p(*alpha, x / beta))
    } else if *x == 0.0 {
        Value::Number(0.0)
    } else {
        let lp = (alpha - 1.0) * x.ln() - x / beta - alpha * beta.ln() - ln_gamma(*alpha);
        Value::Number(lp.exp())
    }
}

fn eval_chisq_dist(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(df), cum_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let k = df / 2.0;
    if is_cum(cum_v) {
        Value::Number(gammainc_p(k, x / 2.0))
    } else {
        let lp = (k - 1.0) * x.ln() - x / 2.0 - k * 2.0_f64.ln() - ln_gamma(k);
        Value::Number(lp.exp())
    }
}

fn eval_chisq_rt(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(df)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((1.0 - gammainc_p(df / 2.0, x / 2.0)).clamp(0.0, 1.0))
}

pub(crate) fn t_cdf(x: f64, df: f64) -> f64 {
    let z = df / (df + x * x);
    let ib = 0.5 * betai(z, df / 2.0, 0.5);
    if x >= 0.0 { 1.0 - ib } else { ib }
}

fn t_pdf(x: f64, df: f64) -> f64 {
    let num = ln_gamma(f64::midpoint(df, 1.0));
    let den = 0.5 * (df * std::f64::consts::PI).ln() + ln_gamma(df / 2.0);
    (num - den - f64::midpoint(df, 1.0) * (1.0 + x * x / df).ln()).exp()
}

fn eval_t_dist(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(df), cum_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(if is_cum(cum_v) {
        t_cdf(*x, *df)
    } else {
        t_pdf(*x, *df)
    })
}

fn eval_t_2t(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(df)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((2.0 * (1.0 - t_cdf(*x, *df))).clamp(0.0, 1.0))
}

fn eval_t_rt(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(df)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *df < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((1.0 - t_cdf(*x, *df)).clamp(0.0, 1.0))
}

fn eval_f_dist(args: &[Value]) -> Value {
    let [
        Value::Number(x),
        Value::Number(d1),
        Value::Number(d2),
        cum_v,
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *d1 < 1.0 || *d2 < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let u = (d1 * x) / (d1 * x + d2);
    if is_cum(cum_v) {
        Value::Number(betai(u, d1 / 2.0, d2 / 2.0))
    } else {
        let lp = 0.5
            * (d1 * (d1 / d2).ln() + (d1 - 2.0) * x.ln() - (d1 + d2) * (1.0 + d1 * x / d2).ln())
            - ln_beta(d1 / 2.0, d2 / 2.0);
        Value::Number(lp.exp())
    }
}

fn eval_f_rt(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(d1), Value::Number(d2)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *x < 0.0 || *d1 < 1.0 || *d2 < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let u = (d1 * x) / (d1 * x + d2);
    Value::Number((1.0 - betai(u, d1 / 2.0, d2 / 2.0)).clamp(0.0, 1.0))
}

fn eval_beta_dist(args: &[Value]) -> Value {
    let [Value::Number(x), Value::Number(a), Value::Number(b), cum_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(0.0..=1.0).contains(x) || *a <= 0.0 || *b <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    if is_cum(cum_v) {
        Value::Number(betai(*x, *a, *b))
    } else {
        let lp = (a - 1.0) * x.ln() + (b - 1.0) * (1.0 - x).ln() - ln_beta(*a, *b);
        Value::Number(lp.exp())
    }
}

/// Lanczos approximation for `ln(Gamma(z))` (error < 2e-15 for `z > 0`).
pub(crate) fn ln_gamma(z: f64) -> f64 {
    const COEFFS: [f64; 8] = [
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let mut x = 0.999_999_999_999_809_9;
    let zm = z - 1.0;
    for (i, &c) in COEFFS.iter().enumerate() {
        let idx = f64::from(u32::try_from(i).unwrap_or(0));
        x += c / (zm + idx + 1.0);
    }
    let t = zm + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (zm + 0.5) * t.ln() - t + x.ln()
}

fn ln_beta(a: f64, b: f64) -> f64 {
    ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b)
}

/// Regularized lower incomplete gamma `P(a, x)`.
pub(crate) fn gammainc_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        let mut ap = a;
        let mut sum = 1.0 / a;
        let mut del = sum;
        for _ in 0..200 {
            ap += 1.0;
            del *= x / ap;
            sum += del;
            if del.abs() < sum.abs() * 1e-12 {
                break;
            }
        }
        (sum * (-x + a * x.ln() - ln_gamma(a)).exp()).clamp(0.0, 1.0)
    } else {
        let mut bb = x + 1.0 - a;
        let mut cc = 1.0 / 1e-30;
        let mut dd = 1.0 / bb;
        let mut hh = dd;
        for i in 1..=200 {
            let fi = f64::from(i);
            let an = -fi * (fi - a);
            bb += 2.0;
            dd = an * dd + bb;
            if dd.abs() < 1e-30 {
                dd = 1e-30;
            }
            cc = bb + an / cc;
            if cc.abs() < 1e-30 {
                cc = 1e-30;
            }
            dd = 1.0 / dd;
            let del = dd * cc;
            hh *= del;
            if (del - 1.0).abs() < 1e-12 {
                break;
            }
        }
        let q = ((-x + a * x.ln() - ln_gamma(a)).exp() * hh).clamp(0.0, 1.0);
        (1.0 - q).clamp(0.0, 1.0)
    }
}

/// Regularized incomplete beta `I_x(a, b)` via symmetry + Lentz continued fraction.
pub(crate) fn betai(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bt = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        (bt * betacf(a, b, x) / a).clamp(0.0, 1.0)
    } else {
        (1.0 - bt * betacf(b, a, 1.0 - x) / b).clamp(0.0, 1.0)
    }
}

fn betacf(a: f64, b: f64, x: f64) -> f64 {
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut cc = 1.0;
    let d0 = 1.0 - qab * x / qap;
    let mut dd = 1.0 / d0.abs().max(1e-30).copysign(d0);
    let mut hh = dd;
    for m in 1..=200 {
        let mf = f64::from(m);
        let m2 = 2.0 * mf;
        let aa = mf * (b - mf) * x / ((qam + m2) * (a + m2));
        dd = (1.0 + aa * dd).abs().max(1e-30).copysign(1.0 + aa * dd);
        cc = (1.0 + aa / cc).abs().max(1e-30).copysign(1.0 + aa / cc);
        dd = 1.0 / dd;
        hh *= dd * cc;
        let aa2 = -(a + mf) * (qab + mf) * x / ((a + m2) * (qap + m2));
        dd = (1.0 + aa2 * dd).abs().max(1e-30).copysign(1.0 + aa2 * dd);
        cc = (1.0 + aa2 / cc).abs().max(1e-30).copysign(1.0 + aa2 / cc);
        dd = 1.0 / dd;
        let del = dd * cc;
        hh *= del;
        if (del - 1.0).abs() < 1e-12 {
            break;
        }
    }
    hh
}
