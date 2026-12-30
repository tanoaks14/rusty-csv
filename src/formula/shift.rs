//! Relative/absolute A1 formula reference shifter for fill-down and autofill.
//!
//! Respects `$` anchors: `$A$1` stays fixed, `$A1` shifts only the row,
//! `A$1` shifts only the column, and `A1` shifts both. String literals
//! (including `""` escapes) and function names (`SUM(`) are preserved verbatim.

use std::fmt::Write as _;

use crate::domain::address::{col_to_index, index_to_col};

/// Shift unlocked A1 references inside `src` by `(col_delta, row_delta)`.
pub fn shift_formula(src: &str, col_delta: isize, row_delta: isize) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 8);
    let mut i = 0usize;
    let mut in_string = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    out.push('"');
                    i += 1;
                } else {
                    in_string = false;
                }
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if let Some((shifted, next_i)) = try_shift_ref(&chars, i, col_delta, row_delta) {
            out.push_str(&shifted);
            i = next_i;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn try_shift_ref(
    chars: &[char],
    start: usize,
    col_delta: isize,
    row_delta: isize,
) -> Option<(String, usize)> {
    // Reject mid-identifier positions (e.g. `foo1` or `B2`).
    if start > 0 && (chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '_') {
        return None;
    }
    let mut i = start;
    let col_locked = chars.get(i) == Some(&'$');
    if col_locked {
        i += 1;
    }
    let col_start = i;
    while chars.get(i).is_some_and(char::is_ascii_alphabetic) {
        i += 1;
    }
    let col_end = i;
    if col_end == col_start {
        return None;
    }
    let row_locked = chars.get(i) == Some(&'$');
    if row_locked {
        i += 1;
    }
    let row_start = i;
    while chars.get(i).is_some_and(char::is_ascii_digit) {
        i += 1;
    }
    if i == row_start
        || chars
            .get(i)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == '(')
    {
        return None;
    }
    let col_text: String = chars[col_start..col_end].iter().collect();
    let row_text: String = chars[row_start..i].iter().collect();
    let shifted = format_shifted(
        &col_text,
        &row_text,
        (col_locked, row_locked),
        (col_delta, row_delta),
    )?;
    Some((shifted, i))
}

fn format_shifted(
    col_text: &str,
    row_text: &str,
    locks: (bool, bool),
    deltas: (isize, isize),
) -> Option<String> {
    let col_idx = col_to_index(col_text)?;
    let row_1: usize = row_text.parse().ok()?;
    if row_1 == 0 {
        return None;
    }
    let new_col = if locks.0 {
        col_idx
    } else {
        col_idx.checked_add_signed(deltas.0)?
    };
    let new_row = if locks.1 {
        row_1
    } else {
        (row_1 - 1).checked_add_signed(deltas.1)? + 1
    };
    let mut out = String::new();
    if locks.0 {
        out.push('$');
    }
    out.push_str(&index_to_col(new_col));
    if locks.1 {
        out.push('$');
    }
    let _ = write!(out, "{new_row}");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::shift_formula;
    use crate::domain::formula::Value;
    use crate::error::AppResult;
    use crate::formula::{MapResolver, evaluate_with};

    #[test]
    fn shifts_relative_refs_and_respects_dollar_locks() {
        assert_eq!(shift_formula("D1*$F$1+A$2+$B3", 0, 1), "D2*$F$1+A$2+$B4");
        assert_eq!(shift_formula("D1*$F$1+A$2+$B3", 1, 0), "E1*$F$1+B$2+$B3");
        assert_eq!(
            shift_formula("SUM(A1:A5) & \"A1\"", 0, 2),
            "SUM(A3:A7) & \"A1\""
        );
    }

    #[test]
    fn new_operators_power_concat_percent_and_escaped_quotes() -> AppResult<()> {
        let mut r = MapResolver::new();
        r.insert("A1", Value::Number(2.0))?;
        assert_eq!(evaluate_with("$A$1^3^2", &r)?, Value::Number(512.0));
        assert_eq!(evaluate_with("50% * 80", &r)?, Value::Number(40.0));
        assert_eq!(
            evaluate_with("\"hi \" & \"there\"", &r)?,
            Value::Text("hi there".to_owned())
        );
        assert_eq!(
            evaluate_with("\"say \"\"hi\"\"\"", &r)?,
            Value::Text("say \"hi\"".to_owned())
        );
        Ok(())
    }
}
