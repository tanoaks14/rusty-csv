//! Wave 3 financial, lookup/choice, and information functions.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::numbers_of;

/// Dispatch Wave 3 financial, choice, and info functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    let nums = numbers_of(args);
    match name {
        "IRR" => Some(irr_fn(&nums)),
        "XIRR" => Some(xirr_fn(args)),
        "NPER" => Some(nper_fn(&nums)),
        "RATE" => Some(rate_fn(&nums)),
        "EFFECT" => Some(effect_fn(&nums)),
        "NOMINAL" => Some(nominal_fn(&nums)),
        "DDB" => Some(ddb_fn(&nums)),
        "SYD" => Some(syd_fn(&nums)),
        "CHOOSE" => Some(choose_fn(args)),
        "TYPE" => Some(type_fn(args)),
        "ISEVEN" => Some(parity_fn(args, true)),
        "ISODD" => Some(parity_fn(args, false)),
        "ISLOGICAL" => Some(matches_fn(args, |v| matches!(v, Value::Bool(_)))),
        "TEXTSPLIT" => Some(text_split_fn(args)),
        _ => None,
    }
}

fn irr_fn(cashflows: &[f64]) -> Value {
    if cashflows.len() < 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut rate = 0.1_f64;
    for _ in 0..100 {
        let mut npv = 0.0;
        let mut deriv = 0.0;
        for (t, &cf) in cashflows.iter().enumerate() {
            let tf = f64::from(i32::try_from(t).unwrap_or(0));
            let disc = (1.0 + rate).powf(tf);
            if disc == 0.0 || !disc.is_finite() {
                return Value::Error(FormulaError::ValueError);
            }
            npv += cf / disc;
            if t > 0 {
                deriv -= tf * cf / ((1.0 + rate) * disc);
            }
        }
        if npv.abs() < 1e-9 {
            return Value::Number(rate);
        }
        if deriv.abs() < 1e-12 {
            break;
        }
        let next = rate - (npv / deriv);
        if !next.is_finite() || next <= -0.999 {
            break;
        }
        if (next - rate).abs() < 1e-10 {
            return Value::Number(next);
        }
        rate = next;
    }
    Value::Error(FormulaError::ValueError)
}

fn xirr_fn(args: &[Value]) -> Value {
    if !args.len().is_multiple_of(2) || args.len() < 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let half = args.len() / 2;
    let mut flows = Vec::with_capacity(half);
    let mut dates = Vec::with_capacity(half);
    for v in &args[..half] {
        match v {
            Value::Number(n) if n.is_finite() => flows.push(*n),
            _ => return Value::Error(FormulaError::ValueError),
        }
    }
    for v in &args[half..] {
        match v {
            Value::Date(d) | Value::Number(d) if d.is_finite() => dates.push(*d),
            _ => return Value::Error(FormulaError::ValueError),
        }
    }
    let d0 = dates[0];
    let mut rate = 0.1_f64;
    for _ in 0..100 {
        let mut f = 0.0;
        let mut df = 0.0;
        for (&cf, &d) in flows.iter().zip(&dates) {
            let years = (d - d0) / 365.0;
            let disc = (1.0 + rate).powf(years);
            if disc == 0.0 || !disc.is_finite() {
                return Value::Error(FormulaError::ValueError);
            }
            f += cf / disc;
            df -= years * cf / ((1.0 + rate) * disc);
        }
        if f.abs() < 1e-8 {
            return Value::Number(rate);
        }
        if df.abs() < 1e-12 {
            break;
        }
        let next = rate - f / df;
        if !next.is_finite() || next <= -0.999 {
            break;
        }
        if (next - rate).abs() < 1e-10 {
            return Value::Number(next);
        }
        rate = next;
    }
    Value::Error(FormulaError::ValueError)
}

