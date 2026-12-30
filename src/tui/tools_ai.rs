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
        self.meta.extras.view.clean_queue = diffs;
        self.mode = Mode::CleanReview;
    }

    pub(crate) fn tool_chart(&mut self, args: &[&str]) {
        let (Some(&lbl), Some(&val)) = (args.first(), args.get(1)) else {
            "Usage: :chart <label_col> <val_col> [sum|avg|count|min|max] [top]"
                .clone_into(&mut self.status);
            return;
        };
        let mut opts = crate::chart::ChartOptions {
            width: 24,
            ..crate::chart::ChartOptions::default()
        };
        if let Some(&agg_s) = args.get(2) {
            match crate::chart::ChartAgg::parse(agg_s) {
                Ok(a) => opts.agg = a,
                Err(err) => {
                    self.status = format!("Chart error: {err}");
                    return;
                }
            }
        }
        if let Some(top) = args.get(3).and_then(|s| s.parse::<usize>().ok()) {
            opts.top = top;
        }
        match crate::chart::aggregate_chart_sheet(&self.sheet, lbl, val, &opts) {
            Ok(series) => {
                let title = format!("Chart: {}({val}) by {lbl}", opts.agg.label());
                let body = crate::chart::render_smart_bar_chart(&series, &title, &opts);
                self.show_modal(&title, body);
            }
            Err(err) => self.status = format!("Chart error: {err}"),
        }
    }

    pub(crate) fn tool_fmt(&mut self, args: &[&str]) {
        let (Some(&col_sel), Some(&spec)) = (args.first(), args.get(1)) else {
            "Usage: :fmt <col> <general|fixed2|currency|percent|thousands>"
                .clone_into(&mut self.status);
            return;
        };
        let res = self
            .sheet
            .find_column(col_sel)
            .and_then(|c| Ok((c, crate::domain::format::CellFormat::parse(spec)?)));
        match res {
            Ok((col, fmt)) => {
                self.meta.extras.view.formats.insert(col, fmt);
                self.status = format!("Formatted column '{col_sel}' as {spec}");
            }
            Err(err) => self.status = format!("Format error: {err}"),
        }
    }

    pub(crate) fn tool_width(&mut self, args: &[&str]) {
        let (Some(&col_sel), Some(w)) = (
            args.first(),
            args.get(1).and_then(|s| s.parse::<usize>().ok()),
        ) else {
            "Usage: :width <col> <4..48>".clone_into(&mut self.status);
            return;
        };
        match self.sheet.find_column(col_sel) {
            Ok(c) => {
                let clamped = w.clamp(4, 48);
                self.meta.extras.view.custom_widths.insert(c, clamped);
                if let Some(slot) = self.col_widths.get_mut(c) {
                    *slot = clamped;
                }
                self.status = format!("Column '{col_sel}' width = {clamped}");
            }
            Err(err) => self.status = format!("Width error: {err}"),
        }
    }

    pub(crate) fn tool_freeze(&mut self, args: &[&str]) {
        let n = args
            .first()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        self.meta.extras.view.freeze_cols = n.min(self.sheet.ncols());
        self.status = format!("Frozen left columns: {}", self.meta.extras.view.freeze_cols);
    }

    pub(crate) fn tool_multisort(&mut self, args: &[&str]) {
        if args.len() < 2 || !args.len().is_multiple_of(2) {
            "Usage: :multisort <col1> <asc|desc> <col2> <asc|desc>".clone_into(&mut self.status);
            return;
        }
        let keys: Vec<(&str, bool)> = args
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[c, d]| (*c, !d.eq_ignore_ascii_case("desc")))
            .collect();
        match crate::ops_ext::multisort_sheet(&mut self.sheet, &keys) {
            Ok(()) => {
                self.meta.dirty = true;
                self.recompute();
                "Applied multi-key sort".clone_into(&mut self.status);
            }
            Err(err) => self.status = format!("Multisort error: {err}"),
        }
    }

    pub(crate) fn tool_goalseek(&mut self, args: &[&str]) {
        let (Some(&in_r), Some(&f_r), Some(target)) = (
            args.first(),
            args.get(1),
            args.get(2)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| n.is_finite()),
        ) else {
            "Usage: :goalseek <input_cell> <formula_cell> <target>".clone_into(&mut self.status);
            return;
        };
        match crate::solver::goal_seek(&self.sheet, in_r, f_r, target, 1.0) {
            Ok(res) if res.converged => {
                let _ = self.sheet.set_input(in_r, &format!("{:.6}", res.value));
                self.meta.dirty = true;
                self.recompute();
                self.status = format!(
                    "Goal Seek: {in_r} = {:.4} ({f_r} = {:.4})",
                    res.value, res.output
                );
            }
            Ok(res) => self.status = format!("Did not converge (best {in_r} = {:.4})", res.value),
            Err(err) => self.status = format!("Goal Seek error: {err}"),
        }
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
