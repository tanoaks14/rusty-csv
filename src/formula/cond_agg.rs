//! Conditional aggregate functions (`COUNTIF`, `SUMIF`, `AVERAGEIF`).
//!
//! Intercepted in [`crate::formula::evaluator::eval_call`] before flattening
//! so parallel ranges keep exact row alignment.

use std::cmp::Ordering;

use crate::domain::formula::{CellRef, Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Dispatch `COUNTIF`, `SUMIF`, `AVERAGEIF`, `COUNTIFS`, or `SUMIFS`.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "COUNTIF" => Some(eval_countif(args, resolver)),
        "SUMIF" => Some(eval_sumif(args, resolver)),
        "AVERAGEIF" => Some(eval_averageif(args, resolver)),
        "COUNTIFS" => Some(eval_countifs(args, resolver)),
        "SUMIFS" => Some(eval_sumifs(args, resolver)),
        _ => None,
    }
}

/// Resolve a same-column range or single cell while preserving row slots.
/// Empty/unresolvable slots are `None`; errors propagate immediately.
pub(crate) fn resolve_range_slots(
    expr: &Expr,
    resolver: &dyn Resolver,
) -> Result<Vec<Option<Value>>, FormulaError> {
    match expr {
        Expr::Range { start, end } => {
            if start.column != end.column {
                return Err(FormulaError::RefError);
            }
            let lo = start.row.min(end.row);
            let hi = start.row.max(end.row);
            let mut out = Vec::with_capacity(usize::try_from(hi - lo + 1).unwrap_or(0));
            let mut reference = CellRef {
                column: start.column.clone(),
                row: lo,
            };
            for row in lo..=hi {
                reference.row = row;
                match resolver.resolve(&reference) {
                    Some(Value::Error(e)) => return Err(e),
                    other => out.push(other),
                }
            }
            Ok(out)
        }
        Expr::Cell(reference) => match resolver.resolve(reference) {
            Some(Value::Error(e)) => Err(e),
            other => Ok(vec![other]),
        },
        _ => Err(FormulaError::ValueError),
    }
}

/// Test whether a cell value matches an Excel criteria value (literal or
/// string comparison such as `">=10"`, `"<>foo"`, `"apple"`).
pub(crate) fn matches_criteria(cell: Option<&Value>, criteria: &Value) -> bool {
    let Some(val) = cell else {
        return false;
    };
    match criteria {
        Value::Number(target) => {
            matches!(val, Value::Number(n) if n.total_cmp(target) == Ordering::Equal)
        }
        Value::Date(target) => {
            matches!(val, Value::Date(d) if d.total_cmp(target) == Ordering::Equal)
        }
        Value::Bool(target) => matches!(val, Value::Bool(b) if b == target),
        Value::Text(spec) => match_text_criteria(val, spec),
        Value::Error(_) | Value::Array(_) => false,
    }
}

fn match_text_criteria(val: &Value, spec: &str) -> bool {
    let (op, rest) = if let Some(r) = spec.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = spec.strip_prefix("<=") {
        ("<=", r)
    } else if let Some(r) = spec.strip_prefix("<>") {
        ("<>", r)
    } else if let Some(r) = spec.strip_prefix('>') {
        (">", r)
    } else if let Some(r) = spec.strip_prefix('<') {
        ("<", r)
    } else if let Some(r) = spec.strip_prefix('=') {
        ("=", r)
    } else {
        ("=", spec)
    };
    let rest_trim = rest.trim();
    let ord = match (val, rest_trim.parse::<f64>().ok().filter(|n| n.is_finite())) {
        (Value::Number(n), Some(target)) => n.total_cmp(&target),
        (Value::Text(text), _) => text.to_lowercase().cmp(&rest.to_lowercase()),
        _ => return false,
    };
    match op {
        "=" => ord == Ordering::Equal,
        "<>" => ord != Ordering::Equal,
        ">" => ord == Ordering::Greater,
        ">=" => ord != Ordering::Less,
        "<" => ord == Ordering::Less,
        "<=" => ord != Ordering::Greater,
        _ => false,
    }
}

