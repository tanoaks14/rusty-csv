//! Virtualized dark-mode Excel TUI powered by `ratatui` and `crossterm`.
//!
//! Full mouse capture (click cells, double-click to edit, click headers to
//! sort, scroll wheel), bracketed paste, key repeat, Excel shortcuts, and
//! idle-0%-CPU redraw (redraws only on input or resize).

mod chrome;
mod clipboard;
mod cmd_complete;
mod commands;
mod nav;
mod render;
pub mod selection;
mod state;
mod tabs;
mod tools;
mod tools_ai;
mod tools_v3;
mod tools_v4;
mod types;

use std::io;
use std::path::Path;
use std::time::Duration;

use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::error::{AppError, AppResult};
use crate::ops::load_sheet;
pub use state::{Action, Mode, QuitState, TuiApp};

/// Guard that always restores terminal state on exit or error.
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> AppResult<Self> {
        enable_raw_mode().map_err(|e| AppError::Storage(format!("raw mode error: {e}")))?;
        if let Err(err) = execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste
        ) {
            let _ = disable_raw_mode();
            return Err(AppError::Storage(format!("terminal setup error: {err}")));
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ = disable_raw_mode();
    }
}

/// Open `path` (CSV, RCF, or huge CSV via streaming window) in the TUI,
/// automatically replaying any orphaned `.rcf.wal` crash-recovery log.
pub fn run_tui(path: &Path) -> AppResult<()> {
    let (mut sheet, banner) = load_sheet_with_recovery(path)?;
    let wb_opt = tabs::load_multi_xlsx(path, &mut sheet);
    let wal_path = path.with_extension("rcf.wal");
    let recovered = crate::storage::wal::replay_wal(&wal_path, &mut sheet).unwrap_or(0);
    let mut app = TuiApp::new(sheet, path.to_path_buf());
    app.meta.extras.wal_path = Some(wal_path);
    app.meta.extras.view.workbook = wb_opt;
    if recovered > 0 {
        app.meta.dirty = true;
        app.status = format!("Recovered {recovered} edit(s) from WAL — Ctrl+S to save");
    } else if let Some(msg) = banner {
        app.status = msg;
    }
    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)
        .map_err(|e| AppError::Storage(format!("terminal init error: {e}")))?;

    loop {
        if app.meta.needs_redraw {
            app.meta.needs_redraw = false;
            let mut drawn = (
                app.viewport.visible_rows,
                app.viewport.visible_cols,
                app.meta.layout.clone(),
            );
            terminal
                .draw(|frame| {
                    drawn = render::draw(frame, &app);
                })
                .map_err(|e| AppError::Storage(format!("render error: {e}")))?;
            app.meta.layout = drawn.2;
            app.set_viewport_size(drawn.0, drawn.1);
        }
        if app.meta.quit == QuitState::Exiting {
            break;
        }
        if event::poll(Duration::from_millis(250))
            .map_err(|e| AppError::Storage(format!("event poll error: {e}")))?
        {
            handle_event(&mut app)?;
        }
    }
    Ok(())
}

fn load_sheet_with_recovery(
    path: &Path,
) -> AppResult<(crate::domain::sheet::Sheet, Option<String>)> {
    match load_sheet(path) {
        Ok(sheet) => Ok((sheet, None)),
        Err(err) if err.to_string().contains("interactive limit") => {
            let win = crate::storage::stream_csv::read_csv_window(path, 0, 5_000)?;
            let mut rows = Vec::with_capacity(win.rows.len());
            for raw_row in win.rows {
                rows.push(
                    raw_row
                        .into_iter()
                        .map(|s| crate::domain::sheet::Sheet::parse_input(&s))
                        .collect(),
                );
            }
            let msg = format!(
                "Streaming preview: first {} of {} rows",
                rows.len(),
                win.total_rows
            );
            Ok((
                crate::domain::sheet::Sheet::new(win.headers, rows),
                Some(msg),
            ))
        }
        Err(err) => Err(err),
    }
}

fn handle_event(app: &mut TuiApp) -> AppResult<()> {
    match event::read().map_err(|e| AppError::Storage(format!("event read error: {e}")))? {
        Event::Key(key) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
            if let Some(action) = map_key(key, app.mode) {
                app.apply(&action);
            }
        }
        Event::Mouse(mouse) => {
            if let Some(action) = map_mouse(mouse) {
                app.apply(&action);
            }
        }
        Event::Paste(text) => app.apply(&Action::Paste(text)),
        Event::Resize(_, _) => app.meta.needs_redraw = true,
        _ => {}
    }
    Ok(())
}

fn map_mouse(mouse: MouseEvent) -> Option<Action> {
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => Some(Action::Click(mouse.column, mouse.row)),
        MouseEventKind::ScrollUp => Some(Action::ScrollRows(-3)),
        MouseEventKind::ScrollDown => Some(Action::ScrollRows(3)),
        MouseEventKind::ScrollLeft => Some(Action::ScrollCols(-1)),
        MouseEventKind::ScrollRight => Some(Action::ScrollCols(1)),
        _ => None,
    }
}

