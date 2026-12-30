//! Financial, math, rounding, and trigonometric functions (+20 -> 94 total).

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::numbers_of;

/// Dispatch financial, math, and trig functions. Returns `None` if unknown.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "PV" => Some(pv_of(args)),
        "FV" => Some(fv_of(args)),
        "PMT" => Some(pmt_of(args)),
        "NPV" => Some(npv_of(args)),
        "SLN" => Some(sln_of(args)),
        "ROUNDUP" => Some(round_dir(args, true)),
        "ROUNDDOWN" => Some(round_dir(args, false)),
        "TRUNC" => Some(trunc_of(args)),
        "SIGN" => Some(unary(args, |x| if x == 0.0 { 0.0 } else { x.signum() })),
        "POWER" => Some(binary(args, f64::powf)),
        "EXP" => Some(unary(args, f64::exp)),
        "LN" => Some(log_of(args, f64::ln)),
        "LOG10" => Some(log_of(args, f64::log10)),
        "SIN" => Some(unary(args, f64::sin)),
        "COS" => Some(unary(args, f64::cos)),
        "TAN" => Some(unary(args, f64::tan)),
        "GCD" => Some(gcd_of(args)),
        "LCM" => Some(lcm_of(args)),
        "FACT" => Some(fact_of(args)),
        "SUMSQ" => Some(sumsq_of(args)),
        _ => None,
    }
}

