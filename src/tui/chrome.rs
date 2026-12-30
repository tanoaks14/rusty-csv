//! TUI chrome rendering: formula bar, status/command bar, and modal popups.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::tui::state::{Mode, TuiApp};

pub(crate) const BG: Color = Color::Rgb(22, 24, 32);
pub(crate) const HEADER_BG: Color = Color::Rgb(36, 40, 56);
pub(crate) const ACTIVE_HDR_BG: Color = Color::Rgb(58, 76, 118);
pub(crate) const CURSOR_BG: Color = Color::Rgb(72, 132, 210);
const STATUS_BG: Color = Color::Rgb(30, 34, 46);
const BORDER_FG: Color = Color::Rgb(68, 76, 102);

pub(crate) fn draw_formula_bar(frame: &mut Frame<'_>, app: &TuiApp, area: Rect) {
    let name = app
        .meta
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sheet");
    let dirty = if app.meta.dirty { " ● modified" } else { "" };
    let title = format!(" rusty-csv — {name}{dirty} ");

    let (text, accent) = if app.mode == Mode::Edit {
        let (before, after) = app.input.split_at_cursor();
        (format!("{before}▌{after}"), Color::Rgb(120, 220, 140))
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
    let border_fg = if app.mode == Mode::Edit {
        Color::Rgb(110, 200, 150)
    } else {
        BORDER_FG
    };
    let bar = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border_fg))
            .title(Span::styled(
                title,
                Style::default()
                    .fg(Color::Rgb(170, 185, 220))
                    .add_modifier(Modifier::BOLD),
            )),
    );
    frame.render_widget(bar, area);
}

pub(crate) fn draw_status_bar(frame: &mut Frame<'_>, app: &TuiApp, area: Rect) {
    let text = match app.mode {
        Mode::Command => {
            let (before, after) = app.input.split_at_cursor();
            format!(":{before}▌{after}")
        }
        Mode::Search => {
            let (before, after) = app.input.split_at_cursor();
            format!("/{before}▌{after}")
        }
        Mode::Edit => {
            if app.input.text.starts_with('=') {
                let hints =
                    crate::formula::suggest_completions(&app.input.text, app.sheet.headers());
                if hints.is_empty() {
                    " ENTER save+down | TAB save+right | ←/→ cursor | ESC cancel ".to_owned()
                } else {
                    format!(
                        " [{}]  |  ENTER save+down | TAB save+right | ESC cancel ",
                        hints.join(" ")
                    )
                }
            } else {
                " ENTER save+down | TAB save+right | ←/→ cursor | ESC cancel ".to_owned()
            }
        }
        Mode::Help | Mode::Stats | Mode::Info => " ESC / ENTER / Click close ".to_owned(),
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

pub(crate) fn draw_modal(frame: &mut Frame<'_>, area: Rect, title: &str, body: &str) {
    let w = area.width.saturating_sub(6).min(78);
    let h = area.height.saturating_sub(4).min(24);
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
                .title(format!(" {title} (Esc or Click to close) ")),
        );
    frame.render_widget(popup, rect);
}

pub(crate) fn help_body() -> &'static str {
    "Mouse
  Click cell         Select (click selected cell again to edit)
  Click header       Sort column ascending / descending
  Click formula bar  Edit active cell
  Scroll wheel       Scroll rows or columns smoothly

Navigation
  Arrows / h j k l   Move cell cursor
  Tab / Shift+Tab    Move right / left (commits edit when editing)
  PgUp/PgDn Ctrl+U/D Scroll by page
  Home/g, End/G      Top / bottom row   |   0, $   First / last col

Editing & Data
  Enter / F2 / e / i Edit active cell (full ←/→ cursor, paste works!)
  =                  Start a new formula
  Delete / Backspace Clear cell
  Ctrl+Z / u         Undo      |   Ctrl+Y / r   Redo
  Ctrl+S             Save file |   Ctrl+F / /   Search (n next)
  s / S              Sort active column asc / desc
  a / A              Add blank row / column

Commands (press :)
  :w [path] | :wq    Save / save & quit   |   :q / :q!  Quit
  :sort <col> [desc] Sort column          |   :filter <c> <op> <v>
  :eval <formula>    Evaluate formula     |   :addrow / :addcol [name]
  :goto <row|A1>     Jump to row or cell  |   :stats   Stats popup
  :unfilter          Clear active filter  |   :filldown [n]  Autofill
  :replace <a> <b>   Find & replace       |   :pivot <g> <v> PivotTable
  :spark <col>       Unicode sparkline    |   :dedup [col]   Deduplicate
  :splitcol <c> <d>  Text to columns      |   :validate <c> <rule>
  :quality           IQR/drift profile    |   :clean   AI review diffs
  :diagnose          Debug active formula |   :ask <q> NL -> formula
  :cf <c> <op> <v> <color>  Cond. format  |   :recipe [path] Save script"
}
