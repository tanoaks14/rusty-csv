//! Cursor movement, scroll clamping, and mouse hit-testing for [`TuiApp`].

use crate::domain::address::index_to_col;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::extract_precedents;
use crate::storage::wal::{WalEntry, append_edit};
use crate::tui::selection::{Selection, copy_range, paste_range};
use crate::tui::state::TuiApp;

impl TuiApp {
    pub(crate) fn commit_edit(&mut self, text: &str) {
        let (col, row) = (self.viewport.cursor_col, self.viewport.cursor_row);
        let entry = Sheet::parse_input(text);
        self.sheet.set_cell(col, row, entry.clone());
        let preds = match &entry {
            CellEntry::Formula(src) => extract_precedents(src),
            _ => Vec::new(),
        };
        self.meta.extras.dag.set_precedents((col, row), preds);
        self.meta
            .extras
            .recipe
            .push(crate::recipe::RecipeStep::SetCell {
                ref_str: self.active_ref(),
                raw: text.to_owned(),
            });
        if let Some(wal) = &self.meta.extras.wal_path
            && let (Ok(c), Ok(r)) = (u32::try_from(col), u32::try_from(row))
        {
            let _ = append_edit(
                wal,
                &WalEntry {
                    col: c,
                    row: r,
                    raw_input: text.to_owned(),
                },
            );
        }
        self.meta.dirty = true;
        self.recalc_cells(&[(col, row)]);
        self.status = format!("Updated {}", self.active_ref());
    }

    pub(crate) fn clear_active_cell(&mut self) {
        if self.sheet.nrows() == 0 || self.sheet.ncols() == 0 {
            return;
        }
        let (col, row) = (self.viewport.cursor_col, self.viewport.cursor_row);
        self.sheet.set_cell(col, row, CellEntry::Empty);
        self.meta.dirty = true;
        self.recalc_cells(&[(col, row)]);
        self.status = format!("Cleared {}", self.active_ref());
    }
    pub(crate) fn extend_selection(&mut self, dr: isize, dc: isize) {
        let anchor = self
            .meta
            .extras
            .view
            .selection
            .map_or((self.viewport.cursor_col, self.viewport.cursor_row), |s| {
                s.anchor
            });
        self.move_cursor(dr, dc);
        self.meta.extras.view.selection = Some(Selection {
            anchor,
            focus: (self.viewport.cursor_col, self.viewport.cursor_row),
        });
    }

    pub(crate) fn copy_active(&mut self) {
        let sel = self.meta.extras.view.selection.unwrap_or_else(|| {
            Selection::single(self.viewport.cursor_col, self.viewport.cursor_row)
        });
        let clip = copy_range(&self.sheet, sel);
        crate::tui::clipboard::os_copy(&crate::tui::clipboard::format_tsv(&clip));
        self.meta.extras.view.clipboard = Some(clip);
        self.status = format!(
            "Copied {} (+OS clipboard) — Ctrl+V to paste",
            self.active_ref()
        );
    }

    pub(crate) fn paste_active(&mut self) {
        if let Some(clip) = self.meta.extras.view.clipboard.clone() {
            let (c0, r0) = (self.viewport.cursor_col, self.viewport.cursor_row);
            let n = paste_range(&mut self.sheet, &clip, (c0, r0));
            let mut coords = Vec::with_capacity(n);
            for (dr, row) in clip.entries.iter().enumerate() {
                for dc in 0..row.len() {
                    coords.push((c0 + dc, r0 + dr));
                }
            }
            self.meta.dirty = true;
            self.recalc_cells(&coords);
            self.status = format!("Pasted {n} cell(s) at {}", self.active_ref());
            return;
        }
        if let Some(text) = crate::tui::clipboard::os_paste() {
            let (c0, r0) = (self.viewport.cursor_col, self.viewport.cursor_row);
            let mut coords = Vec::new();
            for (dr, line) in text.lines().enumerate() {
                for (dc, cell) in line.split('\t').enumerate() {
                    self.sheet
                        .set_cell(c0 + dc, r0 + dr, Sheet::parse_input(cell));
                    coords.push((c0 + dc, r0 + dr));
                }
            }
            self.meta.dirty = true;
            self.recalc_cells(&coords);
            self.status = format!("Pasted {} cell(s) from OS clipboard", coords.len());
            return;
        }
        "Clipboard empty (Ctrl+C first)".clone_into(&mut self.status);
    }

