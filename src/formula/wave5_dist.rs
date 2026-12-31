//! Wave 5 normal distribution functions:
//! `NORM.DIST`, `NORM.S.DIST`, `NORM.INV`, `NORM.S.INV`, `CONFIDENCE.NORM`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Intercept normal-distribution functions before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "NORM.DIST" => Some(eval_norm_dist(args, resolver)),
        "NORM.S.DIST" => Some(eval_norm_s_dist(args, resolver)),
        "NORM.INV" => Some(eval_norm_inv(args, resolver)),
        "NORM.S.INV" => Some(eval_norm_s_inv(args, resolver)),
        "CONFIDENCE.NORM" => Some(eval_confidence_norm(args, resolver)),
        _ => None,
    }
}

fn eval_norm_dist(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [x_e, m_e, s_e, c_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Value::Number(val), Value::Number(mean), Value::Number(sd), cum_v) = (
        eval_with(x_e, resolver),
        eval_with(m_e, resolver),
        eval_with(s_e, resolver),
        eval_with(c_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if sd <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let zscore = (val - mean) / sd;
    let cum = matches!(cum_v, Value::Bool(true)) || matches!(cum_v, Value::Number(n) if n != 0.0);
    Value::Number(if cum {
        norm_cdf(zscore)
    } else {
        norm_pdf(zscore) / sd
    })
}

fn eval_norm_s_dist(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [z_e, c_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(zscore) = eval_with(z_e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let cum_v = eval_with(c_e, resolver);
    let cum = matches!(cum_v, Value::Bool(true)) || matches!(cum_v, Value::Number(n) if n != 0.0);
    Value::Number(if cum {
        norm_cdf(zscore)
    } else {
        norm_pdf(zscore)
    })
}

fn eval_norm_inv(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [p_e, m_e, s_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Value::Number(prob), Value::Number(mean), Value::Number(sd)) = (
        eval_with(p_e, resolver),
        eval_with(m_e, resolver),
        eval_with(s_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if sd <= 0.0 || prob <= 0.0 || prob >= 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(mean + sd * norm_inv(prob))
}

fn eval_norm_s_inv(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [p_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(prob) = eval_with(p_e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if prob <= 0.0 || prob >= 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(norm_inv(prob))
}

fn eval_confidence_norm(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [a_e, s_e, n_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Value::Number(alpha), Value::Number(sd), Value::Number(size)) = (
        eval_with(a_e, resolver),
        eval_with(s_e, resolver),
        eval_with(n_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if alpha <= 0.0 || alpha >= 1.0 || sd <= 0.0 || size < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(norm_inv(1.0 - alpha / 2.0) * sd / size.sqrt())
}

fn norm_pdf(zscore: f64) -> f64 {
    (-0.5 * zscore * zscore).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// Abramowitz & Stegun 7.1.26 erf approximation (max error < 1.5e-7).
pub(crate) fn norm_cdf(zscore: f64) -> f64 {
    let xval = zscore / std::f64::consts::SQRT_2;
    let sign = if xval < 0.0 { -1.0 } else { 1.0 };
    let ax = xval.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * ax);
    let poly = ((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736)
        * t
        + 0.254_829_592;
    let erf = sign * (1.0 - poly * t * (-ax * ax).exp());
    f64::midpoint(1.0, erf)
}

/// Abramowitz & Stegun 26.2.23 inverse normal CDF approximation (error < 4.5e-4).
pub(crate) fn norm_inv(prob: f64) -> f64 {
    let tail = if prob > 0.5 { 1.0 - prob } else { prob };
    let t = (-2.0 * tail.ln()).sqrt();
    let num = ((0.010_328 * t + 0.802_853) * t) + 2.515_517;
    let den = ((0.001_308 * t + 0.189_269) * t + 1.432_788) * t + 1.0;
    let zscore = t - num / den;
    if prob < 0.5 { -zscore } else { zscore }
}
