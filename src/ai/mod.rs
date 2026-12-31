//! Privacy-first AI assistance layer (P5).
//!
//! All data stays local by default: [`LocalRuleProvider`] produces formulas,
//! cleaning diffs, and explanations deterministically without network I/O.
//! Suggestions are always returned as [`ProposedDiff`]s for explicit user
//! confirmation — never auto-applied.
//!
//! To attach a local LLM server (Ollama / llama.cpp OpenAI-compatible
//! endpoint), implement [`Provider::complete`] behind an opt-in adapter.

pub mod debug;
pub mod ollama;

use crate::domain::address::{format_cell_ref, index_to_col};
use crate::domain::formula::{FormulaError, Value};
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::AppResult;
use crate::formula::eval_sheet_all;
pub use debug::{detect_anomalies, diagnose_cell};
pub use ollama::OllamaProvider;

/// Pluggable completion backend (local default, remote opt-in, noop fallback).
pub trait Provider {
    fn complete(&self, prompt: &str, context: &str) -> AppResult<String>;
}

/// Deterministic fallback provider used when no AI backend is configured.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopProvider;

impl Provider for NoopProvider {
    fn complete(&self, _prompt: &str, _context: &str) -> AppResult<String> {
        Ok("AI provider disabled (noop fallback)".to_owned())
    }
}

/// Local rule-based provider answering common spreadsheet prompts offline.
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalRuleProvider;

impl Provider for LocalRuleProvider {
    fn complete(&self, prompt: &str, context: &str) -> AppResult<String> {
        let lower = prompt.to_lowercase();
        if lower.contains("explain") {
            Ok(explain_formula(context))
        } else {
            Ok(format!("Prompt understood offline: '{prompt}'"))
        }
    }
}

/// Proposed single-cell change surfaced to the user for review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedDiff {
    pub cell_ref: String,
    pub before: String,
    pub after: String,
    pub reason: String,
}

/// Inspect `sheet` and propose non-destructive cleaning diffs (trimmed text,
/// whitespace collapsing, and `#ERR` diagnostics). Never mutates `sheet`.
pub fn suggest_cleaning(sheet: &Sheet) -> Vec<ProposedDiff> {
    let mut diffs = Vec::new();
    let mut buf = String::new();
    let matrix = eval_sheet_all(sheet);
    for (r, row) in sheet.rows().iter().enumerate() {
        for (c, entry) in row.iter().enumerate() {
            check_text_whitespace(entry, c, r, &mut buf, &mut diffs);
            if let Some(Value::Error(err)) = matrix.get(r).and_then(|row_v| row_v.get(c)) {
                diffs.push(ProposedDiff {
                    cell_ref: format_cell_ref(c, r),
                    before: format!("{err:?}"),
                    after: "=IFERROR(..., 0)".to_owned(),
                    reason: error_hint(err).to_owned(),
                });
            }
        }
    }
    diffs
}

fn check_text_whitespace(
    entry: &CellEntry,
    col: usize,
    row: usize,
    buf: &mut String,
    diffs: &mut Vec<ProposedDiff>,
) {
    let CellEntry::Value(Value::Text(s)) = entry else {
        return;
    };
    buf.clear();
    for (idx, word) in s.split_whitespace().enumerate() {
        if idx > 0 {
            buf.push(' ');
        }
        buf.push_str(word);
    }
    if buf.as_str() != s.as_str() {
        diffs.push(ProposedDiff {
            cell_ref: format_cell_ref(col, row),
            before: s.clone(),
            after: buf.clone(),
            reason: "collapse/trim extra whitespace".to_owned(),
        });
    }
}

