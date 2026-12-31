//! TUI handlers for `v1.5.0`/`v1.6.0` commands: `:solver`, `:datatable`,
//! `:defname`, `:evalnamed`, `:note`, `:merge`, `:exportmeta`.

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
            "defname" => self.tool_defname(args),
            "evalnamed" => self.tool_evalnamed(args),
            "note" => self.tool_note(args),
            "merge" => self.tool_merge(args),
            "exportmeta" => self.tool_exportmeta(args),
            _ => return false,
        }
        true
    }

    fn tool_defname(&mut self, args: &[&str]) {
        let (Some(&name), Some(&target)) = (args.first(), args.get(1)) else {
            "Usage: :defname <name> <target>".clone_into(&mut self.status);
            return;
        };
        let mut names = self.load_named_ranges();
        if let Err(err) = names.define(name, target) {
            self.status = format!("Defname error: {err}");
            return;
        }
        self.upsert_meta_row("__names", &["name", "target"], &[name, target]);
        self.status = format!("Defined name {} = {target}", name.to_ascii_uppercase());
    }

    fn tool_evalnamed(&mut self, args: &[&str]) {
        if args.is_empty() {
            "Usage: :evalnamed <formula>".clone_into(&mut self.status);
            return;
        }
        let expr = args.join(" ");
        let names = self.load_named_ranges();
        match crate::formula::eval_sheet_formula_named(&self.sheet, &names, &expr) {
            Ok(v) => self.status = format!("= {}", crate::formula::format_value(&v)),
            Err(err) => self.status = format!("Eval error: {err}"),
        }
    }

    fn tool_note(&mut self, args: &[&str]) {
        let cell = crate::domain::address::format_cell_ref(
            self.viewport.cursor_col,
            self.viewport.cursor_row,
        );
        if args.is_empty() {
            let found = self
                .meta_rows("__notes")
                .into_iter()
                .rev()
                .find(|r| r.first().is_some_and(|c| c == &cell));
            self.status = found.map_or_else(
                || format!("No note on {cell}"),
                |r| format!("Note {cell}: {}", r.get(1).map_or("", String::as_str)),
            );
            return;
        }
        let text = args.join(" ");
        self.upsert_meta_row("__notes", &["cell", "text"], &[&cell, &text]);
        self.status = format!("Saved note on {cell}");
    }

    fn tool_merge(&mut self, args: &[&str]) {
        let Some(&region) = args.first() else {
            "Usage: :merge <A1:C1>".clone_into(&mut self.status);
            return;
        };
        self.upsert_meta_row("__merges", &["region"], &[region]);
        self.status = format!("Recorded merge region {region}");
    }

    fn tool_exportmeta(&mut self, args: &[&str]) {
        let Some(&dest) = args.first() else {
            "Usage: :exportmeta <file.xlsx>".clone_into(&mut self.status);
            return;
        };
        let named_ranges = self.load_named_ranges();
        let merged_cells = self
            .meta_rows("__merges")
            .into_iter()
            .filter_map(|r| r.into_iter().next().map(|m| (0_usize, m)))
            .collect();
        let comments = self
            .meta_rows("__notes")
            .into_iter()
            .filter_map(|r| {
                Some(crate::storage::xlsx_meta::CellComment {
                    sheet_idx: 0,
                    cell_ref: r.first()?.clone(),
                    author: "rusty-csv".to_owned(),
                    text: r.get(1)?.clone(),
                })
            })
            .collect();
        let meta = crate::storage::xlsx_meta::XlsxMetadata {
            named_ranges,
            merged_cells,
            comments,
            styles_xml: None,
        };
        let wb = crate::domain::workbook::Workbook::new("Sheet1".to_owned(), self.sheet.clone());
        match crate::storage::xlsx_meta::write_workbook_xlsx_with_meta(dest, &wb, &meta) {
            Ok(()) => self.status = format!("Exported rich XLSX to {dest}"),
            Err(err) => self.status = format!("Export error: {err}"),
        }
    }

    fn load_named_ranges(&self) -> crate::formula::NamedRanges {
        let mut names = crate::formula::NamedRanges::new();
        for r in self.meta_rows("__names") {
            if let (Some(k), Some(v)) = (r.first(), r.get(1)) {
                let _ = names.define(k, v);
            }
        }
        names
    }

    fn meta_rows(&self, tab: &str) -> Vec<Vec<String>> {
        self.meta
            .extras
            .view
            .workbook
            .as_ref()
            .and_then(|wb| wb.get_sheet(tab))
            .map(|s| {
                s.rows()
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|c| match c {
                                CellEntry::Value(v) => crate::formula::format_value(v),
                                _ => String::new(),
                            })
                            .collect()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn upsert_meta_row(&mut self, tab: &str, headers: &[&str], vals: &[&str]) {
        let wb = self.ensure_workbook();
        let prev = wb.active_index();
        let mut rows = wb
            .get_sheet(tab)
            .map(|s| s.rows().to_vec())
            .unwrap_or_default();
        rows.push(
            vals.iter()
                .map(|s| CellEntry::Value(Value::Text((*s).to_owned())))
                .collect(),
        );
        let sheet = crate::domain::sheet::Sheet::new(
            headers.iter().map(|s| (*s).to_owned()).collect(),
            rows,
        );
        if let Some(idx) = wb.find_index(tab) {
            let _ = wb.delete_sheet(idx);
        }
        let _ = wb.add_sheet(tab, sheet);
        let _ = wb.switch_to(prev.min(wb.len().saturating_sub(1)));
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
