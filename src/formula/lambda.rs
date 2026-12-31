//! Excel 365 functional helpers: `MAP`, `REDUCE`, `SCAN`, and `BYROW`.
//!
//! Uses `LAMBDA(param, body)` expressions bound through `meta_fns`'s scoped
//! variable resolver (zero `domain::formula::Expr` changes).

use std::collections::HashMap;

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::cond_agg::resolve_range_slots;
use crate::formula::evaluator::eval_with;
use crate::formula::meta_fns::{LET_PREFIX, LetResolver, eval_scoped};
use crate::formula::resolver::Resolver;

/// Intercept `MAP`, `REDUCE`, `SCAN`, and `BYROW`.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "MAP" | "BYROW" => Some(eval_map(args, resolver)),
        "REDUCE" => Some(eval_reduce(args, resolver)),
        "SCAN" => Some(eval_scan(args, resolver)),
        _ => None,
    }
}

fn eval_map(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [range_expr, lam_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((params, body)) = unpack_lambda(lam_expr) else {
        return Value::Error(FormulaError::ValueError);
    };
    if params.len() != 1 {
        return Value::Error(FormulaError::ValueError);
    }
    let items = match collect_items(range_expr, resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let mut vars = HashMap::new();
        vars.insert(params[0].clone(), item);
        let scope = LetResolver {
            parent: resolver,
            vars,
        };
        out.push(eval_scoped(body, &scope));
    }
    Value::Array(out)
}

fn eval_reduce(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [init_expr, range_expr, lam_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((params, body)) = unpack_lambda(lam_expr) else {
        return Value::Error(FormulaError::ValueError);
    };
    if params.len() != 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut acc = eval_with(init_expr, resolver);
    let items = match collect_items(range_expr, resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    for item in items {
        let mut vars = HashMap::new();
        vars.insert(params[0].clone(), acc);
        vars.insert(params[1].clone(), item);
        let scope = LetResolver {
            parent: resolver,
            vars,
        };
        acc = eval_scoped(body, &scope);
    }
    acc
}

fn eval_scan(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [init_expr, range_expr, lam_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((params, body)) = unpack_lambda(lam_expr) else {
        return Value::Error(FormulaError::ValueError);
    };
    if params.len() != 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut acc = eval_with(init_expr, resolver);
    let items = match collect_items(range_expr, resolver) {
        Ok(v) => v,
        Err(e) => return Value::Error(e),
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let mut vars = HashMap::new();
        vars.insert(params[0].clone(), acc);
        vars.insert(params[1].clone(), item);
        let scope = LetResolver {
            parent: resolver,
            vars,
        };
        acc = eval_scoped(body, &scope);
        out.push(acc.clone());
    }
    Value::Array(out)
}

fn unpack_lambda(expr: &Expr) -> Option<(Vec<String>, &Expr)> {
    let Expr::Call { name, args } = expr else {
        return None;
    };
    if name != "LAMBDA" || args.len() < 2 {
        return None;
    }
    let mut params = Vec::with_capacity(args.len() - 1);
    for param in &args[..args.len() - 1] {
        let Expr::Call { name: pn, args: ea } = param else {
            return None;
        };
        if !ea.is_empty() || !pn.starts_with(LET_PREFIX) {
            return None;
        }
        params.push(pn.clone());
    }
    Some((params, &args[args.len() - 1]))
}

fn collect_items(expr: &Expr, resolver: &dyn Resolver) -> Result<Vec<Value>, FormulaError> {
    if matches!(expr, Expr::Range { .. }) {
        let slots = resolve_range_slots(expr, resolver)?;
        return Ok(slots.into_iter().flatten().collect());
    }
    match eval_with(expr, resolver) {
        Value::Array(items) => Ok(items),
        Value::Error(e) => Err(e),
        other => Ok(vec![other]),
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_formula;

    #[test]
    fn evaluates_map_reduce_and_scan_with_lambda() -> AppResult<()> {
        let mut s = Sheet::new(vec!["n".into()], vec![]);
        s.set_input("A1", "1")?;
        s.set_input("A2", "2")?;
        s.set_input("A3", "3")?;
        assert_eq!(
            eval_sheet_formula(&s, "=SUM(MAP(A1:A3, LAMBDA(x, x * 10)))")?,
            Value::Number(60.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=REDUCE(0, A1:A3, LAMBDA(acc, x, acc + x * x))")?,
            Value::Number(14.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=INDEX(SCAN(0, A1:A3, LAMBDA(acc, x, acc + x)), 3)")?,
            Value::Number(6.0)
        );
        Ok(())
    }
}
