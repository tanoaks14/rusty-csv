//! Dark-mode Excel-style `ratatui` renderer with direct buffer virtualization.
//!
//! Only the visible viewport cells are written into `frame.buffer_mut()`, so
//! frame time is O(`rows_on_screen` x `cols_on_screen`) regardless of sheet size.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::Block;

use crate::domain::address::index_to_col;
use crate::domain::cond_fmt::{FormatTag, evaluate_rules};
use crate::domain::formula::Value;
use crate::domain::sheet::CellEntry;
use crate::formula::format_value;
use crate::ops::{format_summary, summarize_sheet};
use crate::tui::chrome::{
    ACTIVE_HDR_BG, BG, HEADER_BG, cell_style, draw_formula_bar, draw_modal, draw_status_bar,
    help_body, truncate_pad,
};
use crate::tui::state::{GridLayout, Mode, TuiApp};

/// Render the entire TUI frame and return `(visible_rows, visible_cols, layout)`.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &TuiApp) -> (usize, usize, GridLayout) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);

    let has_tabs = app
        .meta
        .extras
        .view
        .workbook
        .as_ref()
        .is_some_and(|wb| wb.len() > 1);
    let (formula_area, grid_area, status_area) = if has_tabs {
        let [tab_area, f_area, g_area, s_area] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .areas(area);
        crate::tui::tabs::draw_tab_bar(frame, app, tab_area);
        (f_area, g_area, s_area)
    } else {
        let [f_area, g_area, s_area] = Layout::vertical([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .areas(area);
        (f_area, g_area, s_area)
    };

    draw_formula_bar(frame, app, formula_area);
    let (vis_rows, mut layout) = draw_grid(app, grid_area, frame.buffer_mut());
    layout.formula_bottom_y = formula_area.bottom();
    draw_status_bar(frame, app, status_area);
    draw_active_modal(frame, app, area);
    (vis_rows, layout.cols.len().max(1), layout)
}

fn draw_active_modal(frame: &mut Frame<'_>, app: &TuiApp, area: Rect) {
    match app.mode {
        Mode::Help => draw_modal(frame, area, "Keyboard & Mouse Shortcuts", help_body()),
        Mode::Stats => {
            let summary = format_summary(&summarize_sheet(&app.sheet), app.sheet.nrows());
            draw_modal(frame, area, "Column Statistics", &summary);
        }
        Mode::Info => draw_modal(
            frame,
            area,
            &app.meta.extras.modal_title,
            &app.meta.extras.modal_body,
        ),
        Mode::CleanReview => draw_modal(frame, area, "AI Cleaning Review", &app.review_body()),
        _ => {}
    }
}

fn draw_grid(app: &TuiApp, area: Rect, buf: &mut Buffer) -> (usize, GridLayout) {
    let vis_rows = usize::from(area.height.saturating_sub(2)).max(1);
    let gutter_w = app.sheet.nrows().max(1).to_string().len().max(4) + 1;
    let gutter_u16 = u16::try_from(gutter_w).unwrap_or(5).min(area.width);
    let max_x = area.right();

    let mut cols: Vec<(usize, u16, u16)> = Vec::new();
    let mut x = area.x.saturating_add(gutter_u16);
    let freeze = app.meta.extras.view.freeze_cols.min(app.sheet.ncols());
    let iter_cols = (0..freeze).chain(app.viewport.col_offset.max(freeze)..app.sheet.ncols());
    for col in iter_cols {
        let w_usize = app.col_widths.get(col).copied().unwrap_or(8) + 2;
        let w = u16::try_from(w_usize).unwrap_or(10);
        if x >= max_x {
            break;
        }
        let draw_w = w.min(max_x.saturating_sub(x));
        if draw_w < 3 {
            break;
        }
        cols.push((col, x, draw_w));
        x = x.saturating_add(draw_w);
    }

    let layout = GridLayout {
        formula_bottom_y: area.y,
        grid_top_y: area.y,
        body_top_y: area.y.saturating_add(2),
        grid_bottom_y: area.bottom(),
        grid_left_x: area.x,
        gutter_w: gutter_u16,
        cols,
    };
    draw_grid_headers(app, &layout, buf);
    draw_grid_body(app, &layout, vis_rows, buf);
    (vis_rows, layout)
}

fn draw_grid_headers(app: &TuiApp, layout: &GridLayout, buf: &mut Buffer) {
    let y_let = layout.grid_top_y;
    let y_hdr = y_let.saturating_add(1);
    let corner_style = Style::default().bg(HEADER_BG).fg(Color::Rgb(130, 142, 175));
    let gw = usize::from(layout.gutter_w);
    buf.set_string(
        layout.grid_left_x,
        y_let,
        format!("{:>gw$}", ""),
        corner_style,
    );
    buf.set_string(
        layout.grid_left_x,
        y_hdr,
        format!("{:>gw$}", "# "),
        corner_style,
    );

    for &(col, x, w) in &layout.cols {
        let active = col == app.viewport.cursor_col;
        let bg = if active { ACTIVE_HDR_BG } else { HEADER_BG };
        let fg = if active {
            Color::White
        } else {
            Color::Rgb(185, 198, 228)
        };
        let style = Style::default().bg(bg).fg(fg).add_modifier(Modifier::BOLD);
        let width = usize::from(w);
        let sort_mark = match app.meta.last_sort {
            Some((c, true)) if c == col => " ▲",
            Some((c, false)) if c == col => " ▼",
            _ => "",
        };
        let badge = crate::tui::clipboard::col_type_badge(app, col);
        let letter = format!(
            "{:^width$}",
            format!("{}{badge}{sort_mark}", index_to_col(col))
        );
        let name = truncate_pad(&app.sheet.headers()[col], width.saturating_sub(1), false);
        buf.set_string(x, y_let, letter, style);
        buf.set_string(x, y_hdr, format!(" {name}"), style);
    }
}

fn draw_grid_body(app: &TuiApp, layout: &GridLayout, vis_rows: usize, buf: &mut Buffer) {
    let row_end = app
        .viewport
        .row_offset
        .saturating_add(vis_rows)
        .min(app.sheet.nrows());
    let num_w = usize::from(layout.gutter_w).saturating_sub(1);
    let active = (app.viewport.cursor_col, app.viewport.cursor_row);
    let preds = app.meta.extras.dag.precedents_of(active);
    let deps = app.meta.extras.dag.dependents_of(active);
    for (screen_r, row_idx) in (app.viewport.row_offset..row_end).enumerate() {
        let y = layout
            .body_top_y
            .saturating_add(u16::try_from(screen_r).unwrap_or(0));
        let row_active = row_idx == app.viewport.cursor_row;
        let gutter_style = Style::default()
            .bg(if row_active { ACTIVE_HDR_BG } else { HEADER_BG })
            .fg(if row_active {
                Color::White
            } else {
                Color::Rgb(140, 152, 185)
            });
        buf.set_string(
            layout.grid_left_x,
            y,
            format!("{:>num_w$} ", row_idx + 1),
            gutter_style,
        );

        for &(col_idx, x, w) in &layout.cols {
            draw_cell(app, buf, (col_idx, row_idx, x, w, y), (preds, deps));
        }
    }
}

type CellLineage<'a> = (&'a [(usize, usize)], &'a [(usize, usize)]);

fn draw_cell(
    app: &TuiApp,
    buf: &mut Buffer,
    pos: (usize, usize, u16, u16, u16),
    lineage: CellLineage<'_>,
) {
    let (col_idx, row_idx, x, w, y) = pos;
    let (preds, deps) = lineage;
    let spilled = app.meta.extras.view.spills.cells.get(&(col_idx, row_idx));
    let val = spilled.or_else(|| app.eval_cache.get(row_idx).and_then(|r| r.get(col_idx)));
    let is_formula = matches!(app.sheet.get(col_idx, row_idx), Some(CellEntry::Formula(_)));
    let is_cursor = row_idx == app.viewport.cursor_row && col_idx == app.viewport.cursor_col;
    let on_crosshair = row_idx == app.viewport.cursor_row || col_idx == app.viewport.cursor_col;
    let in_sel = app
        .meta
        .extras
        .view
        .selection
        .is_some_and(|s| s.contains(col_idx, row_idx));
    let fmt = app.meta.extras.view.formats.get(&col_idx).copied();
    let (text, right) = val.map_or_else(
        || (String::new(), false),
        |v| {
            let rendered = fmt.map_or_else(|| format_value(v), |f| f.format_value(v, format_value));
            (rendered, matches!(v, Value::Number(_)))
        },
    );
    let cf_tag = val.and_then(|v| evaluate_rules(&app.meta.extras.cond_rules, col_idx, v));
    let tint = if in_sel {
        Some(FormatTag::Blue)
    } else {
        cf_tag
    };
    let is_pred = preds.contains(&(col_idx, row_idx));
    let is_dep = deps.contains(&(col_idx, row_idx));
    let mut style = cell_style(val, is_formula, is_cursor, (row_idx, tint, is_pred, is_dep));
    if !is_cursor && !in_sel && tint.is_none() && !is_pred && !is_dep && on_crosshair {
        style = style.bg(Color::Rgb(32, 38, 54));
    }
    let inner = usize::from(w).saturating_sub(2);
    buf.set_string(
        x,
        y,
        format!(" {} ", truncate_pad(&text, inner, right)),
        style,
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::draw;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::tui::state::TuiApp;

    #[test]
    fn renders_formula_bar_headers_cells_layout_and_status() -> AppResult<()> {
        let mut s = Sheet::new(
            vec!["item".to_owned(), "qty".to_owned(), "total".to_owned()],
            vec![],
        );
        s.set_input("A1", "apple")?;
        s.set_input("B1", "3")?;
        s.set_input("C1", "=B1*10")?;
        let app = TuiApp::new(s, PathBuf::from("sales.csv"));

        let backend = TestBackend::new(80, 16);
        let Ok(mut terminal) = Terminal::new(backend);
        let mut captured_cols = 0;
        let _ = terminal.draw(|f| {
            let (_, _, layout) = draw(f, &app);
            captured_cols = layout.cols.len();
        });
        assert_eq!(captured_cols, 3);

        let buf = terminal.backend().buffer();
        let all: String = buf
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        assert!(all.contains("sales.csv"));
        assert!(all.contains("item"));
        assert!(all.contains("apple"));
        assert!(all.contains("30"));
        assert!(all.contains("1/1"));
        Ok(())
    }
}
