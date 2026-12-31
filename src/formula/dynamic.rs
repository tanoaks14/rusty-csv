//! Dynamic-array functions (`UNIQUE`, `SORT`, `FILTER`) — completes Wave 1 (36/36).

use std::cmp::Ordering;

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::cond_agg::resolve_range_slots;
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Intercept `UNIQUE`, `SORT`, and `FILTER` before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "UNIQUE" => Some(eval_unique(args, resolver)),
        "SORT" => Some(eval_sort(args, resolver)),
        "FILTER" => Some(eval_filter(args, resolver)),
        _ => None,
    }
}

fn collect_values(expr: &Expr, resolver: &dyn Resolver) -> Result<Vec<Value>, FormulaError> {
    if let Expr::Range { .. } = expr {
        let slots = resolve_range_slots(expr, resolver)?;
        return Ok(slots.into_iter().flatten().collect());
    }
    match eval_with(expr, resolver) {
        Value::Array(items) => Ok(items),
        Value::Error(e) => Err(e),
        other => Ok(vec![other]),
    }
}

fn values_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => {
            x.total_cmp(y) == Ordering::Equal
        }
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    }
}

fn cmp_values(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => x.total_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        _ => Ordering::Equal,
    }
}

fn eval_unique(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arg] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let items = match collect_values(arg, resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let mut out: Vec<Value> = Vec::new();
    for item in items {
        if !out.iter().any(|seen| values_same(seen, &item)) {
            out.push(item);
        }
    }
    Value::Array(out)
}

fn eval_sort(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || args.len() > 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let ascending = if let Some(order_expr) = args.get(1) {
        match eval_with(order_expr, resolver) {
            Value::Number(n) if n < 0.0 => false,
            Value::Number(_) => true,
            Value::Error(e) => return Value::Error(e),
            _ => return Value::Error(FormulaError::ValueError),
        }
    } else {
        true
    };
    let mut items = match collect_values(&args[0], resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    items.sort_by(|a, b| {
        let ord = cmp_values(a, b);
        if ascending { ord } else { ord.reverse() }
    });
    Value::Array(items)
}

fn eval_filter(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() != 2 && args.len() != 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let (data, mask) = match (
        resolve_range_slots(&args[0], resolver),
        resolve_filter_mask(&args[1], resolver),
    ) {
        (Ok(d), Ok(m)) => (d, m),
        (Err(e), _) | (_, Err(e)) => return Value::Error(e),
    };
    if data.len() != mask.len() {
        return Value::Error(FormulaError::ValueError);
    }
    let mut out = Vec::new();
    for (item, flag) in data.into_iter().zip(mask) {
        let keep = matches!(
            flag,
            Some(Value::Bool(true) | Value::Number(_)) if !matches!(flag, Some(Value::Number(n)) if n == 0.0)
        );
        if keep && let Some(v) = item {
            out.push(v);
        }
    }
    if out.is_empty() {
        if let Some(fallback) = args.get(2) {
            eval_with(fallback, resolver)
        } else {
            Value::Error(FormulaError::NotAvailable)
        }
    } else {
        Value::Array(out)
    }
}

fn resolve_filter_mask(
    expr: &Expr,
    resolver: &dyn Resolver,
) -> Result<Vec<Option<Value>>, FormulaError> {
    if let Expr::Compare { op, lhs, rhs } = expr
        && matches!(lhs.as_ref(), Expr::Range { .. })
    {
        let left_slots = resolve_range_slots(lhs, resolver)?;
        let right_val = eval_with(rhs, resolver);
        let mut out = Vec::with_capacity(left_slots.len());
        for slot in left_slots {
            let keep = slot.is_some_and(|lv| compare_slot(&lv, &right_val, op));
            out.push(Some(Value::Bool(keep)));
        }
        return Ok(out);
    }
    resolve_range_slots(expr, resolver)
}

fn compare_slot(lv: &Value, rv: &Value, op: &crate::domain::formula::ComparisonOp) -> bool {
    use crate::domain::formula::ComparisonOp;
    let ord = match (lv, rv) {
        (Value::Number(a), Value::Number(b)) | (Value::Date(a), Value::Date(b)) => a.total_cmp(b),
        (Value::Text(a), Value::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => return false,
    };
    match op {
        ComparisonOp::Eq => ord == Ordering::Equal,
        ComparisonOp::NotEq => ord != Ordering::Equal,
        ComparisonOp::Lt => ord == Ordering::Less,
        ComparisonOp::Gt => ord == Ordering::Greater,
        ComparisonOp::Le => ord != Ordering::Greater,
        ComparisonOp::Ge => ord != Ordering::Less,
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::{FormulaError, Value};
    use crate::error::AppResult;
    use crate::formula::{MapResolver, evaluate_with};

    fn sample() -> AppResult<MapResolver> {
        let mut r = MapResolver::new();
        r.insert("A1", Value::Text("North".to_owned()))?;
        r.insert("A2", Value::Text("South".to_owned()))?;
        r.insert("A3", Value::Text("north".to_owned()))?;
        r.insert("B1", Value::Number(30.0))?;
        r.insert("B2", Value::Number(10.0))?;
        r.insert("B3", Value::Number(20.0))?;
        r.insert("C1", Value::Bool(true))?;
        r.insert("C2", Value::Bool(false))?;
        r.insert("C3", Value::Bool(true))?;
        Ok(r)
    }

    #[test]
    fn unique_sort_filter_compose_with_aggregates() -> AppResult<()> {
        let r = sample()?;
        assert_eq!(
            evaluate_with("UNIQUE(A1:A3)", &r)?,
            Value::Array(vec![
                Value::Text("North".to_owned()),
                Value::Text("South".to_owned()),
            ])
        );
        assert_eq!(
            evaluate_with("COUNTA(UNIQUE(A1:A3))", &r)?,
            Value::Number(2.0)
        );
        assert_eq!(
            evaluate_with("SORT(B1:B3, -1)", &r)?,
            Value::Array(vec![
                Value::Number(30.0),
                Value::Number(20.0),
                Value::Number(10.0),
            ])
        );
        assert_eq!(
            evaluate_with("SUM(FILTER(B1:B3, C1:C3))", &r)?,
            Value::Number(50.0)
        );
        assert_eq!(
            evaluate_with("FILTER(B1:B3, C2:C2)", &r)?,
            Value::Error(FormulaError::ValueError)
        );
        Ok(())
    }
}
