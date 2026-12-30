//! Evaluate a parsed expression AST to a typed [`Value`].
//!
//! Runtime problems (currently only division by zero) propagate as
//! [`Value::Error`] up the expression tree; evaluation never panics.

use crate::domain::formula::{BinaryOp, Expr, FormulaError, Value};

/// Evaluate `expr` to a [`Value`].
pub(crate) fn eval(expr: &Expr) -> Value {
    match expr {
        Expr::Number(n) => Value::Number(*n),
        Expr::Negate(operand) => match eval(operand) {
            Value::Number(n) => Value::Number(-n),
            Value::Error(e) => Value::Error(e),
        },
        Expr::Binary { op, lhs, rhs } => {
            let lhs = eval(lhs);
            let rhs = eval(rhs);
            match (lhs, rhs) {
                (Value::Error(e), _) | (_, Value::Error(e)) => Value::Error(e),
                (Value::Number(a), Value::Number(b)) => apply_binary(op, a, b),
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

#[cfg(test)]
mod tests {
    use super::eval;
    use crate::domain::formula::{BinaryOp, Expr, FormulaError, Value};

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
}