fn unary(args: &[Value], op: fn(f64) -> f64) -> Value {
    let [Value::Number(n)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let res = op(*n);
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn binary(args: &[Value], op: fn(f64, f64) -> f64) -> Value {
    let [Value::Number(a), Value::Number(b)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let res = op(*a, *b);
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn log_of(args: &[Value], op: fn(f64) -> f64) -> Value {
    let [Value::Number(n)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if *n <= 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Number(op(*n))
}

fn pv_of(args: &[Value]) -> Value {
    let (rate, nper, pmt, fv) = match args {
        [Value::Number(r), Value::Number(n), Value::Number(p)] => (*r, *n, *p, 0.0),
        [
            Value::Number(r),
            Value::Number(n),
            Value::Number(p),
            Value::Number(f),
        ] => (*r, *n, *p, *f),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let pv = if rate == 0.0 {
        -fv - pmt * nper
    } else {
        let factor = (1.0 + rate).powf(nper);
        (-fv - pmt * (factor - 1.0) / rate) / factor
    };
    finite_or_err(pv)
}

fn fv_of(args: &[Value]) -> Value {
    let (rate, nper, pmt, pv) = match args {
        [Value::Number(r), Value::Number(n), Value::Number(p)] => (*r, *n, *p, 0.0),
        [
            Value::Number(r),
            Value::Number(n),
            Value::Number(p),
            Value::Number(v),
        ] => (*r, *n, *p, *v),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let fv = if rate == 0.0 {
        -pv - pmt * nper
    } else {
        let factor = (1.0 + rate).powf(nper);
        -pv * factor - pmt * (factor - 1.0) / rate
    };
    finite_or_err(fv)
}

fn pmt_of(args: &[Value]) -> Value {
    let (rate, nper, pv, fv) = match args {
        [Value::Number(r), Value::Number(n), Value::Number(v)] => (*r, *n, *v, 0.0),
        [
            Value::Number(r),
            Value::Number(n),
            Value::Number(v),
            Value::Number(f),
        ] => (*r, *n, *v, *f),
        _ => return Value::Error(FormulaError::ValueError),
    };
    if nper == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    let pmt = if rate == 0.0 {
        -(pv + fv) / nper
    } else {
        let factor = (1.0 + rate).powf(nper);
        -rate * (pv * factor + fv) / (factor - 1.0)
    };
    finite_or_err(pmt)
}

fn npv_of(args: &[Value]) -> Value {
    let Some((Value::Number(rate), flows)) = args.split_first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if *rate <= -1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut total = 0.0_f64;
    for (i, cf) in numbers_of(flows).iter().enumerate() {
        let t = f64::from(u32::try_from(i + 1).unwrap_or(u32::MAX));
        total += cf / (1.0 + rate).powf(t);
    }
    finite_or_err(total)
}

fn sln_of(args: &[Value]) -> Value {
    let [
        Value::Number(cost),
        Value::Number(salvage),
        Value::Number(life),
    ] = args
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if *life == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    finite_or_err((cost - salvage) / life)
}

fn round_dir(args: &[Value], away_from_zero: bool) -> Value {
    let (num, digits) = match args {
        [Value::Number(n)] => (*n, 0_i32),
        [Value::Number(n), Value::Number(d)] => (*n, to_i32(*d).unwrap_or(0)),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let factor = 10_f64.powi(digits);
    if !factor.is_finite() || factor == 0.0 {
        return Value::Number(num);
    }
    let scaled = num * factor;
    let rounded = if away_from_zero {
        if scaled >= 0.0 {
            scaled.ceil()
        } else {
            scaled.floor()
        }
    } else {
        scaled.trunc()
    };
    finite_or_err(rounded / factor)
}

fn trunc_of(args: &[Value]) -> Value {
    round_dir(args, false)
}

fn gcd_pair(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn gcd_of(args: &[Value]) -> Value {
    let nums = numbers_of(args);
    let Some(first) = nums.first().and_then(|&n| to_u64_nonneg(n)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut acc = first;
    for &n in &nums[1..] {
        let Some(v) = to_u64_nonneg(n) else {
            return Value::Error(FormulaError::ValueError);
        };
        acc = gcd_pair(acc, v);
    }
    finite_or_err(u64_to_f64(acc))
}

fn lcm_of(args: &[Value]) -> Value {
    let nums = numbers_of(args);
    let Some(first) = nums.first().and_then(|&n| to_u64_nonneg(n)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut acc = first;
    for &n in &nums[1..] {
        let Some(v) = to_u64_nonneg(n) else {
            return Value::Error(FormulaError::ValueError);
        };
        let g = gcd_pair(acc, v);
        acc = acc.checked_div(g).map_or(0, |q| q.saturating_mul(v));
    }
    finite_or_err(u64_to_f64(acc))
}

fn fact_of(args: &[Value]) -> Value {
    let [Value::Number(n)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(k) = to_u64_nonneg(*n) else {
        return Value::Error(FormulaError::ValueError);
    };
    if k > 170 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut prod = 1.0_f64;
    for i in 2..=k {
        prod *= u64_to_f64(i);
    }
    finite_or_err(prod)
}

fn sumsq_of(args: &[Value]) -> Value {
    finite_or_err(numbers_of(args).iter().map(|x| x * x).sum())
}

fn finite_or_err(val: f64) -> Value {
    if val.is_finite() {
        Value::Number(val)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn to_i32(n: f64) -> Option<i32> {
    if n.is_finite() && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&n.trunc()) {
        // ALLOW: truncated finite float checked against i32 range.
        #[allow(clippy::cast_possible_truncation)]
        Some(n.trunc() as i32)
    } else {
        None
    }
}

fn to_u64_nonneg(n: f64) -> Option<u64> {
    if n.is_finite() && (0.0..=4_503_599_627_370_496.0).contains(&n.trunc()) {
        // ALLOW: truncated finite float checked inside [0, 2^52].
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(n.trunc() as u64)
    } else {
        None
    }
}

fn u64_to_f64(v: u64) -> f64 {
    // ALLOW: math results converted into spreadsheet Value::Number (f64).
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::{FormulaError, Value};

    #[test]
    fn financial_matches_excel() {
        if let Some(Value::Number(pmt)) = call(
            "PMT",
            &[
                Value::Number(0.05 / 12.0),
                Value::Number(12.0),
                Value::Number(1000.0),
            ],
        ) {
            assert!((pmt - (-85.6075)).abs() < 0.01);
        }
        assert_eq!(
            call(
                "SLN",
                &[
                    Value::Number(10_000.0),
                    Value::Number(1_000.0),
                    Value::Number(5.0)
                ]
            ),
            Some(Value::Number(1_800.0))
        );
    }

    #[test]
    fn math_and_rounding_match_excel() {
        assert_eq!(
            call("ROUNDUP", &[Value::Number(1.21), Value::Number(1.0)]),
            Some(Value::Number(1.3))
        );
        assert_eq!(
            call("ROUNDDOWN", &[Value::Number(1.29), Value::Number(1.0)]),
            Some(Value::Number(1.2))
        );
        assert_eq!(
            call("GCD", &[Value::Number(12.0), Value::Number(18.0)]),
            Some(Value::Number(6.0))
        );
        assert_eq!(
            call("LCM", &[Value::Number(4.0), Value::Number(6.0)]),
            Some(Value::Number(12.0))
        );
        assert_eq!(
            call("FACT", &[Value::Number(5.0)]),
            Some(Value::Number(120.0))
        );
        assert_eq!(
            call("FACT", &[Value::Number(200.0)]),
            Some(Value::Error(FormulaError::ValueError))
        );
        assert_eq!(
            call("SUMSQ", &[Value::Number(3.0), Value::Number(4.0)]),
            Some(Value::Number(25.0))
        );
        assert_eq!(
            call("LN", &[Value::Number(-1.0)]),
            Some(Value::Error(FormulaError::ValueError))
        );
        assert_eq!(
            call("SIGN", &[Value::Number(-7.0)]),
            Some(Value::Number(-1.0))
        );
    }
}
