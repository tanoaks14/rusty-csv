//! Evaluate a parsed expression AST to a typed [`Value`].
//!
//! Runtime problems (division by zero, unresolvable cell references) propagate
//! as [`Value::Error`] up the expression tree; evaluation never panics.

use std::cmp::Ordering;

use crate::domain::formula::{BinaryOp, CellRef, ComparisonOp, Expr, FormulaError, Value};
use crate::formula::function;
use crate::formula::resolver::{NoResolver, Resolver};

/// Evaluate `expr` with no cell-resolution context (every cell is `#REF!`).
pub(crate) fn eval(expr: &Expr) -> Value {
    eval_with(expr, &NoResolver)
}

/// Evaluate `expr`, resolving cell references through `resolver`.
pub(crate) fn eval_with(expr: &Expr, resolver: &dyn Resolver) -> Value {
    match expr {
        Expr::Number(n) => Value::Number(*n),
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Text(text) => Value::Text(text.clone()),
        Expr::Cell(reference) => match resolver.resolve(reference) {
            Some(value) => value,
            None => Value::Error(FormulaError::RefError),
        },
        Expr::Call { name, args } => eval_call(name, args, resolver),
        // A bare range is not a scalar value; ranges are only meaningful as
        // function arguments.
        Expr::Range { .. } => Value::Error(FormulaError::ValueError),
        Expr::Negate(operand) => match eval_with(operand, resolver) {
            Value::Number(n) => Value::Number(-n),
            Value::Error(e) => Value::Error(e),
            _ => Value::Error(FormulaError::ValueError),
        },
        Expr::Binary { op, lhs, rhs } => {
            let lhs = eval_with(lhs, resolver);
            let rhs = eval_with(rhs, resolver);
            binary(lhs, rhs, op)
        }
        Expr::Compare { op, lhs, rhs } => {
            let lhs = eval_with(lhs, resolver);
            let rhs = eval_with(rhs, resolver);
            compare(lhs, rhs, op)
        }
    }
}

