//! AI, conditional formatting, validation, and recipe TUI commands.

use std::fmt::Write as _;
use std::path::Path;

use crate::ai::{
    detect_anomalies, diagnose_cell, explain_formula, nl_to_formula, suggest_cleaning,
};
use crate::domain::cond_fmt::{CondPredicate, ConditionalRule, FormatTag};
use crate::domain::data_ops::{ValidationRule, validate_column};
use crate::formula::DepGraph;
use crate::recipe::format_recipe;
use crate::tui::state::{Mode, TuiApp};

impl TuiApp {
    pub(crate) fn show_modal(&mut self, title: &str, body: String) {
        title.clone_into(&mut self.meta.extras.modal_title);
        self.meta.extras.modal_body = body;
        self.mode = Mode::Info;
    }

    pub(crate) fn tool_diagnose(&mut self) {
        self.status = diagnose_cell(
            &self.sheet,
            self.viewport.cursor_col,
            self.viewport.cursor_row,
        );
    }

    pub(crate) fn tool_validate(&mut self, args: &[&str]) {
        let (Some(&col_sel), Some(&kind)) = (args.first(), args.get(1)) else {
            "Usage: :validate <col> <nonempty|range lo hi|minlen n>".clone_into(&mut self.status);
            return;
        };
        let Some(rule) = parse_validation_rule(kind, &args[2..]) else {
            "Usage: :validate <col> <nonempty|range lo hi|minlen n>".clone_into(&mut self.status);
            return;
        };
        match self
            .sheet
            .find_column(col_sel)
            .and_then(|c| validate_column(&self.sheet, c, &rule))
        {
            Ok(issues) if issues.is_empty() => {
                self.status = format!("Column '{col_sel}' passed validation");
            }
            Ok(issues) => {
                let mut body = format!("{} validation issue(s):\n", issues.len());
                for i in issues.iter().take(20) {
                    let _ = writeln!(body, "  row {}: {}", i.row + 1, i.reason);
                }
                self.show_modal("Validation Issues", body);
            }
            Err(err) => self.status = format!("Validate error: {err}"),
        }
    }

    pub(crate) fn tool_clean(&mut self) {
        let mut diffs = suggest_cleaning(&self.sheet);
        diffs.extend(detect_anomalies(&self.sheet));
        if diffs.is_empty() {
            "No cleaning issues or outliers found".clone_into(&mut self.status);
            return;
        }
        let mut body = format!(
            "{} proposed review item(s) (never auto-applied):\n",
            diffs.len()
        );
        for d in diffs.iter().take(25) {
            let _ = writeln!(
                body,
                "  {}: '{}' -> '{}' ({})",
                d.cell_ref, d.before, d.after, d.reason
            );
        }
        self.show_modal("AI Cleaning & Outlier Review", body);
    }

    pub(crate) fn tool_explain(&mut self) {
        let raw = self.active_raw();
        if raw.starts_with('=') {
            self.status = explain_formula(&raw);
        } else {
            self.status = format!("{} is a literal value (not a formula)", self.active_ref());
        }
    }

    pub(crate) fn tool_ask(&mut self, args: &[&str]) {
        let q = args.join(" ");
        match nl_to_formula(&self.sheet, &q) {
            Some(f) => self.status = format!("Suggested: {f}  (press = to apply)"),
            None => self.status = format!("No offline formula match for '{q}'"),
        }
    }

    pub(crate) fn tool_cf(&mut self, args: &[&str]) {
        let (Some(&col_sel), Some(&op), Some(&val_s), Some(&color_s)) =
            (args.first(), args.get(1), args.get(2), args.get(3))
        else {
            "Usage: :cf <col> <gt|lt|contains> <val> <green|red|yellow|blue>"
                .clone_into(&mut self.status);
            return;
        };
        let Ok(col_idx) = self.sheet.find_column(col_sel) else {
            self.status = format!("Unknown column '{col_sel}'");
            return;
        };
        let pred = match op.to_ascii_lowercase().as_str() {
            "gt" => val_s
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(CondPredicate::Gt),
            "lt" => val_s
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(CondPredicate::Lt),
            "contains" => Some(CondPredicate::Contains(val_s.to_owned())),
            _ => None,
        };
        let tag = match color_s.to_ascii_lowercase().as_str() {
            "green" => Some(FormatTag::Green),
            "red" => Some(FormatTag::Red),
            "yellow" => Some(FormatTag::Yellow),
            "blue" => Some(FormatTag::Blue),
            _ => None,
        };
        if let (Some(predicate), Some(tag)) = (pred, tag) {
            self.meta.extras.cond_rules.push(ConditionalRule {
                col: Some(col_idx),
                predicate,
                tag,
            });
            self.status = format!("Added conditional rule on '{col_sel}'");
        } else {
            "Invalid :cf predicate or color".clone_into(&mut self.status);
        }
    }

    pub(crate) fn tool_save_recipe(&mut self, args: &[&str]) {
        let path = args.first().copied().unwrap_or("pipeline.recipe");
        let script = format_recipe(&self.meta.extras.recipe);
        match std::fs::write(Path::new(path), script) {
            Ok(()) => {
                self.status = format!("Saved {} step(s) to {path}", self.meta.extras.recipe.len());
            }
            Err(err) => self.status = format!("Recipe save error: {err}"),
        }
    }

    pub(crate) fn rebuild_dag(&mut self) {
        self.meta.extras.dag = DepGraph::from_sheet(&self.sheet);
    }
}

fn parse_validation_rule(kind: &str, rest: &[&str]) -> Option<ValidationRule> {
    match kind.to_ascii_lowercase().as_str() {
        "nonempty" => Some(ValidationRule::NonEmpty),
        "minlen" => rest
            .first()?
            .parse::<usize>()
            .ok()
            .map(ValidationRule::MinLen),
        "range" => {
            let min = rest
                .first()?
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())?;
            let max = rest.get(1)?.parse::<f64>().ok().filter(|n| n.is_finite())?;
            Some(ValidationRule::NumberRange { min, max })
        }
        _ => None,
    }
}
