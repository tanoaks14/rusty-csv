//! Built-in worksheet functions (Wave 1 aggregates + text functions).
//!
//! Functions receive their arguments already flattened by the evaluator into
//! resolved [`Value`]s: numbers, booleans, and text from ranges and scalar
//! arguments, while unresolvable cells are skipped and errors propagate before
//! dispatch. Aggregates consume only the numbers (Excel ignores non-numeric
//! arguments); text functions render their arguments to text. Unknown names
//! yield `None`, which the evaluator surfaces as `#NAME?`.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::builtins;

/// Evaluate the function call `name` over the flattened `args`.
///
/// Empty argument lists follow Excel semantics: `SUM`/`MIN`/`MAX`/`COUNT`
/// yield `0`, while `AVERAGE` yields `#DIV/0!`.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "SUM" | "MIN" | "MAX" | "COUNT" | "AVERAGE" => Some(aggregate(name, args)),
        "LEN" => Some(unary_text(args, len_of)),
        "UPPER" => Some(unary_text(args, upper_of)),
        "LOWER" => Some(unary_text(args, lower_of)),
        "TRIM" => Some(unary_text(args, trim_of)),
        "CONCAT" => Some(concat_of(args)),
        "AND" => Some(fold_logic(args, true, |acc, b| acc && b)),
        "OR" => Some(fold_logic(args, false, |acc, b| acc || b)),
        "NOT" => Some(not_of(args)),
        _ => builtins::call(name, args)
            .or_else(|| crate::formula::wave2::call(name, args))
            .or_else(|| crate::formula::wave2_math_fin::call(name, args))
            .or_else(|| crate::formula::wave3_math::call(name, args))
            .or_else(|| crate::formula::wave3_stats::call(name, args))
            .or_else(|| crate::formula::wave3_text_date::call(name, args))
            .or_else(|| crate::formula::wave3_fin_logic::call(name, args))
            .or_else(|| crate::formula::wave4_compat::call(name, args))
            .or_else(|| crate::formula::wave5_misc::call(name, args))
            .or_else(|| crate::formula::wave6_dist::call(name, args))
            .or_else(|| crate::formula::wave7_base::call(name, args))
            .or_else(|| crate::formula::wave7_complex::call(name, args))
            .or_else(|| crate::formula::wave7_math::call(name, args))
            .or_else(|| crate::formula::wave8_fin::call(name, args))
            .or_else(|| crate::formula::wave9_math::call(name, args))
            .or_else(|| crate::formula::wave9_stat_inv::call(name, args))
            .or_else(|| crate::formula::wave9_365::call(name, args))
            .or_else(|| crate::formula::wave10_compat::call(name, args))
            .or_else(|| crate::formula::wave10_eng::call(name, args))
            .or_else(|| crate::formula::wave10_fin::call(name, args))
            .or_else(|| crate::formula::wave10_db_text::call(name, args)),
    }
}

/// Coerce booleans and numbers to logical truth; text/dates are skipped in
/// variadic `AND`/`OR`. Returns `#VALUE!` when no logical value is present.
fn fold_logic(args: &[Value], init: bool, op: fn(bool, bool) -> bool) -> Value {
    let mut acc = init;
    let mut seen = false;
    for arg in args {
        let flag = match arg {
            Value::Bool(b) => *b,
            Value::Number(n) => *n != 0.0,
            _ => continue,
        };
        acc = op(acc, flag);
        seen = true;
    }
    if seen {
        Value::Bool(acc)
    } else {
        Value::Error(FormulaError::ValueError)
    }
}

fn not_of(args: &[Value]) -> Value {
    match args {
        [Value::Bool(b)] => Value::Bool(!b),
        [Value::Number(n)] => Value::Bool(*n == 0.0),
        _ => Value::Error(FormulaError::ValueError),
    }
}

/// Dispatch an aggregate over the numeric subset of `args`.
fn aggregate(name: &str, args: &[Value]) -> Value {
    let nums = numbers_of(args);
    match name {
        "SUM" => Value::Number(sum_of(&nums)),
        "MIN" => Value::Number(min_of(&nums)),
        "MAX" => Value::Number(max_of(&nums)),
        "COUNT" => Value::Number(count_of(&nums)),
        "AVERAGE" => average_of(&nums),
        // Unreachable: `call` only routes the five aggregate names here.
        _ => Value::Error(FormulaError::NameError),
    }
}

