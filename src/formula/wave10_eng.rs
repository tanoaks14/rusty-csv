//! Wave 10 engineering complex reciprocals and Bessel functions (+9):
//! `IMCSC`, `IMCSCH`, `IMSEC`, `IMSECH`, `IMCOT`,
//! `BESSELI`, `BESSELJ`, `BESSELK`, `BESSELY`.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use crate::domain::formula::{FormulaError, Value};
use crate::formula::wave7_complex::{fmt_complex, parse_complex};
use crate::formula::wave9_math::{cpx_cos, cpx_cosh, cpx_sin, cpx_sinh};

const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;
const MAX_BESSEL_ORDER: u32 = 100;

/// Dispatch Wave 10 complex reciprocal and Bessel engineering functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "IMCSC" => Some(cpx_recip(args, cpx_sin)),
        "IMCSCH" => Some(cpx_recip(args, cpx_sinh)),
        "IMSEC" => Some(cpx_recip(args, cpx_cos)),
        "IMSECH" => Some(cpx_recip(args, cpx_cosh)),
        "IMCOT" => Some(eval_imcot(args)),
        "BESSELI" => Some(eval_bessel(args, bessel_i)),
        "BESSELJ" => Some(eval_bessel(args, bessel_j)),
        "BESSELK" => Some(eval_bessel_pos(args, bessel_k)),
        "BESSELY" => Some(eval_bessel_pos(args, bessel_y)),
        _ => None,
    }
}

fn cpx_recip(args: &[Value], op: fn(f64, f64) -> (f64, f64)) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (ar, ai) = op(re, im);
    let den = ar * ar + ai * ai;
    if den == 0.0 || !den.is_finite() {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Text(fmt_complex(ar / den, -ai / den, &sfx))
}

fn eval_imcot(args: &[Value]) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (cr, ci) = cpx_cos(re, im);
    let (sr, si) = cpx_sin(re, im);
    let den = sr * sr + si * si;
    if den == 0.0 || !den.is_finite() {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Text(fmt_complex(
        (cr * sr + ci * si) / den,
        (ci * sr - cr * si) / den,
        &sfx,
    ))
}

fn parse_bessel_args(args: &[Value]) -> Option<(f64, u32)> {
    let [Value::Number(x), Value::Number(n_f)] = args else {
        return None;
    };
    if !x.is_finite() || !n_f.is_finite() || *n_f < 0.0 || *n_f > f64::from(MAX_BESSEL_ORDER) {
        return None;
    }
    // ALLOW: non-negative finite float bounded by MAX_BESSEL_ORDER (100).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = n_f.trunc() as u32;
    Some((*x, n))
}

