//! Formula engine: lexer, parser, and evaluator.
//!
//! The pipeline is [`lexer`] (source text -> tokens) -> [`parser`] (tokens ->
//! the pure [`Expr`] AST in `domain`) -> [`evaluator`] (AST -> [`Value`]).
//! Evaluation errors such as division by zero are typed values that propagate,
//! never panics; syntax errors are reported as [`crate::error::AppError`].

mod evaluator;
mod lexer;
mod parser;
pub mod resolver;
mod table_resolver;

use crate::domain::formula::Value;
use crate::error::AppResult;
pub use resolver::{MapResolver, NoResolver, Resolver};
pub use table_resolver::TableResolver;

/// Parse and evaluate the formula in `src`.
///
/// Returns the resulting [`Value`]. Syntax errors are reported as
/// [`AppError::InvalidInput`][crate::error::AppError::InvalidInput]; evaluation
/// errors (e.g. division by zero) are returned as [`Value::Error`].
///
/// ```
/// use rusty_csv::formula::evaluate;
///
/// // Standard operator precedence.
/// assert!(evaluate("2 + 3 * 4").is_ok());
/// // Division by zero is an error *value*, never a panic.
/// assert!(evaluate("1 / 0").is_ok());
/// // Malformed syntax is a parse error.
/// assert!(evaluate("2 +").is_err());
/// ```
///
/// Cell references (e.g. `A1`) evaluate to `#REF!` here because no resolution
/// context is supplied; use [`evaluate_with`] to resolve them.
pub fn evaluate(src: &str) -> AppResult<Value> {
    let tokens = lexer::lex(src)?;
    let expr = parser::parse(&tokens)?;
    Ok(evaluator::eval(&expr))
}

/// Parse and evaluate the formula in `src`, resolving cell references through
/// `resolver`.
///
/// A reference the resolver cannot answer evaluates to a `#REF!` error value
/// ([`FormulaError::RefError`][crate::domain::formula::FormulaError::RefError]).
///
/// ```
/// use rusty_csv::domain::formula::Value;
/// use rusty_csv::formula::{MapResolver, evaluate_with};
///
/// let mut cells = MapResolver::new();
/// let _ = cells.insert("A1", Value::Number(10.0));
/// assert!(evaluate_with("A1 + 1", &cells).is_ok());
/// ```
pub fn evaluate_with(src: &str, resolver: &dyn Resolver) -> AppResult<Value> {
    let tokens = lexer::lex(src)?;
    let expr = parser::parse(&tokens)?;
    Ok(evaluator::eval_with(&expr, resolver))
}

#[cfg(test)]
mod tests {
    use super::{MapResolver, NoResolver, evaluate, evaluate_with};
    use crate::domain::formula::{FormulaError, Value};
    use crate::error::AppResult;

    #[test]
    fn evaluates_arithmetic_with_precedence() -> AppResult<()> {
        assert_eq!(evaluate("1 + 2 * 3")?, Value::Number(7.0));
        assert_eq!(evaluate("(1 + 2) * 3")?, Value::Number(9.0));
        Ok(())
    }

    #[test]
    fn evaluates_unary_minus() -> AppResult<()> {
        assert_eq!(evaluate("-3 + 2")?, Value::Number(-1.0));
        Ok(())
    }

    #[test]
    fn evaluates_decimal_division() -> AppResult<()> {
        assert_eq!(evaluate("10 / 4")?, Value::Number(2.5));
        Ok(())
    }

    #[test]
    fn division_by_zero_is_error_value() -> AppResult<()> {
        assert_eq!(evaluate("1 / 0")?, Value::Error(FormulaError::DivByZero));
        Ok(())
    }

    #[test]
    fn syntax_error_is_reported() {
        assert!(evaluate("2 +").is_err());
    }

    #[test]
    fn evaluates_comparison_to_bool() -> AppResult<()> {
        assert_eq!(evaluate("1 < 2")?, Value::Bool(true));
        assert_eq!(evaluate("1 = 2")?, Value::Bool(false));
        assert_eq!(evaluate("2 <> 2")?, Value::Bool(false));
        Ok(())
    }

    #[test]
    fn comparison_binds_looser_than_arithmetic() -> AppResult<()> {
        assert_eq!(evaluate("1 + 2 = 3")?, Value::Bool(true));
        Ok(())
    }

    #[test]
    fn evaluates_bool_literals() -> AppResult<()> {
        assert_eq!(evaluate("TRUE")?, Value::Bool(true));
        assert_eq!(evaluate("false")?, Value::Bool(false));
        Ok(())
    }

    #[test]
    fn bool_in_arithmetic_is_value_error() -> AppResult<()> {
        assert_eq!(
            evaluate("TRUE + 1")?,
            Value::Error(FormulaError::ValueError)
        );
        Ok(())
    }

    #[test]
    fn evaluate_with_resolves_cell() -> AppResult<()> {
        let mut cells = MapResolver::new();
        cells.insert("A1", Value::Number(10.0))?;
        assert_eq!(evaluate_with("A1 + 1", &cells)?, Value::Number(11.0));
        Ok(())
    }

    #[test]
    fn evaluate_with_comparison_on_cell() -> AppResult<()> {
        let mut cells = MapResolver::new();
        cells.insert("A1", Value::Number(5.0))?;
        assert_eq!(evaluate_with("A1 < 10", &cells)?, Value::Bool(true));
        Ok(())
    }

    #[test]
    fn evaluate_with_missing_cell_is_ref_error() -> AppResult<()> {
        assert_eq!(
            evaluate_with("A1", &NoResolver)?,
            Value::Error(FormulaError::RefError)
        );
        Ok(())
    }

    #[test]
    fn evaluate_cell_reference_without_context_is_ref_error() -> AppResult<()> {
        assert_eq!(evaluate("A1")?, Value::Error(FormulaError::RefError));
        Ok(())
    }
}