fn map_key(key: KeyEvent, mode: Mode) -> Option<Action> {
    if matches!(mode, Mode::Edit | Mode::Command | Mode::Search) {
        return map_input_key(key);
    }
    if mode == Mode::CleanReview {
        return map_review_key(key);
    }
    if let Some(mod_action) = map_modified_key(key) {
        return Some(mod_action);
    }
    map_normal_key(key)
}

fn map_review_key(key: KeyEvent) -> Option<Action> {
    match key.code {
        KeyCode::Char('y' | 'Y') => Some(Action::ReviewYes),
        KeyCode::Char('n' | 'N') => Some(Action::ReviewNo),
        KeyCode::Char('a' | 'A') => Some(Action::ReviewAll),
        KeyCode::Esc | KeyCode::Char('q') => Some(Action::Escape),
        _ => None,
    }
}

fn map_modified_key(key: KeyEvent) -> Option<Action> {
    if key.modifiers.contains(KeyModifiers::ALT)
        && let KeyCode::Char(c) = key.code
        && let Some(digit) = c.to_digit(10)
        && digit >= 1
    {
        return Some(Action::SwitchTab((digit - 1) as usize));
    }
    if key.modifiers.contains(KeyModifiers::SHIFT) {
        return match key.code {
            KeyCode::Up => Some(Action::SelectMove(-1, 0)),
            KeyCode::Down => Some(Action::SelectMove(1, 0)),
            KeyCode::Left => Some(Action::SelectMove(0, -1)),
            KeyCode::Right => Some(Action::SelectMove(0, 1)),
            _ => None,
        };
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('q') => Some(Action::Quit),
            KeyCode::Char('c') => Some(Action::Copy),
            KeyCode::Char('v') => Some(Action::PasteRange),
            KeyCode::Char('s') => Some(Action::Save),
            KeyCode::Char('z') => Some(Action::Undo),
            KeyCode::Char('y' | 'r') => Some(Action::Redo),
            KeyCode::Char('f') => Some(Action::StartSearch),
            KeyCode::Char('p') => Some(Action::StartCommand),
            KeyCode::Char('d') => Some(Action::Page(1)),
            KeyCode::Char('u') => Some(Action::Page(-1)),
            _ => None,
        };
    }
    None
}

fn map_normal_key(key: KeyEvent) -> Option<Action> {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => Some(Action::Move(-1, 0)),
        KeyCode::Down | KeyCode::Char('j') => Some(Action::Move(1, 0)),
        KeyCode::Left | KeyCode::Char('h') => Some(Action::Move(0, -1)),
        KeyCode::Right | KeyCode::Char('l') => Some(Action::Move(0, 1)),
        KeyCode::Tab => Some(Action::Tab(1)),
        KeyCode::BackTab => Some(Action::Tab(-1)),
        KeyCode::PageUp => Some(Action::Page(-1)),
        KeyCode::PageDown => Some(Action::Page(1)),
        KeyCode::Home | KeyCode::Char('g') => Some(Action::HomeRow),
        KeyCode::End | KeyCode::Char('G') => Some(Action::EndRow),
        KeyCode::Char('0') => Some(Action::FirstCol),
        KeyCode::Char('$') => Some(Action::LastCol),
        KeyCode::Char('[') => Some(Action::ResizeCol(-2)),
        KeyCode::Char(']') => Some(Action::ResizeCol(2)),
        KeyCode::Enter | KeyCode::F(2) | KeyCode::Char('e' | 'i') => Some(Action::EditCell),
        KeyCode::Char('=') => Some(Action::EditFormula),
        KeyCode::Backspace => Some(Action::Backspace),
        KeyCode::Delete => Some(Action::Delete),
        KeyCode::Esc => Some(Action::Escape),
        KeyCode::Char('u') => Some(Action::Undo),
        KeyCode::Char('r') => Some(Action::Redo),
        KeyCode::Char('s') => Some(Action::SortAsc),
        KeyCode::Char('S') => Some(Action::SortDesc),
        KeyCode::Char('p') => Some(Action::QuickPivot),
        KeyCode::Char(' ') => Some(Action::QuickFilter),
        KeyCode::Char('f') => Some(Action::QuickFillDown),
        KeyCode::Char('a') => Some(Action::AddRow),
        KeyCode::Char('A') => Some(Action::AddCol),
        KeyCode::Char('/') => Some(Action::StartSearch),
        KeyCode::Char('n') => Some(Action::NextSearch),
        KeyCode::Char(':') => Some(Action::StartCommand),
        KeyCode::Char('?') => Some(Action::ToggleHelp),
        KeyCode::Char('q') => Some(Action::Quit),
        _ => None,
    }
}

fn map_input_key(key: KeyEvent) -> Option<Action> {
    match key.code {
        KeyCode::Enter => Some(Action::Enter),
        KeyCode::Tab => Some(Action::Tab(1)),
        KeyCode::BackTab => Some(Action::Tab(-1)),
        KeyCode::Esc => Some(Action::Escape),
        KeyCode::Left => Some(Action::InputLeft),
        KeyCode::Right => Some(Action::InputRight),
        KeyCode::Home => Some(Action::InputHome),
        KeyCode::End => Some(Action::InputEnd),
        KeyCode::Backspace => Some(Action::Backspace),
        KeyCode::Delete => Some(Action::Delete),
        KeyCode::Char(c) => Some(Action::Char(c)),
        _ => None,
    }
}
