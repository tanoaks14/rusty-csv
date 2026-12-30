//! Multi-sheet tab bar rendering, workbook tab commands, and interactive AI
//! `y`/`n`/`a`/`q` cleaning review mode.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::domain::sheet::{Sheet, parse_coords};
use crate::domain::workbook::Workbook;
use crate::tui::chrome::{ACTIVE_HDR_BG, HEADER_BG};
use crate::tui::state::{Mode, TuiApp};

/// Load a multi-sheet `.xlsx` workbook into tabs if `path` has 2+ sheets.
pub(crate) fn load_multi_xlsx(path: &std::path::Path, sheet: &mut Sheet) -> Option<Workbook> {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
        && let Ok(wb) = crate::storage::xlsx_read::read_xlsx_workbook(path)
        && wb.len() > 1
    {
        *sheet = wb.active().clone();
        return Some(wb);
    }
    None
}

/// Render the workbook tab strip when the session has 2+ tabs.
pub(crate) fn draw_tab_bar(frame: &mut Frame<'_>, app: &TuiApp, area: Rect) {
    let Some(wb) = &app.meta.extras.view.workbook else {
        return;
    };
    let mut spans = Vec::with_capacity(wb.len() * 2);
    for (idx, (name, _)) in wb.sheets().iter().enumerate() {
        let active = idx == wb.active_index();
        let style = if active {
            Style::default()
                .bg(ACTIVE_HDR_BG)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(HEADER_BG).fg(Color::Rgb(155, 168, 200))
        };
        spans.push(Span::styled(format!(" {}:{} ", idx + 1, name), style));
        spans.push(Span::styled(
            "│",
            Style::default().bg(HEADER_BG).fg(Color::Rgb(70, 78, 104)),
        ));
    }
    let bar = Paragraph::new(Line::from(spans)).style(Style::default().bg(HEADER_BG));
    frame.render_widget(bar, area);
}

impl TuiApp {
    pub(crate) fn ensure_workbook(&mut self) -> &mut Workbook {
        let tab_name = self
            .meta
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Sheet1")
            .to_owned();
        let active_sheet = self.sheet.clone();
        let wb = self
            .meta
            .extras
            .view
            .workbook
            .get_or_insert_with(|| Workbook::new(tab_name, active_sheet.clone()));
        *wb.active_mut() = active_sheet;
        wb
    }

    pub(crate) fn switch_tab(&mut self, idx: usize) {
        self.sync_active_into_workbook();
        let res = self.meta.extras.view.workbook.as_mut().map(|wb| {
            wb.switch_to(idx)?;
            Ok::<(String, Sheet), crate::error::AppError>((
                wb.active_name().to_owned(),
                wb.active().clone(),
            ))
        });
        match res {
            Some(Ok((name, next))) => {
                self.sheet = next;
                self.viewport.cursor_row = 0;
                self.viewport.cursor_col = 0;
                self.viewport.row_offset = 0;
                self.viewport.col_offset = 0;
                self.recompute();
                self.status = format!("Switched to tab '{name}'");
            }
            Some(Err(err)) => self.status = format!("Tab error: {err}"),
            None => "Only 1 sheet open (:newtab <name> to add)".clone_into(&mut self.status),
        }
    }

