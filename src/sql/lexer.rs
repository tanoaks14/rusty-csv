//! Zero-dependency SQL tokenizer supporting quoted strings, arithmetic, and comparison ops.

use crate::error::{AppError, AppResult};

fn is_delim(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            ',' | '(' | ')' | '*' | '+' | '-' | '/' | '=' | '<' | '>' | '!' | '\'' | '"'
        )
}

fn is_neg_prefix(prev: Option<&str>) -> bool {
    match prev {
        None => true,
        Some(p) => matches!(
            p.to_ascii_uppercase().as_str(),
            "," | "("
                | "="
                | "!="
                | "<>"
                | "<"
                | "<="
                | ">"
                | ">="
                | "+"
                | "-"
                | "*"
                | "/"
                | "WHERE"
                | "HAVING"
                | "AND"
                | "OR"
                | "LIMIT"
        ),
    }
}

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
            out.push(read_quoted(&chars, &mut i)?);
        } else if ch == '-'
            && chars.get(i + 1).is_some_and(char::is_ascii_digit)
            && is_neg_prefix(out.last().map(String::as_str))
        {
            out.push(read_word(&chars, &mut i));
        } else if matches!(ch, ',' | '(' | ')' | '*' | '+' | '-' | '/' | '=') {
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
            out.push(read_word(&chars, &mut i));
        }
    }
    Ok(out)
}

fn read_quoted(chars: &[char], i: &mut usize) -> AppResult<String> {
    let quote = chars[*i];
    *i += 1;
    let start = *i;
    while *i < chars.len() && chars[*i] != quote {
        *i += 1;
    }
    if *i >= chars.len() {
        return Err(AppError::InvalidInput(
            "unterminated SQL string literal".into(),
        ));
    }
    let text: String = chars[start..*i].iter().collect();
    *i += 1;
    Ok(text)
}

fn read_word(chars: &[char], i: &mut usize) -> String {
    let start = *i;
    *i += 1;
    while *i < chars.len() && !is_delim(chars[*i]) {
        *i += 1;
    }
    chars[start..*i].iter().collect()
}
