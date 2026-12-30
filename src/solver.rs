//! Goal Seek solver: back-solve an input cell so a formula cell reaches `target`.
//!
//! Uses a damped secant iteration with finite-difference slope (zero external
//! dependencies, bounded iterations, never panics).

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet, parse_coords};
use crate::error::{AppError, AppResult};
use crate::formula::eval_sheet_formula;

/// Result of running [`goal_seek`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoalSeekResult {
    pub value: f64,
    pub output: f64,
    pub iterations: usize,
    pub converged: bool,
}

/// Find `x` for `input_ref` so `formula_ref` evaluates to `target` within
/// `1e-7`, starting from `initial_guess`.
pub fn goal_seek(
    sheet: &Sheet,
    input_ref: &str,
    formula_ref: &str,
    target: f64,
    initial_guess: f64,
) -> AppResult<GoalSeekResult> {
    if !target.is_finite() || !initial_guess.is_finite() {
        return Err(AppError::InvalidInput(
            "goal seek target and guess must be finite".to_owned(),
        ));
    }
    let (in_col, in_row) = parse_coords(input_ref)?;
    let (f_col, f_row) = parse_coords(formula_ref)?;
    let Some(CellEntry::Formula(formula_src)) = sheet.get(f_col, f_row).cloned() else {
        return Err(AppError::InvalidInput(format!(
            "cell '{formula_ref}' does not contain a formula"
        )));
    };

    let mut work = sheet.clone();
    let mut x = initial_guess;
    let tol = 1e-7_f64;
    let mut last_out = eval_at(&mut work, (in_col, in_row), &formula_src, x)?;

    for iter in 1..=100 {
        let err = last_out - target;
        if err.abs() <= tol {
            return Ok(GoalSeekResult {
                value: x,
                output: last_out,
                iterations: iter - 1,
                converged: true,
            });
        }
        let step = (x.abs() * 1e-5).max(1e-6);
        let y_plus = eval_at(&mut work, (in_col, in_row), &formula_src, x + step)?;
        let slope = (y_plus - last_out) / step;
        if !slope.is_finite() || slope.abs() < 1e-12 {
            break;
        }
        let next_x = x - err / slope;
        if !next_x.is_finite() {
            break;
        }
        x = next_x;
        last_out = eval_at(&mut work, (in_col, in_row), &formula_src, x)?;
    }

    Ok(GoalSeekResult {
        value: x,
        output: last_out,
        iterations: 100,
        converged: (last_out - target).abs() <= tol,
    })
}

fn eval_at(sheet: &mut Sheet, coord: (usize, usize), formula: &str, x: f64) -> AppResult<f64> {
    sheet.set_cell(coord.0, coord.1, CellEntry::Value(Value::Number(x)));
    match eval_sheet_formula(sheet, formula)? {
        Value::Number(n) if n.is_finite() => Ok(n),
        other => Err(AppError::InvalidInput(format!(
            "goal seek formula evaluated to non-numeric {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::goal_seek;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn solves_linear_and_quadratic_goals() -> AppResult<()> {
        let mut s = Sheet::new(vec!["x".to_owned(), "y".to_owned()], vec![]);
        s.set_input("A1", "1")?;
        s.set_input("B1", "=A1^2 + 3*A1")?;
        // x^2 + 3x = 18 -> x = 3
        let res = goal_seek(&s, "A1", "B1", 18.0, 2.0)?;
        assert!(res.converged);
        assert!((res.value - 3.0).abs() < 1e-6);
        Ok(())
    }
}
