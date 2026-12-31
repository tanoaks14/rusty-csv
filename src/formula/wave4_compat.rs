//! Wave 4 Excel compatibility functions: `SUBTOTAL`, `AGGREGATE`, `RANK.AVG`,
//! `TRANSPOSE`, `HLOOKUP`, `IMPLICIT_AT` (`@`), and `SPILL_REF` (`#`).

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::cond_agg::resolve_range_slots;
use crate::formula::evaluator::eval_with;
use crate::formula::function::call as call_builtin;
use crate::formula::resolver::Resolver;

/// Intercept `IMPLICIT_AT` (`@`), `SPILL_REF` (`#`), and `TRANSPOSE`.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "IMPLICIT_AT" => Some(eval_implicit_at(args, resolver)),
        "SPILL_REF" => Some(eval_spill_ref(args, resolver)),
        "TRANSPOSE" => Some(eval_transpose(args, resolver)),
        _ => None,
    }
}

/// Dispatch flattened Wave 4 functions (`SUBTOTAL`, `AGGREGATE`, `RANK.AVG`).
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "SUBTOTAL" => Some(eval_subtotal(args)),
        "AGGREGATE" => Some(eval_aggregate(args)),
        "RANK.AVG" => Some(eval_rank_avg(args)),
        _ => None,
    }
}

fn eval_implicit_at(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [inner] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if matches!(inner, Expr::Range { .. }) {
        return match resolve_range_slots(inner, resolver) {
            Ok(slots) => slots
                .into_iter()
                .flatten()
                .next()
                .unwrap_or(Value::Error(FormulaError::ValueError)),
            Err(e) => Value::Error(e),
        };
    }
    match eval_with(inner, resolver) {
        Value::Array(items) => items
            .into_iter()
            .next()
            .unwrap_or(Value::Error(FormulaError::ValueError)),
        other => other,
    }
}

fn eval_spill_ref(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [inner] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    eval_with(inner, resolver)
}

fn eval_transpose(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [inner] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    if matches!(inner, Expr::Range { .. }) {
        return match resolve_range_slots(inner, resolver) {
            Ok(slots) => Value::Array(slots.into_iter().flatten().collect()),
            Err(e) => Value::Error(e),
        };
    }
    match eval_with(inner, resolver) {
        Value::Array(items) => Value::Array(items),
        other => Value::Array(vec![other]),
    }
}

fn eval_subtotal(args: &[Value]) -> Value {
    let Some((Value::Number(code), rest)) = args.split_first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let c = format!("{:.0}", code.trunc()).parse::<u32>().unwrap_or(0);
    let fn_name = match c {
        1 | 101 => "AVERAGE",
        2 | 102 => "COUNT",
        3 | 103 => "COUNTA",
        4 | 104 => "MAX",
        5 | 105 => "MIN",
        6 | 106 => "PRODUCT",
        7 | 107 => "STDEV",
        8 | 108 => "STDEVP",
        9 | 109 => "SUM",
        10 | 110 => "VAR",
        11 | 111 => "VARP",
        _ => return Value::Error(FormulaError::ValueError),
    };
    call_builtin(fn_name, rest).unwrap_or(Value::Error(FormulaError::ValueError))
}

fn eval_aggregate(args: &[Value]) -> Value {
    let Some((Value::Number(code), rest)) = args.split_first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((_, data)) = rest.split_first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let filtered: Vec<Value> = data
        .iter()
        .filter(|v| !matches!(v, Value::Error(_)))
        .cloned()
        .collect();
    let c = format!("{:.0}", code.trunc()).parse::<u32>().unwrap_or(0);
    let fn_name = match c {
        1 => "AVERAGE",
        2 => "COUNT",
        3 => "COUNTA",
        4 => "MAX",
        5 => "MIN",
        6 => "PRODUCT",
        7 => "STDEV",
        8 => "STDEVP",
        9 => "SUM",
        10 => "VAR",
        11 => "VARP",
        12 => "MEDIAN",
        13 => "MODE.SNGL",
        _ => return Value::Error(FormulaError::ValueError),
    };
    call_builtin(fn_name, &filtered).unwrap_or(Value::Error(FormulaError::ValueError))
}

fn eval_rank_avg(args: &[Value]) -> Value {
    let nums: Vec<f64> = args
        .iter()
        .filter_map(|v| match v {
            Value::Number(n) => Some(*n),
            _ => None,
        })
        .collect();
    let Some((&needle, rest)) = nums.split_first() else {
        return Value::Error(FormulaError::ValueError);
    };
    if rest.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    let greater = rest.iter().filter(|&&x| x > needle).count();
    let equal = rest.iter().filter(|&&x| (x - needle).abs() == 0.0).count();
    if equal == 0 {
        return Value::Error(FormulaError::NotAvailable);
    }
    let avg = len_f64(greater) + f64::midpoint(len_f64(equal), 1.0);
    Value::Number(avg)
}

fn len_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_formula;

    #[test]
    fn evaluates_subtotal_aggregate_at_hash_and_rank_avg() -> AppResult<()> {
        let mut s = Sheet::new(vec!["v".into()], vec![]);
        s.set_input("A1", "10")?;
        s.set_input("A2", "20")?;
        s.set_input("A3", "20")?;
        s.set_input("A4", "30")?;
        assert_eq!(
            eval_sheet_formula(&s, "=SUBTOTAL(9, A1:A4)")?,
            Value::Number(80.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=AGGREGATE(1, 6, A1:A4)")?,
            Value::Number(20.0)
        );
        assert_eq!(
            eval_sheet_formula(&s, "=RANK.AVG(20, A1:A4)")?,
            Value::Number(2.5)
        );
        assert_eq!(eval_sheet_formula(&s, "=@A1:A4")?, Value::Number(10.0));
        assert_eq!(eval_sheet_formula(&s, "=A1#")?, Value::Number(10.0));
        Ok(())
    }
}
