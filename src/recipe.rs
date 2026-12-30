//! Replayable spreadsheet recipes — plain-text, Git-friendly automation
//! scripts replacing fragile macros.

use crate::domain::data_ops::remove_duplicates;
use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::formula::shift_formula;
use crate::ops::{FilterOp, filter_sheet, sort_sheet};

/// Recorded replayable transformation step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeStep {
    SetCell {
        ref_str: String,
        raw: String,
    },
    Sort {
        col: String,
        ascending: bool,
    },
    Filter {
        col: String,
        op: String,
        value: String,
    },
    Dedup {
        col: String,
    },
    FillDown {
        start_ref: String,
        count: usize,
    },
}

impl RecipeStep {
    /// Serialize one step into a human-readable recipe line.
    pub fn to_line(&self) -> String {
        match self {
            Self::SetCell { ref_str, raw } => format!("set {ref_str} {raw}"),
            Self::Sort { col, ascending } => {
                let dir = if *ascending { "asc" } else { "desc" };
                format!("sort {col} {dir}")
            }
            Self::Filter { col, op, value } => format!("filter {col} {op} {value}"),
            Self::Dedup { col } => format!("dedup {col}"),
            Self::FillDown { start_ref, count } => format!("filldown {start_ref} {count}"),
        }
    }

    /// Parse one non-empty, non-comment recipe line.
    pub fn parse_line(line: &str) -> AppResult<Self> {
        let trimmed = line.trim();
        let mut parts = trimmed.splitn(3, char::is_whitespace);
        let verb = parts.next().unwrap_or_default().to_ascii_lowercase();
        let a = parts.next().unwrap_or_default();
        let b = parts.next().unwrap_or_default().trim();
        match verb.as_str() {
            "set" if !a.is_empty() => Ok(Self::SetCell {
                ref_str: a.to_owned(),
                raw: b.to_owned(),
            }),
            "sort" if !a.is_empty() => Ok(Self::Sort {
                col: a.to_owned(),
                ascending: !b.eq_ignore_ascii_case("desc"),
            }),
            "filter" => {
                let mut rest = b.splitn(2, char::is_whitespace);
                let op = rest.next().unwrap_or_default();
                let val = rest.next().unwrap_or_default().trim();
                if a.is_empty() || op.is_empty() {
                    return Err(AppError::InvalidInput(format!("bad recipe filter: {line}")));
                }
                Ok(Self::Filter {
                    col: a.to_owned(),
                    op: op.to_owned(),
                    value: val.to_owned(),
                })
            }
            "dedup" if !a.is_empty() => Ok(Self::Dedup { col: a.to_owned() }),
            "filldown" if !a.is_empty() => {
                let count = b
                    .parse::<usize>()
                    .map_err(|_| AppError::InvalidInput(format!("bad filldown count: {line}")))?;
                Ok(Self::FillDown {
                    start_ref: a.to_owned(),
                    count,
                })
            }
            _ => Err(AppError::InvalidInput(format!(
                "unknown recipe line: {line}"
            ))),
        }
    }
}

/// Serialize a list of steps as a multi-line `.recipe` script.
pub fn format_recipe(steps: &[RecipeStep]) -> String {
    let mut out = String::from("# rusty-csv recipe\n");
    for step in steps {
        out.push_str(&step.to_line());
        out.push('\n');
    }
    out
}

/// Parse a multi-line `.recipe` script, ignoring blank lines and `#` comments.
pub fn parse_recipe(script: &str) -> AppResult<Vec<RecipeStep>> {
    let mut steps = Vec::new();
    for line in script.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        steps.push(RecipeStep::parse_line(t)?);
    }
    Ok(steps)
}

/// Replay `steps` sequentially onto `sheet`.
pub fn replay_recipe(sheet: &mut Sheet, steps: &[RecipeStep]) -> AppResult<()> {
    for step in steps {
        match step {
            RecipeStep::SetCell { ref_str, raw } => {
                let _ = sheet.set_input(ref_str, raw)?;
            }
            RecipeStep::Sort { col, ascending } => sort_sheet(sheet, col, *ascending)?,
            RecipeStep::Filter { col, op, value } => {
                let parsed_op = FilterOp::parse(op)?;
                *sheet = filter_sheet(sheet, col, parsed_op, value)?;
            }
            RecipeStep::Dedup { col } => {
                let idx = sheet.find_column(col)?;
                let (deduped, _) = remove_duplicates(sheet, idx)?;
                *sheet = deduped;
            }
            RecipeStep::FillDown { start_ref, count } => {
                fill_down(sheet, start_ref, *count)?;
            }
        }
    }
    Ok(())
}

/// Copy `start_ref`'s formula or value down `count` rows, shifting relative A1
/// references (`$A$1` stays fixed).
pub fn fill_down(sheet: &mut Sheet, start_ref: &str, count: usize) -> AppResult<usize> {
    let (col, start_row) = crate::domain::sheet::parse_coords(start_ref)?;
    let Some(entry) = sheet.get(col, start_row).cloned() else {
        return Err(AppError::InvalidInput(format!("empty cell '{start_ref}'")));
    };
    let mut filled = 0usize;
    for delta in 1..=count {
        let target_row = start_row + delta;
        let next = match &entry {
            crate::domain::sheet::CellEntry::Formula(src) => {
                let shift_i = isize::try_from(delta).unwrap_or(0);
                crate::domain::sheet::CellEntry::Formula(shift_formula(src, 0, shift_i))
            }
            other => other.clone(),
        };
        sheet.set_cell(col, target_row, next);
        filled += 1;
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::{RecipeStep, format_recipe, parse_recipe, replay_recipe};
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;

    #[test]
    fn round_trips_and_replays_recipe_with_filldown() -> AppResult<()> {
        let steps = vec![
            RecipeStep::SetCell {
                ref_str: "C1".to_owned(),
                raw: "=A1*B1".to_owned(),
            },
            RecipeStep::FillDown {
                start_ref: "C1".to_owned(),
                count: 2,
            },
        ];
        let text = format_recipe(&steps);
        let parsed = parse_recipe(&text)?;
        assert_eq!(parsed, steps);

        let mut sheet = Sheet::new(vec!["q".to_owned(), "p".to_owned()], vec![]);
        sheet.set_input("A1", "2")?;
        sheet.set_input("B1", "10")?;
        sheet.set_input("A2", "3")?;
        sheet.set_input("B2", "10")?;
        sheet.set_input("A3", "4")?;
        sheet.set_input("B3", "10")?;
        replay_recipe(&mut sheet, &parsed)?;
        let m = eval_sheet_all(&sheet);
        assert_eq!(m[0][2], Value::Number(20.0));
        assert_eq!(m[1][2], Value::Number(30.0));
        assert_eq!(m[2][2], Value::Number(40.0));
        Ok(())
    }
}
