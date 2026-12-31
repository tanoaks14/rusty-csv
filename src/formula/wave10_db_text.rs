//! Wave 10 byte-oriented text, URL, hyperlink, and sheet-info functions (+17):
//! `LENB`, `LEFTB`, `RIGHTB`, `MIDB`, `FINDB`, `SEARCHB`, `REPLACEB`,
//! `ENCODEURL`, `HYPERLINK`, `AREAS`, `ISREF`, `ISFORMULA`, `ISOMITTED`,
//! `SHEET`, `SHEETS`, `CELL`, `INFO`.

use std::fmt::Write as _;

use crate::domain::address::col_to_index;
use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::function::to_text;
use crate::formula::resolver::Resolver;

/// Intercept Wave 10 reference/info functions before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "AREAS" => Some(eval_areas(args)),
        "ISREF" => Some(Value::Bool(
            args.len() == 1 && matches!(args[0], Expr::Cell(_) | Expr::Range { .. }),
        )),
        "ISFORMULA" => Some(eval_isformula(args, resolver)),
        "ISOMITTED" => Some(Value::Bool(args.is_empty())),
        "SHEET" | "SHEETS" => Some(Value::Number(1.0)),
        "CELL" => Some(eval_cell(args, resolver)),
        "INFO" => Some(eval_info(args, resolver)),
        _ => None,
    }
}

/// Dispatch Wave 10 byte-oriented text, URL encoding, and hyperlink functions.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "LENB" => Some(eval_lenb(args)),
        "LEFTB" => Some(eval_leftb(args)),
        "RIGHTB" => Some(eval_rightb(args)),
        "MIDB" => Some(eval_midb(args)),
        "FINDB" => Some(eval_findb(args, true)),
        "SEARCHB" => Some(eval_findb(args, false)),
        "REPLACEB" => Some(eval_replaceb(args)),
        "ENCODEURL" => Some(eval_encodeurl(args)),
        "HYPERLINK" => Some(eval_hyperlink(args)),
        _ => None,
    }
}

fn eval_areas(args: &[Expr]) -> Value {
    if args.is_empty() {
        Value::Error(FormulaError::ValueError)
    } else {
        Value::Number(f64::from(u32::try_from(args.len()).unwrap_or(u32::MAX)))
    }
}

