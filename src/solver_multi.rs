//! Multi-variable constrained solver and 1D/2D What-If Data Tables.
//!
//! Uses a zero-dependency multi-stage augmented-penalty pattern search over
//! arbitrary Excel formulas (`SheetResolver`), complementing [`crate::solver::goal_seek`].

pub use crate::data_table::{data_table_2d, parse_sweep};
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet, parse_coords};
use crate::error::{AppError, AppResult};
use crate::formula::SheetResolver;

/// Hard safety cap on solver outer iterations.
pub const MAX_SOLVER_ITERS: usize = 5_000;

/// Optimization goal for [`solve_constrained`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Objective {
    Maximize,
    Minimize,
    ValueOf(f64),
}

/// Comparison operator for a solver constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintOp {
    Le,
    Ge,
    Eq,
}

/// Single constraint evaluated against a formula or value cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub cell: String,
    pub op: ConstraintOp,
    pub rhs: f64,
}

/// Problem specification for [`solve_constrained`].
#[derive(Debug, Clone)]
pub struct SolverSpec {
    pub objective_cell: String,
    pub objective: Objective,
    pub var_cells: Vec<String>,
    pub constraints: Vec<Constraint>,
    pub max_iters: usize,
}

/// Optimal values and feasibility metrics returned by [`solve_constrained`].
#[derive(Debug, Clone, PartialEq)]
pub struct SolverResult {
    pub values: Vec<(String, f64)>,
    pub objective: f64,
    pub max_violation: f64,
    pub iterations: usize,
    pub feasible: bool,
}

/// Parse an optimization goal: `max`, `min`, or `val:<num>`.
pub fn parse_objective(raw: &str) -> AppResult<Objective> {
    let low = raw.trim().to_ascii_lowercase();
    if low == "max" || low == "maximize" {
        return Ok(Objective::Maximize);
    }
    if low == "min" || low == "minimize" {
        return Ok(Objective::Minimize);
    }
    let num_s = low
        .strip_prefix("val:")
        .or_else(|| low.strip_prefix("target:"))
        .unwrap_or(&low);
    let val = num_s
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| {
            AppError::InvalidInput(format!(
                "invalid goal '{raw}' (use max, min, or val:<number>)"
            ))
        })?;
    Ok(Objective::ValueOf(val))
}

/// Parse semicolon-separated constraints such as `"C1<=100;C2>=0;C3=50"`.
pub fn parse_constraints(raw: &str) -> AppResult<Vec<Constraint>> {
    let mut out = Vec::new();
    for part in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (cell, op, rhs_s) = if let Some((l, r)) = part.split_once("<=") {
            (l, ConstraintOp::Le, r)
        } else if let Some((l, r)) = part.split_once(">=") {
            (l, ConstraintOp::Ge, r)
        } else if let Some((l, r)) = part.split_once('=') {
            (l, ConstraintOp::Eq, r)
        } else {
            return Err(AppError::InvalidInput(format!(
                "invalid constraint '{part}' (use <=, >=, or =)"
            )));
        };
        let rhs = rhs_s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| AppError::InvalidInput(format!("invalid constraint RHS '{rhs_s}'")))?;
        let _ = parse_coords(cell.trim())?;
        out.push(Constraint {
            cell: cell.trim().to_owned(),
            op,
            rhs,
        });
    }
    Ok(out)
}

struct CompiledProblem {
    obj_coord: (usize, usize),
    var_coords: Vec<(usize, usize)>,
    constraints: Vec<((usize, usize), ConstraintOp, f64)>,
    objective: Objective,
}

/// Solve a multi-variable constrained model over `sheet` formulas.
pub fn solve_constrained(sheet: &Sheet, spec: &SolverSpec) -> AppResult<SolverResult> {
    if spec.var_cells.is_empty() {
        return Err(AppError::InvalidInput(
            "solver requires at least one variable cell".to_owned(),
        ));
    }
    let prob = compile_problem(sheet, spec)?;
    let mut work = sheet.clone();
    let mut xs: Vec<f64> = prob
        .var_coords
        .iter()
        .map(|&(c, r)| eval_coord_num(&work, c, r).unwrap_or(0.0))
        .collect();
    let iters_budget = spec.max_iters.clamp(50, MAX_SOLVER_ITERS);
    let mut iters_used = 0_usize;
    let stages = [10.0_f64, 100.0, 1_000.0, 10_000.0];
    let per_stage = (iters_budget / stages.len()).max(25);
    for &rho in &stages {
        iters_used += run_pattern_stage(&mut work, &prob, &mut xs, rho, per_stage)?;
    }
    write_vars(&mut work, &prob.var_coords, &xs);
    let objective = eval_coord_num(&work, prob.obj_coord.0, prob.obj_coord.1)?;
    let max_violation = compute_max_violation(&work, &prob.constraints)?;
    let values = spec.var_cells.iter().cloned().zip(xs).collect();
    Ok(SolverResult {
        values,
        objective,
        max_violation,
        iterations: iters_used,
        feasible: max_violation <= 1e-2,
    })
}

fn compile_problem(sheet: &Sheet, spec: &SolverSpec) -> AppResult<CompiledProblem> {
    let obj_coord = parse_coords(&spec.objective_cell)?;
    let var_coords: Vec<(usize, usize)> = spec
        .var_cells
        .iter()
        .map(|s| parse_coords(s))
        .collect::<AppResult<_>>()?;
    let mut constraints = Vec::with_capacity(spec.constraints.len());
    for c in &spec.constraints {
        if !c.rhs.is_finite() {
            return Err(AppError::InvalidInput(
                "constraint RHS must be finite".into(),
            ));
        }
        constraints.push((parse_coords(&c.cell)?, c.op, c.rhs));
    }
    let _ = eval_coord_num(sheet, obj_coord.0, obj_coord.1)?;
    Ok(CompiledProblem {
        obj_coord,
        var_coords,
        constraints,
        objective: spec.objective,
    })
}

