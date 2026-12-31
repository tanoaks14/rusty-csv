//! Wave 3 math, rounding, trigonometry, combinatorics, and bitwise functions.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::numbers_of;

/// Dispatch Wave 3 math functions (`None` when `name` is not handled here).
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    let nums = numbers_of(args);
    match name {
        "PI" => Some(Value::Number(std::f64::consts::PI)),
        "RADIANS" => Some(unary(&nums, f64::to_radians)),
        "DEGREES" => Some(unary(&nums, f64::to_degrees)),
        "ASIN" => Some(unary_domain(
            &nums,
            |x| (-1.0..=1.0).contains(&x),
            f64::asin,
        )),
        "ACOS" => Some(unary_domain(
            &nums,
            |x| (-1.0..=1.0).contains(&x),
            f64::acos,
        )),
        "ATAN" => Some(unary(&nums, f64::atan)),
        "ATAN2" => Some(atan2_fn(&nums)),
        "SINH" => Some(unary(&nums, f64::sinh)),
        "COSH" => Some(unary(&nums, f64::cosh)),
        "TANH" => Some(unary(&nums, f64::tanh)),
        "LOG" => Some(log_fn(&nums)),
        "CEILING" | "CEILING.MATH" => Some(ceiling_fn(&nums)),
        "MROUND" => Some(mround_fn(&nums)),
        "EVEN" => Some(unary(&nums, even_fn)),
        "ODD" => Some(unary(&nums, odd_fn)),
        "QUOTIENT" => Some(quotient_fn(&nums)),
        "COMBIN" => Some(combin_fn(&nums)),
        "PERMUT" => Some(permut_fn(&nums)),
        "BITAND" => Some(bitwise_fn(&nums, |a, b| a & b)),
        "BITOR" => Some(bitwise_fn(&nums, |a, b| a | b)),
        "BITXOR" => Some(bitwise_fn(&nums, |a, b| a ^ b)),
        "BASE" => Some(base_fn(args)),
        _ => None,
    }
}

