//! Wave 9 math, logic literals, bitwise shifts, precise rounding, combinatorics,
//! and complex trig/log functions (+18):
//! `TRUE`, `FALSE`, `CONCATENATE`, `BITLSHIFT`, `BITRSHIFT`,
//! `FLOOR.MATH`, `FLOOR.PRECISE`, `CEILING.PRECISE`, `ISO.CEILING`,
//! `COMBINA`, `PERMUTATIONA`,
//! `IMCOS`, `IMSIN`, `IMTAN`, `IMCOSH`, `IMSINH`, `IMLOG10`, `IMLOG2`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::to_text;
use crate::formula::wave6_cont::ln_gamma;
use crate::formula::wave7_complex::{fmt_complex, parse_complex};

const MAX_BIT_VAL: u64 = (1_u64 << 48) - 1;

/// Dispatch Wave 9 flattened math, logic, bitwise, and complex trig/log functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "TRUE" => Some(eval_bool_const(args, true)),
        "FALSE" => Some(eval_bool_const(args, false)),
        "CONCATENATE" => Some(eval_concatenate(args)),
        "BITLSHIFT" => Some(eval_bitshift(args, true)),
        "BITRSHIFT" => Some(eval_bitshift(args, false)),
        "FLOOR.MATH" => Some(eval_floor_math(args)),
        "FLOOR.PRECISE" => Some(eval_floor_precise(args)),
        "CEILING.PRECISE" | "ISO.CEILING" => Some(eval_ceil_precise(args)),
        "COMBINA" => Some(eval_combina(args)),
        "PERMUTATIONA" => Some(eval_permutationa(args)),
        "IMCOS" => Some(unary_cpx(args, cpx_cos)),
        "IMSIN" => Some(unary_cpx(args, cpx_sin)),
        "IMTAN" => Some(eval_imtan(args)),
        "IMCOSH" => Some(unary_cpx(args, cpx_cosh)),
        "IMSINH" => Some(unary_cpx(args, cpx_sinh)),
        "IMLOG10" => Some(eval_imlog(args, std::f64::consts::LN_10)),
        "IMLOG2" => Some(eval_imlog(args, std::f64::consts::LN_2)),
        _ => None,
    }
}