fn nper_fn(nums: &[f64]) -> Value {
    let (Some(&r), Some(&pmt), Some(&pv)) = (nums.first(), nums.get(1), nums.get(2)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let fv = nums.get(3).copied().unwrap_or(0.0);
    if r == 0.0 {
        return if pmt == 0.0 {
            Value::Error(FormulaError::DivByZero)
        } else {
            Value::Number(-(pv + fv) / pmt)
        };
    }
    let num = pmt - fv * r;
    let den = pmt + pv * r;
    let ratio = num / den;
    if !ratio.is_finite() || ratio <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(ratio.ln() / (1.0 + r).ln())
}

fn rate_fn(nums: &[f64]) -> Value {
    let (Some(&nper), Some(&pmt), Some(&pv)) = (nums.first(), nums.get(1), nums.get(2)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let fv = nums.get(3).copied().unwrap_or(0.0);
    let mut r = 0.1_f64;
    for _ in 0..100 {
        let f = pv * (1.0 + r).powf(nper) + pmt * ((1.0 + r).powf(nper) - 1.0) / r + fv;
        let eps = 1e-7;
        let r2 = r + eps;
        let f2 = pv * (1.0 + r2).powf(nper) + pmt * ((1.0 + r2).powf(nper) - 1.0) / r2 + fv;
        let df = (f2 - f) / eps;
        if df.abs() < 1e-12 {
            break;
        }
        let next = r - f / df;
        if !next.is_finite() || next <= -0.999 {
            break;
        }
        if (next - r).abs() < 1e-10 {
            return Value::Number(next);
        }
        r = next;
    }
    Value::Error(FormulaError::ValueError)
}

fn effect_fn(nums: &[f64]) -> Value {
    match nums {
        [nom, npery] if *nom > 0.0 && *npery >= 1.0 => {
            let n = npery.trunc();
            Value::Number((1.0 + nom / n).powf(n) - 1.0)
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn nominal_fn(nums: &[f64]) -> Value {
    match nums {
        [eff, npery] if *eff > 0.0 && *npery >= 1.0 => {
            let n = npery.trunc();
            Value::Number(n * ((1.0 + eff).powf(1.0 / n) - 1.0))
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn ddb_fn(nums: &[f64]) -> Value {
    let (Some(&cost), Some(&salvage), Some(&life), Some(&period)) =
        (nums.first(), nums.get(1), nums.get(2), nums.get(3))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let factor = nums.get(4).copied().unwrap_or(2.0);
    if life <= 0.0 || period < 1.0 || cost < salvage {
        return Value::Error(FormulaError::ValueError);
    }
    let mut book = cost;
    let p_int = format!("{:.0}", period.trunc())
        .parse::<usize>()
        .unwrap_or(1);
    let mut dep = 0.0;
    for _ in 0..p_int {
        dep = (book * factor / life).min(book - salvage).max(0.0);
        book -= dep;
    }
    Value::Number(dep)
}

fn syd_fn(nums: &[f64]) -> Value {
    match nums {
        [cost, salvage, life, per] if *life > 0.0 => {
            Value::Number(((cost - salvage) * (life - per + 1.0) * 2.0) / (life * (life + 1.0)))
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn choose_fn(args: &[Value]) -> Value {
    let Some(Value::Number(idx)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if *idx < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let pos = format!("{:.0}", idx.trunc()).parse::<usize>().unwrap_or(0);
    args.get(pos)
        .cloned()
        .unwrap_or(Value::Error(FormulaError::ValueError))
}

fn type_fn(args: &[Value]) -> Value {
    match args.first() {
        Some(Value::Number(_) | Value::Date(_)) => Value::Number(1.0),
        Some(Value::Text(_)) => Value::Number(2.0),
        Some(Value::Bool(_)) => Value::Number(4.0),
        Some(Value::Error(_)) => Value::Number(16.0),
        Some(Value::Array(_)) => Value::Number(64.0),
        None => Value::Error(FormulaError::ValueError),
    }
}

fn parity_fn(args: &[Value], want_even: bool) -> Value {
    match args {
        [Value::Number(n)] if n.is_finite() => {
            let is_even = (n.trunc() % 2.0).abs() < f64::EPSILON;
            Value::Bool(if want_even { is_even } else { !is_even })
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn text_split_fn(args: &[Value]) -> Value {
    let (Some(Value::Text(s)), Some(Value::Text(d))) = (args.first(), args.get(1)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if d.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Array(
        s.split(d.as_str())
            .map(|p| Value::Text(p.to_owned()))
            .collect(),
    )
}

fn matches_fn(args: &[Value], pred: fn(&Value) -> bool) -> Value {
    match args {
        [v] => Value::Bool(pred(v)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::Value;

    #[test]
    fn wave3_fin_and_logic_functions_work() {
        let Some(Value::Number(irr)) = call(
            "IRR",
            &[
                Value::Number(-100.0),
                Value::Number(60.0),
                Value::Number(60.0),
            ],
        ) else {
            return;
        };
        assert!((irr - 0.130_662_386).abs() < 1e-5);
        assert_eq!(
            call(
                "CHOOSE",
                &[
                    Value::Number(2.0),
                    Value::Text("a".into()),
                    Value::Text("b".into()),
                ]
            ),
            Some(Value::Text("b".into()))
        );
        assert_eq!(
            call("ISEVEN", &[Value::Number(4.0)]),
            Some(Value::Bool(true))
        );
        assert_eq!(
            call("ISODD", &[Value::Number(5.0)]),
            Some(Value::Bool(true))
        );
        assert_eq!(
            call("TYPE", &[Value::Text("hi".into())]),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call(
                "SYD",
                &[
                    Value::Number(1000.0),
                    Value::Number(100.0),
                    Value::Number(3.0),
                    Value::Number(1.0),
                ]
            ),
            Some(Value::Number(450.0))
        );
    }
}
