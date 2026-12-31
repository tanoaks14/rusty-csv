//! Lookup and reference functions (`MATCH`, `INDEX`, `XLOOKUP`, `VLOOKUP`).
//!
//! Intercepted in [`crate::formula::evaluator::eval_call`] before flattening
//! so lookup ranges, return ranges, and rectangular `VLOOKUP` tables keep
//! their structure and row alignment.

use std::cmp::Ordering;

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{CellRef, Expr, FormulaError, Value};
use crate::formula::cond_agg::resolve_range_slots;
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Dispatch `MATCH`, `INDEX`, `XLOOKUP`, or `VLOOKUP`. Returns `None` for other names.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "MATCH" => Some(eval_match(args, resolver)),
        "INDEX" => Some(eval_index(args, resolver)),
        "XLOOKUP" => Some(eval_xlookup(args, resolver)),
        "VLOOKUP" => Some(eval_vlookup(args, resolver)),
        _ => None,
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => {
            x.total_cmp(y) == Ordering::Equal
        }
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x.to_lowercase() == y.to_lowercase(),
        _ => false,
    }
}

fn find_exact(needle: &Value, haystack: &[Option<Value>]) -> Option<usize> {
    haystack
        .iter()
        .position(|slot| slot.as_ref().is_some_and(|v| values_equal(v, needle)))
}

fn to_1based_index(value: &Value) -> Option<usize> {
    match value {
        Value::Number(n) if n.is_finite() && *n >= 1.0 && *n <= 4_503_599_627_370_496.0 => {
            let trunc = n.trunc();
            // ALLOW: truncated finite float is explicitly range-checked to [1, 2^52].
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            usize::try_from(trunc as u64).ok()
        }
        _ => None,
    }
}

fn eval_match(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let haystack = match resolve_range_slots(&args[1], resolver) {
        Ok(r) => r,
        Err(e) => return Value::Error(e),
    };
    let Some(pos) = find_exact(&needle, &haystack) else {
        return Value::Error(FormulaError::NotAvailable);
    };
    Value::Number(f64::from(u32::try_from(pos + 1).unwrap_or(u32::MAX)))
}

fn eval_index(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [range_expr, row_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let range = if matches!(range_expr, Expr::Range { .. }) {
        match resolve_range_slots(range_expr, resolver) {
            Ok(r) => r,
            Err(e) => return Value::Error(e),
        }
    } else {
        match eval_with(range_expr, resolver) {
            Value::Array(items) => items.into_iter().map(Some).collect(),
            Value::Error(e) => return Value::Error(e),
            other => vec![Some(other)],
        }
    };
    let row_val = eval_with(row_expr, resolver);
    if let Value::Error(e) = row_val {
        return Value::Error(e);
    }
    let Some(row_1) = to_1based_index(&row_val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(slot) = range.get(row_1 - 1) else {
        return Value::Error(FormulaError::RefError);
    };
    slot.clone().unwrap_or_else(|| Value::Text(String::new()))
}

fn eval_xlookup(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 3 && args.len() != 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let (lookup, returns) = match (
        resolve_range_slots(&args[1], resolver),
        resolve_range_slots(&args[2], resolver),
    ) {
        (Ok(l), Ok(r)) => (l, r),
        (Err(e), _) | (_, Err(e)) => return Value::Error(e),
    };
    if lookup.len() != returns.len() {
        return Value::Error(FormulaError::ValueError);
    }
    if let Some(pos) = find_exact(&needle, &lookup) {
        return returns[pos]
            .clone()
            .unwrap_or_else(|| Value::Text(String::new()));
    }
    if let Some(fallback) = args.get(3) {
        eval_with(fallback, resolver)
    } else {
        Value::Error(FormulaError::NotAvailable)
    }
}

fn eval_vlookup(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 3 && args.len() != 4 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let Expr::Range { start, end } = &args[1] else {
        return Value::Error(FormulaError::ValueError);
    };
    let col_val = eval_with(&args[2], resolver);
    if let Value::Error(e) = col_val {
        return Value::Error(e);
    }
    let Some(col_offset_1) = to_1based_index(&col_val) else {
        return Value::Error(FormulaError::ValueError);
    };
    vlookup_table(&needle, start, end, col_offset_1, resolver)
}

fn vlookup_table(
    needle: &Value,
    start: &CellRef,
    end: &CellRef,
    col_offset_1: usize,
    resolver: &dyn Resolver,
) -> Value {
    let (Some(c1), Some(c2)) = (col_to_index(&start.column), col_to_index(&end.column)) else {
        return Value::Error(FormulaError::RefError);
    };
    let col_lo = c1.min(c2);
    let col_hi = c1.max(c2);
    let target_col = col_lo.saturating_add(col_offset_1 - 1);
    if target_col > col_hi {
        return Value::Error(FormulaError::RefError);
    }
    let row_lo = start.row.min(end.row);
    let row_hi = start.row.max(end.row);
    let mut key_ref = CellRef {
        column: index_to_col(col_lo),
        row: row_lo,
    };
    for row in row_lo..=row_hi {
        key_ref.row = row;
        if let Some(val) = resolver.resolve(&key_ref) {
            if let Value::Error(e) = val {
                return Value::Error(e);
            }
            if values_equal(&val, needle) {
                let target_ref = CellRef {
                    column: index_to_col(target_col),
                    row,
                };
                return resolver
                    .resolve(&target_ref)
                    .unwrap_or_else(|| Value::Text(String::new()));
            }
        }
    }
    Value::Error(FormulaError::NotAvailable)
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::{FormulaError, Value};
    use crate::error::AppResult;
    use crate::formula::{MapResolver, evaluate_with};

    fn sample() -> AppResult<MapResolver> {
        let mut r = MapResolver::new();
        r.insert("A1", Value::Text("sku-1".to_owned()))?;
        r.insert("A2", Value::Text("sku-2".to_owned()))?;
        r.insert("A3", Value::Text("sku-3".to_owned()))?;
        r.insert("B1", Value::Text("apple".to_owned()))?;
        r.insert("B2", Value::Text("banana".to_owned()))?;
        r.insert("B3", Value::Text("cherry".to_owned()))?;
        r.insert("C1", Value::Number(2.5))?;
        r.insert("C2", Value::Number(1.0))?;
        r.insert("C3", Value::Number(4.0))?;
        Ok(r)
    }

    #[test]
    fn match_index_xlookup_and_vlookup_work() -> AppResult<()> {
        let r = sample()?;
        assert_eq!(
            evaluate_with("MATCH(\"sku-2\", A1:A3, 0)", &r)?,
            Value::Number(2.0)
        );
        assert_eq!(
            evaluate_with("INDEX(B1:B3, 3)", &r)?,
            Value::Text("cherry".to_owned())
        );
        assert_eq!(
            evaluate_with("XLOOKUP(\"sku-3\", A1:A3, C1:C3)", &r)?,
            Value::Number(4.0)
        );
        assert_eq!(
            evaluate_with("XLOOKUP(\"missing\", A1:A3, C1:C3, 0)", &r)?,
            Value::Number(0.0)
        );
        assert_eq!(
            evaluate_with("XLOOKUP(\"missing\", A1:A3, C1:C3)", &r)?,
            Value::Error(FormulaError::NotAvailable)
        );
        assert_eq!(
            evaluate_with("VLOOKUP(\"sku-2\", A1:C3, 3, FALSE)", &r)?,
            Value::Number(1.0)
        );
        Ok(())
    }
}
