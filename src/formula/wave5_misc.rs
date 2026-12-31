//! Wave 5 text, date, comparison, and information functions:
//! `DELTA`, `GESTEP`, `ARRAYTOTEXT`, `VALUETOTEXT`, `WEEKNUM`, `WORKDAY`,
//! `DATEVALUE`, `TIMEVALUE`, `ISERR`, `ISNONTEXT`, `ERROR.TYPE`, `NA`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::builtins::{civil_from_days, days_from_civil};
use crate::formula::evaluator::eval_with;
use crate::formula::function::to_text;
use crate::formula::resolver::Resolver;

const EXCEL_EPOCH_OFFSET: i64 = 25_569;

/// Intercept info functions that must inspect `#ERR` values before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "ISERR" => Some(eval_iserr(args, resolver)),
        "ISNONTEXT" => Some(eval_isnontext(args, resolver)),
        "ERROR.TYPE" => Some(eval_error_type(args, resolver)),
        _ => None,
    }
}

/// Dispatch flattened Wave 5 text, date, and `NA` functions (delegates engineering to `wave5_eng`).
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "NA" => Some(Value::Error(FormulaError::NotAvailable)),
        "DELTA" => Some(eval_delta(args)),
        "GESTEP" => Some(eval_gestep(args)),
        "ARRAYTOTEXT" => Some(eval_arraytotext(args)),
        "VALUETOTEXT" => Some(eval_valuetotext(args)),
        "WEEKNUM" => Some(eval_weeknum(args)),
        "WORKDAY" => Some(eval_workday(args)),
        "DATEVALUE" => Some(eval_datevalue(args)),
        "TIMEVALUE" => Some(eval_timevalue(args)),
        _ => crate::formula::wave5_eng::call(name, args),
    }
}

fn eval_iserr(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arg] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let val = eval_with(arg, resolver);
    Value::Bool(matches!(val, Value::Error(e) if e != FormulaError::NotAvailable))
}

fn eval_isnontext(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arg] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Bool(!matches!(eval_with(arg, resolver), Value::Text(_)))
}

fn eval_error_type(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arg] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Error(err) = eval_with(arg, resolver) else {
        return Value::Error(FormulaError::NotAvailable);
    };
    let code = match err {
        FormulaError::DivByZero => 2.0,
        FormulaError::ValueError => 3.0,
        FormulaError::RefError => 4.0,
        FormulaError::NameError => 5.0,
        FormulaError::NotAvailable => 7.0,
    };
    Value::Number(code)
}

fn eval_delta(args: &[Value]) -> Value {
    match args {
        [Value::Number(a)] => Value::Number(if *a == 0.0 { 1.0 } else { 0.0 }),
        [Value::Number(a), Value::Number(b)] => {
            Value::Number(if (*a - *b).abs() == 0.0 { 1.0 } else { 0.0 })
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_gestep(args: &[Value]) -> Value {
    match args {
        [Value::Number(a)] => Value::Number(if *a >= 0.0 { 1.0 } else { 0.0 }),
        [Value::Number(a), Value::Number(step)] => {
            Value::Number(if *a >= *step { 1.0 } else { 0.0 })
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_arraytotext(args: &[Value]) -> Value {
    let mut out = String::new();
    for (idx, val) in args.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&to_text(val).unwrap_or_default());
    }
    Value::Text(out)
}

fn eval_valuetotext(args: &[Value]) -> Value {
    let Some(val) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let strict = matches!(args.get(1), Some(Value::Number(n)) if n.trunc() != 0.0);
    let s = to_text(val).unwrap_or_default();
    if strict && matches!(val, Value::Text(_)) {
        Value::Text(format!("\"{s}\""))
    } else {
        Value::Text(s)
    }
}

fn serial_days(val: &Value) -> Option<i64> {
    let n = match val {
        Value::Date(d) | Value::Number(d) if d.is_finite() => d.trunc(),
        _ => return None,
    };
    // ALLOW: finite Excel serial dates stay well within i64 range.
    #[allow(clippy::cast_possible_truncation)]
    Some(n as i64)
}

fn eval_weeknum(args: &[Value]) -> Value {
    let Some(serial) = args.first().and_then(serial_days) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (year, _, _) = civil_from_days(serial - EXCEL_EPOCH_OFFSET);
    let jan1 = days_from_civil(year, 1, 1) + EXCEL_EPOCH_OFFSET;
    let dow_jan1 = (jan1 + 6).rem_euclid(7);
    let offset = serial - jan1 + dow_jan1;
    let week = offset / 7 + 1;
    Value::Number(f64::from(i32::try_from(week).unwrap_or(1)))
}

fn eval_workday(args: &[Value]) -> Value {
    let (Some(mut day), Some(Value::Number(raw_days))) =
        (args.first().and_then(serial_days), args.get(1))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if !raw_days.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: finite shift clamped below 1M days.
    #[allow(clippy::cast_possible_truncation)]
    let mut rem = (raw_days.trunc() as i64).clamp(-1_000_000, 1_000_000);
    let step = if rem < 0 { -1 } else { 1 };
    rem = rem.abs();
    while rem > 0 {
        day += step;
        let wd = (day + 5).rem_euclid(7);
        if wd < 5 {
            rem -= 1;
        }
    }
    // ALLOW: Excel date serials are small integers exact in f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Date(day as f64)
}

fn eval_datevalue(args: &[Value]) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(text) = to_text(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let parts: Vec<&str> = text.trim().split(['-', '/']).collect();
    let [y_s, m_s, d_s] = parts.as_slice() else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(y), Ok(m), Ok(d)) = (y_s.parse::<i64>(), m_s.parse::<i64>(), d_s.parse::<i64>()) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Value::Error(FormulaError::ValueError);
    }
    let serial = days_from_civil(y, m, d) + EXCEL_EPOCH_OFFSET;
    // ALLOW: calendar day serial exact in f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Date(serial as f64)
}

fn eval_timevalue(args: &[Value]) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(text) = to_text(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut parts = text.trim().split(':');
    let (Some(h_s), Some(m_s)) = (parts.next(), parts.next()) else {
        return Value::Error(FormulaError::ValueError);
    };
    let s_s = parts.next().unwrap_or("0");
    let (Some(h), Some(m), Some(s)) = (
        h_s.parse::<f64>().ok().filter(|v| v.is_finite()),
        m_s.parse::<f64>().ok().filter(|v| v.is_finite()),
        s_s.parse::<f64>().ok().filter(|v| v.is_finite()),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&m) || !(0.0..60.0).contains(&s) {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number((h * 3600.0 + m * 60.0 + s) / 86_400.0)
}