fn run_pattern_stage(
    work: &mut Sheet,
    prob: &CompiledProblem,
    xs: &mut [f64],
    rho: f64,
    max_iters: usize,
) -> AppResult<usize> {
    let mut step = xs
        .iter()
        .map(|v| v.abs())
        .fold(1.0_f64, f64::max)
        .clamp(0.5, 10.0);
    let mut best = score_point(work, prob, xs, rho)?;
    let mut cand = xs.to_vec();
    let mut used = 0_usize;
    while used < max_iters && step >= 1e-5 {
        used += 1;
        let prev = xs.to_vec();
        let mut improved = false;
        for i in 0..xs.len() {
            for dir in [1.0_f64, -1.0] {
                cand.copy_from_slice(xs);
                cand[i] += dir * step;
                let s = score_point(work, prob, &cand, rho)?;
                if s + 1e-12 < best {
                    best = s;
                    xs.copy_from_slice(&cand);
                    improved = true;
                    break;
                }
            }
        }
        if improved {
            for (c, (&cur, &old)) in cand.iter_mut().zip(xs.iter().zip(&prev)) {
                *c = cur + (cur - old);
            }
            let ps = score_point(work, prob, &cand, rho)?;
            if ps + 1e-12 < best {
                best = ps;
                xs.copy_from_slice(&cand);
            }
        } else {
            step *= 0.5;
        }
    }
    Ok(used)
}

fn score_point(work: &mut Sheet, prob: &CompiledProblem, xs: &[f64], rho: f64) -> AppResult<f64> {
    write_vars(work, &prob.var_coords, xs);
    let obj = eval_coord_num(work, prob.obj_coord.0, prob.obj_coord.1)?;
    let base = match prob.objective {
        Objective::Maximize => -obj,
        Objective::Minimize => obj,
        Objective::ValueOf(t) => (obj - t).powi(2),
    };
    let mut penalty = 0.0_f64;
    for &((cc, cr), op, rhs) in &prob.constraints {
        let v = violation(eval_coord_num(work, cc, cr)?, op, rhs);
        penalty += v * v;
    }
    Ok(base + rho * penalty)
}

fn compute_max_violation(
    work: &Sheet,
    constraints: &[((usize, usize), ConstraintOp, f64)],
) -> AppResult<f64> {
    let mut worst = 0.0_f64;
    for &((cc, cr), op, rhs) in constraints {
        let v = violation(eval_coord_num(work, cc, cr)?, op, rhs);
        if v > worst {
            worst = v;
        }
    }
    Ok(worst)
}

fn violation(val: f64, op: ConstraintOp, rhs: f64) -> f64 {
    match op {
        ConstraintOp::Le => (val - rhs).max(0.0),
        ConstraintOp::Ge => (rhs - val).max(0.0),
        ConstraintOp::Eq => (val - rhs).abs(),
    }
}

fn write_vars(work: &mut Sheet, coords: &[(usize, usize)], xs: &[f64]) {
    for (&(c, r), &x) in coords.iter().zip(xs) {
        work.set_cell(c, r, CellEntry::Value(Value::Number(x)));
    }
}

fn eval_coord_num(sheet: &Sheet, col: usize, row: usize) -> AppResult<f64> {
    match SheetResolver::new(sheet).eval_coords(col, row) {
        Some(Value::Number(n) | Value::Date(n)) if n.is_finite() => Ok(n),
        other => Err(AppError::InvalidInput(format!(
            "solver cell evaluated to non-numeric {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{Objective, SolverSpec, parse_constraints, solve_constrained};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn solves_constrained_lp_and_nonlinear_min() -> AppResult<()> {
        let mut s = Sheet::new(
            vec![
                "x".into(),
                "y".into(),
                "obj".into(),
                "c1".into(),
                "c2".into(),
            ],
            vec![],
        );
        s.set_input("A1", "0")?;
        s.set_input("B1", "0")?;
        s.set_input("C1", "=3*A1+5*B1")?;
        s.set_input("D1", "=A1+2*B1")?;
        s.set_input("E1", "=2*A1+B1")?;
        let res = solve_constrained(
            &s,
            &SolverSpec {
                objective_cell: "C1".into(),
                objective: Objective::Maximize,
                var_cells: vec!["A1".into(), "B1".into()],
                constraints: parse_constraints("D1<=10;E1<=8;A1>=0;B1>=0")?,
                max_iters: 2_000,
            },
        )?;
        assert!(res.feasible, "violation={}", res.max_violation);
        assert!((res.objective - 26.0).abs() < 0.25, "obj={}", res.objective);

        let mut nl = Sheet::new(vec!["x".into(), "y".into(), "f".into()], vec![]);
        nl.set_input("A1", "0")?;
        nl.set_input("B1", "0")?;
        nl.set_input("C1", "=(A1-3)^2+(B1+2)^2")?;
        let min_res = solve_constrained(
            &nl,
            &SolverSpec {
                objective_cell: "C1".into(),
                objective: Objective::Minimize,
                var_cells: vec!["A1".into(), "B1".into()],
                constraints: Vec::new(),
                max_iters: 1_000,
            },
        )?;
        assert!(min_res.objective < 1e-4, "obj={}", min_res.objective);
        Ok(())
    }
}
