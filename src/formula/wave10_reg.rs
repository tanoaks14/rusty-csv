//! Wave 10 regression and grouping functions (+4):
//! `LINEST`, `LOGEST`, `GROWTH`, `GROUPBY`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::function::to_text;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::collect_items;

/// Intercept Wave 10 regression and `GROUPBY` functions before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "LINEST" => Some(eval_linest(args, resolver)),
        "LOGEST" => Some(eval_logest(args, resolver)),
        "GROWTH" => Some(eval_growth(args, resolver)),
        "GROUPBY" => Some(eval_groupby(args, resolver)),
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

fn bool_arg(args: &[Expr], idx: usize, default: bool, resolver: &dyn Resolver) -> bool {
    args.get(idx)
        .map_or(default, |e| match eval_with(e, resolver) {
            Value::Bool(b) => b,
            Value::Number(n) => n != 0.0,
            _ => default,
        })
}

fn fit_linear(xs: &[f64], ys: &[f64], with_const: bool) -> Option<(f64, f64)> {
    if xs.is_empty() || xs.len() != ys.len() {
        return None;
    }
    if !with_const {
        let sxx: f64 = xs.iter().map(|x| x * x).sum();
        if sxx == 0.0 {
            return None;
        }
        let sxy: f64 = xs.iter().zip(ys).map(|(x, y)| x * y).sum();
        return Some((sxy / sxx, 0.0));
    }
    if xs.len() < 2 {
        return None;
    }
    let count = len_f64(xs.len());
    let mx = xs.iter().copied().sum::<f64>() / count;
    let my = ys.iter().copied().sum::<f64>() / count;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    for (&x, &y) in xs.iter().zip(ys) {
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

fn read_xy(args: &[Expr], resolver: &dyn Resolver) -> Result<(Vec<f64>, Vec<f64>), FormulaError> {
    let ys = nums_from(&args[0], resolver)?;
    let xs = if let Some(xe) = args.get(1) {
        nums_from(xe, resolver)?
    } else {
        (1..=ys.len()).map(len_f64).collect()
    };
    if ys.is_empty() || xs.len() != ys.len() {
        return Err(FormulaError::RefError);
    }
    Ok((xs, ys))
}

fn eval_linest(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let (xs, ys) = match read_xy(args, resolver) {
        Ok(p) => p,
        Err(e) => return Value::Error(e),
    };
    let with_const = bool_arg(args, 2, true, resolver);
    let with_stats = bool_arg(args, 3, false, resolver);
    let Some((slope, intercept)) = fit_linear(&xs, &ys, with_const) else {
        return Value::Error(FormulaError::DivByZero);
    };
    if !with_stats {
        return Value::Array(vec![Value::Number(slope), Value::Number(intercept)]);
    }
    let count = len_f64(xs.len());
    let mx = xs.iter().copied().sum::<f64>() / count;
    let my = ys.iter().copied().sum::<f64>() / count;
    let ss_res: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| {
            let r = y - (slope * x + intercept);
            r * r
        })
        .sum();
    let ss_tot: f64 = ys.iter().map(|y| (y - my) * (y - my)).sum();
    let sxx: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
    let df = (count - if with_const { 2.0 } else { 1.0 }).max(1.0);
    let se_y = (ss_res / df).sqrt();
    let se_m = if sxx > 0.0 { se_y / sxx.sqrt() } else { 0.0 };
    let se_b = if with_const && sxx > 0.0 {
        se_y * (1.0 / count + (mx * mx) / sxx).sqrt()
    } else {
        0.0
    };
    let r2 = if ss_tot > 0.0 {
        1.0 - ss_res / ss_tot
    } else {
        1.0
    };
    Value::Array(vec![
        Value::Number(slope),
        Value::Number(intercept),
        Value::Number(se_m),
        Value::Number(se_b),
        Value::Number(r2),
        Value::Number(se_y),
    ])
}

fn eval_logest(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let (xs, ys) = match read_xy(args, resolver) {
        Ok(p) => p,
        Err(e) => return Value::Error(e),
    };
    if ys.iter().any(|&y| y <= 0.0) {
        return Value::Error(FormulaError::ValueError);
    }
    let ln_ys: Vec<f64> = ys.iter().map(|y| y.ln()).collect();
    let with_const = bool_arg(args, 2, true, resolver);
    let Some((slope, intercept)) = fit_linear(&xs, &ln_ys, with_const) else {
        return Value::Error(FormulaError::DivByZero);
    };
    Value::Array(vec![
        Value::Number(slope.exp()),
        Value::Number(intercept.exp()),
    ])
}

fn eval_growth(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let (xs, ys) = match read_xy(args, resolver) {
        Ok(p) => p,
        Err(e) => return Value::Error(e),
    };
    if ys.iter().any(|&y| y <= 0.0) {
        return Value::Error(FormulaError::ValueError);
    }
    let ln_ys: Vec<f64> = ys.iter().map(|y| y.ln()).collect();
    let with_const = bool_arg(args, 3, true, resolver);
    let Some((slope, intercept)) = fit_linear(&xs, &ln_ys, with_const) else {
        return Value::Error(FormulaError::DivByZero);
    };
    let (m, b) = (slope.exp(), intercept.exp());
    let Some(new_e) = args.get(2) else {
        return Value::Array(
            xs.into_iter()
                .map(|x| Value::Number(b * m.powf(x)))
                .collect(),
        );
    };
    if matches!(new_e, Expr::Range { .. }) {
        return match nums_from(new_e, resolver) {
            Ok(nx) => Value::Array(
                nx.into_iter()
                    .map(|x| Value::Number(b * m.powf(x)))
                    .collect(),
            ),
            Err(e) => Value::Error(e),
        };
    }
    match eval_with(new_e, resolver) {
        Value::Number(x) => Value::Number(b * m.powf(x)),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|v| match v {
                    Value::Number(x) => Value::Number(b * m.powf(x)),
                    other => other,
                })
                .collect(),
        ),
        Value::Error(e) => Value::Error(e),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_groupby(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [keys_e, vals_e, fn_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(keys), Ok(vals)) = (
        collect_items(keys_e, resolver),
        collect_items(vals_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if keys.is_empty() || keys.len() != vals.len() {
        return Value::Error(FormulaError::ValueError);
    }
    let agg_name = match to_text(&eval_with(fn_e, resolver)) {
        Some(s) => s.trim().to_ascii_uppercase(),
        None => return Value::Error(FormulaError::ValueError),
    };
    let mut groups: Vec<(String, Vec<f64>)> = Vec::new();
    for (k, v) in keys.into_iter().zip(vals) {
        let Some(label) = to_text(&k) else {
            continue;
        };
        let Value::Number(n) = v else {
            continue;
        };
        if let Some((_, bucket)) = groups.iter_mut().find(|(g, _)| g == &label) {
            bucket.push(n);
        } else {
            groups.push((label, vec![n]));
        }
    }
    let mut out = Vec::with_capacity(groups.len() * 2);
    for (label, nums) in groups {
        let agg = match agg_name.as_str() {
            "SUM" => nums.iter().copied().sum(),
            "AVERAGE" | "AVG" => nums.iter().copied().sum::<f64>() / len_f64(nums.len()),
            "COUNT" => len_f64(nums.len()),
            "MIN" => nums.iter().copied().reduce(f64::min).unwrap_or(0.0),
            "MAX" => nums.iter().copied().reduce(f64::max).unwrap_or(0.0),
            _ => return Value::Error(FormulaError::ValueError),
        };
        out.push(Value::Text(label));
        out.push(Value::Number(agg));
    }
    Value::Array(out)
}