    pub(crate) fn tab_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "newtab" => self.cmd_newtab(args),
            "sheet" => self.cmd_sheet(args),
            "renametab" => self.cmd_renametab(args),
            "deltab" => self.cmd_deltab(),
            _ => return false,
        }
        true
    }

    fn cmd_newtab(&mut self, args: &[&str]) {
        let name = args.first().copied().unwrap_or("Sheet2");
        let empty = Sheet::new(vec!["A".to_owned(), "B".to_owned()], vec![]);
        match self.ensure_workbook().add_sheet(name, empty) {
            Ok(idx) => {
                self.switch_tab(idx);
                self.meta.dirty = true;
            }
            Err(err) => self.status = format!("Tab error: {err}"),
        }
    }

    fn cmd_sheet(&mut self, args: &[&str]) {
        let Some(&sel) = args.first() else {
            "Usage: :sheet <name|index>".clone_into(&mut self.status);
            return;
        };
        if let Ok(n) = sel.parse::<usize>()
            && n > 0
        {
            self.switch_tab(n - 1);
            return;
        }
        let found = self
            .meta
            .extras
            .view
            .workbook
            .as_ref()
            .and_then(|wb| wb.find_index(sel));
        match found {
            Some(idx) => self.switch_tab(idx),
            None => self.status = format!("Unknown tab '{sel}'"),
        }
    }

    fn cmd_renametab(&mut self, args: &[&str]) {
        let Some(&new_name) = args.first() else {
            "Usage: :renametab <name>".clone_into(&mut self.status);
            return;
        };
        let wb = self.ensure_workbook();
        let idx = wb.active_index();
        match wb.rename_sheet(idx, new_name) {
            Ok(()) => self.status = format!("Renamed tab to '{new_name}'"),
            Err(err) => self.status = format!("Tab error: {err}"),
        }
    }

    fn cmd_deltab(&mut self) {
        self.sync_active_into_workbook();
        let res = self.meta.extras.view.workbook.as_mut().map(|wb| {
            let idx = wb.active_index();
            wb.delete_sheet(idx)?;
            Ok::<(String, Sheet), crate::error::AppError>((
                wb.active_name().to_owned(),
                wb.active().clone(),
            ))
        });
        match res {
            Some(Ok((name, next))) => {
                self.sheet = next;
                self.meta.dirty = true;
                self.recompute();
                self.status = format!("Deleted tab; active: '{name}'");
            }
            Some(Err(err)) => self.status = format!("Tab error: {err}"),
            None => "Cannot delete the sole sheet".clone_into(&mut self.status),
        }
    }

    pub(crate) fn sync_active_into_workbook(&mut self) {
        if let Some(wb) = self.meta.extras.view.workbook.as_mut() {
            *wb.active_mut() = self.sheet.clone();
        }
    }

    pub(crate) fn review_body(&self) -> String {
        let Some(diff) = self.meta.extras.view.clean_queue.first() else {
            return "All review items handled.".to_owned();
        };
        let remaining = self.meta.extras.view.clean_queue.len();
        format!(
            "{remaining} item(s) remaining:\n\n  Cell:   {}\n  Before: '{}'\n  After:  '{}'\n  Reason: {}\n\nKeys: [y] apply  [n] skip  [a] apply all  [q/Esc] close",
            diff.cell_ref, diff.before, diff.after, diff.reason
        )
    }

    pub(crate) fn review_step(&mut self, apply_one: bool, apply_all: bool) {
        if apply_all {
            let items = std::mem::take(&mut self.meta.extras.view.clean_queue);
            let mut count = 0usize;
            for d in items {
                if d.after != "(review)"
                    && d.after != "=IFERROR(..., 0)"
                    && self.sheet.set_input(&d.cell_ref, &d.after).is_ok()
                {
                    count += 1;
                }
            }
            if count > 0 {
                self.meta.dirty = true;
                self.recompute();
            }
            self.mode = Mode::Normal;
            self.status = format!("Applied {count} cleaning change(s)");
            return;
        }
        if self.meta.extras.view.clean_queue.is_empty() {
            self.mode = Mode::Normal;
            return;
        }
        let item = self.meta.extras.view.clean_queue.remove(0);
        if apply_one
            && item.after != "(review)"
            && item.after != "=IFERROR(..., 0)"
            && let Ok((c, r)) = parse_coords(&item.cell_ref)
        {
            self.sheet.set_cell(c, r, Sheet::parse_input(&item.after));
            self.meta.dirty = true;
            self.recompute();
            self.status = format!("Applied fix to {}", item.cell_ref);
        } else if !apply_one {
            self.status = format!("Skipped {}", item.cell_ref);
        }
        if self.meta.extras.view.clean_queue.is_empty() {
            self.mode = Mode::Normal;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::tui::state::{Action, Mode, TuiApp};

    #[test]
    fn tabs_clean_review_formats_and_selection_paste_work() -> AppResult<()> {
        let mut s = Sheet::new(vec!["name".to_owned(), "price".to_owned()], vec![]);
        s.set_input("A1", "  apple   pie ")?;
        s.set_input("B1", "12.5")?;
        let mut app = TuiApp::new(s, PathBuf::from("test.csv"));

        app.run_command("fmt price currency");
        assert!(app.meta.extras.view.formats.contains_key(&1));
        app.run_command("freeze 1");
        assert_eq!(app.meta.extras.view.freeze_cols, 1);

        app.run_command("clean");
        assert_eq!(app.mode, Mode::CleanReview);
        app.apply(&Action::ReviewYes);
        assert_eq!(app.active_raw(), "apple pie");

        app.run_command("newtab Summary");
        assert_eq!(
            app.meta
                .extras
                .view
                .workbook
                .as_ref()
                .map(crate::domain::workbook::Workbook::len),
            Some(2)
        );
        app.apply(&Action::SwitchTab(0));
        assert_eq!(app.active_raw(), "apple pie");
        Ok(())
    }
}
