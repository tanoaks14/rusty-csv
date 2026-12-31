//! Named-range registry and identifier-boundary formula expansion.

use std::collections::HashMap;

use crate::domain::formula::Value;
use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::formula::eval_sheet_formula;

/// Case-insensitive mapping of named ranges (e.g. `TAX_RATE` -> `"$B$1"`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedRanges {
    entries: HashMap<String, String>,
}

impl NamedRanges {
    pub fn new() -> Self {
        Self::default()
    }

    /// Define or replace a named cell/range target.
    pub fn define(&mut self, name: &str, target: &str) -> AppResult<()> {
        let key = name.trim().to_ascii_uppercase();
        if key.is_empty()
            || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || key.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return Err(AppError::InvalidInput(format!(
                "invalid named range identifier '{name}'"
            )));
        }
        self.entries.insert(key, target.trim().to_owned());
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .get(&name.to_ascii_uppercase())
            .map(String::as_str)
    }

    /// Iterate over all `(NAME, target)` definitions.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Expand defined names outside string literals and function calls.
    pub fn expand(&self, src: &str) -> String {
        if self.entries.is_empty() {
            return src.to_owned();
        }
        let chars: Vec<char> = src.chars().collect();
        let mut out = String::with_capacity(src.len());
        let mut i = 0_usize;
        let mut in_str = false;
        while i < chars.len() {
            let ch = chars[i];
            if in_str {
                out.push(ch);
                if ch == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        out.push('"');
                        i += 1;
                    } else {
                        in_str = false;
                    }
                }
                i += 1;
                continue;
            }
            if ch == '"' {
                in_str = true;
                out.push(ch);
                i += 1;
                continue;
            }
            if ch.is_ascii_alphabetic() || ch == '_' {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let is_call = chars.get(i) == Some(&'(');
                if !is_call && let Some(target) = self.get(&word) {
                    out.push_str(target);
                } else {
                    out.push_str(&word);
                }
            } else {
                out.push(ch);
                i += 1;
            }
        }
        out
    }
}

/// Evaluate a formula against `sheet` after expanding any defined `names`.
pub fn eval_sheet_formula_named(sheet: &Sheet, names: &NamedRanges, src: &str) -> AppResult<Value> {
    eval_sheet_formula(sheet, &names.expand(src))
}

#[cfg(test)]
mod tests {
    use super::{NamedRanges, eval_sheet_formula_named};
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn expands_named_ranges_without_touching_strings_or_calls() -> AppResult<()> {
        let mut s = Sheet::new(vec!["qty".into(), "rate".into()], vec![]);
        s.set_input("A1", "10")?;
        s.set_input("A2", "20")?;
        s.set_input("B1", "0.1")?;
        let mut names = NamedRanges::new();
        names.define("qtys", "A1:A2")?;
        names.define("tax", "B1")?;
        assert_eq!(
            eval_sheet_formula_named(&s, &names, "=SUM(qtys) * (1 + tax)")?,
            Value::Number(33.0)
        );
        assert_eq!(
            names.expand("=CONCAT(\"tax\", tax)"),
            "=CONCAT(\"tax\", B1)"
        );
        Ok(())
    }
}
