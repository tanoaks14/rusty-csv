//! Wave 7 trig reciprocals, hyperbolic inverses, error functions, math helpers,
//! and international business-date functions (+22 functions):
//! `CSC`, `SEC`, `COT`, `ACOT`, `ACOTH`, `CSCH`, `SECH`, `COTH`,
//! `ASINH`, `ACOSH`, `ATANH`, `ERF`, `ERF.PRECISE`, `ERFC`, `ERFC.PRECISE`,
//! `SQRTPI`, `DECIMAL`, `SERIESSUM`, `YEARFRAC`, `DAYS360`, `WORKDAY.INTL`,
//! `NETWORKDAYS.INTL`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::builtins::civil_from_days;
use crate::formula::function::to_text;
use crate::formula::wave5_dist::norm_cdf;

const EXCEL_EPOCH_OFFSET: i64 = 25_569;

/// Dispatch Wave 7 trig, hyperbolic, ERF, math, and business-date functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "CSC" => Some(unary_recip(args, f64::sin)),
        "SEC" => Some(unary_recip(args, f64::cos)),
        "COT" => Some(unary_recip(args, f64::tan)),
        "ACOT" => Some(unary_num(args, |x| std::f64::consts::FRAC_PI_2 - x.atan())),
        "ACOTH" => Some(eval_acoth(args)),
        "CSCH" => Some(unary_recip(args, f64::sinh)),
        "SECH" => Some(unary_recip(args, f64::cosh)),
        "COTH" => Some(unary_recip(args, f64::tanh)),
        "ASINH" => Some(unary_num(args, f64::asinh)),
        "ACOSH" => Some(eval_acosh(args)),
        "ATANH" => Some(eval_atanh(args)),
        "ERF" => Some(eval_erf(args)),
        "ERF.PRECISE" => Some(unary_num(args, erf_fn)),
        "ERFC" | "ERFC.PRECISE" => Some(unary_num(args, |x| 1.0 - erf_fn(x))),
        "SQRTPI" => Some(eval_sqrtpi(args)),
        "DECIMAL" => Some(eval_decimal(args)),
        "SERIESSUM" => Some(eval_seriessum(args)),
        "YEARFRAC" => Some(eval_yearfrac(args)),
        "DAYS360" => Some(eval_days360(args)),
        "WORKDAY.INTL" => Some(eval_workday_intl(args)),
        "NETWORKDAYS.INTL" => Some(eval_networkdays_intl(args)),
        _ => None,
    }
}

fn unary_num(args: &[Value], op: fn(f64) -> f64) -> Value {
    let [Value::Number(x)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let res = op(*x);
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::DivByZero)
    }
}

