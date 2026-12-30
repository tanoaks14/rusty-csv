//! Built-in worksheet functions (Wave 1 aggregates).
//!
//! Aggregates receive their arguments already flattened to numeric values by
//! the evaluator: numbers from ranges and scalar arguments, while booleans and
//! unresolvable cells are skipped (Excel ignores non-numeric arguments to
//! these functions). Unknown names yield `None`, which the evaluator surfaces
//! as `#NAME?`.

use crate::domain::formula::{FormulaError, Value};

/// Evaluate the function call `name` over the flattened numeric `args`.
///
/// Empty argument lists follow Excel semantics: `SUM`/`MIN`/`MAX`/`COUNT`
/// yield `0`, while `AVERAGE` yields `#DIV/0!`.
pub(crate) fn call(name: &str, args: &[f64]) -> Option<Value> {
    match name {
        "SUM" => Some(Value::Number(sum_of(args))),
        "MIN" => Some(Value::Number(min_of(args))),
        "MAX" => Some(Value::Number(max_of(args))),
        "COUNT" => Some(Value::Number(count_of(args))),
        "AVERAGE" => Some(average_of(args)),
        _ => None,
    }
}

fn sum_of(args: &[f64]) -> f64 {
    args.iter().copied().sum()
}

fn min_of(args: &[f64]) -> f64 {
    args.iter().copied().reduce(f64::min).unwrap_or(0.0)
}

fn max_of(args: &[f64]) -> f64 {
    args.iter().copied().reduce(f64::max).unwrap_or(0.0)
}

fn count_of(args: &[f64]) -> f64 {
    // Counts stay far below 2^53; `usize as f64` would trip
    // `cast_precision_loss`, so route through `u32` (which `f64` converts
    // from exactly). The saturating fallback is unreachable in practice.
    f64::from(u32::try_from(args.len()).unwrap_or(u32::MAX))
}

fn average_of(args: &[f64]) -> Value {
    if args.is_empty() {
        return Value::Error(FormulaError::DivByZero);
    }
    Value::Number(sum_of(args) / count_of(args))
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::{FormulaError, Value};

    #[test]
    fn sums_numbers() {
        assert_eq!(call("SUM", &[1.0, 2.0, 3.0]), Some(Value::Number(6.0)));
    }

    #[test]
    fn min_and_max() {
        assert_eq!(call("MIN", &[3.0, -1.0, 2.0]), Some(Value::Number(-1.0)));
        assert_eq!(call("MAX", &[3.0, -1.0, 2.0]), Some(Value::Number(3.0)));
    }

    #[test]
    fn counts_numbers() {
        assert_eq!(call("COUNT", &[1.0, 2.0, 3.0]), Some(Value::Number(3.0)));
    }

    #[test]
    fn averages_numbers() {
        assert_eq!(
            call("AVERAGE", &[1.0, 2.0, 3.0, 4.0]),
            Some(Value::Number(2.5))
        );
    }

    #[test]
    fn empty_arguments_follow_excel() {
        assert_eq!(call("SUM", &[]), Some(Value::Number(0.0)));
        assert_eq!(call("MIN", &[]), Some(Value::Number(0.0)));
        assert_eq!(call("MAX", &[]), Some(Value::Number(0.0)));
        assert_eq!(call("COUNT", &[]), Some(Value::Number(0.0)));
        assert_eq!(
            call("AVERAGE", &[]),
            Some(Value::Error(FormulaError::DivByZero))
        );
    }

    #[test]
    fn unknown_function_is_none() {
        assert_eq!(call("FOO", &[1.0]), None);
    }
}