fn eval_isformula(args: &[Expr], resolver: &dyn Resolver) -> Value {
    match args {
        [Expr::Cell(c)] => Value::Bool(resolver.is_formula(c)),
        [_] => Value::Bool(false),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_cell(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let Some(info_e) = args.first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(kind) = to_text(&eval_with(info_e, resolver)).map(|s| s.to_ascii_lowercase()) else {
        return Value::Error(FormulaError::ValueError);
    };
    let cell = match args.get(1) {
        Some(Expr::Cell(c)) => Some(c),
        Some(Expr::Range { start, .. }) => Some(start),
        None => None,
        _ => return Value::Error(FormulaError::ValueError),
    };
    match kind.as_str() {
        "address" => cell.map_or(Value::Text("$A$1".to_owned()), |c| {
            Value::Text(format!("${}${}", c.column, c.row))
        }),
        "col" => cell
            .and_then(|c| col_to_index(&c.column))
            .map_or(Value::Number(1.0), |i| {
                Value::Number(f64::from(u32::try_from(i + 1).unwrap_or(u32::MAX)))
            }),
        "row" => cell.map_or(Value::Number(1.0), |c| Value::Number(f64::from(c.row))),
        "width" => Value::Number(12.0),
        "contents" => cell
            .and_then(|c| resolver.resolve(c))
            .unwrap_or(Value::Text(String::new())),
        "type" => match cell.and_then(|c| resolver.resolve(c)) {
            None => Value::Text("b".to_owned()),
            Some(Value::Text(_)) => Value::Text("l".to_owned()),
            Some(_) => Value::Text("v".to_owned()),
        },
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn eval_info(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [kind_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(kind) = to_text(&eval_with(kind_e, resolver)).map(|s| s.to_ascii_lowercase()) else {
        return Value::Error(FormulaError::ValueError);
    };
    match kind.as_str() {
        "system" => Value::Text(std::env::consts::OS.to_owned()),
        "osversion" => Value::Text(format!(
            "{}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )),
        "release" => Value::Text(env!("CARGO_PKG_VERSION").to_owned()),
        "recalc" => Value::Text("Automatic".to_owned()),
        "numfile" => Value::Number(1.0),
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn floor_char(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

fn to_usize(v: &Value) -> Option<usize> {
    match v {
        Value::Number(n) if n.is_finite() && *n >= 0.0 => {
            // ALLOW: non-negative finite byte offset clamped to u32::MAX.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Some((*n).min(f64::from(u32::MAX)) as usize)
        }
        _ => None,
    }
}

fn eval_lenb(args: &[Value]) -> Value {
    let [v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    to_text(v).map_or(Value::Error(FormulaError::ValueError), |s| {
        Value::Number(f64::from(u32::try_from(s.len()).unwrap_or(u32::MAX)))
    })
}

fn eval_leftb(args: &[Value]) -> Value {
    let Some(s) = args.first().and_then(to_text) else {
        return Value::Error(FormulaError::ValueError);
    };
    let n = args.get(1).map_or(Some(1), to_usize);
    let Some(count) = n else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Text(s[..floor_char(&s, count)].to_owned())
}

fn eval_rightb(args: &[Value]) -> Value {
    let Some(s) = args.first().and_then(to_text) else {
        return Value::Error(FormulaError::ValueError);
    };
    let n = args.get(1).map_or(Some(1), to_usize);
    let Some(count) = n else {
        return Value::Error(FormulaError::ValueError);
    };
    let start = ceil_char(&s, s.len().saturating_sub(count));
    Value::Text(s[start..].to_owned())
}

fn eval_midb(args: &[Value]) -> Value {
    let [text_v, start_v, len_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(s), Some(start_1), Some(len)) = (to_text(text_v), to_usize(start_v), to_usize(len_v))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    if start_1 == 0 {
        return Value::Error(FormulaError::ValueError);
    }
    let start = floor_char(&s, start_1 - 1);
    let end = floor_char(&s, start.saturating_add(len));
    Value::Text(s[start..end].to_owned())
}

fn eval_findb(args: &[Value], case_sensitive: bool) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Some(needle), Some(hay)) = (to_text(&args[0]), to_text(&args[1])) else {
        return Value::Error(FormulaError::ValueError);
    };
    let start_1 = args.get(2).map_or(Some(1), to_usize).unwrap_or(0);
    if start_1 == 0 || start_1 > hay.len() + 1 {
        return Value::Error(FormulaError::ValueError);
    }
    let offset = floor_char(&hay, start_1 - 1);
    let tail = &hay[offset..];
    let pos = if case_sensitive {
        tail.find(&needle)
    } else {
        tail.to_lowercase().find(&needle.to_lowercase())
    };
    pos.map_or(Value::Error(FormulaError::ValueError), |p| {
        Value::Number(f64::from(u32::try_from(offset + p + 1).unwrap_or(u32::MAX)))
    })
}

fn eval_replaceb(args: &[Value]) -> Value {
    let [old_v, start_v, count_v, new_v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(old), Some(start_1), Some(count), Some(new_t)) = (
        to_text(old_v),
        to_usize(start_v),
        to_usize(count_v),
        to_text(new_v),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if start_1 == 0 {
        return Value::Error(FormulaError::ValueError);
    }
    let start = floor_char(&old, start_1 - 1);
    let end = ceil_char(&old, start.saturating_add(count));
    Value::Text(format!("{}{}{}", &old[..start], new_t, &old[end..]))
}

fn eval_encodeurl(args: &[Value]) -> Value {
    let [v] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(s) = to_text(v) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    Value::Text(out)
}

fn eval_hyperlink(args: &[Value]) -> Value {
    match args {
        [url] => to_text(url).map_or(Value::Error(FormulaError::ValueError), Value::Text),
        [_, label] => to_text(label).map_or(Value::Error(FormulaError::ValueError), Value::Text),
        _ => Value::Error(FormulaError::ValueError),
    }
}
