//! Cursor movement, scroll clamping, and mouse hit-testing for [`TuiApp`].

use crate::tui::state::TuiApp;

impl TuiApp {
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