fn unary(nums: &[f64], op: fn(f64) -> f64) -> Value {
    match nums {
        [x] => Value::Number(op(*x)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn unary_domain(nums: &[f64], valid: fn(f64) -> bool, op: fn(f64) -> f64) -> Value {
    match nums {
        [x] if valid(*x) => Value::Number(op(*x)),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn atan2_fn(nums: &[f64]) -> Value {
    match nums {
        // Excel ATAN2(x_num, y_num) reverses Rust's y.atan2(x).
        [x, y] if !(*x == 0.0 && *y == 0.0) => Value::Number(y.atan2(*x)),
        [_, _] => Value::Error(FormulaError::DivByZero),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn log_fn(nums: &[f64]) -> Value {
    match nums {
        [x] if *x > 0.0 => Value::Number(x.log10()),
        [x, base] if *x > 0.0 && *base > 0.0 && (*base - 1.0).abs() > f64::EPSILON => {
            Value::Number(x.log(*base))
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn ceiling_fn(nums: &[f64]) -> Value {
    match nums {
        [x] => Value::Number(x.ceil()),
        [x, sig] if *sig != 0.0 => Value::Number((x / sig).ceil() * sig),
        [_, _] => Value::Number(0.0),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn mround_fn(nums: &[f64]) -> Value {
    match nums {
        [x, mult] if *mult == 0.0 => Value::Number(0.0),
        [x, mult] if (x * mult) >= 0.0 => Value::Number((x / mult).round() * mult),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn even_fn(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let mag = (x.abs() / 2.0).ceil() * 2.0;
    sign * mag
}

fn odd_fn(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let mut mag = x.abs().ceil();
    if (mag % 2.0).abs() < f64::EPSILON {
        mag += 1.0;
    }
    sign * mag
}

fn quotient_fn(nums: &[f64]) -> Value {
    match nums {
        [_, d] if *d == 0.0 => Value::Error(FormulaError::DivByZero),
        [n, d] => Value::Number((n / d).trunc()),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn combin_fn(nums: &[f64]) -> Value {
    match nums {
        [n, k] if *n >= 0.0 && *k >= 0.0 && *k <= *n => {
            let Some((ni, ki)) = as_u64_pair(*n, *k) else {
                return Value::Error(FormulaError::ValueError);
            };
            let kk = ki.min(ni - ki);
            let mut acc = 1.0_f64;
            for i in 1..=kk {
                acc *= u64_f64(ni - kk + i) / u64_f64(i);
            }
            Value::Number(acc.round())
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn permut_fn(nums: &[f64]) -> Value {
    match nums {
        [n, k] if *n >= 0.0 && *k >= 0.0 && *k <= *n => {
            let Some((ni, ki)) = as_u64_pair(*n, *k) else {
                return Value::Error(FormulaError::ValueError);
            };
            let mut acc = 1.0_f64;
            for i in 0..ki {
                acc *= u64_f64(ni - i);
            }
            Value::Number(acc)
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn bitwise_fn(nums: &[f64], op: fn(u64, u64) -> u64) -> Value {
    match nums {
        [a, b] if *a >= 0.0 && *b >= 0.0 => {
            let Some((ai, bi)) = as_u64_pair(*a, *b) else {
                return Value::Error(FormulaError::ValueError);
            };
            Value::Number(u64_f64(op(ai, bi)))
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn base_fn(args: &[Value]) -> Value {
    let (Some(Value::Number(num)), Some(Value::Number(radix))) = (args.first(), args.get(1)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let min_len = match args.get(2) {
        Some(Value::Number(m)) if *m >= 0.0 => {
            format!("{:.0}", m.trunc()).parse::<usize>().unwrap_or(0)
        }
        _ => 0,
    };
    let (Some(mut n), Some(r)) = (to_u64(*num), to_u64(*radix)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(2..=36).contains(&r) {
        return Value::Error(FormulaError::ValueError);
    }
    let digits = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut buf = Vec::new();
    if n == 0 {
        buf.push('0');
    } else {
        while n > 0 {
            let idx = usize::try_from(n % r).unwrap_or(0);
            buf.push(char::from(digits[idx]));
            n /= r;
        }
        buf.reverse();
    }
    let mut s: String = buf.into_iter().collect();
    if s.len() < min_len {
        let pad = "0".repeat(min_len - s.len());
        s.insert_str(0, &pad);
    }
    Value::Text(s)
}

fn as_u64_pair(a: f64, b: f64) -> Option<(u64, u64)> {
    Some((to_u64(a)?, to_u64(b)?))
}

fn to_u64(x: f64) -> Option<u64> {
    if !x.is_finite() || x < 0.0 {
        return None;
    }
    format!("{:.0}", x.trunc()).parse::<u64>().ok()
}

fn u64_f64(v: u64) -> f64 {
    // ALLOW: Excel worksheet numbers are IEEE-754 f64.
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::Value;

    #[test]
    fn wave3_math_functions_work() {
        assert_eq!(
            call("EVEN", &[Value::Number(1.5)]),
            Some(Value::Number(2.0))
        );
        assert_eq!(call("ODD", &[Value::Number(2.0)]), Some(Value::Number(3.0)));
        assert_eq!(
            call("QUOTIENT", &[Value::Number(7.0), Value::Number(2.0)]),
            Some(Value::Number(3.0))
        );
        assert_eq!(
            call("COMBIN", &[Value::Number(5.0), Value::Number(2.0)]),
            Some(Value::Number(10.0))
        );
        assert_eq!(
            call("PERMUT", &[Value::Number(5.0), Value::Number(2.0)]),
            Some(Value::Number(20.0))
        );
        assert_eq!(
            call("BITXOR", &[Value::Number(6.0), Value::Number(3.0)]),
            Some(Value::Number(5.0))
        );
        assert_eq!(
            call(
                "BASE",
                &[Value::Number(15.0), Value::Number(16.0), Value::Number(4.0)]
            ),
            Some(Value::Text("000F".to_owned()))
        );
        assert_eq!(
            call("LOG", &[Value::Number(8.0), Value::Number(2.0)]),
            Some(Value::Number(3.0))
        );
    }
}
