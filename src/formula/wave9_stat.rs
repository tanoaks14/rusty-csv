//! Wave 9 paired statistical tests and regression arrays (+7):
//! `PEARSON`, `COVAR`, `CHISQ.TEST`, `F.TEST`, `PROB`, `FREQUENCY`, `TREND`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::collect_items;
use crate::formula::wave6_cont::{betai, gammainc_p};

/// Intercept Wave 9 paired-range statistical tests and array helpers.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "PEARSON" => crate::formula::wave5_stats::try_eval("CORREL", args, resolver),
        "COVAR" => crate::formula::wave5_stats::try_eval("COVARIANCE.P", args, resolver),
        "CHISQ.TEST" => Some(eval_chisq_test(args, resolver)),
        "F.TEST" => Some(eval_f_test(args, resolver)),
        "PROB" => Some(eval_prob(args, resolver)),
        "FREQUENCY" => Some(eval_frequency(args, resolver)),
        "TREND" => Some(eval_trend(args, resolver)),
        _ => None,
    }
}

fn nums_from(expr: &Expr, resolver: &dyn Resolver) -> Result<Vec<f64>, FormulaError> {
    let items = collect_items(expr, resolver)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if let Value::Number(n) = item {
            out.push(n);
        }
    }
    Ok(out)
}

fn len_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn eval_chisq_test(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [act_e, exp_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(actual), Ok(expected)) = (nums_from(act_e, resolver), nums_from(exp_e, resolver))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if actual.is_empty() || actual.len() != expected.len() {
        return Value::Error(FormulaError::NotAvailable);
    }
    let mut chi2 = 0.0;
    for (&act, &exp) in actual.iter().zip(expected.iter()) {
        if exp <= 0.0 {
            return Value::Error(FormulaError::DivByZero);
        }
        let diff = act - exp;
        chi2 += (diff * diff) / exp;
    }
    let df = (len_f64(actual.len()) - 1.0).max(1.0);
    Value::Number((1.0 - gammainc_p(df / 2.0, chi2 / 2.0)).clamp(0.0, 1.0))
}

fn sample_variance(vals: &[f64]) -> Option<f64> {
    if vals.len() < 2 {
        return None;
    }
    let count = len_f64(vals.len());
    let mean = vals.iter().copied().sum::<f64>() / count;
    let sum_sq: f64 = vals.iter().map(|v| (v - mean) * (v - mean)).sum();
    Some(sum_sq / (count - 1.0))
}

fn eval_f_test(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [a1_e, a2_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(xs), Ok(ys)) = (nums_from(a1_e, resolver), nums_from(a2_e, resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(var1), Some(var2)) = (sample_variance(&xs), sample_variance(&ys)) else {
        return Value::Error(FormulaError::DivByZero);
    };
    if var2 == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let f_stat = var1 / var2;
    let df1 = len_f64(xs.len() - 1);
    let df2 = len_f64(ys.len() - 1);
    let ratio = (df1 * f_stat) / (df1 * f_stat + df2);
    let cdf = betai(ratio, df1 / 2.0, df2 / 2.0);
    Value::Number((2.0 * cdf.min(1.0 - cdf)).clamp(0.0, 1.0))
}

fn eval_prob(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 3 || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Ok(xs), Ok(probs)) = (nums_from(&args[0], resolver), nums_from(&args[1], resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if xs.is_empty() || xs.len() != probs.len() {
        return Value::Error(FormulaError::NotAvailable);
    }
    let Value::Number(lower) = eval_with(&args[2], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let upper = match args.get(3) {
        Some(e) => match eval_with(e, resolver) {
            Value::Number(u) if u.is_finite() => u,
            _ => return Value::Error(FormulaError::ValueError),
        },
        None => lower,
    };
    if probs.iter().any(|&p| !(0.0..=1.0).contains(&p)) {
        return Value::Error(FormulaError::ValueError);
    }
    let sum_p: f64 = probs.iter().copied().sum();
    if (sum_p - 1.0).abs() > 1e-6 {
        return Value::Error(FormulaError::ValueError);
    }
    let total: f64 = xs
        .iter()
        .zip(probs.iter())
        .filter(|(x, _)| **x >= lower && **x <= upper)
        .map(|(_, &p)| p)
        .sum();
    Value::Number(total)
}

fn eval_frequency(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [data_e, bins_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(data), Ok(mut bins)) = (nums_from(data_e, resolver), nums_from(bins_e, resolver))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    bins.sort_by(f64::total_cmp);
    let mut counts = vec![0_u32; bins.len() + 1];
    for val in data {
        let bucket = bins.iter().position(|&b| val <= b).unwrap_or(bins.len());
        counts[bucket] = counts[bucket].saturating_add(1);
    }
    Value::Array(
        counts
            .into_iter()
            .map(|c| Value::Number(f64::from(c)))
            .collect(),
    )
}

fn ols_slope_intercept(xs: &[f64], ys: &[f64]) -> Option<(f64, f64)> {
    if xs.len() < 2 || xs.len() != ys.len() {
        return None;
    }
    let count = len_f64(xs.len());
    let mx = xs.iter().copied().sum::<f64>() / count;
    let my = ys.iter().copied().sum::<f64>() / count;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        sxx += dx * dx;
        sxy += dx * (y - my);
    }
    if sxx == 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    Some((slope, my - slope * mx))
}

fn eval_trend(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let Ok(ys) = nums_from(&args[0], resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    let xs = if let Some(x_expr) = args.get(1) {
        match nums_from(x_expr, resolver) {
            Ok(v) => v,
            Err(e) => return Value::Error(e),
        }
    } else {
        (1..=ys.len()).map(len_f64).collect()
    };
    let Some((slope, intercept)) = ols_slope_intercept(&xs, &ys) else {
        return Value::Error(FormulaError::DivByZero);
    };
    let Some(new_expr) = args.get(2) else {
        let preds = xs
            .into_iter()
            .map(|x| Value::Number(intercept + slope * x))
            .collect();
        return Value::Array(preds);
    };
    if matches!(new_expr, Expr::Range { .. }) {
        return match nums_from(new_expr, resolver) {
            Ok(nx) => Value::Array(
                nx.into_iter()
                    .map(|x| Value::Number(intercept + slope * x))
                    .collect(),
            ),
            Err(e) => Value::Error(e),
        };
    }
    match eval_with(new_expr, resolver) {
        Value::Number(x) => Value::Number(intercept + slope * x),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|v| match v {
                    Value::Number(x) => Value::Number(intercept + slope * x),
                    other => other,
                })
                .collect(),
        ),
        Value::Error(e) => Value::Error(e),
        _ => Value::Error(FormulaError::ValueError),
    }
}
