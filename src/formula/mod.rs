//! Formula engine: lexer, parser, and evaluator.
//!
//! The pipeline is [`lexer`] (source text -> tokens) -> [`parser`] (tokens ->
//! the pure [`Expr`] AST in `domain`) -> [`evaluator`] (AST -> [`Value`]).
//! Evaluation errors such as division by zero are typed values that propagate,
//! never panics; syntax errors are reported as [`crate::error::AppError`].

pub mod autocomplete;
mod builtins;
mod cond_agg;
pub mod dag;
mod dynamic;
mod evaluator;
mod fn_names;
mod function;
mod lambda;
mod lexer;
mod lookup;
mod meta_fns;
pub mod named;
mod parser;
pub mod pushdown;
mod pushdown_cond;
pub mod resolver;
mod sheet_eval;
pub mod sheet_ref;
pub mod shift;
pub mod spill;
mod table_ref;
mod table_resolver;
mod wave1;
mod wave10_arr;
mod wave10_compat;
mod wave10_db_text;
mod wave10_depr;
mod wave10_eng;
mod wave10_fin;
mod wave10_matrix;
mod wave10_reg;
mod wave2;
mod wave2_ext;
mod wave2_math_fin;
mod wave3_fin_logic;
mod wave3_math;
mod wave3_stats;
mod wave3_text_date;
mod wave4_compat;
mod wave5_arrays;
mod wave5_cond;
mod wave5_dist;
mod wave5_eng;
mod wave5_misc;
mod wave5_stats;
mod wave6_cont;
mod wave6_dist;
mod wave6_fin;
mod wave6_math;
mod wave7_base;
mod wave7_complex;
mod wave7_math;
mod wave8_db;
mod wave8_fin;
mod wave8_stat2;
mod wave8_util;
mod wave9_365;
mod wave9_math;
mod wave9_stat;
mod wave9_stat_inv;

