//! Command-line parsing and dispatch for `rusty-csv`.

use std::path::{Path, PathBuf};

use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::grid::{GridView, render_grid};
use crate::ops::{FilterOp, load_sheet, save_sheet, sort_sheet};

/// Parsed CLI command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    View {
        path: PathBuf,
        view: GridView,
    },
    Stats {
        path: PathBuf,
    },
    Eval {
        path: PathBuf,
        formula: String,
    },
    Filter {
        path: PathBuf,
        col: String,
        op: FilterOp,
        value: String,
        out: Option<PathBuf>,
    },
    Sort {
        path: PathBuf,
        col: String,
        ascending: bool,
        out: Option<PathBuf>,
    },
    Convert {
        input: PathBuf,
        output: PathBuf,
    },
    Shell {
        path: PathBuf,
    },
    Tui {
        path: PathBuf,
    },
    Mcp {
        path: PathBuf,
    },
    Extra {
        cmd: String,
        args: Vec<String>,
    },
    Help,
}

/// Help banner for `rusty-csv`.
pub fn help_text() -> &'static str {
    "rusty-csv — Excel-style spreadsheet CLI for CSV and RCF files

USAGE:
  rusty-csv view <file> [--rows N] [--offset N] [--cols N]
  rusty-csv stats <file>
  rusty-csv eval <file> \"<formula>\"
  rusty-csv filter <file> <col> <op> <value> [-o <out>]
  rusty-csv sort <file> <col> [--desc] [-o <out>]
  rusty-csv convert <input> <output>
  rusty-csv tui <file>
  rusty-csv mcp <file>
  rusty-csv shell <file>
  rusty-csv pivot <file> <col1[,col2]> <val_col> [--agg sum,avg,min,max,count,median]
  rusty-csv spark <file> <col>
  rusty-csv dedup <file> <col>
  rusty-csv export <file> <json|tsv|html> [--chart <lbl> <val>]
  rusty-csv chart <file> <lbl> <val> [--agg sum|avg|count|min|max] [--top N] [--asc] [--svg]
  rusty-csv goalseek <file> <input_cell> <formula_cell> <target> [guess]
  rusty-csv diff <old> <new>
  rusty-csv profile <file>
  rusty-csv recipe <file> <script.recipe>
  rusty-csv ai <explain|clean|ask> ...
  rusty-csv <sql|anomaly|forecast|pca|hist|eda|freq|rolling|plot|automl|fuzzydedup|fuzzyjoin|page> ...
  rusty-csv help

OPERATORS: = != > >= < <= contains
"
}

/// Parse CLI arguments (excluding argv[0]) into a [`Command`].
pub fn parse_args(args: &[String]) -> AppResult<Command> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Ok(Command::Help);
    };
    let rest = &args[1..];
    match cmd {
        "help" | "-h" | "--help" => Ok(Command::Help),
        "view" => parse_view(rest),
        "stats" => Ok(Command::Stats {
            path: PathBuf::from(req(rest, 0, "file")?),
        }),
        "eval" => Ok(Command::Eval {
            path: PathBuf::from(req(rest, 0, "file")?),
            formula: req(rest, 1, "formula")?.to_owned(),
        }),
        "filter" => parse_filter(rest),
        "sort" => parse_sort(rest),
        "convert" => Ok(Command::Convert {
            input: PathBuf::from(req(rest, 0, "input")?),
            output: PathBuf::from(req(rest, 1, "output")?),
        }),
        "tui" | "ui" => Ok(Command::Tui {
            path: PathBuf::from(req(rest, 0, "file")?),
        }),
        "mcp" => Ok(Command::Mcp {
            path: PathBuf::from(req(rest, 0, "file")?),
        }),
        "pivot" | "spark" | "dedup" | "export" | "chart" | "goalseek" | "ai" | "diff"
        | "profile" | "recipe" | "np" | "ml" | "join" | "crosstab" | "svgchart" | "xlsxchart"
        | "fuzzydedup" | "fuzzyjoin" | "page" => Ok(Command::Extra {
            cmd: cmd.to_owned(),
            args: rest.to_vec(),
        }),
        "shell" | "open" => Ok(Command::Shell {
            path: PathBuf::from(req(rest, 0, "file")?),
        }),
        other if Path::new(other).exists() => Ok(Command::View {
            path: PathBuf::from(other),
            view: GridView::default(),
        }),
        other => Err(AppError::InvalidInput(format!(
            "unknown command '{other}' (run `rusty-csv help`)"
        ))),
    }
}

/// Execute a non-interactive [`Command`] and return formatted output text.
pub fn run_command(cmd: &Command) -> AppResult<String> {
    match cmd {
        Command::Help => Ok(help_text().to_owned()),
        Command::View { path, view } => Ok(render_grid(&load_sheet(path)?, view)),
        Command::Stats { path } => crate::cli_extra::run_stats(path),
        Command::Eval { path, formula } => crate::cli_extra::run_eval(path, formula),
        Command::Convert { input, output } => {
            let sheet = load_sheet(input)?;
            save_sheet(&sheet, output)?;
            Ok(saved_msg(&sheet, output))
        }
        Command::Extra { cmd, args } => match cmd.as_str() {
            "np" => crate::cli_ml::run_np(args),
            "ml" => crate::cli_ml::run_ml(args),
            "join" | "crosstab" | "svgchart" | "xlsxchart" => crate::cli_v3::run_v3(cmd, args),
            "sql" | "anomaly" | "forecast" | "pca" | "hist" | "eda" | "freq" | "rolling"
            | "plot" | "automl" => crate::cli_v4::run_v4(cmd, args),
            "fuzzydedup" | "fuzzyjoin" | "page" => crate::cli_v5::run_v5(cmd, args),
            _ => crate::cli_extra::run_extra(cmd, args),
        },
        Command::Filter { .. } | Command::Sort { .. } => run_transform(cmd),
        Command::Shell { .. } | Command::Tui { .. } | Command::Mcp { .. } => {
            Err(AppError::InvalidInput(
                "interactive/stdio command must be run via the binary".to_owned(),
            ))
        }
    }
}

