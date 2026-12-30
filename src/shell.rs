//! Interactive spreadsheet shell (REPL) operating on an editable [`Sheet`].

use std::path::{Path, PathBuf};

use crate::domain::address::format_cell_ref;
use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_formula, format_value};
use crate::grid::{GridView, render_grid};
use crate::ops::{FilterOp, filter_sheet, format_summary, save_sheet, sort_sheet, summarize_sheet};

/// Mutable session state for the interactive spreadsheet shell.
#[derive(Debug)]
pub struct ShellState {
    pub sheet: Sheet,
    pub path: PathBuf,
    pub view: GridView,
}

impl ShellState {
    pub fn new(sheet: Sheet, path: PathBuf) -> Self {
        Self {
            sheet,
            path,
            view: GridView::default(),
        }
    }
}

/// Result of executing one interactive shell command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandOutcome {
    Output(String),
    Exit,
}

/// Help summary displayed inside the interactive shell.
pub fn shell_help() -> &'static str {
    "Commands:
  show | view               render current grid window
  next | prev               page rows down / up
  goto <row>                jump to 1-based row
  set <A1> <value|=formula> edit a cell (or shorthand: A1 = 42, C1 = =A1+B1)
  eval <formula>            evaluate a formula (or shorthand: =SUM(B1:B5))
  sort <col> [asc|desc]     sort rows by column name or letter
  filter <col> <op> <val>   preview rows matching predicate
  stats                     show column summary statistics
  undo | redo               revert / reapply last cell edit
  save [path]               save evaluated sheet as CSV or RCF
  help | quit"
}

/// Execute one line of user input against `state`.
pub fn execute_command(state: &mut ShellState, line: &str) -> AppResult<CommandOutcome> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(CommandOutcome::Output(String::new()));
    }
    if let Some(formula) = trimmed.strip_prefix('=') {
        let val = eval_sheet_formula(&state.sheet, formula)?;
        return Ok(CommandOutcome::Output(format!("{}\n", format_value(&val))));
    }
    if let Some((lhs, rhs)) = try_parse_assignment(trimmed) {
        let (col, row) = state.sheet.set_input(lhs, rhs)?;
        let msg = format!(
            "Set {}\n{}",
            format_cell_ref(col, row),
            render_grid(&state.sheet, &state.view)
        );
        return Ok(CommandOutcome::Output(msg));
    }
    let mut parts = trimmed.split_whitespace();
    let verb = parts.next().unwrap_or_default().to_ascii_lowercase();
    let args: Vec<&str> = parts.collect();
    dispatch_verb(state, &verb, &args)
}

fn dispatch_verb(state: &mut ShellState, verb: &str, args: &[&str]) -> AppResult<CommandOutcome> {
    let out = match verb {
        "quit" | "exit" | "q" => return Ok(CommandOutcome::Exit),
        "help" | "?" => format!("{}\n", shell_help()),
        "show" | "view" => render_grid(&state.sheet, &state.view),
        "next" => page_next(state),
        "prev" => page_prev(state),
        "goto" => page_goto(state, args)?,
        "set" => cmd_set(state, args)?,
        "eval" => cmd_eval(state, args)?,
        "sort" => cmd_sort(state, args)?,
        "filter" => cmd_filter(state, args)?,
        "stats" => format_summary(&summarize_sheet(&state.sheet), state.sheet.nrows()),
        "undo" => cmd_undo(state),
        "redo" => cmd_redo(state),
        "save" => cmd_save(state, args)?,
        other => {
            return Err(AppError::InvalidInput(format!(
                "unknown shell command '{other}' (type 'help')"
            )));
        }
    };
    Ok(CommandOutcome::Output(out))
}

fn try_parse_assignment(trimmed: &str) -> Option<(&str, &str)> {
    let (lhs, rhs) = trimmed.split_once('=')?;
    let cell = lhs.trim();
    if crate::domain::formula::CellRef::parse(cell).is_some() {
        Some((cell, rhs.trim()))
    } else {
        None
    }
}

fn page_next(state: &mut ShellState) -> String {
    let next = state.view.row_offset.saturating_add(state.view.row_limit);
    if next < state.sheet.nrows() {
        state.view.row_offset = next;
    }
    render_grid(&state.sheet, &state.view)
}

fn page_prev(state: &mut ShellState) -> String {
    state.view.row_offset = state.view.row_offset.saturating_sub(state.view.row_limit);
    render_grid(&state.sheet, &state.view)
}

