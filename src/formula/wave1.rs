//! Additional Wave-1 formula helpers: `TEXTJOIN`, `TEXT` (number/date formats),
//! and `Clock`-injected `TODAY`/`NOW`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::builtins::format_excel_date;
use crate::formula::evaluator::eval_with;
use crate::formula::function::to_text;
use crate::formula::resolver::Resolver;

/// Intercept `TODAY`, `NOW`, `TEXTJOIN`, and `TEXT` before standard flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "TODAY" => Some(eval_today(args, resolver)),
        "NOW" => Some(eval_now(args, resolver)),
        "TEXT" => Some(eval_text(args, resolver)),
        "TEXTJOIN" => Some(eval_textjoin(args, resolver)),
        _ => None,
    }
}

fn eval_today(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if !args.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    match resolver.now_serial() {
        Some(serial) => Value::Date(serial.floor()),
        None => Value::Error(FormulaError::ValueError),
    }
}

fn eval_now(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if !args.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    match resolver.now_serial() {
        Some(serial) => Value::Date(serial),
        None => Value::Error(FormulaError::ValueError),
    }
}

fn eval_text(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [val_expr, fmt_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let val = eval_with(val_expr, resolver);
    if let Value::Error(e) = val {
        return Value::Error(e);
    }
    let fmt_val = eval_with(fmt_expr, resolver);
    let Some(fmt) = to_text(&fmt_val) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Text(format_with_pattern(&val, &fmt))
}

fn eval_textjoin(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let delim_val = eval_with(&args[0], resolver);
    let Some(delim) = to_text(&delim_val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let ignore_empty = match eval_with(&args[1], resolver) {
        Value::Bool(b) => b,
        Value::Number(n) => n != 0.0,
        Value::Error(e) => return Value::Error(e),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let mut parts = Vec::new();
    for arg in &args[2..] {
        if let Err(e) = collect_text_parts(arg, resolver, ignore_empty, &mut parts) {
            return Value::Error(e);
        }
    }
    Value::Text(parts.join(&delim))
}

fn collect_text_parts(
    expr: &Expr,
    resolver: &dyn Resolver,
    ignore_empty: bool,
    out: &mut Vec<String>,
) -> Result<(), FormulaError> {
    if let Expr::Range { .. } = expr {
        let slots = crate::formula::cond_agg::resolve_range_slots(expr, resolver)?;
        for slot in slots {
            match slot {
                None if ignore_empty => {}
                None => out.push(String::new()),
                Some(v) => push_part(&v, ignore_empty, out)?,
            }
        }
        return Ok(());
    }
    let val = eval_with(expr, resolver);
    if let Value::Error(e) = val {
        return Err(e);
    }
    push_part(&val, ignore_empty, out)
}

fn push_part(val: &Value, ignore_empty: bool, out: &mut Vec<String>) -> Result<(), FormulaError> {
    let text = match val {
        Value::Date(s) => format_excel_date(*s).ok_or(FormulaError::ValueError)?,
        other => to_text(other).ok_or(FormulaError::ValueError)?,
    };
    if !(ignore_empty && text.is_empty()) {
        out.push(text);
    }
    Ok(())
}

/// Format a formula value using a practical subset of Excel format patterns.
pub(crate) fn format_with_pattern(val: &Value, pattern: &str) -> String {
    match val {
        Value::Date(serial) => format_date_pattern(*serial, pattern),
        Value::Number(n) => format_number_pattern(*n, pattern),
        other => to_text(other).unwrap_or_default(),
    }
}

fn format_date_pattern(serial: f64, pattern: &str) -> String {
    let Some(iso) = format_excel_date(serial) else {
        return format!("{serial}");
    };
    let upper = pattern.to_ascii_uppercase();
    if upper == "YYYY-MM-DD" {
        return iso;
    }
    let parts: Vec<&str> = iso.split('-').collect();
    if parts.len() == 3 {
        let (y, m, d) = (parts[0], parts[1], parts[2]);
        if upper == "MM/DD/YYYY" {
            return format!("{m}/{d}/{y}");
        }
        if upper == "DD/MM/YYYY" {
            return format!("{d}/{m}/{y}");
        }
    }
    iso
}

fn format_number_pattern(num: f64, pattern: &str) -> String {
    if !num.is_finite() {
        return format!("{num}");
    }
    let is_pct = pattern.ends_with('%');
    let clean = pattern.trim_end_matches('%');
    let use_commas = clean.contains(',');
    let decimals = clean.split_once('.').map_or(0, |(_, frac)| {
        frac.chars().filter(|c| *c == '0' || *c == '#').count()
    });
    let scaled = if is_pct { num * 100.0 } else { num };
    let raw = format!("{scaled:.decimals$}");
    let mut out = if use_commas { insert_commas(&raw) } else { raw };
    if is_pct {
        out.push('%');
    }
    out
}

fn insert_commas(num_str: &str) -> String {
    let (neg, rest) = num_str
        .strip_prefix('-')
        .map_or((false, num_str), |s| (true, s));
    let (int_part, frac_part) = rest.split_once('.').unwrap_or((rest, ""));
    let bytes = int_part.as_bytes();
    let mut out = String::with_capacity(num_str.len() + bytes.len() / 3);
    if neg {
        out.push('-');
    }
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    if !frac_part.is_empty() {
        out.push('.');
        out.push_str(frac_part);
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::{FormulaError, Value};
    use crate::error::AppResult;
    use crate::formula::{MapResolver, evaluate_with};

    #[test]
    fn textjoin_text_and_clock_work() -> AppResult<()> {
        let mut r = MapResolver::new();
        r.set_now_serial(46_022.5); // 2025-12-31 12:00
        r.insert("A1", Value::Text("red".to_owned()))?;
        r.insert("A2", Value::Text(String::new()))?;
        r.insert("A3", Value::Text("blue".to_owned()))?;

        assert_eq!(
            evaluate_with("TEXTJOIN(\", \", TRUE, A1:A3)", &r)?,
            Value::Text("red, blue".to_owned())
        );
        assert_eq!(
            evaluate_with("TEXTJOIN(\"-\", FALSE, A1:A3)", &r)?,
            Value::Text("red--blue".to_owned())
        );
        assert_eq!(
            evaluate_with("TEXT(1234.5, \"#,##0.00\")", &r)?,
            Value::Text("1,234.50".to_owned())
        );
        assert_eq!(
            evaluate_with("TEXT(0.256, \"0.0%\")", &r)?,
            Value::Text("25.6%".to_owned())
        );
        assert_eq!(evaluate_with("TODAY()", &r)?, Value::Date(46_022.0));
        assert_eq!(evaluate_with("NOW()", &r)?, Value::Date(46_022.5));
        assert_eq!(
            evaluate_with("TEXT(TODAY(), \"MM/DD/YYYY\")", &r)?,
            Value::Text("12/31/2025".to_owned())
        );
        assert_eq!(
            evaluate_with("TODAY()", &MapResolver::new())?,
            Value::Error(FormulaError::ValueError)
        );
        Ok(())
    }
}
