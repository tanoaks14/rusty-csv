//! TUI handlers for `v1.0.0` commands: `:eda`, `:freq`, `:rolling`,
//! `:insertcol`, `:delcol`, `:renamecol`.

use crate::analytics::column_numbers;
use crate::analytics_v1::{auto_eda, rolling_stats, value_counts};
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::tui::state::TuiApp;

impl TuiApp {
    /// Dispatch extended tab/v3/v4/row/v5 command modules.
    pub(crate) fn extra_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        self.tab_command(cmd, args)
            || self.v3_command(cmd, args)
            || self.v4_command(cmd, args)
            || self.row_command(cmd, args)
            || self.v5_command(cmd, args)
    }

    /// Dispatch `v1.0.0` data-science and column-editing commands.
    pub(crate) fn v5_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "eda" => self.tool_eda(),
            "freq" => self.tool_freq(args),
            "rolling" => self.tool_rolling(args),
            "insertcol" => self.tool_insertcol(args),
            "delcol" => self.tool_delcol(args),
            "renamecol" => self.tool_renamecol(args),
            _ => return false,
        }
        true
    }

    fn tool_eda(&mut self) {
        match auto_eda(&self.sheet) {
            Ok(report) => self.show_modal("Auto-EDA Report", report),
            Err(err) => self.status = format!("EDA error: {err}"),
        }
    }

    fn tool_freq(&mut self, args: &[&str]) {
        let Some(&col) = args.first() else {
            "Usage: :freq <col> [top]".clone_into(&mut self.status);
            return;
        };
        let top = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(20);
        match value_counts(&self.sheet, col, top) {
            Ok((total, items)) => {
                let tab = build_freq_sheet(&items);
                let label = format!("freq_{col}");
                let wb = self.ensure_workbook();
                let mut name = label.clone();
                let mut n = 2_usize;
                while wb.find_index(&name).is_some() {
                    name = format!("{label}_{n}");
                    n += 1;
                }
                if let Ok(idx) = wb.add_sheet(&name, tab) {
                    self.switch_tab(idx);
                    self.status = format!("Value counts for '{col}' ({total} rows)");
                }
            }
            Err(err) => self.status = format!("Freq error: {err}"),
        }
    }

    fn tool_rolling(&mut self, args: &[&str]) {
        let (Some(&col), Some(&win_s)) = (args.first(), args.get(1)) else {
            "Usage: :rolling <col> <window> [mean|sum|std|min|max|zscore]"
                .clone_into(&mut self.status);
            return;
        };
        let Ok(window) = win_s.parse::<usize>() else {
            self.status = format!("Invalid window '{win_s}'");
            return;
        };
        let op = args.get(2).copied().unwrap_or("mean");
        let vals = match column_numbers(&self.sheet, col) {
            Ok(v) => v,
            Err(err) => {
                self.status = format!("Rolling error: {err}");
                return;
            }
        };
        match rolling_stats(&vals, window, op) {
            Ok(rep) => self.show_modal(
                &format!("Rolling {}({col}, w={})", rep.op, rep.window),
                format!(
                    "Windows: {}\nMin:  {:.4}\nMax:  {:.4}\nMean: {:.4}\nHead: {:?}\nTail: {:?}",
                    rep.count, rep.min, rep.max, rep.mean, rep.head, rep.tail
                ),
            ),
            Err(err) => self.status = format!("Rolling error: {err}"),
        }
    }

    fn tool_insertcol(&mut self, args: &[&str]) {
        let name = args.first().copied().unwrap_or("");
        let idx = self.viewport.cursor_col;
        match self.sheet.insert_col(idx, name) {
            Ok(pos) => {
                self.meta.dirty = true;
                self.recompute();
                self.jump_to(self.viewport.cursor_row, pos);
                self.status = format!("Inserted column '{}'", self.sheet.headers()[pos]);
            }
            Err(err) => self.status = format!("Insert col error: {err}"),
        }
    }

    fn tool_delcol(&mut self, args: &[&str]) {
        let idx = match args.first() {
            Some(&sel) => match self.sheet.find_column(sel) {
                Ok(c) => c,
                Err(err) => {
                    self.status = format!("Delete col error: {err}");
                    return;
                }
            },
            None => self.viewport.cursor_col,
        };
        match self.sheet.delete_col(idx) {
            Ok(name) => {
                self.meta.dirty = true;
                self.recompute();
                self.jump_to(
                    self.viewport.cursor_row,
                    idx.min(self.sheet.ncols().saturating_sub(1)),
                );
                self.status = format!("Deleted column '{name}'");
            }
            Err(err) => self.status = format!("Delete col error: {err}"),
        }
    }

    fn tool_renamecol(&mut self, args: &[&str]) {
        let (Some(&old), Some(&new_name)) = (args.first(), args.get(1)) else {
            "Usage: :renamecol <old_col> <new_name>".clone_into(&mut self.status);
            return;
        };
        match self.sheet.rename_col(old, new_name) {
            Ok(_) => {
                self.meta.dirty = true;
                self.status = format!("Renamed '{old}' -> '{new_name}'");
            }
            Err(err) => self.status = format!("Rename col error: {err}"),
        }
    }
}

fn build_freq_sheet(items: &[crate::analytics_v1::ValueCount]) -> Sheet {
    let max_c = items.iter().map(|i| i.count).max().unwrap_or(1).max(1);
    let rows = items
        .iter()
        .map(|it| {
            let bar = "█".repeat((it.count * 20) / max_c);
            vec![
                CellEntry::Value(Value::Text(it.value.clone())),
                CellEntry::Value(Value::Number(f64::from(
                    u32::try_from(it.count).unwrap_or(u32::MAX),
                ))),
                CellEntry::Value(Value::Number(it.pct)),
                CellEntry::Value(Value::Number(it.cum_pct)),
                CellEntry::Value(Value::Text(bar)),
            ]
        })
        .collect();
    Sheet::new(
        vec![
            "value".into(),
            "count".into(),
            "pct".into(),
            "cum_pct".into(),
            "bar".into(),
        ],
        rows,
    )
}