/// The numeric subset of `args` (Excel aggregates ignore text and booleans).
pub(crate) fn numbers_of(args: &[Value]) -> Vec<f64> {
    args.iter()
        .filter_map(|value| match value {
            Value::Number(n) => Some(*n),
            _ => None,
        })
        .collect()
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

/// Apply the single-argument text function `f` to the text rendering of
/// `args`. Zero or multiple arguments yield `#VALUE!` (these are scalar).
fn unary_text(args: &[Value], f: fn(&str) -> Value) -> Value {
    match args {
        [one] => match to_text(one) {
            Some(text) => f(&text),
            None => Value::Error(FormulaError::ValueError),
        },
        _ => Value::Error(FormulaError::ValueError),
    }
}

/// Render `value` as the text a text function consumes. Numbers use Rust's
/// default display formatting (Excel's number-to-text formatting is deferred);
/// booleans render as `TRUE`/`FALSE`. Dates have no rendering yet (date
/// formatting belongs to the UI phase), and errors never reach here (the
/// evaluator propagates them first), so those map to `None`.
pub(crate) fn to_text(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Bool(true) => Some("TRUE".to_owned()),
        Value::Bool(false) => Some("FALSE".to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Date(_) | Value::Array(_) | Value::Error(_) => None,
    }
}

fn len_of(text: &str) -> Value {
    // Excel's LEN counts characters, not bytes.
    let chars = text.chars().count();
    // `usize as f64` would trip `cast_precision_loss`; route through `u32`.
    Value::Number(f64::from(u32::try_from(chars).unwrap_or(u32::MAX)))
}

fn upper_of(text: &str) -> Value {
    Value::Text(text.to_uppercase())
}

fn lower_of(text: &str) -> Value {
    Value::Text(text.to_lowercase())
}

/// Excel's TRIM: strip leading/trailing whitespace and collapse internal runs
/// of whitespace to single spaces.
fn trim_of(text: &str) -> Value {
    Value::Text(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// CONCAT: render every argument to text and join with no separator.
fn concat_of(args: &[Value]) -> Value {
    let mut joined = String::new();
    for arg in args {
        match to_text(arg) {
            Some(text) => joined.push_str(&text),
            None => return Value::Error(FormulaError::ValueError),
        }
    }
    Value::Text(joined)
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::{FormulaError, Value};

    /// Wrap numbers as `Value::Number` arguments.
    fn nums(values: &[f64]) -> Vec<Value> {
        values.iter().map(|v| Value::Number(*v)).collect()
    }

    #[test]
    fn sums_numbers() {
        assert_eq!(
            call("SUM", &nums(&[1.0, 2.0, 3.0])),
            Some(Value::Number(6.0))
        );
    }

    #[test]
    fn min_and_max() {
        assert_eq!(
            call("MIN", &nums(&[3.0, -1.0, 2.0])),
            Some(Value::Number(-1.0))
        );
        assert_eq!(
            call("MAX", &nums(&[3.0, -1.0, 2.0])),
            Some(Value::Number(3.0))
        );
    }

    #[test]
    fn counts_numbers() {
        assert_eq!(
            call("COUNT", &nums(&[1.0, 2.0, 3.0])),
            Some(Value::Number(3.0))
        );
    }

    #[test]
    fn averages_numbers() {
        assert_eq!(
            call("AVERAGE", &nums(&[1.0, 2.0, 3.0, 4.0])),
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
    fn aggregates_ignore_text_and_bool() {
        assert_eq!(
            call("SUM", &[Value::Text("a".to_owned()), Value::Number(2.0)]),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call("COUNT", &[Value::Bool(true), Value::Number(2.0)]),
            Some(Value::Number(1.0))
        );
    }

    #[test]
    fn len_counts_characters() {
        assert_eq!(
            call("LEN", &[Value::Text("hello".to_owned())]),
            Some(Value::Number(5.0))
        );
    }

    #[test]
    fn upper_and_lower() {
        assert_eq!(
            call("UPPER", &[Value::Text("hello".to_owned())]),
            Some(Value::Text("HELLO".to_owned()))
        );
        assert_eq!(
            call("LOWER", &[Value::Text("HeLLo".to_owned())]),
            Some(Value::Text("hello".to_owned()))
        );
    }

    #[test]
    fn trim_collapses_whitespace() {
        assert_eq!(
            call("TRIM", &[Value::Text("  a  b  ".to_owned())]),
            Some(Value::Text("a b".to_owned()))
        );
    }

    #[test]
    fn concat_renders_and_joins() {
        assert_eq!(
            call(
                "CONCAT",
                &[
                    Value::Text("a".to_owned()),
                    Value::Number(1.0),
                    Value::Bool(true),
                ]
            ),
            Some(Value::Text("a1TRUE".to_owned()))
        );
    }

    #[test]
    fn concat_without_arguments_is_empty_text() {
        assert_eq!(call("CONCAT", &[]), Some(Value::Text(String::new())));
    }

    #[test]
    fn text_function_wrong_arity_is_value_error() {
        assert_eq!(
            call("LEN", &[]),
            Some(Value::Error(FormulaError::ValueError))
        );
        assert_eq!(
            call(
                "LEN",
                &[Value::Text("a".to_owned()), Value::Text("b".to_owned())]
            ),
            Some(Value::Error(FormulaError::ValueError))
        );
    }

    #[test]
    fn unknown_function_is_none() {
        assert_eq!(call("FOO", &nums(&[1.0])), None);
    }

    #[test]
    fn aggregates_skip_dates() {
        // Excel treats dates as numbers, but v1 aggregates are Number-only;
        // date serials are skipped rather than summed.
        assert_eq!(
            call("SUM", &[Value::Date(25_569.0), Value::Number(2.0)]),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call("COUNT", &[Value::Date(25_569.0)]),
            Some(Value::Number(0.0))
        );
    }

    #[test]
    fn date_in_text_function_is_value_error() {
        // Date-to-text formatting is deferred, so text functions reject dates.
        assert_eq!(
            call("LEN", &[Value::Date(25_569.0)]),
            Some(Value::Error(FormulaError::ValueError))
        );
    }

    #[test]
    fn logical_and_or_not() {
        assert_eq!(
            call("AND", &[Value::Bool(true), Value::Bool(true)]),
            Some(Value::Bool(true))
        );
        assert_eq!(
            call("AND", &[Value::Bool(true), Value::Number(0.0)]),
            Some(Value::Bool(false))
        );
        assert_eq!(
            call("OR", &[Value::Bool(false), Value::Number(2.0)]),
            Some(Value::Bool(true))
        );
        assert_eq!(
            call("OR", &[]),
            Some(Value::Error(FormulaError::ValueError))
        );
        assert_eq!(call("NOT", &[Value::Bool(false)]), Some(Value::Bool(true)));
        assert_eq!(call("NOT", &[Value::Number(0.0)]), Some(Value::Bool(true)));
        assert_eq!(
            call("NOT", &[Value::Bool(true), Value::Bool(false)]),
            Some(Value::Error(FormulaError::ValueError))
        );
    }
}
