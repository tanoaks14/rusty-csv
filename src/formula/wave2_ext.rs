//! Wave-2 logical and information functions: `IFS`, `IFNA`, `SWITCH`, `XOR`,
//! `ISBLANK`, `ISNUMBER`, `ISTEXT`, `ISERROR`, and `ISNA`.

use std::cmp::Ordering;

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;

/// Intercept Wave-2 logical/info functions before standard argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "IFS" => Some(eval_ifs(args, resolver)),
        "IFNA" => Some(eval_ifna(args, resolver)),
        "SWITCH" => Some(eval_switch(args, resolver)),
        "XOR" => Some(eval_xor(args, resolver)),
        "ISBLANK" => Some(eval_isblank(args, resolver)),
        "ISNUMBER" => Some(eval_pred(args, resolver, |v| matches!(v, Value::Number(_)))),
        "ISTEXT" => Some(eval_pred(args, resolver, |v| matches!(v, Value::Text(_)))),
        "ISERROR" => Some(eval_pred(args, resolver, |v| matches!(v, Value::Error(_)))),
        "ISNA" => Some(eval_pred(args, resolver, |v| {
            matches!(v, Value::Error(FormulaError::NotAvailable))
        })),
        _ => None,
    }
}

fn eval_ifs(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() || !args.len().is_multiple_of(2) {
        return Value::Error(FormulaError::ValueError);
    }
    for [cond_expr, val_expr] in args.as_chunks::<2>().0 {
        match eval_with(cond_expr, resolver) {
            Value::Bool(true) => return eval_with(val_expr, resolver),
            Value::Number(n) if n != 0.0 => return eval_with(val_expr, resolver),
            Value::Bool(false) | Value::Number(_) => {}
            Value::Error(e) => return Value::Error(e),
            _ => return Value::Error(FormulaError::ValueError),
        }
    }
    Value::Error(FormulaError::NotAvailable)
}

fn eval_ifna(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [expr, fallback] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    match eval_with(expr, resolver) {
        Value::Error(FormulaError::NotAvailable) => eval_with(fallback, resolver),
        other => other,
    }
}

fn eval_switch(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.len() < 3 {
        return Value::Error(FormulaError::ValueError);
    }
    let needle = eval_with(&args[0], resolver);
    if let Value::Error(e) = needle {
        return Value::Error(e);
    }
    let rest = &args[1..];
    let (pairs, rem) = rest.as_chunks::<2>();
    for [case_expr, val_expr] in pairs {
        let candidate = eval_with(case_expr, resolver);
        if values_eq(&needle, &candidate) {
            return eval_with(val_expr, resolver);
        }
    }
    if let [default_expr] = rem {
        eval_with(default_expr, resolver)
    } else {
        Value::Error(FormulaError::NotAvailable)
    }
}

fn eval_xor(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let mut odd = false;
    let mut seen = false;
    for arg in args {
        let flag = match eval_with(arg, resolver) {
            Value::Bool(b) => b,
            Value::Number(n) => n != 0.0,
            Value::Error(e) => return Value::Error(e),
            _ => return Value::Error(FormulaError::ValueError),
        };
        if flag {
            odd = !odd;
        }
        seen = true;
    }
    if seen {
        Value::Bool(odd)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn eval_isblank(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arg] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if let Expr::Cell(reference) = arg {
        return match resolver.resolve(reference) {
            None => Value::Bool(true),
            Some(Value::Text(s)) if s.is_empty() => Value::Bool(true),
            Some(_) => Value::Bool(false),
        };
    }
    match eval_with(arg, resolver) {
        Value::Text(s) => Value::Bool(s.is_empty()),
        _ => Value::Bool(false),
    }
}

fn eval_pred(args: &[Expr], resolver: &dyn Resolver, pred: fn(&Value) -> bool) -> Value {
    let [arg] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let val = eval_with(arg, resolver);
    Value::Bool(pred(&val))
}

fn values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => {
            x.total_cmp(y) == Ordering::Equal
        }
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x.eq_ignore_ascii_case(y),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::Value;
    use crate::error::AppResult;
    use crate::formula::{MapResolver, evaluate_with};

    #[test]
    fn ifs_ifna_switch_xor_and_info_work() -> AppResult<()> {
        let mut r = MapResolver::new();
        r.insert("A1", Value::Number(75.0))?;
        assert_eq!(
            evaluate_with("IFS(A1>=90, \"A\", A1>=70, \"B\", TRUE, \"C\")", &r)?,
            Value::Text("B".to_owned())
        );
        assert_eq!(
            evaluate_with("SWITCH(2, 1, \"one\", 2, \"two\", \"other\")", &r)?,
            Value::Text("two".to_owned())
        );
        assert_eq!(
            evaluate_with("IFNA(XLOOKUP(\"x\", A1:A1, A1:A1), 0)", &r)?,
            Value::Number(0.0)
        );
        assert_eq!(evaluate_with("XOR(TRUE, FALSE)", &r)?, Value::Bool(true));
        assert_eq!(evaluate_with("ISNUMBER(A1)", &r)?, Value::Bool(true));
        assert_eq!(evaluate_with("ISBLANK(Z9)", &r)?, Value::Bool(true));
        assert_eq!(evaluate_with("ISERROR(1/0)", &r)?, Value::Bool(true));
        Ok(())
    }
}
