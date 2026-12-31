//! TUI chrome rendering: formula bar, status/command bar, and modal popups.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::domain::cond_fmt::FormatTag;
use crate::domain::formula::Value;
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
    let text = status_text(app);
    let bar =
        Paragraph::new(text).style(Style::default().bg(STATUS_BG).fg(Color::Rgb(195, 206, 230)));
    frame.render_widget(bar, area);
}

fn status_text(app: &TuiApp) -> String {
    match app.mode {
        Mode::Command => command_status_text(app),
        Mode::Search => {
            let (before, after) = app.input.split_at_cursor();
            format!(" [SEARCH] /{before}▌{after}")
        }
        Mode::Edit => edit_status_text(app),
        Mode::Help | Mode::Stats | Mode::Info => " [MODAL] ESC / ENTER / Click close ".to_owned(),
        Mode::CleanReview => " [REVIEW] y apply | n skip | a apply all | q/Esc close ".to_owned(),
        Mode::Normal => normal_status_text(app),
    }
}

fn edit_status_text(app: &TuiApp) -> String {
    if app.input.text.starts_with('=') {
        let hints = crate::formula::suggest_completions(&app.input.text, app.sheet.headers());
        if !hints.is_empty() {
            return format!(
                " [EDIT] Tab: {}  |  ENTER save | ESC cancel ",
                hints.join("  ")
            );
        }
    }
    " [EDIT] ENTER save+down | TAB save+right | ←/→ cursor | ESC cancel ".to_owned()
}

fn command_status_text(app: &TuiApp) -> String {
    let (before, after) = app.input.split_at_cursor();
    let hints = crate::tui::cmd_complete::command_hints(&app.input.text, app.sheet.headers());
    let items = crate::tui::cmd_complete::format_col_hint(app.sheet.headers(), &app.input.text);
    let list = if items.is_empty() {
        String::new()
    } else {
        format!("  [Tab: {}]", items.join("  "))
    };
    let usage = hints.usage.map_or_else(String::new, |u| format!("  ({u})"));
    format!(" [CMD] :{before}▌{after}{list}{usage}")
}

fn normal_status_text(app: &TuiApp) -> String {
    let nrows = app.sheet.nrows();
    let pos = if nrows == 0 {
        "0/0".to_owned()
    } else {
        format!("{}/{nrows}", app.viewport.cursor_row + 1)
    };
    let sel_info = app
        .meta
        .extras
        .view
        .selection
        .map(|sel| {
            let (c, sum, avg) = sel.numeric_stats(&app.eval_cache);
            if c > 0 {
                format!(" | SEL n={c} sum={sum:.2} avg={:.2}", avg.unwrap_or(0.0))
            } else {
                String::new()
            }
        })
        .unwrap_or_default();
    let clip_info = app
        .meta
        .extras
        .view
        .clipboard
        .as_ref()
        .map(|clip| {
            let rows = clip.entries.len();
            let cols = clip.entries.first().map_or(0, Vec::len);
            format!(" | CLIP {rows}x{cols}")
        })
        .unwrap_or_default();
    format!(
        " [NORMAL] {pos} | {}{sel_info}{clip_info} | {} ",
        app.active_ref(),
        app.status
    )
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

pub(crate) fn cell_style(
    val: Option<&Value>,
    is_formula: bool,
    is_cursor: bool,
    ctx: (usize, Option<FormatTag>, bool, bool),
) -> Style {
    let (row_idx, cf_tag, is_pred, is_dep) = ctx;
    if is_cursor {
        return Style::default()
            .bg(CURSOR_BG)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD);
    }
    let base_bg = if row_idx.is_multiple_of(2) {
        BG
    } else {
        Color::Rgb(27, 30, 40)
    };
    let bg = match (cf_tag, is_pred, is_dep) {
        (Some(FormatTag::Green), _, _) => Color::Rgb(26, 66, 44),
        (Some(FormatTag::Red), _, _) => Color::Rgb(84, 30, 34),
        (Some(FormatTag::Yellow), _, _) => Color::Rgb(80, 66, 22),
        (Some(FormatTag::Blue), _, _) => Color::Rgb(34, 62, 108),
        (None, true, _) => Color::Rgb(28, 56, 76),
        (None, false, true) => Color::Rgb(30, 62, 46),
        (None, false, false) => base_bg,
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

pub(crate) fn truncate_pad(text: &str, width: usize, right_align: bool) -> String {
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
  s / S              Sort active col   |   p   Instant pivot tab
  Space              Quick-filter cell |   f   Fill-down to bottom
  a / A              Add blank row/col |   Ctrl+P / :  Commands (Tab)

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
  :cf <c> <op> <v> <color>  Cond. format  |   :recipe [path] Save script
  :fmt <col> <currency|percent|fixed2|thousands>   |   :freeze <n>
  :width <col> <n>  (or [ / ])   |   :multisort <c1> <dir> <c2> <dir>
  :chart <lbl> <val>  Bar chart  |   :goalseek <in> <f> <target>
  :newtab <n> | :sheet <n|i> | :renametab <n> | :deltab  (Alt+1..9)
  :insertrow [top|mid|row] | :delrow [pos] | :duprow | :insertpaste [pos]
  :autofit [col|all] | :sql <SELECT...> | :plot <kind> <c1> [c2] | :automl <y>
  o/O row below/above | D del row | y yank row | P insert-paste | w fit
  Shift+Arrows Select | Ctrl+C/X/V Copy/Cut/Paste | ↑/↓ cmd history"
}