/// Evaluate a function call: flatten every argument to resolved values, then
/// dispatch to the function registry. Unknown names yield `#NAME?`.
fn eval_call(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Value {
    let mut values = Vec::new();
    for arg in args {
        if let Err(error) = flatten_arg(arg, resolver, &mut values) {
            return Value::Error(error);
        }
    }
    match function::call(name, &values) {
        Some(value) => value,
        None => Value::Error(FormulaError::NameError),
    }
}

/// Contribute `arg` to `values`. A range expands to its per-cell values
/// (same column only; reversed endpoints are normalized); any other argument
/// evaluates to a scalar. Numbers, booleans, and text are kept (each function
/// decides which kinds it consumes), unresolvable cells are skipped, and
/// errors propagate.
fn flatten_arg(
    arg: &Expr,
    resolver: &dyn Resolver,
    values: &mut Vec<Value>,
) -> Result<(), FormulaError> {
    match arg {
        Expr::Range { start, end } => flatten_range(start, end, resolver, values),
        other => match eval_with(other, resolver) {
            Value::Error(e) => Err(e),
            value => {
                values.push(value);
                Ok(())
            }
        },
    }
}

/// Expand a same-column range into its resolvable cells.
fn flatten_range(
    start: &CellRef,
    end: &CellRef,
    resolver: &dyn Resolver,
    values: &mut Vec<Value>,
) -> Result<(), FormulaError> {
    if start.column != end.column {
        return Err(FormulaError::RefError);
    }
    let lo = start.row.min(end.row);
    let hi = start.row.max(end.row);
    let mut reference = CellRef {
        column: start.column.clone(),
        row: lo,
    };
    for row in lo..=hi {
        reference.row = row;
        match resolver.resolve(&reference) {
            Some(Value::Error(e)) => return Err(e),
            Some(value) => values.push(value),
            None => {}
        }
    }
    Ok(())
}

/// Apply a binary arithmetic operator to two evaluated values.
///
/// Numbers combine as usual. Dates participate in addition and subtraction:
/// `Date ± Number` shifts a date by a number of days, and `Date - Date`
/// yields the day difference as a number. Any other combination involving a
/// date (or two dates added together) is `#VALUE!`.
fn binary(lhs: Value, rhs: Value, op: &BinaryOp) -> Value {
    match (lhs, rhs) {
        (Value::Error(e), _) | (_, Value::Error(e)) => Value::Error(e),
        (Value::Number(a), Value::Number(b)) => apply_binary(op, a, b),
        (Value::Date(d), Value::Number(n)) => match op {
            BinaryOp::Add => Value::Date(d + n),
            BinaryOp::Subtract => Value::Date(d - n),
            _ => Value::Error(FormulaError::ValueError),
        },
        (Value::Number(n), Value::Date(d)) => match op {
            BinaryOp::Add => Value::Date(d + n),
            _ => Value::Error(FormulaError::ValueError),
        },
        (Value::Date(d1), Value::Date(d2)) => match op {
            BinaryOp::Subtract => Value::Number(d1 - d2),
            _ => Value::Error(FormulaError::ValueError),
        },
        _ => Value::Error(FormulaError::ValueError),
    }
}

/// Apply a relational comparison to two evaluated values.
///
/// Numbers compare as usual and dates compare by serial number; comparing a
/// date with a number, or any non-numeric, non-date pair, is `#VALUE!`.
fn compare(lhs: Value, rhs: Value, op: &ComparisonOp) -> Value {
    match (lhs, rhs) {
        (Value::Error(e), _) | (_, Value::Error(e)) => Value::Error(e),
        (Value::Number(a), Value::Number(b)) | (Value::Date(a), Value::Date(b)) => {
            Value::Bool(apply_compare(op, a, b))
        }
        _ => Value::Error(FormulaError::ValueError),
    }
}

fn apply_binary(op: &BinaryOp, a: f64, b: f64) -> Value {
    match op {
        BinaryOp::Add => Value::Number(a + b),
        BinaryOp::Subtract => Value::Number(a - b),
        BinaryOp::Multiply => Value::Number(a * b),
        BinaryOp::Divide => {
            if b == 0.0 {
                Value::Error(FormulaError::DivByZero)
            } else {
                Value::Number(a / b)
            }
        }
    }
}

fn apply_compare(op: &ComparisonOp, a: f64, b: f64) -> bool {
    match op {
        ComparisonOp::Eq => a.partial_cmp(&b) == Some(Ordering::Equal),
        ComparisonOp::NotEq => a.partial_cmp(&b) != Some(Ordering::Equal),
        ComparisonOp::Lt => a < b,
        ComparisonOp::Gt => a > b,
        ComparisonOp::Le => a <= b,
        ComparisonOp::Ge => a >= b,
    }
}

#[cfg(test)]
mod tests {
    use super::{eval, eval_with};
    use crate::domain::formula::{BinaryOp, CellRef, ComparisonOp, Expr, FormulaError, Value};
    use crate::error::AppResult;
    use crate::formula::resolver::{MapResolver, NoResolver};

    #[test]
    fn evaluates_number() {
        assert_eq!(eval(&Expr::Number(5.0)), Value::Number(5.0));
    }

    #[test]
    fn evaluates_addition() {
        let expr = Expr::Binary {
            op: BinaryOp::Add,
            lhs: Box::new(Expr::Number(2.0)),
            rhs: Box::new(Expr::Number(3.0)),
        };
        assert_eq!(eval(&expr), Value::Number(5.0));
    }

    #[test]
    fn evaluates_negate() {
        let expr = Expr::Negate(Box::new(Expr::Number(4.0)));
        assert_eq!(eval(&expr), Value::Number(-4.0));
    }

    #[test]
    fn divide_by_zero_is_error_value() {
        let expr = Expr::Binary {
            op: BinaryOp::Divide,
            lhs: Box::new(Expr::Number(1.0)),
            rhs: Box::new(Expr::Number(0.0)),
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::DivByZero));
    }

    #[test]
    fn error_propagates_through_parent() {
        // (1 / 0) + 5 -> error, even though the other operand is a number.
        let expr = Expr::Binary {
            op: BinaryOp::Add,
            lhs: Box::new(Expr::Binary {
                op: BinaryOp::Divide,
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Number(0.0)),
            }),
            rhs: Box::new(Expr::Number(5.0)),
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::DivByZero));
    }

    #[test]
    fn evaluates_bool_literal() {
        assert_eq!(eval(&Expr::Bool(true)), Value::Bool(true));
    }

    #[test]
    fn comparison_of_numbers_yields_bool() {
        let lt = Expr::Compare {
            op: ComparisonOp::Lt,
            lhs: Box::new(Expr::Number(1.0)),
            rhs: Box::new(Expr::Number(2.0)),
        };
        assert_eq!(eval(&lt), Value::Bool(true));
        let eq = Expr::Compare {
            op: ComparisonOp::Eq,
            lhs: Box::new(Expr::Number(1.0)),
            rhs: Box::new(Expr::Number(2.0)),
        };
        assert_eq!(eval(&eq), Value::Bool(false));
    }

    #[test]
    fn comparison_with_bool_operand_is_value_error() {
        let expr = Expr::Compare {
            op: ComparisonOp::Eq,
            lhs: Box::new(Expr::Bool(true)),
            rhs: Box::new(Expr::Number(1.0)),
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::ValueError));
    }

    #[test]
    fn negate_bool_is_value_error() {
        let expr = Expr::Negate(Box::new(Expr::Bool(true)));
        assert_eq!(eval(&expr), Value::Error(FormulaError::ValueError));
    }

    #[test]
    fn arithmetic_with_bool_operand_is_value_error() {
        let expr = Expr::Binary {
            op: BinaryOp::Add,
            lhs: Box::new(Expr::Bool(true)),
            rhs: Box::new(Expr::Number(1.0)),
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::ValueError));
    }

    #[test]
    fn cell_resolves_via_resolver() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(5.0))?;
        let expr = Expr::Cell(CellRef {
            column: "A".to_owned(),
            row: 1,
        });
        assert_eq!(eval_with(&expr, &resolver), Value::Number(5.0));
        Ok(())
    }

    #[test]
    fn unresolvable_cell_is_ref_error() {
        let expr = Expr::Cell(CellRef {
            column: "A".to_owned(),
            row: 1,
        });
        assert_eq!(
            eval_with(&expr, &NoResolver),
            Value::Error(FormulaError::RefError)
        );
    }

    #[test]
    fn cell_in_arithmetic() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(5.0))?;
        let expr = Expr::Binary {
            op: BinaryOp::Add,
            lhs: Box::new(Expr::Cell(CellRef {
                column: "A".to_owned(),
                row: 1,
            })),
            rhs: Box::new(Expr::Number(1.0)),
        };
        assert_eq!(eval_with(&expr, &resolver), Value::Number(6.0));
        Ok(())
    }

    /// Build `SUM(start:end)` over column `A`.
    fn sum_range(start_row: u32, end_row: u32) -> Expr {
        Expr::Call {
            name: "SUM".to_owned(),
            args: vec![Expr::Range {
                start: CellRef {
                    column: "A".to_owned(),
                    row: start_row,
                },
                end: CellRef {
                    column: "A".to_owned(),
                    row: end_row,
                },
            }],
        }
    }

    #[test]
    fn sum_over_range_via_resolver() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(1.0))?;
        resolver.insert("A2", Value::Number(2.0))?;
        resolver.insert("A3", Value::Number(3.0))?;
        assert_eq!(eval_with(&sum_range(1, 3), &resolver), Value::Number(6.0));
        Ok(())
    }

    #[test]
    fn reversed_range_is_normalized() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(1.0))?;
        resolver.insert("A2", Value::Number(2.0))?;
        assert_eq!(eval_with(&sum_range(2, 1), &resolver), Value::Number(3.0));
        Ok(())
    }

    #[test]
    fn unresolvable_and_bool_cells_are_skipped() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(1.0))?;
        resolver.insert("A2", Value::Bool(true))?;
        // A3 absent -> skipped.
        assert_eq!(eval_with(&sum_range(1, 3), &resolver), Value::Number(1.0));
        Ok(())
    }

    #[test]
    fn error_inside_range_propagates() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Error(FormulaError::DivByZero))?;
        assert_eq!(
            eval_with(&sum_range(1, 2), &resolver),
            Value::Error(FormulaError::DivByZero)
        );
        Ok(())
    }

    #[test]
    fn cross_column_range_is_ref_error() {
        let expr = Expr::Call {
            name: "SUM".to_owned(),
            args: vec![Expr::Range {
                start: CellRef {
                    column: "A".to_owned(),
                    row: 1,
                },
                end: CellRef {
                    column: "B".to_owned(),
                    row: 2,
                },
            }],
        };
        assert_eq!(
            eval_with(&expr, &NoResolver),
            Value::Error(FormulaError::RefError)
        );
    }

    #[test]
    fn unknown_function_is_name_error() {
        let expr = Expr::Call {
            name: "FOO".to_owned(),
            args: vec![Expr::Number(1.0)],
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::NameError));
    }

    #[test]
    fn bare_range_is_value_error() {
        let expr = Expr::Range {
            start: CellRef {
                column: "A".to_owned(),
                row: 1,
            },
            end: CellRef {
                column: "A".to_owned(),
                row: 3,
            },
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::ValueError));
    }

    #[test]
    fn nested_calls_flatten() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(1.0))?;
        resolver.insert("A2", Value::Number(2.0))?;
        let expr = Expr::Call {
            name: "SUM".to_owned(),
            args: vec![
                Expr::Call {
                    name: "SUM".to_owned(),
                    args: vec![sum_range(1, 2)],
                },
                Expr::Number(3.0),
            ],
        };
        assert_eq!(eval_with(&expr, &resolver), Value::Number(6.0));
        Ok(())
    }

    #[test]
    fn evaluates_text_literal() {
        assert_eq!(
            eval(&Expr::Text("hi".to_owned())),
            Value::Text("hi".to_owned())
        );
    }

    #[test]
    fn text_in_arithmetic_is_value_error() {
        let expr = Expr::Binary {
            op: BinaryOp::Add,
            lhs: Box::new(Expr::Text("a".to_owned())),
            rhs: Box::new(Expr::Number(1.0)),
        };
        assert_eq!(eval(&expr), Value::Error(FormulaError::ValueError));
    }

    #[test]
    fn text_in_negation_is_value_error() {
        let expr = Expr::Negate(Box::new(Expr::Text("a".to_owned())));
        assert_eq!(eval(&expr), Value::Error(FormulaError::ValueError));
    }
}
