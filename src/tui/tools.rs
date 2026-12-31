//! Power-user TUI data commands: fill-down, find/replace, unfilter, pivot,
//! sparklines, dedup, and text-to-columns.

use crate::analytics::{column_numbers, sparkline};
use crate::domain::data_ops::{remove_duplicates, text_to_columns};
use crate::domain::formula::Value;
use crate::domain::sheet::CellEntry;
use crate::quality::{format_profile, profile_sheet};
use crate::recipe::{RecipeStep, fill_down};
use crate::tui::state::TuiApp;

impl TuiApp {
    /// Dispatch extended power commands entered via `:`.
    pub(crate) fn run_tool_command(&mut self, cmd: &str, args: &[&str]) {
        if self.tab_command(cmd, args)
            || self.v3_command(cmd, args)
            || self.v4_command(cmd, args)
            || self.row_command(cmd, args)
        {
            return;
        }
        match cmd {
            "filldown" | "fd" => self.tool_filldown(args),
            "replace" => self.tool_replace(args),
            "unfilter" | "reset" => self.tool_unfilter(),
            "pivot" => self.tool_pivot(args),
            "chart" => self.tool_chart(args),
            "fmt" => self.tool_fmt(args),
            "width" => self.tool_width(args),
            "freeze" => self.tool_freeze(args),
            "multisort" => self.tool_multisort(args),
            "goalseek" => self.tool_goalseek(args),
            "spark" => self.tool_spark(args),
            "dedup" => self.tool_dedup(args),
            "splitcol" => self.tool_splitcol(args),
            "validate" => self.tool_validate(args),
            "quality" => self.show_modal(
                "Data Quality Report",
                format_profile(&profile_sheet(&self.sheet), self.sheet.nrows()),
            ),
            "diagnose" | "diag" => self.tool_diagnose(),
            "clean" => self.tool_clean(),
            "explain" => self.tool_explain(),
            "ask" => self.tool_ask(args),
            "ollama" => {
                let (m, q) = match args {
                    [] => {
                        "Usage: :ollama [model] <question>".clone_into(&mut self.status);
                        return;
                    }
                    [only] => ("llama3.2", (*only).to_owned()),
                    [model, rest @ ..] => (*model, rest.join(" ")),
                };
                match crate::ai::ollama::ask_with_headers(m, &q, self.sheet.headers()) {
                    Ok(ans) => self.show_modal(&format!("Ollama ({m})"), ans),
                    Err(err) => self.status = format!("Ollama error: {err}"),
                }
            }
            "cf" => self.tool_cf(args),
            "recipe" => self.tool_save_recipe(args),
            other => self.status = format!("Unknown command ':{other}' (type :help)"),
        }
    }

    fn tool_filldown(&mut self, args: &[&str]) {
        let count = args
            .first()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or_else(|| {
                self.sheet
                    .nrows()
                    .saturating_sub(self.viewport.cursor_row + 1)
            });
        let start = self.active_ref();
        match fill_down(&mut self.sheet, &start, count) {
            Ok(n) => {
                self.meta.extras.recipe.push(RecipeStep::FillDown {
                    start_ref: start.clone(),
                    count,
                });
                self.meta.dirty = true;
                self.recompute();
                self.status = format!("Filled {n} row(s) down from {start}");
            }
            Err(err) => self.status = format!("Filldown error: {err}"),
        }
    }

    fn tool_replace(&mut self, args: &[&str]) {
        let (Some(&find), Some(&repl)) = (args.first(), args.get(1)) else {
            "Usage: :replace <find> <replacement>".clone_into(&mut self.status);
            return;
        };
        let mut count = 0usize;
        for r in 0..self.sheet.nrows() {
            for c in 0..self.sheet.ncols() {
                if let Some(CellEntry::Value(Value::Text(s))) = self.sheet.get(c, r)
                    && s.contains(find)
                {
                    let next = s.replace(find, repl);
                    self.sheet
                        .set_cell(c, r, CellEntry::Value(Value::Text(next)));
                    count += 1;
                }
            }
        }
        if count > 0 {
            self.meta.dirty = true;
            self.recompute();
        }
        self.status = format!("Replaced {count} cell(s)");
    }

