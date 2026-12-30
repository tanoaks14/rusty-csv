//! Pure per-column display number formats (currency, percent, thousands, fixed).

use crate::domain::formula::Value;
use crate::error::{AppError, AppResult};

/// Display formatting rule applied when rendering numeric cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellFormat {
    #[default]
    General,
    Fixed(u8),
    Currency(char),
    Percent(u8),
    Thousands(u8),
}

impl CellFormat {
    /// Parse a format keyword (`general`, `fixed2`, `currency`, `euro`, `percent`, `thousands`).
    pub fn parse(spec: &str) -> AppResult<Self> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "general" | "gen" => Ok(Self::General),
            "fixed" | "fixed2" => Ok(Self::Fixed(2)),
            "fixed0" => Ok(Self::Fixed(0)),
            "fixed4" => Ok(Self::Fixed(4)),
            "currency" | "usd" | "$" => Ok(Self::Currency('$')),
            "euro" | "eur" => Ok(Self::Currency('€')),
            "inr" | "rs" => Ok(Self::Currency('₹')),
            "percent" | "pct" | "%" => Ok(Self::Percent(1)),
            "pct0" => Ok(Self::Percent(0)),
            "pct2" => Ok(Self::Percent(2)),
            "thousands" | "comma" => Ok(Self::Thousands(2)),
            other => Err(AppError::InvalidInput(format!(
                "unknown format '{other}' (use general, fixed2, currency, percent, thousands)"
            ))),
        }
    }

    /// Format a [`Value::Number`] according to this rule; other values pass
    /// through `fallback`.
    pub fn format_value(self, value: &Value, fallback: impl FnOnce(&Value) -> String) -> String {
        let Value::Number(n) = *value else {
            return fallback(value);
        };
        if !n.is_finite() {
            return fallback(value);
        }
        match self {
            Self::General => fallback(value),
            Self::Fixed(dec) => format!("{n:.prec$}", prec = usize::from(dec)),
            Self::Currency(sym) => {
                let raw = format!("{:.2}", n.abs());
                let grouped = group_thousands(&raw);
                if n < 0.0 {
                    format!("-{sym}{grouped}")
                } else {
                    format!("{sym}{grouped}")
                }
            }
            Self::Percent(dec) => format!("{:.prec$}%", n * 100.0, prec = usize::from(dec)),
            Self::Thousands(dec) => {
                group_thousands(&format!("{n:.prec$}", prec = usize::from(dec)))
            }
        }
    }
}

fn group_thousands(num_str: &str) -> String {
    let (neg, rest) = num_str
        .strip_prefix('-')
        .map_or((false, num_str), |s| (true, s));
    let (int_part, frac_part) = rest.split_once('.').unwrap_or((rest, ""));
    let bytes = int_part.as_bytes();
    let mut out = String::with_capacity(num_str.len() + bytes.len() / 3);
    if neg {
        out.push('-');
    }
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    if !frac_part.is_empty() {
        out.push('.');
        out.push_str(frac_part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::CellFormat;
    use crate::domain::formula::Value;
    use crate::error::AppResult;

    #[test]
    fn formats_currency_percent_and_thousands() -> AppResult<()> {
        let fb = |v: &Value| format!("{v:?}");
        assert_eq!(
            CellFormat::parse("currency")?.format_value(&Value::Number(1234.5), fb),
            "$1,234.50"
        );
        assert_eq!(
            CellFormat::parse("currency")?.format_value(&Value::Number(-42.0), fb),
            "-$42.00"
        );
        assert_eq!(
            CellFormat::parse("percent")?.format_value(&Value::Number(0.125), fb),
            "12.5%"
        );
        assert_eq!(
            CellFormat::parse("thousands")?.format_value(&Value::Number(9_876_543.2), fb),
            "9,876,543.20"
        );
        Ok(())
    }
}
