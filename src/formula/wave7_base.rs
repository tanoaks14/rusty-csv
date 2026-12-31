//! Wave 7 base-conversion functions (unlocked by the `v0.4.0` mixed-digit lexer fix):
//! `BIN2DEC`, `BIN2HEX`, `BIN2OCT`, `DEC2BIN`, `DEC2HEX`, `DEC2OCT`,
//! `HEX2BIN`, `HEX2DEC`, `HEX2OCT`, `OCT2BIN`, `OCT2DEC`, `OCT2HEX`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::to_text;

/// Dispatch all 12 Excel radix-conversion functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    let (src_radix, dst_radix) = match name {
        "BIN2DEC" => (2, 10),
        "BIN2HEX" => (2, 16),
        "BIN2OCT" => (2, 8),
        "DEC2BIN" => (10, 2),
        "DEC2HEX" => (10, 16),
        "DEC2OCT" => (10, 8),
        "HEX2BIN" => (16, 2),
        "HEX2DEC" => (16, 10),
        "HEX2OCT" => (16, 8),
        "OCT2BIN" => (8, 2),
        "OCT2DEC" => (8, 10),
        "OCT2HEX" => (8, 16),
        _ => return None,
    };
    Some(convert_base(args, src_radix, dst_radix))
}

fn convert_base(args: &[Value], src_radix: u32, dst_radix: u32) -> Value {
    let Some(raw) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(val) = parse_in_radix(raw, src_radix) else {
        return Value::Error(FormulaError::ValueError);
    };
    if dst_radix == 10 {
        // ALLOW: base-conversion values are bounded within +/- 2^39 (exact in f64).
        #[allow(clippy::cast_precision_loss)]
        return Value::Number(val as f64);
    }
    let places = match args.get(1) {
        Some(Value::Number(p)) if p.is_finite() && *p >= 1.0 && *p <= 10.0 => {
            // ALLOW: bounded to [1, 10].
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Some(p.trunc() as usize)
        }
        Some(_) => return Value::Error(FormulaError::ValueError),
        None => None,
    };
    let digits = format_in_radix(val, dst_radix);
    if let Some(width) = places {
        if val >= 0 && digits.len() > width {
            return Value::Error(FormulaError::ValueError);
        }
        if val >= 0 && digits.len() < width {
            return Value::Text(format!("{digits:0>width$}"));
        }
    }
    Value::Text(digits)
}

fn parse_in_radix(raw: &Value, radix: u32) -> Option<i64> {
    if radix == 10 {
        let Value::Number(n) = raw else {
            return to_text(raw)?.trim().parse::<i64>().ok();
        };
        if !n.is_finite() || n.abs() > 549_755_813_888.0 {
            return None;
        }
        // ALLOW: finite and bounded well within i64.
        #[allow(clippy::cast_possible_truncation)]
        return Some(n.trunc() as i64);
    }
    let s = to_text(raw)?.trim().to_ascii_uppercase();
    if s.is_empty() || s.len() > 10 {
        return None;
    }
    let unsigned = u64::from_str_radix(&s, radix).ok()?;
    let bits = match radix {
        2 => 10_u32,
        8 => 30_u32,
        16 => 40_u32,
        _ => return None,
    };
    let sign_bit = 1_u64 << (bits - 1);
    let mask = 1_u64 << bits;
    let signed = if s.len() == 10 && (unsigned & sign_bit) != 0 {
        i64::try_from(unsigned).ok()? - i64::try_from(mask).ok()?
    } else {
        i64::try_from(unsigned).ok()?
    };
    Some(signed)
}

fn format_in_radix(val: i64, radix: u32) -> String {
    let bits = match radix {
        2 => 10_u32,
        8 => 30_u32,
        16 => 40_u32,
        _ => return String::new(),
    };
    let unsigned = if val < 0 {
        let mask = 1_i64 << bits;
        u64::try_from(mask + val).unwrap_or(0)
    } else {
        u64::try_from(val).unwrap_or(0)
    };
    match radix {
        2 => format!("{unsigned:b}"),
        8 => format!("{unsigned:o}"),
        16 => format!("{unsigned:X}"),
        _ => String::new(),
    }
}
