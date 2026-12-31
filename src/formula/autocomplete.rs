//! Prefix-based formula autocomplete for built-in functions and column headers.

pub use crate::formula::fn_names::FUNCTION_NAMES;

/// Return matching function names and column headers for the trailing identifier
/// token inside a formula input (e.g. `"=SUM(A1:A5) + AV"` -> `["AVERAGE", ...]`).
pub fn suggest_completions(input: &str, headers: &[String]) -> Vec<String> {
    let limit = 8;
    let body = input.trim_start().strip_prefix('=').unwrap_or(input);
    let prefix: String = body
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if prefix.is_empty() {
        return Vec::new();
    }
    let upper = prefix.to_ascii_uppercase();
    let mut out = Vec::new();
    for &name in FUNCTION_NAMES {
        if name.starts_with(&upper) && name != upper {
            out.push(format!("{name}("));
            if out.len() >= limit {
                return out;
            }
        }
    }
    for h in headers {
        if h.to_ascii_uppercase().starts_with(&upper) {
            out.push(h.clone());
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::suggest_completions;

    #[test]
    fn completes_functions_and_headers_by_prefix() {
        let headers = vec!["amount".to_owned(), "region".to_owned()];
        let s = suggest_completions("=AV", &headers);
        assert!(s.contains(&"AVERAGE(".to_owned()));
        let s2 = suggest_completions("=SUM(am", &headers);
        assert!(s2.contains(&"amount".to_owned()));
        assert_eq!(suggest_completions("=1 + ", &headers), Vec::<String>::new());
    }
}
