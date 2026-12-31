//! Structured table reference expansion (`Table[Col]`, `[Col]`, `[@Col]`).
//!
//! Expands outside string literals before lexing so every worksheet function
//! supports structured references natively with zero overhead when `[` is absent.

use crate::domain::address::index_to_col;

/// Expand `Table[Col]`, `[Col]`, and `[@Col]` references using `headers`.
///
/// - `[@Col]` expands to `<ColLetter><row + 1>` when `current_row` is `Some(row)`.
/// - `Table[Col]` or `[Col]` expands to `<ColLetter>1:<ColLetter><nrows>`.
pub(crate) fn expand_structured_refs(
    src: &str,
    headers: &[String],
    nrows: usize,
    current_row: Option<usize>,
) -> String {
    if !src.contains('[') || headers.is_empty() || nrows == 0 {
        return src.to_owned();
    }
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut idx = 0_usize;
    let mut in_str = false;
    while idx < bytes.len() {
        let ch = src[idx..].chars().next().unwrap_or('\0');
        let clen = ch.len_utf8();
        if in_str {
            out.push(ch);
            if ch == '"' {
                if bytes.get(idx + 1) == Some(&b'"') {
                    out.push('"');
                    idx += 1;
                } else {
                    in_str = false;
                }
            }
            idx += clen;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            idx += clen;
            continue;
        }
        if ch == '['
            && let Some((expanded, consumed)) =
                try_expand_bracket(&src[idx..], headers, nrows, current_row)
        {
            // Strip an optional preceding table identifier (e.g. `Sales[qty]`).
            while out
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                out.pop();
            }
            out.push_str(&expanded);
            idx += consumed;
            continue;
        }
        out.push(ch);
        idx += clen;
    }
    out
}

fn try_expand_bracket(
    tail: &str,
    headers: &[String],
    nrows: usize,
    current_row: Option<usize>,
) -> Option<(String, usize)> {
    let close = tail.find(']')?;
    let inner = tail[1..close].trim();
    let (this_row, name) = inner
        .strip_prefix('@')
        .map_or((false, inner), |rest| (true, rest.trim()));
    let col_idx = headers.iter().position(|h| h.eq_ignore_ascii_case(name))?;
    let col = index_to_col(col_idx);
    let expanded = if this_row {
        let row = current_row?;
        format!("{col}{}", row + 1)
    } else {
        format!("{col}1:{col}{nrows}")
    };
    Some((expanded, close + 1))
}

#[cfg(test)]
mod tests {
    use super::expand_structured_refs;

    #[test]
    fn expands_table_and_this_row_refs_outside_strings() {
        let headers = vec!["cat".to_owned(), "qty".to_owned(), "price".to_owned()];
        assert_eq!(
            expand_structured_refs("SUM(Sales[qty])", &headers, 4, None),
            "SUM(B1:B4)"
        );
        assert_eq!(
            expand_structured_refs("[@qty]*[@price]", &headers, 4, Some(1)),
            "B2*C2"
        );
        assert_eq!(
            expand_structured_refs("CONCAT(\"Sales[qty]\",[cat])", &headers, 4, None),
            "CONCAT(\"Sales[qty]\",A1:A4)"
        );
    }
}