/// Produce a plain-language explanation for a formula expression.
pub fn explain_formula(src: &str) -> String {
    let clean = src.trim().strip_prefix('=').unwrap_or(src.trim());
    let upper = clean.to_ascii_uppercase();
    let mut parts = Vec::new();
    for (token, meaning) in [
        ("SUMIFS", "sums matching rows across multiple criteria"),
        ("SUMIF", "sums values matching a single criterion"),
        ("COUNTIFS", "counts rows matching multiple criteria"),
        ("COUNTIF", "counts cells matching a single criterion"),
        ("AVERAGEIF", "averages values matching a criterion"),
        ("XLOOKUP", "looks up a key and returns a matching value"),
        ("VLOOKUP", "looks up a key in the first column of a table"),
        ("IFERROR", "returns a fallback when an error occurs"),
        ("UNIQUE", "returns unique values preserving order"),
        ("FILTER", "keeps rows matching a boolean mask"),
        ("SORT", "sorts values ascending or descending"),
        ("SUM", "adds numeric values"),
        ("AVERAGE", "computes the arithmetic mean"),
        ("MEDIAN", "computes the middle value"),
        ("IF(", "branches conditionally on a test"),
    ] {
        if upper.contains(token) {
            parts.push(meaning);
        }
    }
    if parts.is_empty() {
        format!("Evaluates expression '{clean}'")
    } else {
        format!("Formula '{clean}' {}", parts.join("; "))
    }
}

/// Translate simple natural-language questions into a spreadsheet formula over
/// `sheet` (e.g. `"total qty"`, `"average price"`, `"unique region"`).
pub fn nl_to_formula(sheet: &Sheet, question: &str) -> Option<String> {
    let q = question.to_lowercase();
    let nrows = sheet.nrows().max(1);
    let col_idx = sheet
        .headers()
        .iter()
        .position(|h| q.contains(&h.to_lowercase()))?;
    let col = index_to_col(col_idx);
    let range = format!("{col}1:{col}{nrows}");
    let func = if q.contains("total") || q.contains("sum") {
        "SUM"
    } else if q.contains("avg") || q.contains("average") || q.contains("mean") {
        "AVERAGE"
    } else if q.contains("max") || q.contains("highest") {
        "MAX"
    } else if q.contains("min") || q.contains("lowest") {
        "MIN"
    } else if q.contains("unique") || q.contains("distinct") {
        "UNIQUE"
    } else if q.contains("median") {
        "MEDIAN"
    } else if q.contains("count") {
        "COUNTA"
    } else {
        return None;
    };
    Some(format!("={func}({range})"))
}

fn error_hint(err: &FormulaError) -> &'static str {
    match err {
        FormulaError::DivByZero => "division by zero — guard divisor with IFERROR or IF",
        FormulaError::ValueError => "type/arity mismatch — check argument types",
        FormulaError::RefError => "invalid or circular cell reference",
        FormulaError::NameError => "unknown function name — check spelling",
        FormulaError::NotAvailable => "lookup value not found — add IFERROR or XLOOKUP fallback",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LocalRuleProvider, NoopProvider, Provider, explain_formula, nl_to_formula, suggest_cleaning,
    };
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn providers_nl_explain_and_cleaning_diffs_work() -> AppResult<()> {
        assert!(NoopProvider.complete("hi", "")?.contains("noop"));
        assert!(
            LocalRuleProvider
                .complete("explain", "=SUM(A1:A5)")?
                .contains("adds numeric")
        );
        assert!(explain_formula("=XLOOKUP(A1, B1:B5, C1:C5)").contains("looks up"));

        let mut sheet = Sheet::new(vec!["region".to_owned(), "qty".to_owned()], vec![]);
        sheet.set_input("A1", "  North   East  ")?;
        sheet.set_input("B1", "=1/0")?;
        assert_eq!(
            nl_to_formula(&sheet, "total qty"),
            Some("=SUM(B1:B1)".to_owned())
        );
        assert_eq!(
            nl_to_formula(&sheet, "unique region"),
            Some("=UNIQUE(A1:A1)".to_owned())
        );

        let diffs = suggest_cleaning(&sheet);
        assert_eq!(diffs.len(), 2);
        assert_eq!(diffs[0].after, "North East");
        assert!(diffs[1].reason.contains("division by zero"));
        Ok(())
    }
}
