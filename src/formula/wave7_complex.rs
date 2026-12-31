//! Wave 7 complex-number functions:
//! `COMPLEX`, `IMREAL`, `IMAGINARY`, `IMABS`, `IMARGUMENT`, `IMCONJUGATE`,
//! `IMSUM`, `IMSUB`, `IMPRODUCT`, `IMDIV`, `IMEXP`, `IMLN`, `IMSQRT`, `IMPOWER`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::to_text;

/// Dispatch all 14 Excel complex-number engineering functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "COMPLEX" => Some(eval_complex(args)),
        "IMREAL" => Some(unary_scalar(args, |re, _| re)),
        "IMAGINARY" => Some(unary_scalar(args, |_, im| im)),
        "IMABS" => Some(unary_scalar(args, f64::hypot)),
        "IMARGUMENT" => Some(unary_scalar(args, |re, im| im.atan2(re))),
        "IMCONJUGATE" => Some(unary_complex(args, |re, im| (re, -im))),
        "IMSUM" => Some(fold_complex(args, (0.0, 0.0), |(a, b), (c, d)| {
            (a + c, b + d)
        })),
        "IMSUB" => Some(binary_complex(args, |(a, b), (c, d)| Some((a - c, b - d)))),
        "IMPRODUCT" => Some(fold_complex(args, (1.0, 0.0), |(a, b), (c, d)| {
            (a * c - b * d, a * d + b * c)
        })),
        "IMDIV" => Some(binary_complex(args, |(a, b), (c, d)| {
            let den = c * c + d * d;
            if den == 0.0 {
                None
            } else {
                Some(((a * c + b * d) / den, (b * c - a * d) / den))
            }
        })),
        "IMEXP" => Some(unary_complex(args, |re, im| {
            let mag = re.exp();
            (mag * im.cos(), mag * im.sin())
        })),
        "IMLN" => Some(unary_complex(args, |re, im| {
            (re.hypot(im).ln(), im.atan2(re))
        })),
        "IMSQRT" => Some(unary_complex(args, |re, im| {
            let r = re.hypot(im).sqrt();
            let theta = im.atan2(re) / 2.0;
            (r * theta.cos(), r * theta.sin())
        })),
        "IMPOWER" => Some(eval_impower(args)),
        _ => None,
    }
}

fn eval_complex(args: &[Value]) -> Value {
    let (Some(Value::Number(re)), Some(Value::Number(im))) = (args.first(), args.get(1)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let suffix = match args.get(2) {
        Some(v) => match to_text(v) {
            Some(s) if s == "i" || s == "j" => s,
            _ => return Value::Error(FormulaError::ValueError),
        },
        None => "i".to_owned(),
    };
    Value::Text(fmt_complex(*re, *im, &suffix))
}

fn unary_scalar(args: &[Value], op: fn(f64, f64) -> f64) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, _)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number(op(re, im))
}

fn unary_complex(args: &[Value], op: fn(f64, f64) -> (f64, f64)) -> Value {
    let [val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (nr, ni) = op(re, im);
    Value::Text(fmt_complex(nr, ni, &sfx))
}

type Cpx = (f64, f64);

fn binary_complex(args: &[Value], op: fn(Cpx, Cpx) -> Option<Cpx>) -> Value {
    let [a_v, b_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some((ar, ai, sfx)), Some((br, bi, _))) = (parse_complex(a_v), parse_complex(b_v)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((nr, ni)) = op((ar, ai), (br, bi)) else {
        return Value::Error(FormulaError::DivByZero);
    };
    Value::Text(fmt_complex(nr, ni, &sfx))
}

fn fold_complex(args: &[Value], init: Cpx, op: fn(Cpx, Cpx) -> Cpx) -> Value {
    if args.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    let mut acc = init;
    let mut sfx = "i".to_owned();
    for val in args {
        let Some((re, im, s)) = parse_complex(val) else {
            return Value::Error(FormulaError::ValueError);
        };
        sfx = s;
        acc = op(acc, (re, im));
    }
    Value::Text(fmt_complex(acc.0, acc.1, &sfx))
}

fn eval_impower(args: &[Value]) -> Value {
    let [z_v, Value::Number(exp)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((re, im, sfx)) = parse_complex(z_v) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mag = re.hypot(im).powf(*exp);
    let ang = im.atan2(re) * exp;
    Value::Text(fmt_complex(mag * ang.cos(), mag * ang.sin(), &sfx))
}

pub(crate) fn parse_complex(val: &Value) -> Option<(f64, f64, String)> {
    if let Value::Number(n) = val {
        return if n.is_finite() {
            Some((*n, 0.0, "i".to_owned()))
        } else {
            None
        };
    }
    let raw = to_text(val)?.trim().replace(' ', "");
    if raw.is_empty() {
        return None;
    }
    let sfx = if raw.ends_with('j') { "j" } else { "i" };
    if let Some(body) = raw.strip_suffix(sfx) {
        if body.is_empty() || body == "+" {
            return Some((0.0, 1.0, sfx.to_owned()));
        }
        if body == "-" {
            return Some((0.0, -1.0, sfx.to_owned()));
        }
        let split = body[1..].rfind(['+', '-']).map(|i| i + 1);
        if let Some(pos) = split {
            let re = body[..pos].parse::<f64>().ok().filter(|n| n.is_finite())?;
            let im_s = &body[pos..];
            let im = if im_s == "+" {
                1.0
            } else if im_s == "-" {
                -1.0
            } else {
                im_s.parse::<f64>().ok().filter(|n| n.is_finite())?
            };
            return Some((re, im, sfx.to_owned()));
        }
        let im = body.parse::<f64>().ok().filter(|n| n.is_finite())?;
        return Some((0.0, im, sfx.to_owned()));
    }
    let re = raw.parse::<f64>().ok().filter(|n| n.is_finite())?;
    Some((re, 0.0, "i".to_owned()))
}

fn fmt_num(n: f64) -> String {
    let clean = if n.abs() < 1e-12 {
        0.0
    } else if (n - n.round()).abs() < 1e-12 {
        n.round()
    } else {
        n
    };
    if clean.fract() == 0.0 && clean.abs() < 1e15 {
        format!("{clean:.0}")
    } else {
        format!("{clean}")
    }
}

pub(crate) fn fmt_complex(re: f64, im: f64, sfx: &str) -> String {
    let r = if re.abs() < 1e-12 { 0.0 } else { re };
    let i = if im.abs() < 1e-12 { 0.0 } else { im };
    if i == 0.0 {
        return fmt_num(r);
    }
    let im_part = if (i.abs() - 1.0).abs() == 0.0 {
        sfx.to_owned()
    } else {
        format!("{}{sfx}", fmt_num(i.abs()))
    };
    if r == 0.0 {
        if i < 0.0 {
            format!("-{im_part}")
        } else {
            im_part
        }
    } else if i < 0.0 {
        format!("{}-{im_part}", fmt_num(r))
    } else {
        format!("{}+{im_part}", fmt_num(r))
    }
}