    pub(crate) fn quick_filter_toggle(&mut self) {
        if self.meta.extras.backup_sheet.is_some() {
            self.tool_unfilter();
            return;
        }
        let (col, row) = (self.viewport.cursor_col, self.viewport.cursor_row);
        let Some(val) = self.eval_cache.get(row).and_then(|r| r.get(col)) else {
            return;
        };
        let target = crate::formula::format_value(val);
        let col_name = self.sheet.headers()[col].clone();
        self.meta.extras.backup_sheet = Some(self.sheet.clone());
        match crate::ops::filter_sheet(&self.sheet, &col_name, crate::ops::FilterOp::Eq, &target) {
            Ok(filtered) => {
                self.sheet = filtered;
                self.viewport.cursor_row = 0;
                self.viewport.row_offset = 0;
                self.recompute();
                self.status = format!(
                    "Filter {col_name}='{target}' ({} rows; Space clears)",
                    self.sheet.nrows()
                );
            }
            Err(err) => {
                self.meta.extras.backup_sheet = None;
                self.status = format!("Filter error: {err}");
            }
        }
    }

    pub(crate) fn quick_fill_down(&mut self) {
        let count = self
            .sheet
            .nrows()
            .saturating_sub(self.viewport.cursor_row + 1);
        if count == 0 {
            "Already at bottom row".clone_into(&mut self.status);
            return;
        }
        let count_s = count.to_string();
        self.tool_filldown(&[&count_s]);
    }

    fn tool_unfilter(&mut self) {
        if let Some(orig) = self.meta.extras.backup_sheet.take() {
            self.sheet = orig;
            self.viewport.cursor_row = 0;
            self.viewport.row_offset = 0;
            self.recompute();
            self.status = format!("Restored {} rows", self.sheet.nrows());
        } else {
            "No active filter to clear".clone_into(&mut self.status);
        }
    }

    pub(crate) fn quick_pivot_tab(&mut self) {
        let g_idx = self.viewport.cursor_col;
        let Some(g_name) = self.sheet.headers().get(g_idx).cloned() else {
            return;
        };
        let v_idx = (0..self.sheet.ncols())
            .find(|&c| {
                c != g_idx
                    && self
                        .eval_cache
                        .iter()
                        .any(|r| matches!(r.get(c), Some(Value::Number(_))))
            })
            .unwrap_or(g_idx);
        let v_name = self.sheet.headers()[v_idx].clone();
        let aggs = if v_idx == g_idx {
            vec![crate::pivot::PivotAgg::Count]
        } else {
            vec![
                crate::pivot::PivotAgg::Sum,
                crate::pivot::PivotAgg::Avg,
                crate::pivot::PivotAgg::Min,
                crate::pivot::PivotAgg::Max,
                crate::pivot::PivotAgg::Count,
            ]
        };
        self.open_pivot_tab(&[g_name.as_str()], &v_name, &aggs);
    }

    fn tool_pivot(&mut self, args: &[&str]) {
        let (Some(&g_spec), Some(&v)) = (args.first(), args.get(1)) else {
            "Usage: :pivot <group_col[,col2]> <val_col> [sum,avg,min,max,count,median]"
                .clone_into(&mut self.status);
            return;
        };
        let group_cols: Vec<&str> = g_spec.split(',').collect();
        let metrics = if let Some(&spec) = args.get(2) {
            match crate::pivot::parse_agg_list(spec) {
                Ok(list) => list,
                Err(err) => {
                    self.status = format!("Pivot error: {err}");
                    return;
                }
            }
        } else {
            vec![crate::pivot::PivotAgg::Sum, crate::pivot::PivotAgg::Count]
        };
        self.open_pivot_tab(&group_cols, v, &metrics);
    }

