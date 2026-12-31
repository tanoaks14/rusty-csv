//! Wave 8 depreciation, discount/bond, and T-bill financial functions (+11):
//! `DB`, `ISPMT`, `DISC`, `INTRATE`, `RECEIVED`, `TBILLPRICE`, `TBILLYIELD`,
//! `TBILLEQ`, `PRICEMAT`, `YIELDMAT`, `ACCRINTM`.

use crate::domain::formula::{FormulaError, Value};

/// Dispatch Wave 8 depreciation, bond, and T-bill functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "DB" => Some(eval_db_depr(args)),
        "ISPMT" => Some(eval_ispmt(args)),
        "DISC" => Some(eval_disc(args)),
        "INTRATE" => Some(eval_intrate(args)),
        "RECEIVED" => Some(eval_received(args)),
        "TBILLPRICE" => Some(eval_tbillprice(args)),
        "TBILLYIELD" => Some(eval_tbillyield(args)),
        "TBILLEQ" => Some(eval_tbilleq(args)),
        "PRICEMAT" => Some(eval_pricemat(args)),
        "YIELDMAT" => Some(eval_yieldmat(args)),
        "ACCRINTM" => Some(eval_accrintm(args)),
        _ => None,
    }
}

fn num_at(args: &[Value], idx: usize) -> Option<f64> {
    match args.get(idx)? {
        Value::Number(n) | Value::Date(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn eval_db_depr(args: &[Value]) -> Value {
    let (Some(cost), Some(salvage), Some(life), Some(period)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let month = num_at(args, 4).unwrap_or(12.0);
    if cost < 0.0 || salvage < 0.0 || life <= 0.0 || period < 1.0 || period > life + 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let rate = if cost == 0.0 {
        0.0
    } else {
        ((1.0 - (salvage / cost).powf(1.0 / life)) * 1000.0).round() / 1000.0
    };
    let mut total = cost * rate * month / 12.0;
    // ALLOW: period bounded by life+1.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let per = period.trunc() as u32;
    if per == 1 {
        return Value::Number(total);
    }
    let mut depr = 0.0;
    for p in 2..=per {
        if f64::from(p) > life {
            depr = (cost - total) * rate * (12.0 - month) / 12.0;
        } else {
            depr = (cost - total) * rate;
        }
        total += depr;
    }
    Value::Number(depr)
}

fn eval_ispmt(args: &[Value]) -> Value {
    let (Some(rate), Some(per), Some(nper), Some(pv)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nper == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Number(pv * rate * (per / nper - 1.0))
}

fn eval_disc(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(pr), Some(red)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat || pr <= 0.0 || red <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(((red - pr) / red) / ((mat - settle) / 365.0))
}

fn eval_intrate(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(inv), Some(red)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat || inv <= 0.0 || red <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(((red - inv) / inv) / ((mat - settle) / 365.0))
}

fn eval_received(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(inv), Some(disc)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let den = 1.0 - disc * ((mat - settle) / 365.0);
    if settle >= mat || inv <= 0.0 || disc <= 0.0 || den <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(inv / den)
}

fn eval_tbillprice(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(disc)) = (num_at(args, 0), num_at(args, 1), num_at(args, 2))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let dsm = mat - settle;
    if dsm <= 0.0 || dsm > 365.0 || disc <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(100.0 * (1.0 - disc * dsm / 360.0))
}

fn eval_tbillyield(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(pr)) = (num_at(args, 0), num_at(args, 1), num_at(args, 2))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let dsm = mat - settle;
    if dsm <= 0.0 || dsm > 365.0 || pr <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(((100.0 - pr) / pr) * (360.0 / dsm))
}

fn eval_tbilleq(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(disc)) = (num_at(args, 0), num_at(args, 1), num_at(args, 2))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let dsm = mat - settle;
    let den = 360.0 - disc * dsm;
    if dsm <= 0.0 || dsm > 365.0 || disc <= 0.0 || den <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(365.0 * disc / den)
}

fn eval_pricemat(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(issue), Some(rate), Some(yld)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat || issue >= settle || rate < 0.0 || yld < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let dim = mat - issue;
    let dsm = mat - settle;
    let acc = settle - issue;
    let num = 100.0 + dim / 365.0 * rate * 100.0;
    let den = 1.0 + dsm / 365.0 * yld;
    Value::Number(num / den - acc / 365.0 * rate * 100.0)
}

fn eval_yieldmat(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(issue), Some(rate), Some(pr)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if settle >= mat || issue >= settle || rate < 0.0 || pr <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let dim = mat - issue;
    let dsm = mat - settle;
    let acc = settle - issue;
    let num = 1.0 + dim / 365.0 * rate - (pr / 100.0 + acc / 365.0 * rate);
    let den = (pr / 100.0 + acc / 365.0 * rate) * (dsm / 365.0);
    Value::Number(num / den)
}

fn eval_accrintm(args: &[Value]) -> Value {
    let (Some(issue), Some(settle), Some(rate)) =
        (num_at(args, 0), num_at(args, 1), num_at(args, 2))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let par = num_at(args, 3).unwrap_or(1000.0);
    if issue >= settle || rate <= 0.0 || par <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(par * rate * (settle - issue) / 365.0)
}
