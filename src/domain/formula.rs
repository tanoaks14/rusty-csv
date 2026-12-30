//! Pure formula data model: the expression AST, typed values, and formula errors.
//!
//! These are the shared types that `formula`'s lexer, parser, and evaluator
//! produce and consume. They are pure data — no I/O and no evaluation logic
//! lives here (the evaluator lives in `formula`).

/// A binary arithmetic operator.
#[derive(Debug, Clone, PartialEq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// A parsed formula expression (the AST produced by `formula::parser`).
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A numeric literal.
    Number(f64),
    /// Unary minus applied to a sub-expression.
    Negate(Box<Expr>),
    /// A binary operation over two sub-expressions.
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
}

/// A formula error, surfaced as a typed value that propagates through the AST
/// rather than panicking (aligns with the crate-wide `panic = deny` policy).
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    /// Division by zero — Excel's `#DIV/0!`.
    DivByZero,
}

/// The typed result of evaluating a formula.
///
/// Arithmetic yields [`Value::Number`]; runtime problems (e.g. division by
/// zero) yield [`Value::Error`], which propagates up the expression tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Error(FormulaError),
}