fn eval_countif(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [range_expr, crit_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let range = match resolve_range_slots(range_expr, resolver) {
        Ok(r) => r,
        Err(e) => return Value::Error(e),
    };
    let criteria = eval_with(crit_expr, resolver);
    if let Value::Error(e) = criteria {
        return Value::Error(e);
    }
    let count = range
        .iter()
        .filter(|slot| matches_criteria(slot.as_ref(), &criteria))
        .count();
    Value::Number(f64::from(u32::try_from(count).unwrap_or(u32::MAX)))
}

fn eval_sumif(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let (sum, _count) = match sum_and_count_if(args, resolver) {
        Ok(pair) => pair,
        Err(e) => return Value::Error(e),
    };
    Value::Number(sum)
}

fn eval_averageif(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let (sum, count) = match sum_and_count_if(args, resolver) {
        Ok(pair) => pair,
        Err(e) => return Value::Error(e),
    };
    if count == 0 {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Number(sum / f64::from(u32::try_from(count).unwrap_or(u32::MAX)))
}

fn sum_and_count_if(args: &[Expr], resolver: &dyn Resolver) -> Result<(f64, usize), FormulaError> {
    let (range_expr, crit_expr, sum_expr) = match args {
        [r, c] => (r, c, None),
        [r, c, s] => (r, c, Some(s)),
        _ => return Err(FormulaError::ValueError),
    };
    let range = resolve_range_slots(range_expr, resolver)?;
    let criteria = eval_with(crit_expr, resolver);
    if let Value::Error(e) = criteria {
        return Err(e);
    }
    let values = match sum_expr {
        Some(expr) => resolve_range_slots(expr, resolver)?,
        None => range.clone(),
    };
    if values.len() != range.len() {
        return Err(FormulaError::ValueError);
    }
    let mut sum = 0.0_f64;
    let mut count = 0_usize;
    for (crit_slot, val_slot) in range.iter().zip(values.iter()) {
        if matches_criteria(crit_slot.as_ref(), &criteria)
            && let Some(Value::Number(n)) = val_slot
        {
            sum += n;
            count += 1;
        }
    }
    Ok((sum, count))
}

fn eval_countifs(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let mask = match build_criteria_mask(args, resolver) {
        Ok(m) => m,
        Err(e) => return Value::Error(e),
    };
    let count = mask.into_iter().filter(|&m| m).count();
    Value::Number(f64::from(u32::try_from(count).unwrap_or(u32::MAX)))
}

fn eval_sumifs(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let values = match resolve_range_slots(&args[0], resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let mask = match build_criteria_mask(&args[1..], resolver) {
        Ok(m) => m,
        Err(e) => return Value::Error(e),
    };
    if values.len() != mask.len() {
        return Value::Error(FormulaError::ValueError);
    }
    let mut sum = 0.0_f64;
    for (slot, &keep) in values.iter().zip(mask.iter()) {
        if keep && let Some(Value::Number(n)) = slot {
            sum += n;
        }
    }
    Value::Number(sum)
}

fn build_criteria_mask(pairs: &[Expr], resolver: &dyn Resolver) -> Result<Vec<bool>, FormulaError> {
    if pairs.is_empty() || !pairs.len().is_multiple_of(2) {
        return Err(FormulaError::ValueError);
    }
    let mut mask: Option<Vec<bool>> = None;
    for [range_expr, crit_expr] in pairs.as_chunks::<2>().0 {
        let range = resolve_range_slots(range_expr, resolver)?;
        let crit = eval_with(crit_expr, resolver);
        if let Value::Error(e) = crit {
            return Err(e);
        }
        match &mut mask {
            None => {
                mask = Some(
                    range
                        .iter()
                        .map(|slot| matches_criteria(slot.as_ref(), &crit))
                        .collect(),
                );
            }
            Some(existing) => {
                if existing.len() != range.len() {
                    return Err(FormulaError::ValueError);
                }
                for (flag, slot) in existing.iter_mut().zip(range.iter()) {
                    *flag = *flag && matches_criteria(slot.as_ref(), &crit);
                }
            }
        }
    }
    mask.ok_or(FormulaError::ValueError)
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::Value;
    use crate::error::AppResult;
    use crate::formula::{MapResolver, evaluate_with};

    fn sample() -> AppResult<MapResolver> {
        let mut r = MapResolver::new();
        r.insert("A1", Value::Text("apple".to_owned()))?;
        r.insert("A2", Value::Text("banana".to_owned()))?;
        r.insert("A3", Value::Text("Apple".to_owned()))?;
        r.insert("B1", Value::Number(10.0))?;
        r.insert("B2", Value::Number(20.0))?;
        r.insert("B3", Value::Number(30.0))?;
        Ok(r)
    }

    #[test]
    fn countif_sumif_averageif_work_over_parallel_ranges() -> AppResult<()> {
        let r = sample()?;
        assert_eq!(
            evaluate_with("COUNTIF(A1:A3, \"apple\")", &r)?,
            Value::Number(2.0)
        );
        assert_eq!(
            evaluate_with("SUMIF(A1:A3, \"apple\", B1:B3)", &r)?,
            Value::Number(40.0)
        );
        assert_eq!(
            evaluate_with("AVERAGEIF(B1:B3, \">=20\")", &r)?,
            Value::Number(25.0)
        );
        assert_eq!(
            evaluate_with("COUNTIF(B1:B3, \"<>20\")", &r)?,
            Value::Number(2.0)
        );
        assert_eq!(
            evaluate_with("COUNTIFS(A1:A3, \"apple\", B1:B3, \">15\")", &r)?,
            Value::Number(1.0)
        );
        assert_eq!(
            evaluate_with("SUMIFS(B1:B3, A1:A3, \"apple\", B1:B3, \">=10\")", &r)?,
            Value::Number(40.0)
        );
        Ok(())
    }
}
