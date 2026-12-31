//! Additional built-in worksheet functions: date, math, text slicing, and
//! `COUNTA`/`MEDIAN`. Called from [`crate::formula::function::call`].

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::{numbers_of, to_text};

/// Offset from Unix epoch (1970-01-01) to Excel serial epoch (1899-12-30).
const EXCEL_EPOCH_OFFSET: i64 = 25_569;

/// Format an Excel serial date as `YYYY-MM-DD`, or `None` if out of range.
pub(crate) fn format_excel_date(serial: f64) -> Option<String> {
    if !serial.is_finite() {
        return None;
    }
    let excel_days = to_trunc_i64(&Value::Number(serial.floor()))?;
    let (year, month, day) = civil_from_days(excel_days - EXCEL_EPOCH_OFFSET);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Dispatch extended built-in functions. Returns `None` for unknown names.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "DATE" => Some(date_of(args)),
        "YEAR" => Some(date_part(args, |y, _, _| y)),
        "MONTH" => Some(date_part(args, |_, m, _| i64::from(m))),
        "DAY" => Some(date_part(args, |_, _, d| i64::from(d))),
        "ABS" => Some(unary_num(args, f64::abs)),
        "INT" => Some(unary_num(args, f64::floor)),
        "FLOOR" => Some(floor_of(args)),
        "SQRT" => Some(sqrt_of(args)),
        "ROUND" => Some(round_of(args)),
        "MOD" => Some(mod_of(args)),
        "LEFT" => Some(left_of(args)),
        "RIGHT" => Some(right_of(args)),
        "MID" => Some(mid_of(args)),
        "SUBSTITUTE" => Some(substitute_of(args)),
        "COUNTA" => Some(counta_of(args)),
        "MEDIAN" => Some(median_of(args)),
        _ => None,
    }
}

/// Convert a proleptic Gregorian civil date to days since 1970-01-01
/// (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`]: days since 1970-01-01 to `(year, month, day)`.
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    let month = u32::try_from(m).unwrap_or(1);
    let day = u32::try_from(d).unwrap_or(1);
    (year, month, day)
}

fn to_trunc_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) if n.is_finite() => {
            let truncated = n.trunc();
            // Bound safely within i64-exact f64 range (+/- 2^52).
            if (-4_503_599_627_370_496.0..=4_503_599_627_370_496.0).contains(&truncated) {
                // ALLOW: truncated finite float is explicitly range-checked to +/- 2^52.
                #[allow(clippy::cast_possible_truncation)]
                Some(truncated as i64)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn i64_to_f64(value: i64) -> f64 {
    // ALLOW: date serials and calendar components fit comfortably in f64's 53-bit mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        value as f64
    }
}

fn date_of(args: &[Value]) -> Value {
    let [y, m, d] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(year), Some(month), Some(day)) = (to_trunc_i64(y), to_trunc_i64(m), to_trunc_i64(d))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let zero_m = month - 1;
    let norm_year = year + zero_m.div_euclid(12);
    let norm_month = zero_m.rem_euclid(12) + 1;
    let unix_days = days_from_civil(norm_year, norm_month, 1) + (day - 1);
    Value::Date(i64_to_f64(unix_days + EXCEL_EPOCH_OFFSET))
}