    fn open_pivot_tab(
        &mut self,
        group_cols: &[&str],
        val_col: &str,
        aggs: &[crate::pivot::PivotAgg],
    ) {
        match crate::pivot::pivot_sheet_multi(&self.sheet, group_cols, val_col, aggs) {
            Ok(pivot) => {
                let raw_name = format!("piv_{}", group_cols.join("_"));
                let wb = self.ensure_workbook();
                let mut name = raw_name.clone();
                let mut n = 2_usize;
                while wb.find_index(&name).is_some() {
                    name = format!("{raw_name}_{n}");
                    n += 1;
                }
                match wb.add_sheet(&name, pivot) {
                    Ok(idx) => {
                        self.switch_tab(idx);
                        self.status = format!("Pivot tab '{name}' (Alt+1 for data)");
                    }
                    Err(err) => self.status = format!("Pivot tab error: {err}"),
                }
            }
            Err(err) => self.status = format!("Pivot error: {err}"),
        }
    }

    fn tool_spark(&mut self, args: &[&str]) {
        let col = args.first().copied().unwrap_or("A");
        match column_numbers(&self.sheet, col) {
            Ok(nums) => self.status = format!("{col}: {}", sparkline(&nums)),
            Err(err) => self.status = format!("Spark error: {err}"),
        }
    }

    fn tool_dedup(&mut self, args: &[&str]) {
        let col_idx = match args.first() {
            Some(&sel) => match self.sheet.find_column(sel) {
                Ok(i) => i,
                Err(err) => {
                    self.status = format!("Dedup error: {err}");
                    return;
                }
            },
            None => self.viewport.cursor_col,
        };
        match remove_duplicates(&self.sheet, col_idx) {
            Ok((deduped, removed)) => {
                self.meta.extras.recipe.push(RecipeStep::Dedup {
                    col: self.sheet.headers()[col_idx].clone(),
                });
                self.sheet = deduped;
                self.meta.dirty = true;
                self.recompute();
                self.status = format!("Removed {removed} duplicate row(s)");
            }
            Err(err) => self.status = format!("Dedup error: {err}"),
        }
    }

    fn tool_splitcol(&mut self, args: &[&str]) {
        let (Some(&col_sel), Some(&delim)) = (args.first(), args.get(1)) else {
            "Usage: :splitcol <col> <delimiter>".clone_into(&mut self.status);
            return;
        };
        let res = self
            .sheet
            .find_column(col_sel)
            .and_then(|c| text_to_columns(&self.sheet, c, delim));
        match res {
            Ok(next) => {
                self.sheet = next;
                self.meta.dirty = true;
                self.recompute();
                self.status = format!("Split column '{col_sel}' on '{delim}'");
            }
            Err(err) => self.status = format!("Split error: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::tui::state::{Mode, TuiApp};

    #[test]
    fn tui_tools_filldown_unfilter_cf_replace_and_diagnose() -> AppResult<()> {
        let mut s = Sheet::new(
            vec!["region".to_owned(), "qty".to_owned(), "price".to_owned()],
            vec![],
        );
        s.set_input("A1", "North")?;
        s.set_input("B1", "2")?;
        s.set_input("C1", "10")?;
        s.set_input("A2", "South")?;
        s.set_input("B2", "3")?;
        s.set_input("C2", "20")?;
        let mut app = TuiApp::new(s, PathBuf::from("test.csv"));

        app.sheet.set_input("D1", "=B1*C1")?;
        app.recompute();
        app.run_command("goto D1");
        app.run_command("filldown 1");
        assert_eq!(app.eval_cache[1][3], Value::Number(60.0));

        app.run_command("filter region = North");
        assert_eq!(app.sheet.nrows(), 1);
        app.run_command("unfilter");
        assert_eq!(app.sheet.nrows(), 2);

        app.run_command("cf qty gt 2 green");
        assert_eq!(app.meta.extras.cond_rules.len(), 1);

        app.run_command("replace North East");
        assert_eq!(app.eval_cache[0][0], Value::Text("East".to_owned()));

        app.run_command("quality");
        assert_eq!(app.mode, Mode::Info);
        app.run_command("diagnose");
        assert!(app.status.contains("D1"));
        Ok(())
    }
}
