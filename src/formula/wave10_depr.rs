//! Wave 10 depreciation and accrued-interest functions (+4):
//! `ACCRINT`, `AMORDEGRC`, `AMORLINC`, `VDB`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::wave10_fin::{num_at, valid_freq, year_days_for_basis};

/// Dispatch Wave 10 depreciation and accrued-interest financial functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "ACCRINT" => Some(eval_accrint(args)),
        "AMORDEGRC" => Some(eval_amor(args, true)),
        "AMORLINC" => Some(eval_amor(args, false)),
        "VDB" => Some(eval_vdb(args)),
        _ => None,
    }
}

fn eval_accrint(args: &[Value]) -> Value {
    let (Some(issue), Some(_first_int), Some(settle), Some(rate), Some(par), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
        num_at(args, 5).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if issue >= settle || rate <= 0.0 || par <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let _ = freq;
    let year_days = year_days_for_basis(num_at(args, 6).unwrap_or(0.0));
    Value::Number(par * rate * (settle - issue) / year_days)
}

fn eval_amor(args: &[Value], degressive: bool) -> Value {
    let (Some(cost), Some(purch), Some(first_per), Some(salvage), Some(period), Some(rate)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
        num_at(args, 5),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if cost <= 0.0 || salvage < 0.0 || salvage > cost || rate <= 0.0 || period < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let year_days = year_days_for_basis(num_at(args, 6).unwrap_or(0.0));
    let life = 1.0 / rate;
    let eff_rate = if degressive {
        let coeff = if life < 3.0 {
            1.0
        } else if life <= 4.0 {
            1.5
        } else if life <= 6.0 {
            2.0
        } else {
            2.5
        };
        rate * coeff
    } else {
        rate
    };
    let frac = ((first_per - purch) / year_days).clamp(0.0, 1.0);
    let mut rem = cost - salvage;
    let first = (cost * eff_rate * frac).min(rem);
    // ALLOW: non-negative period count truncated to u32.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let per = period.trunc() as u32;
    if per == 0 {
        return Value::Number(if degressive { first.round() } else { first });
    }
    rem -= first;
    let mut depr = 0.0;
    for _ in 1..=per {
        let base = if degressive { rem + salvage } else { cost };
        depr = (base * eff_rate).min(rem.max(0.0));
        rem -= depr;
    }
    Value::Number(if degressive { depr.round() } else { depr })
}

fn eval_vdb(args: &[Value]) -> Value {
    let (Some(cost), Some(salvage), Some(life), Some(start_p), Some(end_p)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || start_p < 0.0
        || end_p < start_p
        || end_p > life
    {
        return Value::Error(FormulaError::ValueError);
    }
    let factor = num_at(args, 5).unwrap_or(2.0);
    let no_switch = args
        .get(6)
        .is_some_and(|v| matches!(v, Value::Bool(true) | Value::Number(1.0)));
    let max_per = end_p.ceil();
    // ALLOW: bounded by finite asset life (capped at 1000).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = max_per.min(1000.0) as u32;
    let mut book = cost;
    let mut total = 0.0;
    for p in 1..=steps {
        let pf = f64::from(p);
        let ddb = (book * factor / life).min((book - salvage).max(0.0));
        let sln = ((book - salvage) / (life - pf + 1.0).max(1.0)).max(0.0);
        let depr = if no_switch { ddb } else { ddb.max(sln) };
        let overlap = (end_p.min(pf) - start_p.max(pf - 1.0)).max(0.0);
        total += depr * overlap;
        book = (book - depr).max(salvage);
    }
    Value::Number(total)
}
