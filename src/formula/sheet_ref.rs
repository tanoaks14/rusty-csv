//! Cross-sheet formula reference resolver (`Sheet2!A1`, `'My Sheet'!A1:A5`).

use crate::domain::address::col_to_index;
use crate::domain::formula::{CellRef, Value};
use crate::domain::workbook::Workbook;
use crate::error::AppResult;
use crate::formula::{SheetResolver, eval_sheet_formula, format_value};

/// Evaluate `src` against the workbook's active sheet, resolving any
/// `SheetName!Ref` or `'Sheet Name'!Start:End` references against their target
/// tabs.
pub fn eval_workbook_formula(wb: &Workbook, src: &str) -> AppResult<Value> {
    let trimmed = src.trim().strip_prefix('=').unwrap_or(src.trim());
    let rewritten = expand_cross_sheet_refs(wb, trimmed);
    eval_sheet_formula(wb.active(), &rewritten)
}

fn expand_cross_sheet_refs(wb: &Workbook, src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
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
        if let Some((replacement, next_i)) = try_expand_one(wb, &chars, i) {
            out.push_str(&replacement);
            i = next_i;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn try_expand_one(wb: &Workbook, chars: &[char], start: usize) -> Option<(String, usize)> {
    let (sheet_name, after_name) = if chars.get(start) == Some(&'\'') {
        let mut j = start + 1;
        while j < chars.len() && chars[j] != '\'' {
            j += 1;
        }
        if j >= chars.len() {
            return None;
        }
        let name: String = chars[start + 1..j].iter().collect();
        (name, j + 1)
    } else {
        if start > 0 && (chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '_') {
            return None;
        }
        let mut j = start;
        while chars
            .get(j)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            j += 1;
        }
        if j == start {
            return None;
        }
        let name: String = chars[start..j].iter().collect();
        (name, j)
    };
    if chars.get(after_name) != Some(&'!') {
        return None;
    }
    let mut k = after_name + 1;
    let ref_start = k;
    while chars
        .get(k)
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '$' || *c == ':')
    {
        k += 1;
    }
    if k == ref_start {
        return None;
    }
    let ref_text: String = chars[ref_start..k].iter().collect();
    let replacement = resolve_target_ref(wb, &sheet_name, &ref_text);
    Some((replacement, k))
}

fn resolve_target_ref(wb: &Workbook, sheet_name: &str, ref_text: &str) -> String {
    let Some(sheet) = wb.get_sheet(sheet_name) else {
        return "1/0".to_owned(); // surfaces as error value cleanly
    };
    let resolver = SheetResolver::new(sheet);
    if let Some((a_raw, b_raw)) = ref_text.split_once(':') {
        let (Some(a), Some(b)) = (
            CellRef::parse(&a_raw.replace('$', "")),
            CellRef::parse(&b_raw.replace('$', "")),
        ) else {
            return "1/0".to_owned();
        };
        if a.column != b.column {
            return "1/0".to_owned();
        }
        let Some(col) = col_to_index(&a.column) else {
            return "1/0".to_owned();
        };
        let mut items = Vec::new();
        for row in a.row.min(b.row)..=a.row.max(b.row) {
            let val = resolver.eval_coords(col, usize::try_from(row - 1).unwrap_or(0));
            if let Some(v) = val {
                items.push(encode_literal(&v));
            }
        }
        return items.join(", ");
    }
    let Some(cell) = CellRef::parse(&ref_text.replace('$', "")) else {
        return "1/0".to_owned();
    };
    let Some(col) = col_to_index(&cell.column) else {
        return "1/0".to_owned();
    };
    match resolver.eval_coords(col, usize::try_from(cell.row - 1).unwrap_or(0)) {
        Some(v) => encode_literal(&v),
        None => "0".to_owned(),
    }
}

fn encode_literal(v: &Value) -> String {
    match v {
        Value::Number(n) => format!("{n}"),
        Value::Bool(true) => "TRUE".to_owned(),
        Value::Bool(false) => "FALSE".to_owned(),
        Value::Text(s) => format!("\"{}\"", s.replace('"', "\"\"")),
        Value::Date(_) => format!("\"{}\"", format_value(v)),
        Value::Error(_) | Value::Array(_) => "1/0".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::eval_workbook_formula;
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::domain::workbook::Workbook;
    use crate::error::AppResult;

    #[test]
    fn evaluates_cross_sheet_refs_and_ranges() -> AppResult<()> {
        let mut sales = Sheet::new(vec!["rev".to_owned()], vec![]);
        sales.set_input("A1", "10")?;
        sales.set_input("A2", "20")?;
        let mut costs = Sheet::new(vec!["cost".to_owned()], vec![]);
        costs.set_input("A1", "7")?;

        let mut wb = Workbook::new("Sales".to_owned(), sales);
        wb.add_sheet("Q1 Costs", costs)?;

        assert_eq!(
            eval_workbook_formula(&wb, "=SUM(Sales!A1:A2) - 'Q1 Costs'!A1")?,
            Value::Number(23.0)
        );
        Ok(())
    }
}