fn eval_bool_const(args: &[Value], val: bool) -> Value {
    if args.is_empty() {
        Value::Bool(val)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn eval_concatenate(args: &[Value]) -> Value {
    let mut out = String::new();
    for val in args {
        if let Some(s) = to_text(val) {
            out.push_str(&s);
        }
    }
    Value::Text(out)
}

fn to_bit_int(v: &Value) -> Option<u64> {
    let Value::Number(n) = v else {
        return None;
    };
    if !n.is_finite() || *n < 0.0 || n.fract() != 0.0 {
        return None;
    }
    // ALLOW: non-negative finite integer checked against MAX_BIT_VAL (2^48 - 1).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let out = *n as u64;
    (out <= MAX_BIT_VAL).then_some(out)
}

fn eval_bitshift(args: &[Value], is_left: bool) -> Value {
    let [num_v, Value::Number(shift_f)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(num) = to_bit_int(num_v) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !shift_f.is_finite() || shift_f.fract() != 0.0 || shift_f.abs() > 53.0 {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: bounded integer within [-53, 53].
    #[allow(clippy::cast_possible_truncation)]
    let shift = *shift_f as i32;
    let go_left = if shift >= 0 { is_left } else { !is_left };
    let mag = shift.unsigned_abs();
    let res = if go_left {
        if mag >= 48 {
            if num == 0 {
                0
            } else {
                return Value::Error(FormulaError::ValueError);
            }
        } else {
            let shifted = num.checked_shl(mag).unwrap_or(u64::MAX);
            if shifted > MAX_BIT_VAL {
                return Value::Error(FormulaError::ValueError);
            }
            shifted
        }
    } else if mag >= 64 {
        0
    } else {
        num >> mag
    };
    // ALLOW: res <= 2^48 - 1, exact in f64.
    #[allow(clippy::cast_precision_loss)]
    Value::Number(res as f64)
}

fn eval_floor_math(args: &[Value]) -> Value {
    let Some(Value::Number(num)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if !num.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let sig = match args.get(1) {
        Some(Value::Number(s)) if s.is_finite() => s.abs(),
        None => 1.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    if sig == 0.0 {
        return Value::Number(0.0);
    }
    let mode = match args.get(2) {
        Some(Value::Number(m)) if m.is_finite() => *m,
        None => 0.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    let out = if *num < 0.0 && mode != 0.0 {
        (num / sig).ceil() * sig
    } else {
        (num / sig).floor() * sig
    };
    Value::Number(out)
}

fn eval_floor_precise(args: &[Value]) -> Value {
    let Some(Value::Number(num)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if !num.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let sig = match args.get(1) {
        Some(Value::Number(s)) if s.is_finite() => s.abs(),
        None => 1.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    if sig == 0.0 {
        Value::Number(0.0)
    } else {
        Value::Number((num / sig).floor() * sig)
    }
}

fn eval_ceil_precise(args: &[Value]) -> Value {
    let Some(Value::Number(num)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if !num.is_finite() {
        return Value::Error(FormulaError::ValueError);
    }
    let sig = match args.get(1) {
        Some(Value::Number(s)) if s.is_finite() => s.abs(),
        None => 1.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    if sig == 0.0 {
        Value::Number(0.0)
    } else {
        Value::Number((num / sig).ceil() * sig)
    }
}

fn eval_combina(args: &[Value]) -> Value {
    let [Value::Number(nv), Value::Number(kv)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if !nv.is_finite() || !kv.is_finite() || *nv < 0.0 || *kv < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let n = nv.trunc();
    let k = kv.trunc();
    if k == 0.0 {
        return Value::Number(1.0);
    }
    if n == 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let top = n + k - 1.0;
    let res = (ln_gamma(top + 1.0) - ln_gamma(k + 1.0) - ln_gamma(n)).exp();
    Value::Number(res.round())
}

fn eval_permutationa(args: &[Value]) -> Value {
    let [Value::Number(nv), Value::Number(kv)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if !nv.is_finite() || !kv.is_finite() || *nv < 0.0 || *kv < 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let res = nv.trunc().powf(kv.trunc());
    if res.is_finite() {
        Value::Number(res)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

pub(crate) fn cpx_cos(re: f64, im: f64) -> (f64, f64) {
    (re.cos() * im.cosh(), -re.sin() * im.sinh())
}

pub(crate) fn cpx_sin(re: f64, im: f64) -> (f64, f64) {
    (re.sin() * im.cosh(), re.cos() * im.sinh())
}

pub(crate) fn cpx_cosh(re: f64, im: f64) -> (f64, f64) {
    (re.cosh() * im.cos(), re.sinh() * im.sin())
}

pub(crate) fn cpx_sinh(re: f64, im: f64) -> (f64, f64) {
    (re.sinh() * im.cos(), re.cosh() * im.sin())
}

fn unary_cpx(args: &[Value], op: fn(f64, f64) -> (f64, f64)) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (nr, ni) = op(re, im);
    Value::Text(fmt_complex(nr, ni, &sfx))
}

fn eval_imtan(args: &[Value]) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (sr, si) = cpx_sin(re, im);
    let (cr, ci) = cpx_cos(re, im);
    let den = cr * cr + ci * ci;
    if den == 0.0 {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Text(fmt_complex(
        (sr * cr + si * ci) / den,
        (si * cr - sr * ci) / den,
        &sfx,
    ))
}

fn eval_imlog(args: &[Value], ln_base: f64) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mag = re.hypot(im);
    if mag == 0.0 {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Text(fmt_complex(
        mag.ln() / ln_base,
        im.atan2(re) / ln_base,
        &sfx,
    ))
}
