//! Dark-mode Excel-style `ratatui` renderer with direct buffer virtualization.
//!
//! Only the visible viewport cells are written into `frame.buffer_mut()`, so
//! frame time is O(`rows_on_screen` x `cols_on_screen`) regardless of sheet size.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::domain::address::index_to_col;
use crate::domain::formula::Value;
use crate::domain::sheet::CellEntry;
use crate::formula::format_value;
use crate::ops::{format_summary, summarize_sheet};
use crate::tui::state::{Mode, TuiApp};

const BG: Color = Color::Rgb(22, 24, 32);
const HEADER_BG: Color = Color::Rgb(36, 40, 56);
const ACTIVE_HDR_BG: Color = Color::Rgb(58, 76, 118);
const CURSOR_BG: Color = Color::Rgb(72, 132, 210);
const STATUS_BG: Color = Color::Rgb(30, 34, 46);
const BORDER_FG: Color = Color::Rgb(68, 76, 102);

/// Render the entire TUI frame and return `(visible_rows, visible_cols)` for scroll clamping.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &TuiApp) -> (usize, usize) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);

    let [formula_area, grid_area, status_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_formula_bar(frame, app, formula_area);
    let vis = draw_grid(app, grid_area, frame.buffer_mut());
    draw_status_bar(frame, app, status_area);

    match app.mode {
        Mode::Help => draw_modal(frame, area, "Keyboard Shortcuts", help_body()),
        Mode::Stats => {
            let summary = format_summary(&summarize_sheet(&app.sheet), app.sheet.nrows());
            draw_modal(frame, area, "Column Statistics", &summary);
        }
        _ => {}
    }
    vis
}

fn draw_formula_bar(frame: &mut Frame<'_>, app: &TuiApp, area: Rect) {
    let name = app
        .meta
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sheet");
    let dirty = if app.meta.dirty { " ● modified" } else { "" };
    let title = format!(" rusty-csv — {name}{dirty} ");

    let (text, accent) = if app.mode == Mode::Edit {
        (format!("{}▌", app.input), Color::Rgb(120, 220, 140))
    } else {
        (app.active_raw(), Color::Rgb(210, 220, 240))
    };

    let line = Line::from(vec![
        Span::styled(
            format!(" {} ", app.active_ref()),
            Style::default()
                .bg(ACTIVE_HDR_BG)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" ƒ ", Style::default().fg(Color::Rgb(110, 200, 150))),
        Span::styled(text, Style::default().fg(accent)),
    ]);

    let bar = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if app.mode == Mode::Edit {
                Color::Rgb(110, 200, 150)
            } else {
                BORDER_FG
            }))
            .title(Span::styled(
                title,
                Style::default()
                    .fg(Color::Rgb(170, 185, 220))
                    .add_modifier(Modifier::BOLD),
            )),
    );
    frame.render_widget(bar, area);
}

fn draw_grid(app: &TuiApp, area: Rect, buf: &mut Buffer) -> (usize, usize) {
    let vis_rows = usize::from(area.height.saturating_sub(2)).max(1);
    let gutter_w = app.sheet.nrows().max(1).to_string().len().max(4) + 1;
    let gutter_u16 = u16::try_from(gutter_w).unwrap_or(5).min(area.width);
    let max_x = area.right();

    // Compute visible columns fitting inside terminal width.
    let mut cols: Vec<(usize, u16, u16)> = Vec::new();
    let mut x = area.x.saturating_add(gutter_u16);
    for col in app.viewport.col_offset..app.sheet.ncols() {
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

    let geom = GridGeom {
        area,
        gutter_w: gutter_u16,
        vis_rows,
    };
    draw_grid_headers(app, geom, buf, &cols);
    draw_grid_body(app, geom, buf, &cols);

    (vis_rows, cols.len().max(1))
}

#[derive(Clone, Copy)]
struct GridGeom {
    area: Rect,
    gutter_w: u16,
    vis_rows: usize,
}

fn draw_grid_headers(app: &TuiApp, geom: GridGeom, buf: &mut Buffer, cols: &[(usize, u16, u16)]) {
    let area = geom.area;
    let gutter_w = geom.gutter_w;
    let y_let = area.y;
    let y_hdr = area.y.saturating_add(1);
    let corner_style = Style::default().bg(HEADER_BG).fg(Color::Rgb(130, 142, 175));
    buf.set_string(
        area.x,
        y_let,
        format!("{:>width$}", "", width = usize::from(gutter_w)),
        corner_style,
    );
    buf.set_string(
        area.x,
        y_hdr,
        format!("{:>width$}", "# ", width = usize::from(gutter_w)),
        corner_style,
    );

    for &(col, x, w) in cols {
        let active = col == app.viewport.cursor_col;
        let bg = if active { ACTIVE_HDR_BG } else { HEADER_BG };
        let fg = if active {
            Color::White
        } else {
            Color::Rgb(185, 198, 228)
        };
        let style = Style::default().bg(bg).fg(fg).add_modifier(Modifier::BOLD);
        let width = usize::from(w);
        let letter = format!("{:^width$}", index_to_col(col));
        let name = truncate_pad(&app.sheet.headers()[col], width.saturating_sub(1), false);
        buf.set_string(x, y_let, letter, style);
        buf.set_string(x, y_hdr, format!(" {name}"), style);
    }
}

fn draw_grid_body(app: &TuiApp, geom: GridGeom, buf: &mut Buffer, cols: &[(usize, u16, u16)]) {
    let area = geom.area;
    let gutter_w = geom.gutter_w;
    let vis_rows = geom.vis_rows;
    let body_y = area.y.saturating_add(2);
    let row_end = app
        .viewport
        .row_offset
        .saturating_add(vis_rows)
        .min(app.sheet.nrows());
    for (screen_r, row_idx) in (app.viewport.row_offset..row_end).enumerate() {
        let y = body_y.saturating_add(u16::try_from(screen_r).unwrap_or(0));
        let row_active = row_idx == app.viewport.cursor_row;
        let gutter_style = Style::default()
            .bg(if row_active { ACTIVE_HDR_BG } else { HEADER_BG })
            .fg(if row_active {
                Color::White
            } else {
                Color::Rgb(140, 152, 185)
            });
        let num_label = format!(
            "{:>width$} ",
            row_idx + 1,
            width = usize::from(gutter_w).saturating_sub(1)
        );
        buf.set_string(area.x, y, num_label, gutter_style);

        for &(col_idx, x, w) in cols {
            let val = app.eval_cache.get(row_idx).and_then(|r| r.get(col_idx));
            let is_formula = matches!(app.sheet.get(col_idx, row_idx), Some(CellEntry::Formula(_)));
            let is_cursor = row_active && col_idx == app.viewport.cursor_col;
            let (text, right) = val.map_or_else(
                || (String::new(), false),
                |v| (format_value(v), matches!(v, Value::Number(_))),
            );
            let style = cell_style(val, is_formula, is_cursor, row_idx);
            let inner = usize::from(w).saturating_sub(2);
            let cell_str = format!(" {} ", truncate_pad(&text, inner, right));
            buf.set_string(x, y, cell_str, style);
        }
    }
}

fn cell_style(val: Option<&Value>, is_formula: bool, is_cursor: bool, row_idx: usize) -> Style {
    if is_cursor {
        return Style::default()
            .bg(CURSOR_BG)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD);
    }
    let bg = if row_idx.is_multiple_of(2) {
        BG
    } else {
        Color::Rgb(27, 30, 40)
    };
    let fg = match val {
        Some(Value::Error(_)) => {
            return Style::default()
                .bg(bg)
                .fg(Color::Rgb(255, 105, 105))
                .add_modifier(Modifier::BOLD);
        }
        Some(Value::Bool(_)) => Color::Rgb(240, 200, 100),
        Some(Value::Date(_)) => Color::Rgb(190, 150, 245),
        Some(Value::Number(_)) if is_formula => Color::Rgb(120, 225, 155),
        Some(Value::Number(_)) => Color::Rgb(120, 195, 245),
        _ if is_formula => Color::Rgb(120, 225, 155),
        _ => Color::Rgb(220, 224, 236),
    };
    Style::default().bg(bg).fg(fg)
}

