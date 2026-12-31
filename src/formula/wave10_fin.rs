//! Wave 10 bond and coupon-schedule financial functions (+8):
//! `COUPDAYBS`, `COUPDAYSNC`, `COUPNCD`, `COUPPCD`,
//! `DURATION`, `MDURATION`, `PRICE`, `YIELD`.

use crate::domain::formula::{FormulaError, Value};

/// Dispatch Wave 10 bond and coupon-schedule financial functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "COUPDAYBS" => Some(eval_coup_metric(args, &CoupMetric::DayBs)),
        "COUPDAYSNC" => Some(eval_coup_metric(args, &CoupMetric::DaysNc)),
        "COUPNCD" => Some(eval_coup_metric(args, &CoupMetric::Ncd)),
        "COUPPCD" => Some(eval_coup_metric(args, &CoupMetric::Pcd)),
        "DURATION" => Some(eval_duration(args, false)),
        "MDURATION" => Some(eval_duration(args, true)),
        "PRICE" => Some(eval_price(args)),
        "YIELD" => Some(eval_yield(args)),
        _ => crate::formula::wave10_depr::call(name, args),
    }
}

enum CoupMetric {
    DayBs,
    DaysNc,
    Ncd,
    Pcd,
}

pub(crate) fn num_at(args: &[Value], idx: usize) -> Option<f64> {
    match args.get(idx)? {
        Value::Number(n) | Value::Date(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

pub(crate) fn valid_freq(freq: f64) -> Option<f64> {
    let f = freq.trunc();
    if (f - 1.0).abs() == 0.0 || (f - 2.0).abs() == 0.0 || (f - 4.0).abs() == 0.0 {
        Some(f)
    } else {
        None
    }
}

pub(crate) fn year_days_for_basis(basis: f64) -> f64 {
    if (basis.trunc() - 3.0).abs() == 0.0 {
        365.0
    } else {
        360.0
    }
}

struct CoupSchedule {
    pcd: f64,
    ncd: f64,
    e: f64,
    a: f64,
    dsc: f64,
    n: u32,
}

fn coup_schedule(settle: f64, mat: f64, freq: f64, basis: f64) -> Option<CoupSchedule> {
    if settle >= mat {
        return None;
    }
    let e = year_days_for_basis(basis) / freq;
    let rem_periods = ((mat - settle) / e).ceil().max(1.0);
    // ALLOW: finite positive count of coupon periods bounded to sane maturities.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = rem_periods.min(1000.0) as u32;
    let pcd = mat - rem_periods * e;
    let ncd = pcd + e;
    let a = (settle - pcd).max(0.0);
    let dsc = (ncd - settle).max(0.0);
    Some(CoupSchedule {
        pcd,
        ncd,
        e,
        a,
        dsc,
        n,
    })
}

fn eval_coup_metric(args: &[Value], metric: &CoupMetric) -> Value {
    let (Some(settle), Some(mat), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let basis = num_at(args, 3).unwrap_or(0.0);
    let Some(s) = coup_schedule(settle, mat, freq, basis) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number(match metric {
        CoupMetric::DayBs => s.a,
        CoupMetric::DaysNc => s.dsc,
        CoupMetric::Ncd => s.ncd,
        CoupMetric::Pcd => s.pcd,
    })
}

fn bond_price(s: &CoupSchedule, rate: f64, yld: f64, red: f64, freq: f64) -> f64 {
    let c = 100.0 * rate / freq;
    let base = 1.0 + yld / freq;
    let dsc_e = s.dsc / s.e;
    if s.n == 1 {
        let num = red + c;
        let den = 1.0 + dsc_e * yld / freq;
        return num / den - (s.a / s.e) * c;
    }
    let nf = f64::from(s.n);
    let mut pv_coupons = 0.0;
    for k in 1..=s.n {
        pv_coupons += c / base.powf(f64::from(k - 1) + dsc_e);
    }
    let pv_red = red / base.powf(nf - 1.0 + dsc_e);
    pv_red + pv_coupons - (s.a / s.e) * c
}

fn eval_price(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(rate), Some(yld), Some(red), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
        num_at(args, 5).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if rate < 0.0 || yld < 0.0 || red <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let basis = num_at(args, 6).unwrap_or(0.0);
    let Some(s) = coup_schedule(settle, mat, freq, basis) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number(bond_price(&s, rate, yld, red, freq))
}

fn eval_yield(args: &[Value]) -> Value {
    let (Some(settle), Some(mat), Some(rate), Some(pr), Some(red), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4),
        num_at(args, 5).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if rate < 0.0 || pr <= 0.0 || red <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let basis = num_at(args, 6).unwrap_or(0.0);
    let Some(s) = coup_schedule(settle, mat, freq, basis) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (mut lo, mut hi) = (-0.99, 10.0);
    for _ in 0..100 {
        let mid = f64::midpoint(lo, hi);
        let diff = bond_price(&s, rate, mid, red, freq) - pr;
        if diff.abs() < 1e-10 {
            return Value::Number(mid);
        }
        if diff > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Value::Number(f64::midpoint(lo, hi))
}

fn eval_duration(args: &[Value], modified: bool) -> Value {
    let (Some(settle), Some(mat), Some(coupon), Some(yld), Some(freq)) = (
        num_at(args, 0),
        num_at(args, 1),
        num_at(args, 2),
        num_at(args, 3),
        num_at(args, 4).and_then(valid_freq),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if coupon < 0.0 || yld < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let basis = num_at(args, 5).unwrap_or(0.0);
    let Some(s) = coup_schedule(settle, mat, freq, basis) else {
        return Value::Error(FormulaError::ValueError);
    };
    let c = 100.0 * coupon / freq;
    let base = 1.0 + yld / freq;
    let dsc_e = s.dsc / s.e;
    let mut dirty = 0.0;
    let mut weighted = 0.0;
    for k in 1..=s.n {
        let t_per = f64::from(k - 1) + dsc_e;
        let cf = if k == s.n { c + 100.0 } else { c };
        let pv = cf / base.powf(t_per);
        dirty += pv;
        weighted += pv * (t_per / freq);
    }
    if dirty <= 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let mac = weighted / dirty;
    Value::Number(if modified { mac / base } else { mac })
}
