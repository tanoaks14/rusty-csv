use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use rusty_csv::cli::{Command, parse_args, run_command};
use rusty_csv::error::AppResult;
use rusty_csv::grid::render_grid;
use rusty_csv::mcp::run_mcp_stdio;
use rusty_csv::ops::load_sheet;
use rusty_csv::shell::{CommandOutcome, ShellState, execute_command};
use rusty_csv::tui::run_tui;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run(&args) {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

// ALLOW: CLI binary prints its primary output to stdout.
#[allow(clippy::print_stdout)]
fn run(args: &[String]) -> AppResult<()> {
    let cmd = parse_args(args)?;
    match cmd {
        Command::Tui { path } => run_tui(&path),
        Command::Mcp { path } => run_mcp_stdio(&path),
        Command::Shell { path } => {
            let sheet = load_sheet(&path)?;
            let mut state = ShellState::new(sheet, path);
            print!("{}", render_grid(&state.sheet, &state.view));
            println!("Type 'help' for commands, 'quit' to exit.");
            run_repl(&mut state)
        }
        other => {
            print!("{}", run_command(&other)?);
            Ok(())
        }
    }
}

// ALLOW: interactive CLI shell prints prompts and command output to stdout.
#[allow(clippy::print_stdout)]
fn run_repl(state: &mut ShellState) -> AppResult<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut line = String::new();
    loop {
        print!("rusty-csv> ");
        let _ = stdout.flush();
        line.clear();
        if stdin.lock().read_line(&mut line)? == 0 {
            break;
        }
        match execute_command(state, &line) {
            Ok(CommandOutcome::Output(out)) => print!("{out}"),
            Ok(CommandOutcome::Exit) => break,
            Err(err) => eprintln!("error: {err}"),
        }
    }
    Ok(())
}
