//! Zero-dependency SQL tokenizer supporting quoted strings and comparison ops.

use crate::error::{AppError, AppResult};

/// Split a SQL query string into keywords, identifiers, literals, and operators.
pub(super) fn tokenize(src: &str) -> AppResult<Vec<String>> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '\'' || ch == '"' {
            let quote = ch;
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != quote {
                i += 1;
            }
            if i >= chars.len() {
                return Err(AppError::InvalidInput(
                    "unterminated SQL string literal".into(),
                ));
            }
            out.push(chars[start..i].iter().collect());
            i += 1;
        } else if matches!(ch, ',' | '(' | ')' | '*' | '=') {
            out.push(ch.to_string());
            i += 1;
        } else if matches!(ch, '<' | '>' | '!') {
            let mut s = ch.to_string();
            if let Some(&nx) = chars.get(i + 1)
                && matches!(nx, '=' | '>')
            {
                s.push(nx);
                i += 1;
            }
            out.push(s);
            i += 1;
        } else {
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !matches!(
                    chars[i],
                    ',' | '(' | ')' | '*' | '=' | '<' | '>' | '!' | '\'' | '"'
                )
            {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        }
    }
    Ok(out)
}
