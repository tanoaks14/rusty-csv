//! Incremental 1M-row `eval_cache` sync, column width sampling, and autofit.

use crate::domain::address::index_to_col;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::{
    SheetResolver, compute_spills, eval_sheet_all, extract_precedents, format_value,
};
use crate::tui::state::TuiApp;

const MAX_COL_WIDTH: usize = 24;
const MIN_COL_WIDTH: usize = 6;
const WIDTH_SAMPLE_ROWS: usize = 512;

/// Compute bounded initial column widths from a sampled prefix of `cache`.
pub(super) fn compute_widths(sheet: &Sheet, cache: &[Vec<Value>]) -> Vec<usize> {
    (0..sheet.ncols())
        .map(|c| {
            let mut w = MIN_COL_WIDTH
                .max(index_to_col(c).chars().count())
                .max(sheet.headers()[c].chars().count());
            for row in cache.iter().take(WIDTH_SAMPLE_ROWS) {
                if let Some(val) = row.get(c) {
                    w = w.max(format_value(val).chars().count());
                }
            }
            w.min(MAX_COL_WIDTH)
        })
        .collect()
}

impl TuiApp {
    /// Full recalculation of `eval_cache`, spills, widths, and dependency graph.
    pub(crate) fn recompute(&mut self) {
        self.eval_cache = eval_sheet_all(&self.sheet);
        self.meta.extras.view.spills = compute_spills(&self.sheet, &self.eval_cache);
        let mut widths = compute_widths(&self.sheet, &self.eval_cache);
        for (&col, &custom) in &self.meta.extras.view.custom_widths {
            if let Some(slot) = widths.get_mut(col) {
                *slot = custom;
            }
        }
        self.col_widths = widths;
        self.rebuild_dag();
        self.clamp_scroll();
    }

    /// Incrementally recalculate only `coords` and their transitive dependents.
    pub(crate) fn recalc_cells(&mut self, coords: &[(usize, usize)]) {
        if coords.is_empty() {
            return;
        }
        if self.eval_cache.len() != self.sheet.nrows()
            || coords
                .iter()
                .any(|&(c, r)| self.eval_cache.get(r).and_then(|row| row.get(c)).is_none())
        {
            self.recompute();
            return;
        }
        let mut saw_formula = false;
        for &(col, row) in coords {
            let preds = match self.sheet.get(col, row) {
                Some(CellEntry::Formula(src)) => {
                    saw_formula = true;
                    extract_precedents(src)
                }
                _ => Vec::new(),
            };
            self.meta.extras.dag.set_precedents((col, row), preds);
        }
        self.meta
            .extras
            .dag
            .recalc_dirty(&self.sheet, &mut self.eval_cache, coords);
        if saw_formula || !self.meta.extras.view.spills.cells.is_empty() {
            self.meta.extras.view.spills = compute_spills(&self.sheet, &self.eval_cache);
        }
        self.clamp_scroll();
    }

    /// Fast `O(N)` row-pointer shift into `eval_cache` when no formulas depend on row indices.
    pub(crate) fn sync_row_inserted(&mut self, idx: usize) {
        if self.meta.extras.dag.is_empty()
            && self.eval_cache.len() + 1 == self.sheet.nrows()
            && self.sheet.ncols() == self.col_widths.len()
            && idx <= self.eval_cache.len()
        {
            let resolver = SheetResolver::new(&self.sheet);
            let ncols = self.sheet.ncols();
            let mut row_vals = Vec::with_capacity(ncols);
            for col in 0..ncols {
                row_vals.push(
                    resolver
                        .eval_coords(col, idx)
                        .unwrap_or_else(|| Value::Text(String::new())),
                );
            }
            self.eval_cache.insert(idx, row_vals);
            self.clamp_scroll();
            return;
        }
        self.recompute();
    }

    /// Fast `O(N)` row-pointer removal from `eval_cache` when no formulas exist.
    pub(crate) fn sync_row_deleted(&mut self, idx: usize) {
        if self.meta.extras.dag.is_empty()
            && self.eval_cache.len() == self.sheet.nrows() + 1
            && idx < self.eval_cache.len()
        {
            self.eval_cache.remove(idx);
            self.clamp_scroll();
            return;
        }
        self.recompute();
    }

    pub(crate) fn autofit_col(&mut self, col_opt: Option<usize>) {
        let targets: Vec<usize> = match col_opt {
            Some(c) if c < self.sheet.ncols() => vec![c],
            _ => (0..self.sheet.ncols()).collect(),
        };
        for c in &targets {
            self.meta.extras.view.custom_widths.remove(c);
            let mut w = MIN_COL_WIDTH
                .max(index_to_col(*c).chars().count())
                .max(self.sheet.headers()[*c].chars().count());
            for row in self.eval_cache.iter().take(WIDTH_SAMPLE_ROWS) {
                if let Some(val) = row.get(*c) {
                    w = w.max(format_value(val).chars().count());
                }
            }
            if let Some(val) = self
                .eval_cache
                .get(self.viewport.cursor_row)
                .and_then(|r| r.get(*c))
            {
                w = w.max(format_value(val).chars().count());
            }
            if let Some(slot) = self.col_widths.get_mut(*c) {
                *slot = w.min(40);
            }
        }
        self.status = if targets.len() == 1 {
            format!("Auto-fit column {}", index_to_col(targets[0]))
        } else {
            format!("Auto-fit {} columns", targets.len())
        };
    }
}