fn draw_status_bar(frame: &mut Frame<'_>, app: &TuiApp, area: Rect) {
    let text = match app.mode {
        Mode::Command => format!(":{}▌", app.input),
        Mode::Search => format!("/{}▌", app.input),
        Mode::Edit => " ENTER save cell | ESC cancel ".to_owned(),
        Mode::Help | Mode::Stats => " ESC / ENTER close ".to_owned(),
        Mode::Normal => {
            let nrows = app.sheet.nrows();
            let pos = if nrows == 0 {
                "0/0".to_owned()
            } else {
                format!("{}/{nrows}", app.viewport.cursor_row + 1)
            };
            format!(" {pos} | {} | {} ", app.active_ref(), app.status)
        }
    };
    let bar =
        Paragraph::new(text).style(Style::default().bg(STATUS_BG).fg(Color::Rgb(195, 206, 230)));
    frame.render_widget(bar, area);
}

fn draw_modal(frame: &mut Frame<'_>, area: Rect, title: &str, body: &str) {
    let w = area.width.saturating_sub(6).min(78);
    let h = area.height.saturating_sub(4).min(20);
    let rect = Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + (area.height.saturating_sub(h)) / 2,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);
    let popup = Paragraph::new(body)
        .wrap(Wrap { trim: false })
        .style(Style::default().bg(HEADER_BG).fg(Color::White))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Rgb(120, 175, 240)))
                .title(format!(" {title} (Esc to close) ")),
        );
    frame.render_widget(popup, rect);
}

fn truncate_pad(text: &str, width: usize, right_align: bool) -> String {
    let clean = text.replace(['\n', '\r'], " ");
    let count = clean.chars().count();
    let trimmed = if count <= width {
        clean
    } else if width <= 1 {
        clean.chars().take(width).collect()
    } else {
        let mut s: String = clean.chars().take(width - 1).collect();
        s.push('…');
        s
    };
    if right_align {
        format!("{trimmed:>width$}")
    } else {
        format!("{trimmed:<width$}")
    }
}

fn help_body() -> &'static str {
    "Navigation
  Arrows / h j k l   Move cell cursor
  PgUp / PgDn        Scroll by page
  Home/g, End/G      Jump to top / bottom row
  0, $               Jump to first / last column

Editing & Data
  Enter              Edit cell (supports =formulas!)
  =                  Start a new formula
  Delete / Backspace Clear cell
  u / Ctrl+r / r     Undo / Redo
  s / S              Sort active column asc / desc
  /  then  n         Search / next match

Commands (press :)
  :w [path]          Save CSV or RCF
  :sort <col> [desc] Sort column
  :filter <c> <op> v Filter rows (e.g. :filter qty >= 3)
  :eval <formula>    Evaluate formula in status bar
  :goto <row|A1>     Jump to row or cell
  :stats             Column summary popup
  :q / :q! / :wq     Quit / force quit / save & quit"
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
    fn renders_formula_bar_headers_cells_and_status() -> AppResult<()> {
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
        let _ = terminal.draw(|f| {
            let _ = draw(f, &app);
        });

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
