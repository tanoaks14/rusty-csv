//! Wave 5 engineering and numeral functions: `CONVERT`, `ROMAN`, `ARABIC`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::to_text;

/// Dispatch `CONVERT`, `ROMAN`, and `ARABIC`.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "CONVERT" => Some(eval_convert(args)),
        "ROMAN" => Some(eval_roman(args)),
        "ARABIC" => Some(eval_arabic(args)),
        _ => None,
    }
}

fn eval_convert(args: &[Value]) -> Value {
    let [Value::Number(val), from_v, to_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(from), Some(to)) = (to_text(from_v), to_text(to_v)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if let Some(res) = convert_temp(*val, &from, &to) {
        return Value::Number(res);
    }
    if let (Some(f), Some(t)) = (length_to_m(&from), length_to_m(&to)) {
        return Value::Number(val * f / t);
    }
    if let (Some(f), Some(t)) = (mass_to_g(&from), mass_to_g(&to)) {
        return Value::Number(val * f / t);
    }
    Value::Error(FormulaError::NotAvailable)
}

fn length_to_m(unit: &str) -> Option<f64> {
    match unit {
        "m" => Some(1.0),
        "km" => Some(1000.0),
        "cm" => Some(0.01),
        "mm" => Some(0.001),
        "in" => Some(0.0254),
        "ft" => Some(0.3048),
        "yd" => Some(0.9144),
        "mi" => Some(1609.344),
        _ => None,
    }
}

fn mass_to_g(unit: &str) -> Option<f64> {
    match unit {
        "g" => Some(1.0),
        "kg" => Some(1000.0),
        "mg" => Some(0.001),
        "lbm" | "lb" => Some(453.592_37),
        "ozm" | "oz" => Some(28.349_523_125),
        _ => None,
    }
}

fn convert_temp(val: f64, from: &str, to: &str) -> Option<f64> {
    let celsius = match from {
        "C" => val,
        "F" => (val - 32.0) * 5.0 / 9.0,
        "K" => val - 273.15,
        _ => return None,
    };
    match to {
        "C" => Some(celsius),
        "F" => Some(celsius * 9.0 / 5.0 + 32.0),
        "K" => Some(celsius + 273.15),
        _ => None,
    }
}

fn eval_roman(args: &[Value]) -> Value {
    let Some(Value::Number(n)) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if !n.is_finite() || *n < 0.0 || *n > 3999.0 {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: checked to be finite and within [0, 3999].
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mut rem = n.trunc() as u32;
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (val, sym) in table {
        while rem >= val {
            out.push_str(sym);
            rem -= val;
        }
    }
    Value::Text(out)
}

fn eval_arabic(args: &[Value]) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(raw) = to_text(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let text = raw.trim().to_ascii_uppercase();
    let mut total: i64 = 0;
    let mut prev: i64 = 0;
    for ch in text.chars().rev() {
        let cur = match ch {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return Value::Error(FormulaError::ValueError),
        };
        if cur < prev {
            total -= cur;
        } else {
            total += cur;
            prev = cur;
        }
    }
    Value::Number(f64::from(i32::try_from(total).unwrap_or(0)))
}
