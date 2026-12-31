//! Virtualized dark-mode Excel TUI powered by `ratatui` and `crossterm`.
//!
//! Full mouse capture (click cells, double-click to edit, click headers to
//! sort, scroll wheel), bracketed paste, key repeat, Excel shortcuts, and
//! idle-0%-CPU redraw (redraws only on input or resize).

mod chrome;
mod clipboard;
mod cmd_complete;
mod commands;
mod input_buf;
mod keymap;
mod nav;
mod recalc;
mod render;
mod row_ops;
pub mod selection;
mod state;
mod tabs;
mod tools;
mod tools_ai;
mod tools_v3;
mod tools_v4;
mod tools_v5;
mod tools_v6;
mod types;

use std::io;
use std::path::Path;
use std::time::Duration;

use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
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
            if let Some(action) = keymap::map_key(key, app.mode) {
                app.apply(&action);
            }
        }
        Event::Mouse(mouse) => {
            if let Some(action) = keymap::map_mouse(mouse) {
                app.apply(&action);
            }
        }
        Event::Paste(text) => app.apply(&Action::Paste(text)),
        Event::Resize(_, _) => app.meta.needs_redraw = true,
        _ => {}
    }
    Ok(())
}
