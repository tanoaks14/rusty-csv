//! TUI handlers for `v1.5.0` commands: `:solver`, `:datatable`.

use std::fmt::Write as _;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, parse_coords};
use crate::solver_multi::{
    SolverSpec, data_table_2d, parse_constraints, parse_objective, parse_sweep, solve_constrained,
};
use crate::tui::state::TuiApp;

impl TuiApp {
    /// Dispatch `v1.5.0+` solver, data-table, and rich XLSX commands.
    pub(crate) fn v7_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "solver" => self.tool_solver(args),
            "datatable" => self.tool_datatable(args),
            _ => return false,
        }
        true
    }

    fn tool_solver(&mut self, args: &[&str]) {
        let (Some(&obj_cell), Some(&goal_s), Some(&vars_s)) =
            (args.first(), args.get(1), args.get(2))
        else {
            "Usage: :solver <obj_cell> <max|min|val:N> <v1,v2,...> [constraints]"
                .clone_into(&mut self.status);
            return;
        };
        let objective = match parse_objective(goal_s) {
            Ok(o) => o,
            Err(err) => {
                self.status = format!("Solver error: {err}");
                return;
            }
        };
        let constraints = match args.get(3) {
            Some(&raw) => match parse_constraints(raw) {
                Ok(c) => c,
                Err(err) => {
                    self.status = format!("Solver error: {err}");
                    return;
                }
            },
            None => Vec::new(),
        };
        let var_cells: Vec<String> = vars_s
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let spec = SolverSpec {
            objective_cell: obj_cell.to_owned(),
            objective,
            var_cells,
            constraints,
            max_iters: 2_000,
        };
        match solve_constrained(&self.sheet, &spec) {
            Ok(res) => self.apply_solver_result(obj_cell, &res),
            Err(err) => self.status = format!("Solver error: {err}"),
        }
    }

    fn apply_solver_result(&mut self, obj_cell: &str, res: &crate::solver_multi::SolverResult) {
        let mut body = format!(
            "Objective ({obj_cell}): {:.6}\nFeasible: {} (max violation: {:.6})\nIterations: {}\n\nVariables:\n",
            res.objective, res.feasible, res.max_violation, res.iterations
        );
        for (cell, val) in &res.values {
            let _ = writeln!(body, "  {cell} = {val:.6}");
            if res.feasible
                && let Ok((c, r)) = parse_coords(cell)
            {
                self.sheet
                    .set_cell(c, r, CellEntry::Value(Value::Number(*val)));
            }
        }
        if res.feasible {
            self.meta.dirty = true;
            self.recompute();
        }
        self.show_modal("Solver Result", body);
        let state = if res.feasible {
            "converged"
        } else {
            "infeasible"
        };
        self.status = format!("Solver {state}: {obj_cell}={:.4}", res.objective);
    }

    fn tool_datatable(&mut self, args: &[&str]) {
        let (Some(&f_cell), Some(&r_cell), Some(&r_vals_s)) =
            (args.first(), args.get(1), args.get(2))
        else {
            "Usage: :datatable <formula_cell> <row_cell> <vals> [col_cell col_vals]"
                .clone_into(&mut self.status);
            return;
        };
        let r_vals = match parse_sweep(r_vals_s) {
            Ok(v) => v,
            Err(err) => {
                self.status = format!("DataTable error: {err}");
                return;
            }
        };
        let c_vals = match (args.get(3), args.get(4)) {
            (Some(&cc), Some(&cvs)) => match parse_sweep(cvs) {
                Ok(v) => Some((cc, v)),
                Err(err) => {
                    self.status = format!("DataTable error: {err}");
                    return;
                }
            },
            _ => None,
        };
        let col_spec = c_vals.as_ref().map(|(c, v)| (*c, v.as_slice()));
        match data_table_2d(&self.sheet, f_cell, (r_cell, &r_vals), col_spec) {
            Ok(tab) => {
                let rows = tab.nrows();
                self.open_named_tab("datatable", tab);
                self.status = format!("Data table built ({rows} rows)");
            }
            Err(err) => self.status = format!("DataTable error: {err}"),
        }
    }
}
