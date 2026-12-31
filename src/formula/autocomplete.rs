//! Prefix-based formula autocomplete for built-in functions and column headers.

/// All built-in worksheet function names supported by `rusty-csv` (184 total).
pub const FUNCTION_NAMES: &[&str] = &[
    "ABS",
    "ACOS",
    "AGGREGATE",
    "AND",
    "ASIN",
    "ATAN",
    "ATAN2",
    "AVEDEV",
    "AVERAGE",
    "AVERAGEA",
    "AVERAGEIF",
    "BASE",
    "BITAND",
    "BITOR",
    "BITXOR",
    "BYROW",
    "CEILING",
    "CEILING.MATH",
    "CHAR",
    "CHOOSE",
    "CLEAN",
    "CODE",
    "COMBIN",
    "CONCAT",
    "COS",
    "COSH",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "COUNTIF",
    "COUNTIFS",
    "DATE",
    "DATEDIF",
    "DAY",
    "DAYS",
    "DDB",
    "DEGREES",
    "DEVSQ",
    "DOLLAR",
    "EDATE",
    "EFFECT",
    "EOMONTH",
    "EVEN",
    "EXACT",
    "EXP",
    "FACT",
    "FILTER",
    "FIND",
    "FIXED",
    "FLOOR",
    "FV",
    "GCD",
    "GEOMEAN",
    "HARMEAN",
    "HOUR",
    "IF",
    "IFERROR",
    "IFNA",
    "IFS",
    "INDEX",
    "INDIRECT",
    "INT",
    "IRR",
    "ISBLANK",
    "ISERROR",
    "ISEVEN",
    "ISLOGICAL",
    "ISNA",
    "ISNUMBER",
    "ISODD",
    "ISOWEEKNUM",
    "ISTEXT",
    "KURT",
    "LAMBDA",
    "LARGE",
    "LCM",
    "LEFT",
    "LEN",
    "LET",
    "LN",
    "LOG",
    "LOG10",
    "LOWER",
    "MAP",
    "MATCH",
    "MAX",
    "MAXA",
    "MEDIAN",
    "MID",
    "MIN",
    "MINA",
    "MINUTE",
    "MOD",
    "MODE",
    "MODE.SNGL",
    "MONTH",
    "MROUND",
    "N",
    "NETWORKDAYS",
    "NOMINAL",
    "NOT",
    "NOW",
    "NPER",
    "NPV",
    "NUMBERVALUE",
    "ODD",
    "OFFSET",
    "OR",
    "PERCENTILE",
    "PERMUT",
    "PI",
    "PMT",
    "POWER",
    "PRODUCT",
    "PROPER",
    "PV",
    "QUARTILE",
    "QUARTILE.INC",
    "QUOTIENT",
    "RADIANS",
    "RANK",
    "RANK.AVG",
    "RANK.EQ",
    "RATE",
    "REDUCE",
    "REPLACE",
    "REPT",
    "RIGHT",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "SCAN",
    "SEARCH",
    "SECOND",
    "SIGN",
    "SIN",
    "SINH",
    "SKEW",
    "SLN",
    "SMALL",
    "SORT",
    "SQRT",
    "STDEV",
    "STDEV.P",
    "STDEV.S",
    "STDEVP",
    "SUBSTITUTE",
    "SUBTOTAL",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "SUMPRODUCT",
    "SUMSQ",
    "SWITCH",
    "SYD",
    "T",
    "TAN",
    "TANH",
    "TEXT",
    "TEXTAFTER",
    "TEXTBEFORE",
    "TEXTJOIN",
    "TEXTSPLIT",
    "TIME",
    "TODAY",
    "TRANSPOSE",
    "TRIM",
    "TRUNC",
    "TYPE",
    "UNICHAR",
    "UNICODE",
    "UNIQUE",
    "UPPER",
    "VALUE",
    "VAR",
    "VAR.P",
    "VAR.S",
    "VARP",
    "VLOOKUP",
    "WEEKDAY",
    "XIRR",
    "XLOOKUP",
    "XOR",
    "YEAR",
];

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