fn run_transform(cmd: &Command) -> AppResult<String> {
    match cmd {
        Command::Filter {
            path,
            col,
            op,
            value,
            out,
        } => {
            let filtered = crate::cli_extra::run_filter_fast(path, col, *op, value)?;
            finish_sheet_output(&filtered, out.as_deref())
        }
        Command::Sort {
            path,
            col,
            ascending,
            out,
        } => {
            let mut sheet = load_sheet(path)?;
            sort_sheet(&mut sheet, col, *ascending)?;
            finish_sheet_output(&sheet, out.as_deref())
        }
        _ => Err(AppError::InvalidInput("not a transform command".to_owned())),
    }
}

fn saved_msg(sheet: &Sheet, path: &Path) -> String {
    format!(
        "Saved {} rows x {} cols to {}\n",
        sheet.nrows(),
        sheet.ncols(),
        path.display()
    )
}

fn finish_sheet_output(sheet: &Sheet, out: Option<&Path>) -> AppResult<String> {
    if let Some(dest) = out {
        save_sheet(sheet, dest)?;
        Ok(saved_msg(sheet, dest))
    } else {
        Ok(render_grid(sheet, &GridView::default()))
    }
}

fn parse_view(args: &[String]) -> AppResult<Command> {
    let path = PathBuf::from(req(args, 0, "file")?);
    let mut view = GridView::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--rows" => {
                view.row_limit = parse_usize(req(args, i + 1, "rows")?, "--rows")?;
                i += 2;
            }
            "--offset" => {
                view.row_offset = parse_usize(req(args, i + 1, "offset")?, "--offset")?;
                i += 2;
            }
            "--cols" => {
                view.col_limit = parse_usize(req(args, i + 1, "cols")?, "--cols")?;
                i += 2;
            }
            other => {
                return Err(AppError::InvalidInput(format!("unknown flag '{other}'")));
            }
        }
    }
    Ok(Command::View { path, view })
}

fn parse_filter(args: &[String]) -> AppResult<Command> {
    let path = PathBuf::from(req(args, 0, "file")?);
    let col = req(args, 1, "column")?.to_owned();
    let op = FilterOp::parse(req(args, 2, "operator")?)?;
    let value = req(args, 3, "value")?.to_owned();
    let out = parse_out_flag(&args[4..])?;
    Ok(Command::Filter {
        path,
        col,
        op,
        value,
        out,
    })
}

fn parse_sort(args: &[String]) -> AppResult<Command> {
    let path = PathBuf::from(req(args, 0, "file")?);
    let col = req(args, 1, "column")?.to_owned();
    let mut ascending = true;
    let mut out = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--desc" => {
                ascending = false;
                i += 1;
            }
            "-o" | "--out" => {
                out = Some(PathBuf::from(req(args, i + 1, "output path")?));
                i += 2;
            }
            other => {
                return Err(AppError::InvalidInput(format!("unknown flag '{other}'")));
            }
        }
    }
    Ok(Command::Sort {
        path,
        col,
        ascending,
        out,
    })
}

fn parse_out_flag(args: &[String]) -> AppResult<Option<PathBuf>> {
    match args {
        [] => Ok(None),
        [flag, dest] if flag == "-o" || flag == "--out" => Ok(Some(PathBuf::from(dest))),
        _ => Err(AppError::InvalidInput(
            "expected optional `-o <path>`".to_owned(),
        )),
    }
}

fn req<'a>(args: &'a [String], idx: usize, name: &str) -> AppResult<&'a str> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required argument <{name}>")))
}

fn parse_usize(text: &str, flag: &str) -> AppResult<usize> {
    text.parse::<usize>()
        .map_err(|_| AppError::InvalidInput(format!("invalid integer '{text}' for {flag}")))
}

#[cfg(test)]
mod tests {
    use super::{Command, parse_args};
    use crate::error::AppResult;
    use crate::ops::FilterOp;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|&x| x.to_owned()).collect()
    }

    #[test]
    fn parses_core_subcommands() -> AppResult<()> {
        assert_eq!(parse_args(&[])?, Command::Help);
        assert!(matches!(
            parse_args(&s(&["view", "a.csv", "--rows", "10"]))?,
            Command::View { view, .. } if view.row_limit == 10
        ));
        assert!(matches!(
            parse_args(&s(&["filter", "a.csv", "price", ">=", "10"]))?,
            Command::Filter {
                op: FilterOp::Ge,
                ..
            }
        ));
        assert!(matches!(
            parse_args(&s(&["sort", "a.csv", "price", "--desc"]))?,
            Command::Sort {
                ascending: false,
                ..
            }
        ));
        assert!(matches!(
            parse_args(&s(&["eval", "a.csv", "=SUM(B1:B3)"]))?,
            Command::Eval { .. }
        ));
        Ok(())
    }

    #[test]
    fn rejects_unknown_command() {
        assert!(parse_args(&s(&["nope-no-such-file"])).is_err());
    }
}