fn eval_bessel(args: &[Value], f: fn(f64, u32) -> f64) -> Value {
    let Some((x, n)) = parse_bessel_args(args) else {
        return Value::Error(FormulaError::ValueError);
    };
    let res = f(x, n);
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn eval_bessel_pos(args: &[Value], f: fn(f64, u32) -> f64) -> Value {
    let Some((x, n)) = parse_bessel_args(args) else {
        return Value::Error(FormulaError::ValueError);
    };
    if x <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let res = f(x, n);
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn bessel_j(x: f64, n: u32) -> f64 {
    if x == 0.0 {
        return if n == 0 { 1.0 } else { 0.0 };
    }
    let sign = if x < 0.0 && !n.is_multiple_of(2) {
        -1.0
    } else {
        1.0
    };
    let ax = x.abs();
    if ax > 18.0 {
        let nf = f64::from(n);
        let phase = ax - nf * FRAC_PI_2 - FRAC_PI_4;
        return sign * (2.0 / (PI * ax)).sqrt() * phase.cos();
    }
    let half = 0.5 * ax;
    let mut fact = 1.0;
    for k in 1..=n {
        fact *= f64::from(k);
    }
    let mut term = half.powf(f64::from(n)) / fact;
    let mut sum = term;
    let q = -0.25 * ax * ax;
    for k in 1..=80_u32 {
        term *= q / (f64::from(k) * f64::from(k + n));
        sum += term;
        if term.abs() <= sum.abs() * 1e-15 {
            break;
        }
    }
    sign * sum
}

fn bessel_i(x: f64, n: u32) -> f64 {
    if x == 0.0 {
        return if n == 0 { 1.0 } else { 0.0 };
    }
    let sign = if x < 0.0 && !n.is_multiple_of(2) {
        -1.0
    } else {
        1.0
    };
    let ax = x.abs();
    let half = 0.5 * ax;
    let mut fact = 1.0;
    for k in 1..=n {
        fact *= f64::from(k);
    }
    let mut term = half.powf(f64::from(n)) / fact;
    let mut sum = term;
    let q = 0.25 * ax * ax;
    for k in 1..=100_u32 {
        term *= q / (f64::from(k) * f64::from(k + n));
        sum += term;
        if !sum.is_finite() || term.abs() <= sum.abs() * 1e-15 {
            break;
        }
    }
    sign * sum
}

fn bessel_y0_y1(x: f64) -> (f64, f64) {
    if x > 8.0 {
        let amp = (2.0 / (PI * x)).sqrt();
        let y0 = amp * (x - FRAC_PI_4).sin();
        let y1 = amp * (x - 3.0 * FRAC_PI_4).sin();
        return (y0, y1);
    }
    let q = 0.25 * x * x;
    let ln_half = (0.5 * x).ln() + EULER_GAMMA;
    let (mut term0, mut sum0, mut harm) = (1.0, 0.0, 0.0);
    let (mut term1, mut sum1) = (0.5 * x, -0.5 * x);
    let (mut j0, mut j1) = (1.0, 0.5 * x);
    for k in 1..=60_u32 {
        let fk = f64::from(k);
        harm += 1.0 / fk;
        term0 *= -q / (fk * fk);
        j0 += term0;
        sum0 += term0 * harm;
        term1 *= -q / (fk * (fk + 1.0));
        j1 += term1;
        sum1 += term1 * (2.0 * harm + 1.0 / (fk + 1.0));
        if term0.abs() < 1e-16 && term1.abs() < 1e-16 {
            break;
        }
    }
    let y0 = (2.0 / PI) * (ln_half * j0 - sum0);
    let y1 = (2.0 / PI) * (ln_half * j1 - 1.0 / x) - sum1 / PI;
    (y0, y1)
}

fn bessel_y(x: f64, n: u32) -> f64 {
    let (mut prev, mut curr) = bessel_y0_y1(x);
    if n == 0 {
        return prev;
    }
    if n == 1 {
        return curr;
    }
    for k in 1..n {
        let next = (2.0 * f64::from(k) / x) * curr - prev;
        prev = curr;
        curr = next;
    }
    curr
}

fn bessel_k0_k1(x: f64) -> (f64, f64) {
    if x <= 2.0 {
        let t = (x / 2.0) * (x / 2.0);
        let k0 = -(x / 2.0).ln() * bessel_i(x, 0) - 0.577_215_66
            + t * (0.422_784_20
                + t * (0.230_697_56
                    + t * (0.034_885_90
                        + t * (0.002_626_98 + t * (0.000_107_50 + t * 0.000_007_40)))));
        let k1 = (x / 2.0).ln() * bessel_i(x, 1)
            + (1.0
                + t * (0.154_431_44
                    + t * (-0.672_785_79
                        + t * (-0.181_568_97
                            + t * (-0.019_194_02 + t * (-0.001_104_04 + t * (-0.000_046_86)))))))
                / x;
        return (k0, k1);
    }
    let t = 2.0 / x;
    let ex = (-x).exp() / x.sqrt();
    let k0 = ex
        * (1.253_314_14
            + t * (-0.078_323_58
                + t * (0.021_895_68
                    + t * (-0.010_624_46
                        + t * (0.005_878_72 + t * (-0.002_515_40 + t * 0.000_532_08))))));
    let k1 = ex
        * (1.253_314_14
            + t * (0.234_986_19
                + t * (-0.036_556_20
                    + t * (0.015_042_68
                        + t * (-0.007_803_53 + t * (0.003_256_14 + t * (-0.000_682_45)))))));
    (k0, k1)
}

fn bessel_k(x: f64, n: u32) -> f64 {
    let (mut prev, mut curr) = bessel_k0_k1(x);
    if n == 0 {
        return prev;
    }
    if n == 1 {
        return curr;
    }
    for k in 1..n {
        let next = (2.0 * f64::from(k) / x) * curr + prev;
        prev = curr;
        curr = next;
    }
    curr
}
