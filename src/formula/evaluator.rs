//! Evaluate a parsed expression AST to a typed [`Value`].
//!
//! Runtime problems (currently only division by zero) propagate as
//! [`Value::Error`] up the expression tree; evaluation never panics.

use std::cmp::Ordering;

use crate::domain::formula::{BinaryOp, ComparisonOp, Expr, FormulaError, Value};

/// Evaluate `expr` to a [`Value`].
pub(crate) fn eval(expr: &Expr) -> Value {
    match expr {
        Expr::Number(n) => Value::Number(*n),
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Negate(operand) => match eval(operand) {
            Value::Number(n) => Value::Number(-n),
            Value::Error(e) => Value::Error(e),
            Value::Bool(_) => Value::Error(FormulaError::ValueError),
        },
        Expr::Binary { op, lhs, rhs } => {
            let lhs = eval(lhs);
            let rhs = eval(rhs);
            match (lhs, rhs) {
                (Value::Error(e), _) | (_, Value::Error(e)) => Value::Error(e),
                (Value::Number(a), Value::Number(b)) => apply_binary(op, a, b),
                _ => Value::Error(FormulaError::ValueError),
            }
        }
        Expr::Compare { op, lhs, rhs } => {
            let lhs = eval(lhs);
            let rhs = eval(rhs);
            match (lhs, rhs) {
                (Value::Error(e), _) | (_, Value::Error(e)) => Value::Error(e),
                (Value::Number(a), Value::Number(b)) => Value::Bool(apply_compare(op, a, b)),
                _ => Value::Error(FormulaError::ValueError),
            }
        }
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
    use super::eval;
    use crate::domain::formula::{BinaryOp, ComparisonOp, Expr, FormulaError, Value};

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
}