fn page_goto(state: &mut ShellState, args: &[&str]) -> AppResult<String> {
    let text = args
        .first()
        .ok_or_else(|| AppError::InvalidInput("usage: goto <row>".to_owned()))?;
    let row_1: usize = text
        .parse()
        .map_err(|_| AppError::InvalidInput(format!("invalid row '{text}'")))?;
    if row_1 == 0 {
        return Err(AppError::InvalidInput("row numbers start at 1".to_owned()));
    }
    state.view.row_offset = (row_1 - 1).min(state.sheet.nrows().saturating_sub(1));
    Ok(render_grid(&state.sheet, &state.view))
}

fn cmd_set(state: &mut ShellState, args: &[&str]) -> AppResult<String> {
    let (Some(&cell), rest) = (args.first(), args.get(1..).unwrap_or(&[])) else {
        return Err(AppError::InvalidInput(
            "usage: set <A1> <value|=formula>".to_owned(),
        ));
    };
    let raw = rest.join(" ");
    let (col, row) = state.sheet.set_input(cell, &raw)?;
    Ok(format!(
        "Set {}\n{}",
        format_cell_ref(col, row),
        render_grid(&state.sheet, &state.view)
    ))
}

fn cmd_eval(state: &ShellState, args: &[&str]) -> AppResult<String> {
    if args.is_empty() {
        return Err(AppError::InvalidInput("usage: eval <formula>".to_owned()));
    }
    let expr = args.join(" ");
    let val = eval_sheet_formula(&state.sheet, &expr)?;
    Ok(format!("{}\n", format_value(&val)))
}

fn cmd_sort(state: &mut ShellState, args: &[&str]) -> AppResult<String> {
    let Some(&col) = args.first() else {
        return Err(AppError::InvalidInput(
            "usage: sort <col> [asc|desc]".to_owned(),
        ));
    };
    let ascending = !args
        .get(1)
        .is_some_and(|dir| dir.eq_ignore_ascii_case("desc"));
    sort_sheet(&mut state.sheet, col, ascending)?;
    Ok(render_grid(&state.sheet, &state.view))
}

fn cmd_filter(state: &ShellState, args: &[&str]) -> AppResult<String> {
    let (Some(&col), Some(&op_str), Some(&val)) = (args.first(), args.get(1), args.get(2)) else {
        return Err(AppError::InvalidInput(
            "usage: filter <col> <op> <value>".to_owned(),
        ));
    };
    let op = FilterOp::parse(op_str)?;
    let filtered = filter_sheet(&state.sheet, col, op, val)?;
    Ok(render_grid(&filtered, &GridView::default()))
}

fn cmd_undo(state: &mut ShellState) -> String {
    if state.sheet.undo() {
        format!("Undone.\n{}", render_grid(&state.sheet, &state.view))
    } else {
        "Nothing to undo.\n".to_owned()
    }
}

fn cmd_redo(state: &mut ShellState) -> String {
    if state.sheet.redo() {
        format!("Redone.\n{}", render_grid(&state.sheet, &state.view))
    } else {
        "Nothing to redo.\n".to_owned()
    }
}

fn cmd_save(state: &mut ShellState, args: &[&str]) -> AppResult<String> {
    let target: PathBuf = match args.first() {
        Some(p) => PathBuf::from(p),
        None => state.path.clone(),
    };
    save_sheet(&state.sheet, Path::new(&target))?;
    state.path.clone_from(&target);
    Ok(format!(
        "Saved {} rows x {} cols to {}\n",
        state.sheet.nrows(),
        state.sheet.ncols(),
        target.display()
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{CommandOutcome, ShellState, execute_command};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn shell_edits_evaluates_and_undoes() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["a".to_owned(), "b".to_owned()], vec![]);
        sheet.set_input("A1", "10")?;
        sheet.set_input("B1", "20")?;
        let mut state = ShellState::new(sheet, PathBuf::from("test.csv"));

        let out = execute_command(&mut state, "C1 = =A1 + B1")?;
        assert!(matches!(out, CommandOutcome::Output(s) if s.contains("30")));

        let sum = execute_command(&mut state, "=SUM(A1:A1)+C1")?;
        assert_eq!(sum, CommandOutcome::Output("40\n".to_owned()));

        let undone = execute_command(&mut state, "undo")?;
        assert!(matches!(undone, CommandOutcome::Output(s) if s.contains("Undone")));

        let quit = execute_command(&mut state, "q")?;
        assert_eq!(quit, CommandOutcome::Exit);
        Ok(())
    }
}
