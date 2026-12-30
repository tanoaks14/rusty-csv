//! Prefix-based formula autocomplete for built-in functions and column headers.

/// All built-in worksheet function names supported by `rusty-csv`.
pub const FUNCTION_NAMES: &[&str] = &[
    "ABS",
    "AND",
    "AVERAGE",
    "AVERAGEIF",
    "CLEAN",
    "CONCAT",
    "COS",
    "COUNT",
    "COUNTA",
    "COUNTIF",
    "COUNTIFS",
    "DATE",
    "DAY",
    "DAYS",
    "EDATE",
    "EOMONTH",
    "EXP",
    "FACT",
    "FILTER",
    "FIND",
    "FLOOR",
    "FV",
    "GCD",
    "IF",
    "IFERROR",
    "IFNA",
    "IFS",
    "INDEX",
    "INT",
    "ISBLANK",
    "ISERROR",
    "ISNA",
    "ISNUMBER",
    "ISTEXT",
    "LARGE",
    "LCM",
    "LEFT",
    "LEN",
    "LN",
    "LOG10",
    "LOWER",
    "MATCH",
    "MAX",
    "MEDIAN",
    "MID",
    "MIN",
    "MOD",
    "MONTH",
    "NOT",
    "NOW",
    "NPV",
    "OR",
    "PERCENTILE",
    "PMT",
    "POWER",
    "PROPER",
    "PV",
    "RANK",
    "REPT",
    "RIGHT",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "SEARCH",
    "SIGN",
    "SIN",
    "SLN",
    "SMALL",
    "SORT",
    "SQRT",
    "STDEV",
    "SUBSTITUTE",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "SUMSQ",
    "SWITCH",
    "TAN",
    "TEXT",
    "TEXTAFTER",
    "TEXTBEFORE",
    "TEXTJOIN",
    "TODAY",
    "TRIM",
    "TRUNC",
    "UNIQUE",
    "UPPER",
    "VALUE",
    "VAR",
    "VLOOKUP",
    "WEEKDAY",
    "XLOOKUP",
    "XOR",
    "YEAR",
];

/// Return up to 6 matching function names (and headers) for the current token
/// suffix of a formula input buffer.
pub fn suggest_completions(input: &str, headers: &[String]) -> Vec<String> {
    let token = trailing_ident(input);
    if token.is_empty() {
        return Vec::new();
    }
    let upper = token.to_ascii_uppercase();
    let mut matches: Vec<String> = FUNCTION_NAMES
        .iter()
        .filter(|name| name.starts_with(&upper))
        .map(|&name| format!("{name}("))
        .collect();
    for h in headers {
        if h.to_ascii_uppercase().starts_with(&upper) && matches.len() < 8 {
            matches.push(h.clone());
        }
    }
    matches.truncate(6);
    matches
}

fn trailing_ident(input: &str) -> &str {
    let start = input
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    &input[start..]
}

#[cfg(test)]
mod tests {
    use super::suggest_completions;

    #[test]
    fn suggests_matching_functions_and_headers() {
        let headers = vec!["summary".to_owned(), "qty".to_owned()];
        let out = suggest_completions("=su", &headers);
        assert!(out.contains(&"SUM(".to_owned()));
        assert!(out.contains(&"SUMIF(".to_owned()));
        assert!(out.len() <= 6);
        assert_eq!(suggest_completions("=", &headers), Vec::<String>::new());
    }
}