    pub(crate) fn resize_active_col(&mut self, delta: isize) {
        let col = self.viewport.cursor_col;
        let cur = self.col_widths.get(col).copied().unwrap_or(10);
        let next = cur.saturating_add_signed(delta).clamp(4, 48);
        self.meta.extras.view.custom_widths.insert(col, next);
        if let Some(slot) = self.col_widths.get_mut(col) {
            *slot = next;
        }
        self.status = format!("Column {} width = {next}", index_to_col(col));
    }
    pub(crate) fn handle_click(&mut self, x: u16, y: u16) {
        let layout = &self.meta.layout;
        if y < layout.formula_bottom_y {
            self.begin_edit(self.active_raw());
            return;
        }
        if y < layout.grid_top_y || y >= layout.grid_bottom_y {
            return;
        }
        let col_hit = layout
            .cols
            .iter()
            .find(|&&(_, cx, cw)| x >= cx && x < cx.saturating_add(cw))
            .map(|&(c, _, _)| c);
        let Some(col) = col_hit else {
            return;
        };
        if y < layout.body_top_y {
            let asc = self.meta.last_sort != Some((col, true));
            self.do_sort(col, asc);
            return;
        }
        let row = self.viewport.row_offset + usize::from(y - layout.body_top_y);
        if row >= self.sheet.nrows() {
            return;
        }
        if row == self.viewport.cursor_row && col == self.viewport.cursor_col {
            self.begin_edit(self.active_raw());
        } else {
            self.jump_to(row, col);
        }
    }

    pub(crate) fn scroll_rows(&mut self, delta: isize) {
        let max_off = self
            .sheet
            .nrows()
            .saturating_sub(self.viewport.visible_rows);
        self.viewport.row_offset = self
            .viewport
            .row_offset
            .saturating_add_signed(delta)
            .min(max_off);
    }

    pub(crate) fn scroll_cols(&mut self, delta: isize) {
        let max_off = self.sheet.ncols().saturating_sub(1);
        self.viewport.col_offset = self
            .viewport
            .col_offset
            .saturating_add_signed(delta)
            .min(max_off);
    }

    pub(crate) fn move_cursor(&mut self, dr: isize, dc: isize) {
        let max_row = self.sheet.nrows().saturating_sub(1);
        let max_col = self.sheet.ncols().saturating_sub(1);
        let next_row = self
            .viewport
            .cursor_row
            .saturating_add_signed(dr)
            .min(max_row);
        let next_col = self
            .viewport
            .cursor_col
            .saturating_add_signed(dc)
            .min(max_col);
        self.jump_to(next_row, next_col);
    }

    pub(crate) fn jump_to(&mut self, row: usize, col: usize) {
        self.viewport.cursor_row = row.min(self.sheet.nrows().saturating_sub(1));
        self.viewport.cursor_col = col.min(self.sheet.ncols().saturating_sub(1));
        self.clamp_scroll();
    }

    pub(crate) fn clamp_scroll(&mut self) {
        let v = &mut self.viewport;
        if v.cursor_row < v.row_offset {
            v.row_offset = v.cursor_row;
        } else if v.cursor_row >= v.row_offset.saturating_add(v.visible_rows) {
            v.row_offset = v
                .cursor_row
                .saturating_sub(v.visible_rows.saturating_sub(1));
        }
        if v.cursor_col < v.col_offset {
            v.col_offset = v.cursor_col;
        } else if v.cursor_col >= v.col_offset.saturating_add(v.visible_cols) {
            v.col_offset = v
                .cursor_col
                .saturating_sub(v.visible_cols.saturating_sub(1));
        }
    }
}
