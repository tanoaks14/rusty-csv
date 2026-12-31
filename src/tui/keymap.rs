//! Keyboard and mouse event decoding for the spreadsheet TUI.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::tui::types::{Action, Mode};

pub(super) fn map_mouse(mouse: MouseEvent) -> Option<Action> {
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => Some(Action::Click(mouse.column, mouse.row)),
        MouseEventKind::ScrollUp => Some(Action::ScrollRows(-3)),
        MouseEventKind::ScrollDown => Some(Action::ScrollRows(3)),
        MouseEventKind::ScrollLeft => Some(Action::ScrollCols(-1)),
        MouseEventKind::ScrollRight => Some(Action::ScrollCols(1)),
        _ => None,
    }
}

pub(super) fn map_key(key: KeyEvent, mode: Mode) -> Option<Action> {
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
        match key.code {
            KeyCode::Up => return Some(Action::SelectMove(-1, 0)),
            KeyCode::Down => return Some(Action::SelectMove(1, 0)),
            KeyCode::Left => return Some(Action::SelectMove(0, -1)),
            KeyCode::Right => return Some(Action::SelectMove(0, 1)),
            _ => {}
        }
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('q') => Some(Action::Quit),
            KeyCode::Char('c') => Some(Action::Copy),
            KeyCode::Char('x') => Some(Action::Cut),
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
        KeyCode::Char('o') => Some(Action::InsertRowBelow),
        KeyCode::Char('O') => Some(Action::InsertRowAbove),
        KeyCode::Char('D') => Some(Action::DeleteRow),
        KeyCode::Char('y') => Some(Action::YankRow),
        KeyCode::Char('P') => Some(Action::InsertPaste),
        KeyCode::Char('w') => Some(Action::AutoFitCol),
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
        KeyCode::Up => Some(Action::InputUp),
        KeyCode::Down => Some(Action::InputDown),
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