fn unary_recip(args: &[Value], op: fn(f64) -> f64) -> Value {
    let [Value::Number(x)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let den = op(*x);
    if den.abs() < 1e-15 {
        Value::Error(FormulaError::DivByZero)
    } else {
        Value::Number(1.0 / den)
    }
}

fn eval_acoth(args: &[Value]) -> Value {
    let [Value::Number(x)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if x.abs() <= 1.0 {
        Value::Error(FormulaError::ValueError)
    } else {
        Value::Number(0.5 * ((x + 1.0) / (x - 1.0)).ln())
    }
}

fn eval_acosh(args: &[Value]) -> Value {
    match args {
        [Value::Number(x)] if *x >= 1.0 => Value::Number(x.acosh()),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_atanh(args: &[Value]) -> Value {
    match args {
        [Value::Number(x)] if *x > -1.0 && *x < 1.0 => Value::Number(x.atanh()),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn erf_fn(x: f64) -> f64 {
    2.0 * norm_cdf(x * std::f64::consts::SQRT_2) - 1.0
}

fn eval_erf(args: &[Value]) -> Value {
    match args {
        [Value::Number(lo)] => Value::Number(erf_fn(*lo)),
        [Value::Number(lo), Value::Number(hi)] => Value::Number(erf_fn(*hi) - erf_fn(*lo)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_sqrtpi(args: &[Value]) -> Value {
    match args {
        [Value::Number(x)] if *x >= 0.0 => Value::Number((x * std::f64::consts::PI).sqrt()),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_decimal(args: &[Value]) -> Value {
    let [text_v, Value::Number(radix_f)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(raw) = to_text(text_v) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(2.0..=36.0).contains(radix_f) {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: bounded to [2, 36].
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let radix = radix_f.trunc() as u32;
    let Ok(val) = i128::from_str_radix(raw.trim(), radix) else {
        return Value::Error(FormulaError::ValueError);
    };
    // ALLOW: spreadsheet decimal output uses f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Number(val as f64)
}

fn eval_seriessum(args: &[Value]) -> Value {
    if args.len() < 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Value::Number(xval), Value::Number(n_start), Value::Number(m_step)) =
        (&args[0], &args[1], &args[2])
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut sum = 0.0;
    for (idx, coef_v) in args[3..].iter().enumerate() {
        let Value::Number(coef) = coef_v else {
            return Value::Error(FormulaError::ValueError);
        };
        let fi = f64::from(u32::try_from(idx).unwrap_or(u32::MAX));
        sum += coef * xval.powf(n_start + fi * m_step);
    }
    Value::Number(sum)
}

fn serial_day(val: &Value) -> Option<i64> {
    let n = match val {
        Value::Date(d) | Value::Number(d) if d.is_finite() => d.trunc(),
        _ => return None,
    };
    // ALLOW: Excel date serials fit comfortably inside i64.
    #[allow(clippy::cast_possible_truncation)]
    Some(n as i64)
}

fn eval_yearfrac(args: &[Value]) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Some(start), Some(end)) = (serial_day(&args[0]), serial_day(&args[1])) else {
        return Value::Error(FormulaError::ValueError);
    };
    let basis = args
        .get(2)
        .and_then(|v| match v {
            Value::Number(n) => Some(n.trunc()),
            _ => None,
        })
        .unwrap_or(0.0);
    // ALLOW: day differences fit exactly in f64.
    #[allow(clippy::cast_precision_loss)]
    let diff = (end - start).abs() as f64;
    let denom = match basis {
        2.0 => 360.0,
        3.0 => 365.0,
        _ => 365.25,
    };
    Value::Number(if basis == 0.0 || (basis - 4.0).abs() == 0.0 {
        days360_calc(start.min(end), start.max(end)) / 360.0
    } else {
        diff / denom
    })
}

fn days360_calc(start: i64, end: i64) -> f64 {
    let (y1, m1, d1_raw) = civil_from_days(start - EXCEL_EPOCH_OFFSET);
    let (y2, m2, d2_raw) = civil_from_days(end - EXCEL_EPOCH_OFFSET);
    let d1 = i64::from(d1_raw.min(30));
    let d2 = if d2_raw == 31 && d1 == 30 {
        30
    } else {
        i64::from(d2_raw)
    };
    // ALLOW: calendar arithmetic fits exactly in f64.
    #[allow(clippy::cast_precision_loss)]
    {
        ((y2 - y1) * 360 + (i64::from(m2) - i64::from(m1)) * 30 + (d2 - d1)) as f64
    }
}

fn eval_days360(args: &[Value]) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Some(start), Some(end)) = (serial_day(&args[0]), serial_day(&args[1])) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number(days360_calc(start, end))
}

fn is_weekend_mask(day: i64, mask: &str) -> bool {
    let wd = usize::try_from((day + 5).rem_euclid(7)).unwrap_or(0); // 0=Mon..6=Sun
    mask.as_bytes().get(wd) == Some(&b'1')
}

fn weekend_mask(arg: Option<&Value>) -> &'static str {
    match arg {
        Some(Value::Number(n)) if (n - 2.0).abs() == 0.0 => "1100000",
        Some(Value::Number(n)) if (n - 7.0).abs() == 0.0 => "0000110",
        Some(Value::Number(n)) if (n - 11.0).abs() == 0.0 => "0000001",
        _ => "0000011",
    }
}

fn eval_workday_intl(args: &[Value]) -> Value {
    let (Some(mut day), Some(Value::Number(raw_days))) =
        (args.first().and_then(serial_day), args.get(1))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if !raw_days.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let mask = weekend_mask(args.get(2));
    // ALLOW: finite shift clamped below 1M days.
    #[allow(clippy::cast_possible_truncation)]
    let mut rem = (raw_days.trunc() as i64).clamp(-1_000_000, 1_000_000);
    let step = if rem < 0 { -1 } else { 1 };
    rem = rem.abs();
    while rem > 0 {
        day += step;
        if !is_weekend_mask(day, mask) {
            rem -= 1;
        }
    }
    // ALLOW: Excel date serial exact in f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Date(day as f64)
}

fn eval_networkdays_intl(args: &[Value]) -> Value {
    let (Some(start), Some(end)) = (
        args.first().and_then(serial_day),
        args.get(1).and_then(serial_day),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mask = weekend_mask(args.get(2));
    let (lo, hi, sign) = if start <= end {
        (start, end, 1_i64)
    } else {
        (end, start, -1_i64)
    };
    if hi - lo > 1_000_000 {
        return Value::Error(FormulaError::ValueError);
    }
    let count =
        i64::try_from((lo..=hi).filter(|&d| !is_weekend_mask(d, mask)).count()).unwrap_or(i64::MAX);
    // ALLOW: day count bounded <= 1M, exact in f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Number((count * sign) as f64)
}
