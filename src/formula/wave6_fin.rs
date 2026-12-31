//! Wave 6 financial functions:
//! `XNPV`, `MIRR`, `IPMT`, `PPMT`, `CUMIPMT`, `CUMPRINC`, `PDURATION`, `RRI`,
//! `FVSCHEDULE`. Delegates paired-array/dollar/math to `wave6_math`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::collect_items;

/// Intercept Wave 6 financial and paired-array functions before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "XNPV" => Some(eval_xnpv(args, resolver)),
        "MIRR" => Some(eval_mirr(args, resolver)),
        "IPMT" => Some(eval_ipmt_ppmt(args, resolver, true)),
        "PPMT" => Some(eval_ipmt_ppmt(args, resolver, false)),
        "CUMIPMT" => Some(eval_cum(args, resolver, true)),
        "CUMPRINC" => Some(eval_cum(args, resolver, false)),
        "PDURATION" => Some(eval_pduration(args, resolver)),
        "RRI" => Some(eval_rri(args, resolver)),
        "FVSCHEDULE" => Some(eval_fvschedule(args, resolver)),
        _ => crate::formula::wave6_math::try_eval(name, args, resolver),
    }
}

pub(crate) fn eval_num(expr: &Expr, resolver: &dyn Resolver) -> Result<f64, FormulaError> {
    match eval_with(expr, resolver) {
        Value::Number(n) | Value::Date(n) if n.is_finite() => Ok(n),
        Value::Error(e) => Err(e),
        _ => Err(FormulaError::ValueError),
    }
}

pub(crate) fn collect_nums(expr: &Expr, resolver: &dyn Resolver) -> Result<Vec<f64>, FormulaError> {
    let items = collect_items(expr, resolver)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if let Value::Number(n) | Value::Date(n) = item
            && n.is_finite()
        {
            out.push(n);
        }
    }
    Ok(out)
}

fn eval_xnpv(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [rate_e, vals_e, dates_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(rate), Ok(vals), Ok(dates)) = (
        eval_num(rate_e, resolver),
        collect_nums(vals_e, resolver),
        collect_nums(dates_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if vals.is_empty() || vals.len() != dates.len() || rate <= -1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let d0 = dates[0];
    let total: f64 = vals
        .iter()
        .zip(dates.iter())
        .map(|(&v, &d)| v / (1.0 + rate).powf((d - d0) / 365.0))
        .sum();
    Value::Number(total)
}

fn eval_mirr(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [vals_e, fin_e, reinv_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(vals), Ok(fin_r), Ok(reinv_r)) = (
        collect_nums(vals_e, resolver),
        eval_num(fin_e, resolver),
        eval_num(reinv_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let n = vals.len();
    if n < 2 {
        return Value::Error(FormulaError::DivByZero);
    }
    let mut pv_neg = 0.0;
    let mut fv_pos = 0.0;
    for (i, &cf) in vals.iter().enumerate() {
        let fi = f64::from(u32::try_from(i).unwrap_or(u32::MAX));
        let rem = f64::from(u32::try_from(n - 1 - i).unwrap_or(u32::MAX));
        if cf < 0.0 {
            pv_neg += cf / (1.0 + fin_r).powf(fi);
        } else if cf > 0.0 {
            fv_pos += cf * (1.0 + reinv_r).powf(rem);
        }
    }
    if pv_neg == 0.0 || fv_pos == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let exp = 1.0 / f64::from(u32::try_from(n - 1).unwrap_or(1));
    Value::Number((-fv_pos / pv_neg).powf(exp) - 1.0)
}

fn pmt_val(rate: f64, nper: f64, pv: f64, fv: f64) -> f64 {
    if rate == 0.0 {
        -(pv + fv) / nper
    } else {
        let factor = (1.0 + rate).powf(nper);
        -rate * (pv * factor + fv) / (factor - 1.0)
    }
}

fn ipmt_val(rate: f64, per: u32, nper: f64, pv: f64, fv: f64) -> f64 {
    let pmt = pmt_val(rate, nper, pv, fv);
    let mut bal = pv;
    for _ in 1..per {
        let interest = bal * rate;
        bal += interest + pmt;
    }
    -bal * rate
}

fn eval_ipmt_ppmt(args: &[Expr], resolver: &dyn Resolver, is_ipmt: bool) -> Value {
    if args.len() < 4 || args.len() > 5 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Ok(rate), Ok(per_f), Ok(nper), Ok(pv)) = (
        eval_num(&args[0], resolver),
        eval_num(&args[1], resolver),
        eval_num(&args[2], resolver),
        eval_num(&args[3], resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let fv = args
        .get(4)
        .map_or(0.0, |e| eval_num(e, resolver).unwrap_or(0.0));
    if nper <= 0.0 || per_f < 1.0 || per_f > nper {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: per_f bounded to [1, nper] and finite.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let per = per_f.trunc() as u32;
    let interest = ipmt_val(rate, per, nper, pv, fv);
    Value::Number(if is_ipmt {
        interest
    } else {
        pmt_val(rate, nper, pv, fv) - interest
    })
}

fn eval_cum(args: &[Expr], resolver: &dyn Resolver, is_ipmt: bool) -> Value {
    if args.len() != 6 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Ok(rate), Ok(nper), Ok(pv), Ok(s_f), Ok(e_f)) = (
        eval_num(&args[0], resolver),
        eval_num(&args[1], resolver),
        eval_num(&args[2], resolver),
        eval_num(&args[3], resolver),
        eval_num(&args[4], resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if rate <= 0.0 || nper <= 0.0 || pv <= 0.0 || s_f < 1.0 || e_f < s_f || e_f > nper {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: start/end bounded to [1, nper].
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (start, end) = (s_f.trunc() as u32, e_f.trunc() as u32);
    let pmt = pmt_val(rate, nper, pv, 0.0);
    let mut sum = 0.0;
    for per in start..=end {
        let interest = ipmt_val(rate, per, nper, pv, 0.0);
        sum += if is_ipmt { interest } else { pmt - interest };
    }
    Value::Number(sum)
}

fn eval_pduration(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [r_e, pv_e, fv_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(rate), Ok(pv), Ok(fv)) = (
        eval_num(r_e, resolver),
        eval_num(pv_e, resolver),
        eval_num(fv_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if rate <= 0.0 || pv <= 0.0 || fv <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((fv.ln() - pv.ln()) / (1.0 + rate).ln())
}

fn eval_rri(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [n_e, pv_e, fv_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(nper), Ok(pv), Ok(fv)) = (
        eval_num(n_e, resolver),
        eval_num(pv_e, resolver),
        eval_num(fv_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nper <= 0.0 || pv == 0.0 || (fv / pv) < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((fv / pv).powf(1.0 / nper) - 1.0)
}

fn eval_fvschedule(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [p_e, sched_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(mut principal), Ok(rates)) = (eval_num(p_e, resolver), collect_nums(sched_e, resolver))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    for r in rates {
        principal *= 1.0 + r;
    }
    Value::Number(principal)
}
