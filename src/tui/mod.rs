//! Virtualized dark-mode Excel TUI powered by `ratatui` and `crossterm`.
//!
//! Renders strictly the visible viewport cells into the terminal buffer and
//! redraws only on input or resize events (0% idle CPU).

mod render;
mod state;

use std::io;
use std::path::Path;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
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
        if let Err(err) = execute!(io::stdout(), EnterAlternateScreen) {
            let _ = disable_raw_mode();
            return Err(AppError::Storage(format!("alt screen error: {err}")));
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

/// Open `path` (CSV or RCF) in the interactive full-screen spreadsheet TUI.
pub fn run_tui(path: &Path) -> AppResult<()> {
    let sheet = load_sheet(path)?;
    let mut app = TuiApp::new(sheet, path.to_path_buf());
    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)
        .map_err(|e| AppError::Storage(format!("terminal init error: {e}")))?;

    loop {
        if app.meta.needs_redraw {
            let mut vis = (app.viewport.visible_rows, app.viewport.visible_cols);
            terminal
                .draw(|frame| {
                    vis = render::draw(frame, &app);
                })
                .map_err(|e| AppError::Storage(format!("render error: {e}")))?;
            app.set_viewport_size(vis.0, vis.1);
            app.meta.needs_redraw = false;
        }
        if app.meta.quit == QuitState::Exiting {
            break;
        }
        if event::poll(Duration::from_millis(250))
            .map_err(|e| AppError::Storage(format!("event poll error: {e}")))?
        {
            match event::read().map_err(|e| AppError::Storage(format!("event read error: {e}")))? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if let Some(action) = map_key(key, app.mode) {
                        app.apply(&action);
                    }
                }
                Event::Resize(_, _) => app.meta.needs_redraw = true,
                _ => {}
            }
        }
    }
    Ok(())
}

fn map_key(key: KeyEvent, mode: Mode) -> Option<Action> {
    if matches!(mode, Mode::Edit | Mode::Command | Mode::Search) {
        return map_input_key(key);
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('c') => Some(Action::Quit),
            KeyCode::Char('r') => Some(Action::Redo),
            KeyCode::Char('d') => Some(Action::Page(1)),
            KeyCode::Char('u') => Some(Action::Page(-1)),
            _ => None,
        };
    }
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => Some(Action::Move(-1, 0)),
        KeyCode::Down | KeyCode::Char('j') => Some(Action::Move(1, 0)),
        KeyCode::Left | KeyCode::Char('h') => Some(Action::Move(0, -1)),
        KeyCode::Right | KeyCode::Char('l') => Some(Action::Move(0, 1)),
        KeyCode::PageUp => Some(Action::Page(-1)),
        KeyCode::PageDown => Some(Action::Page(1)),
        KeyCode::Home | KeyCode::Char('g') => Some(Action::HomeRow),
        KeyCode::End | KeyCode::Char('G') => Some(Action::EndRow),
        KeyCode::Char('0') => Some(Action::FirstCol),
        KeyCode::Char('$') => Some(Action::LastCol),
        KeyCode::Enter => Some(Action::Enter),
        KeyCode::Char('=') => Some(Action::EditFormula),
        KeyCode::Backspace => Some(Action::Backspace),
        KeyCode::Delete => Some(Action::Delete),
        KeyCode::Esc => Some(Action::Escape),
        KeyCode::Char('u') => Some(Action::Undo),
        KeyCode::Char('r') => Some(Action::Redo),
        KeyCode::Char('s') => Some(Action::SortAsc),
        KeyCode::Char('S') => Some(Action::SortDesc),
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
        KeyCode::Esc => Some(Action::Escape),
        KeyCode::Backspace => Some(Action::Backspace),
        KeyCode::Char(c) => Some(Action::Char(c)),
        _ => None,
    }
}