fn date_part(args: &[Value], extract: fn(i64, u32, u32) -> i64) -> Value {
    let [Value::Date(serial)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if !serial.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let Some(excel_days) = to_trunc_i64(&Value::Number(serial.floor())) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (y, m, d) = civil_from_days(excel_days - EXCEL_EPOCH_OFFSET);
    Value::Number(i64_to_f64(extract(y, m, d)))
}

fn unary_num(args: &[Value], op: fn(f64) -> f64) -> Value {
    match args {
        [Value::Number(n)] => Value::Number(op(*n)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn floor_of(args: &[Value]) -> Value {
    match args {
        [Value::Number(x)] => Value::Number(x.floor()),
        [Value::Number(x), Value::Number(sig)] if *sig != 0.0 => {
            Value::Number((x / sig).floor() * sig)
        }
        [Value::Number(_), Value::Number(_)] => Value::Error(FormulaError::DivByZero),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn sqrt_of(args: &[Value]) -> Value {
    match args {
        [Value::Number(n)] if *n >= 0.0 => Value::Number(n.sqrt()),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn round_of(args: &[Value]) -> Value {
    let (num, digits) = match args {
        [Value::Number(n)] => (*n, 0_i32),
        [Value::Number(n), d] => {
            let Some(di) = to_trunc_i64(d).and_then(|v| i32::try_from(v).ok()) else {
                return Value::Error(FormulaError::ValueError);
            };
            (*n, di)
        }
        _ => return Value::Error(FormulaError::ValueError),
    };
    if !num.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let factor = 10_f64.powi(digits);
    if !factor.is_finite() || factor == 0.0 {
        return Value::Number(num);
    }
    Value::Number((num * factor).round() / factor)
}

fn mod_of(args: &[Value]) -> Value {
    let [Value::Number(n), Value::Number(d)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *d == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    // Excel MOD matches divisor sign: n - d * floor(n / d).
    Value::Number(n - d * (n / d).floor())
}

fn non_neg_usize(value: &Value) -> Option<usize> {
    let n = to_trunc_i64(value)?;
    usize::try_from(n).ok()
}

fn left_of(args: &[Value]) -> Value {
    let (text, count) = match args {
        [t] => (to_text(t), Some(1)),
        [t, c] => (to_text(t), non_neg_usize(c)),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let (Some(text), Some(count)) = (text, count) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Text(text.chars().take(count).collect())
}

fn right_of(args: &[Value]) -> Value {
    let (text, count) = match args {
        [t] => (to_text(t), Some(1)),
        [t, c] => (to_text(t), non_neg_usize(c)),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let (Some(text), Some(count)) = (text, count) else {
        return Value::Error(FormulaError::ValueError);
    };
    let chars: Vec<char> = text.chars().collect();
    let start = chars.len().saturating_sub(count);
    Value::Text(chars[start..].iter().collect())
}

fn mid_of(args: &[Value]) -> Value {
    let [t, s, c] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(text), Some(start_1), Some(count)) = (to_text(t), non_neg_usize(s), non_neg_usize(c))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if start_1 == 0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Text(text.chars().skip(start_1 - 1).take(count).collect())
}

fn substitute_of(args: &[Value]) -> Value {
    let [t, old, new] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(text), Some(old), Some(new)) = (to_text(t), to_text(old), to_text(new)) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Text(text.replace(&old, &new))
}

fn counta_of(args: &[Value]) -> Value {
    Value::Number(f64::from(u32::try_from(args.len()).unwrap_or(u32::MAX)))
}

fn median_of(args: &[Value]) -> Value {
    let mut nums = numbers_of(args);
    if nums.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    nums.sort_by(f64::total_cmp);
    let mid = nums.len() / 2;
    if nums.len() % 2 == 1 {
        Value::Number(nums[mid])
    } else {
        Value::Number(f64::midpoint(nums[mid - 1], nums[mid]))
    }
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::{FormulaError, Value};

    #[test]
    fn date_round_trips_epoch_and_overflow() {
        let unix_epoch = call(
            "DATE",
            &[
                Value::Number(1970.0),
                Value::Number(1.0),
                Value::Number(1.0),
            ],
        );
        assert_eq!(unix_epoch, Some(Value::Date(25_569.0)));
        // 2024 is a leap year; DATE(2024, 3, 0) == 2024-02-29.
        let leap = call(
            "DATE",
            &[
                Value::Number(2024.0),
                Value::Number(3.0),
                Value::Number(0.0),
            ],
        );
        let Some(leap_val) = leap else {
            return;
        };
        assert_eq!(
            call("YEAR", std::slice::from_ref(&leap_val)),
            Some(Value::Number(2024.0))
        );
        assert_eq!(
            call("MONTH", std::slice::from_ref(&leap_val)),
            Some(Value::Number(2.0))
        );
        assert_eq!(call("DAY", &[leap_val]), Some(Value::Number(29.0)));
    }

    #[test]
    fn math_functions_match_excel() {
        assert_eq!(
            call("ABS", &[Value::Number(-4.5)]),
            Some(Value::Number(4.5))
        );
        assert_eq!(
            call("INT", &[Value::Number(-2.3)]),
            Some(Value::Number(-3.0))
        );
        assert_eq!(
            call("SQRT", &[Value::Number(9.0)]),
            Some(Value::Number(3.0))
        );
        assert_eq!(
            call("SQRT", &[Value::Number(-1.0)]),
            Some(Value::Error(FormulaError::ValueError))
        );
        assert_eq!(
            call("ROUND", &[Value::Number(1.23456), Value::Number(2.0)]),
            Some(Value::Number(1.23))
        );
        assert_eq!(
            call("MOD", &[Value::Number(-1.0), Value::Number(3.0)]),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call("MOD", &[Value::Number(1.0), Value::Number(0.0)]),
            Some(Value::Error(FormulaError::DivByZero))
        );
    }

    #[test]
    fn text_slice_and_substitute() {
        assert_eq!(
            call(
                "LEFT",
                &[Value::Text("rusty".to_owned()), Value::Number(2.0)]
            ),
            Some(Value::Text("ru".to_owned()))
        );
        assert_eq!(
            call(
                "RIGHT",
                &[Value::Text("rusty".to_owned()), Value::Number(2.0)]
            ),
            Some(Value::Text("ty".to_owned()))
        );
        assert_eq!(
            call(
                "MID",
                &[
                    Value::Text("abcdef".to_owned()),
                    Value::Number(2.0),
                    Value::Number(3.0),
                ]
            ),
            Some(Value::Text("bcd".to_owned()))
        );
        assert_eq!(
            call(
                "SUBSTITUTE",
                &[
                    Value::Text("a-b-c".to_owned()),
                    Value::Text("-".to_owned()),
                    Value::Text("_".to_owned()),
                ]
            ),
            Some(Value::Text("a_b_c".to_owned()))
        );
    }

    #[test]
    fn counta_and_median() {
        assert_eq!(
            call(
                "COUNTA",
                &[
                    Value::Number(1.0),
                    Value::Text("x".to_owned()),
                    Value::Bool(true)
                ]
            ),
            Some(Value::Number(3.0))
        );
        assert_eq!(
            call(
                "MEDIAN",
                &[Value::Number(10.0), Value::Number(2.0), Value::Number(4.0)]
            ),
            Some(Value::Number(4.0))
        );
        assert_eq!(
            call(
                "MEDIAN",
                &[
                    Value::Number(1.0),
                    Value::Number(2.0),
                    Value::Number(3.0),
                    Value::Number(4.0),
                ]
            ),
            Some(Value::Number(2.5))
        );
    }
}
