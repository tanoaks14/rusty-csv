//! Wave 3 text, encoding, conversion, and date/time functions.

use crate::domain::formula::{FormulaError, Value};

/// Dispatch Wave 3 text and date/time functions (`None` when not handled here).
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "EXACT" => Some(exact_fn(args)),
        "REPLACE" => Some(replace_fn(args)),
        "CHAR" | "UNICHAR" => Some(char_fn(args)),
        "CODE" | "UNICODE" => Some(code_fn(args)),
        "T" => Some(t_fn(args)),
        "N" => Some(n_fn(args)),
        "DOLLAR" => Some(dollar_fn(args)),
        "FIXED" => Some(fixed_fn(args)),
        "NUMBERVALUE" => Some(numbervalue_fn(args)),
        "HOUR" => Some(time_part(args, |s| (s / 3_600) % 24)),
        "MINUTE" => Some(time_part(args, |s| (s / 60) % 60)),
        "SECOND" => Some(time_part(args, |s| s % 60)),
        "TIME" => Some(time_fn(args)),
        "NETWORKDAYS" => Some(networkdays_fn(args)),
        "DATEDIF" => Some(datedif_fn(args)),
        "ISOWEEKNUM" => Some(isoweeknum_fn(args)),
        _ => None,
    }
}

fn exact_fn(args: &[Value]) -> Value {
    match (args.first(), args.get(1)) {
        (Some(a), Some(b)) => Value::Bool(as_str(a) == as_str(b)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn replace_fn(args: &[Value]) -> Value {
    let (Some(old), Some(Value::Number(start)), Some(Value::Number(num)), Some(new_s)) =
        (args.first(), args.get(1), args.get(2), args.get(3))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if *start < 1.0 || *num < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let chars: Vec<char> = as_str(old).chars().collect();
    let s_idx = to_usize(*start).saturating_sub(1).min(chars.len());
    let e_idx = s_idx.saturating_add(to_usize(*num)).min(chars.len());
    let mut out: String = chars[..s_idx].iter().collect();
    out.push_str(&as_str(new_s));
    out.extend(&chars[e_idx..]);
    Value::Text(out)
}

fn char_fn(args: &[Value]) -> Value {
    match args {
        [Value::Number(n)] if *n >= 1.0 => {
            let code = format!("{:.0}", n.trunc()).parse::<u32>().ok();
            code.and_then(char::from_u32)
                .map_or(Value::Error(FormulaError::ValueError), |c| {
                    Value::Text(c.to_string())
                })
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn code_fn(args: &[Value]) -> Value {
    match args {
        [v] => as_str(v)
            .chars()
            .next()
            .map_or(Value::Error(FormulaError::ValueError), |c| {
                Value::Number(f64::from(u32::from(c)))
            }),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn t_fn(args: &[Value]) -> Value {
    match args {
        [Value::Text(s)] => Value::Text(s.clone()),
        [_] => Value::Text(String::new()),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn n_fn(args: &[Value]) -> Value {
    match args {
        [Value::Number(n)] => Value::Number(*n),
        [Value::Date(d)] => Value::Number(*d),
        [Value::Bool(b)] => Value::Number(if *b { 1.0 } else { 0.0 }),
        [_] => Value::Number(0.0),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn dollar_fn(args: &[Value]) -> Value {
    let Some(Value::Number(n)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let dec = args
        .get(1)
        .and_then(|v| match v {
            Value::Number(d) if *d >= 0.0 => Some(to_usize(*d).min(10)),
            _ => None,
        })
        .unwrap_or(2);
    if *n < 0.0 {
        Value::Text(format!("(${:.dec$})", n.abs()))
    } else {
        Value::Text(format!("${n:.dec$}"))
    }
}

fn fixed_fn(args: &[Value]) -> Value {
    let Some(Value::Number(n)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let dec = args
        .get(1)
        .and_then(|v| match v {
            Value::Number(d) if *d >= 0.0 => Some(to_usize(*d).min(10)),
            _ => None,
        })
        .unwrap_or(2);
    Value::Text(format!("{n:.dec$}"))
}

fn numbervalue_fn(args: &[Value]) -> Value {
    let Some(val) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let raw = as_str(val).replace([',', ' '], "");
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map_or(Value::Error(FormulaError::ValueError), Value::Number)
}

fn time_part(args: &[Value], extract: fn(i64) -> i64) -> Value {
    let Some(v) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let serial = match v {
        Value::Number(n) | Value::Date(n) => *n,
        _ => return Value::Error(FormulaError::ValueError),
    };
    let frac = serial.rem_euclid(1.0);
    let secs = format!("{:.0}", (frac * 86_400.0).round())
        .parse::<i64>()
        .unwrap_or(0);
    Value::Number(f64::from(i32::try_from(extract(secs)).unwrap_or(0)))
}

fn time_fn(args: &[Value]) -> Value {
    match args {
        [Value::Number(h), Value::Number(m), Value::Number(s)] => {
            let total = (h * 3_600.0 + m * 60.0 + s).rem_euclid(86_400.0);
            Value::Number(total / 86_400.0)
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn networkdays_fn(args: &[Value]) -> Value {
    let (Some(a), Some(b)) = (args.first(), args.get(1)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(s1), Some(s2)) = (serial_day(a), serial_day(b)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (lo, hi, sign) = if s1 <= s2 {
        (s1, s2, 1_i64)
    } else {
        (s2, s1, -1_i64)
    };
    // Excel serial 0 = 1899-12-30 (Saturday = 6, Sunday = 0).
    let mut count = 0_i64;
    for day in lo..=hi {
        let dow = (day + 6).rem_euclid(7);
        if dow != 0 && dow != 6 {
            count += 1;
        }
    }
    Value::Number(f64::from(i32::try_from(count * sign).unwrap_or(0)))
}

fn datedif_fn(args: &[Value]) -> Value {
    let (Some(a), Some(b), Some(unit)) = (args.first(), args.get(1), args.get(2)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(s1), Some(s2)) = (serial_day(a), serial_day(b)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if s2 < s1 {
        return Value::Error(FormulaError::ValueError);
    }
    let diff = s2 - s1;
    let u = as_str(unit).to_ascii_uppercase();
    let res = match u.as_str() {
        "D" => diff,
        "M" => diff / 30,
        "Y" => diff / 365,
        _ => return Value::Error(FormulaError::ValueError),
    };
    Value::Number(f64::from(i32::try_from(res).unwrap_or(0)))
}

fn isoweeknum_fn(args: &[Value]) -> Value {
    let Some(day) = args.first().and_then(serial_day) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (y, m, d) = civil_from_days(day - 25_569);
    let doy = day - days_from_civil(y, 1, 1) - 25_569 + 1;
    let dow = (day + 5).rem_euclid(7) + 1; // ISO Mon=1..Sun=7
    let week = (doy - dow + 10) / 7;
    let _ = (m, d);
    Value::Number(f64::from(i32::try_from(week.clamp(1, 53)).unwrap_or(1)))
}

fn serial_day(v: &Value) -> Option<i64> {
    match v {
        Value::Date(d) | Value::Number(d) if d.is_finite() => {
            format!("{:.0}", d.floor()).parse::<i64>().ok()
        }
        _ => None,
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let yr = if m <= 2 { y - 1 } else { y };
    let era = yr.div_euclid(400);
    let yoe = yr - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn as_str(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Number(n) => format!("{n}"),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        _ => String::new(),
    }
}

fn to_usize(x: f64) -> usize {
    format!("{:.0}", x.trunc()).parse::<usize>().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::Value;

    #[test]
    fn wave3_text_and_date_functions_work() {
        assert_eq!(
            call(
                "EXACT",
                &[Value::Text("Ab".into()), Value::Text("ab".into())]
            ),
            Some(Value::Bool(false))
        );
        assert_eq!(
            call(
                "REPLACE",
                &[
                    Value::Text("abcdef".into()),
                    Value::Number(2.0),
                    Value::Number(3.0),
                    Value::Text("XY".into()),
                ]
            ),
            Some(Value::Text("aXYef".to_owned()))
        );
        assert_eq!(
            call("CODE", &[Value::Text("A".into())]),
            Some(Value::Number(65.0))
        );
        assert_eq!(
            call("CHAR", &[Value::Number(65.0)]),
            Some(Value::Text("A".into()))
        );
        assert_eq!(
            call("HOUR", &[Value::Number(0.5)]),
            Some(Value::Number(12.0))
        );
        assert_eq!(
            call("DOLLAR", &[Value::Number(-12.5), Value::Number(2.0)]),
            Some(Value::Text("($12.50)".into()))
        );
    }
}
