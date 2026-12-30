//! Minimal zero-dependency JSON helpers for MCP JSON-RPC 2.0 requests.

/// Escape a string for safe inclusion inside JSON double quotes.
pub(crate) fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Extract a string field value (`"key": "value"`) starting from `json`.
pub(crate) fn extract_str(json: &str, key: &str) -> Option<String> {
    let after = value_after_key(json, key)?;
    let inner = after.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => out.push(other),
            },
            '"' => return Some(out),
            c => out.push(c),
        }
    }
    None
}

/// Extract a raw JSON scalar token (`id`, numbers, booleans) after `"key":`.
pub(crate) fn extract_raw(json: &str, key: &str) -> Option<String> {
    let after = value_after_key(json, key)?;
    if after.starts_with('"') {
        return extract_str(json, key).map(|s| format!("\"{}\"", json_escape(&s)));
    }
    let end = after.find([',', '}', ']']).unwrap_or(after.len());
    let token = after[..end].trim();
    (!token.is_empty()).then(|| token.to_owned())
}

/// Extract a balanced JSON object `{...}` stored under `"key": { ... }`.
pub(crate) fn extract_object(json: &str, key: &str) -> Option<String> {
    let after = value_after_key(json, key)?;
    if !after.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escape = false;
    for (idx, ch) in after.char_indices() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(after[..=idx].to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

fn value_after_key<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search = json;
    while let Some(pos) = search.find(&needle) {
        let rest = &search[pos + needle.len()..];
        if let Some(after_colon) = rest.trim_start().strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        search = rest;
    }
    None
}