use crate::domain::formula::Value;
use crate::error::AppResult;
pub use autocomplete::{FUNCTION_NAMES, suggest_completions};
pub use dag::{Coord, DepGraph, extract_precedents};
pub use named::{NamedRanges, eval_sheet_formula_named};
pub use pushdown::try_eval_table_fast;
pub use resolver::{MapResolver, NoResolver, Resolver};
pub use sheet_eval::{
    SheetResolver, eval_sheet_all, eval_sheet_formula, format_value, system_now_serial,
};
pub use sheet_ref::eval_workbook_formula;
pub use shift::shift_formula;
pub use spill::{SpillMap, compute_spills};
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
/// // Functions aggregate their literal arguments.
/// assert!(evaluate("SUM(1, 2, 3)").is_ok());
/// // Text functions work on string literals.
/// assert!(evaluate("LEN(\"hi\")").is_ok());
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

    /// Bind `A1`..`A4` to 1.0..4.0.
    fn cells_1_to_4() -> AppResult<MapResolver> {
        let mut cells = MapResolver::new();
        for (reference, value) in [("A1", 1.0), ("A2", 2.0), ("A3", 3.0), ("A4", 4.0)] {
            cells.insert(reference, Value::Number(value))?;
        }
        Ok(cells)
    }

    #[test]
    fn evaluates_sum_over_range() -> AppResult<()> {
        let cells = cells_1_to_4()?;
        assert_eq!(evaluate_with("SUM(A1:A4)", &cells)?, Value::Number(10.0));
        Ok(())
    }

    #[test]
    fn evaluates_wave_one_aggregates() -> AppResult<()> {
        let cells = cells_1_to_4()?;
        assert_eq!(evaluate_with("MIN(A1:A4)", &cells)?, Value::Number(1.0));
        assert_eq!(evaluate_with("MAX(A1:A4)", &cells)?, Value::Number(4.0));
        assert_eq!(evaluate_with("COUNT(A1:A4)", &cells)?, Value::Number(4.0));
        assert_eq!(evaluate_with("AVERAGE(A1:A4)", &cells)?, Value::Number(2.5));
        Ok(())
    }

    #[test]
    fn function_names_are_case_insensitive() -> AppResult<()> {
        let cells = cells_1_to_4()?;
        assert_eq!(evaluate_with("sum(A1:A2)", &cells)?, Value::Number(3.0));
        Ok(())
    }

    #[test]
    fn unknown_function_is_name_error() -> AppResult<()> {
        assert_eq!(evaluate("FOO(1)")?, Value::Error(FormulaError::NameError));
        Ok(())
    }

    #[test]
    fn average_without_numbers_is_div_zero() -> AppResult<()> {
        assert_eq!(
            evaluate("AVERAGE()")?,
            Value::Error(FormulaError::DivByZero)
        );
        Ok(())
    }

    #[test]
    fn bare_range_is_value_error() -> AppResult<()> {
        assert_eq!(evaluate("A1:A3")?, Value::Error(FormulaError::ValueError));
        Ok(())
    }

    #[test]
    fn nested_function_calls() -> AppResult<()> {
        let cells = cells_1_to_4()?;
        // SUM(SUM(A1:A2), A3) = (1 + 2) + 3 = 6
        assert_eq!(
            evaluate_with("SUM(SUM(A1:A2), A3)", &cells)?,
            Value::Number(6.0)
        );
        Ok(())
    }

    #[test]
    fn evaluates_text_literal_and_functions() -> AppResult<()> {
        assert_eq!(evaluate("\"hi\"")?, Value::Text("hi".to_owned()));
        assert_eq!(evaluate("LEN(\"hello\")")?, Value::Number(5.0));
        assert_eq!(
            evaluate("CONCAT(\"a\", \"b\")")?,
            Value::Text("ab".to_owned())
        );
        Ok(())
    }

    #[test]
    fn evaluates_upper_over_cell_text() -> AppResult<()> {
        let mut cells = MapResolver::new();
        cells.insert("A1", Value::Text("hello".to_owned()))?;
        assert_eq!(
            evaluate_with("UPPER(A1)", &cells)?,
            Value::Text("HELLO".to_owned())
        );
        Ok(())
    }

    #[test]
    fn text_in_arithmetic_is_value_error() -> AppResult<()> {
        assert_eq!(
            evaluate("\"a\" + 1")?,
            Value::Error(FormulaError::ValueError)
        );
        Ok(())
    }

    #[test]
    fn evaluates_date_arithmetic() -> AppResult<()> {
        let mut cells = MapResolver::new();
        cells.insert("A1", Value::Date(25_569.0))?; // 1970-01-01
        cells.insert("A2", Value::Date(25_599.0))?; // 1970-01-31
        // date + days shifts the date; date - date yields the day count.
        assert_eq!(evaluate_with("A1 + 30", &cells)?, Value::Date(25_599.0));
        assert_eq!(evaluate_with("A2 - A1", &cells)?, Value::Number(30.0));
        Ok(())
    }

    #[test]
    fn compares_dates() -> AppResult<()> {
        let mut cells = MapResolver::new();
        cells.insert("A1", Value::Date(25_569.0))?;
        cells.insert("A2", Value::Date(25_599.0))?;
        assert_eq!(evaluate_with("A1 < A2", &cells)?, Value::Bool(true));
        assert_eq!(evaluate_with("A2 >= A1", &cells)?, Value::Bool(true));
        Ok(())
    }

    #[test]
    fn date_times_number_is_value_error() -> AppResult<()> {
        let mut cells = MapResolver::new();
        cells.insert("A1", Value::Date(25_569.0))?;
        assert_eq!(
            evaluate_with("A1 * 2", &cells)?,
            Value::Error(FormulaError::ValueError)
        );
        Ok(())
    }

    #[test]
    fn evaluates_logical_functions_end_to_end() -> AppResult<()> {
        assert_eq!(
            evaluate("IF(1 < 2, \"yes\", \"no\")")?,
            Value::Text("yes".to_owned())
        );
        assert_eq!(evaluate("IF(1 = 1, 10, 1 / 0)")?, Value::Number(10.0));
        assert_eq!(evaluate("IFERROR(1 / 0, 0)")?, Value::Number(0.0));
        assert_eq!(evaluate("AND(TRUE, 2 > 1)")?, Value::Bool(true));
        assert_eq!(evaluate("OR(FALSE, 1 = 2)")?, Value::Bool(false));
        assert_eq!(evaluate("NOT(1 = 2)")?, Value::Bool(true));
        Ok(())
    }

    #[test]
    fn evaluates_wave_one_builtins_end_to_end() -> AppResult<()> {
        assert_eq!(evaluate("YEAR(DATE(2025, 13, 1))")?, Value::Number(2026.0));
        assert_eq!(evaluate("ROUND(1.23456, 2)")?, Value::Number(1.23));
        assert_eq!(evaluate("ABS(-7)")?, Value::Number(7.0));
        assert_eq!(
            evaluate("LEFT(\"spreadsheet\", 6)")?,
            Value::Text("spread".to_owned())
        );
        assert_eq!(evaluate("MEDIAN(9, 1, 5)")?, Value::Number(5.0));
        Ok(())
    }
}
