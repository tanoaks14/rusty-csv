//! Pure P4 conditional formatting rules (first-match / stop-if-true order).

use crate::domain::formula::Value;

/// Visual accent tag resolved by a conditional formatting rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatTag {
    Green,
    Red,
    Yellow,
    Blue,
}

/// Predicate condition for a cell value.
#[derive(Debug, Clone, PartialEq)]
pub enum CondPredicate {
    Gt(f64),
    Lt(f64),
    Between { lo: f64, hi: f64 },
    EqText(String),
    Contains(String),
}

impl CondPredicate {
    pub fn matches(&self, val: &Value) -> bool {
        match (self, val) {
            (Self::Gt(t), Value::Number(n)) => n.is_finite() && *n > *t,
            (Self::Lt(t), Value::Number(n)) => n.is_finite() && *n < *t,
            (Self::Between { lo, hi }, Value::Number(n)) => n.is_finite() && *n >= *lo && *n <= *hi,
            (Self::EqText(t), Value::Text(s)) => s.eq_ignore_ascii_case(t),
            (Self::Contains(t), Value::Text(s)) => s.to_lowercase().contains(&t.to_lowercase()),
            _ => false,
        }
    }
}

/// Rule scoped to one column (or all columns when `col` is `None`).
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionalRule {
    pub col: Option<usize>,
    pub predicate: CondPredicate,
    pub tag: FormatTag,
}

/// Evaluate `rules` in order, returning the first matching [`FormatTag`].
pub fn evaluate_rules(rules: &[ConditionalRule], col: usize, val: &Value) -> Option<FormatTag> {
    rules
        .iter()
        .find(|r| r.col.is_none_or(|c| c == col) && r.predicate.matches(val))
        .map(|r| r.tag)
}

#[cfg(test)]
mod tests {
    use super::{CondPredicate, ConditionalRule, FormatTag, evaluate_rules};
    use crate::domain::formula::Value;

    #[test]
    fn first_matching_rule_wins() {
        let rules = vec![
            ConditionalRule {
                col: Some(1),
                predicate: CondPredicate::Gt(100.0),
                tag: FormatTag::Green,
            },
            ConditionalRule {
                col: None,
                predicate: CondPredicate::Contains("err".to_owned()),
                tag: FormatTag::Red,
            },
        ];
        assert_eq!(
            evaluate_rules(&rules, 1, &Value::Number(150.0)),
            Some(FormatTag::Green)
        );
        assert_eq!(
            evaluate_rules(&rules, 0, &Value::Number(150.0)),
            None,
            "rule scoped to col 1"
        );
        assert_eq!(
            evaluate_rules(&rules, 0, &Value::Text("ERROR".to_owned())),
            Some(FormatTag::Red)
        );
    }
}
