//! Pure formula data model: the expression AST, typed values, and formula errors.
//!
//! These are the shared types that `formula`'s lexer, parser, and evaluator
//! produce and consume. They are pure data — no I/O and no evaluation logic
//! lives here (the evaluator lives in `formula`).

/// A binary arithmetic operator.
#[derive(Debug, Clone, PartialEq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Concat,
}

/// A relational comparison operator.
#[derive(Debug, Clone, PartialEq)]
pub enum ComparisonOp {
    Eq,
    NotEq,
    Lt,
    Gt,
    Le,
    Ge,
}

/// An A1-style cell reference (e.g. `A1`, `BC23`).
///
/// Column letters are normalized to upper case by [`CellRef::parse`], so
/// `a1` and `A1` denote the same cell. The row is 1-based.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CellRef {
    /// Column letters, normalized to upper case (e.g. `"A"`, `"BC"`).
    pub column: String,
    /// 1-based row number.
    pub row: u32,
}

impl CellRef {
    /// Parse an A1-style reference of the form `<letters><digits>`.
    ///
    /// Returns `None` when there is no column, no row, the row is `0`, or the
    /// row does not fit in a [`u32`].
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let mut col_end = 0;
        while col_end < bytes.len() && bytes[col_end].is_ascii_alphabetic() {
            col_end += 1;
        }
        if col_end == 0 || col_end == bytes.len() {
            return None;
        }
        let row_text = &text[col_end..];
        if !row_text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let row: u32 = row_text.parse().ok()?;
        if row == 0 {
            return None;
        }
        Some(Self {
            column: text[..col_end].to_ascii_uppercase(),
            row,
        })
    }
}

/// A parsed formula expression (the AST produced by `formula::parser`).
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A numeric literal.
    Number(f64),
    /// A boolean literal (`TRUE` / `FALSE`).
    Bool(bool),
    /// A string literal (e.g. `"hello"`).
    Text(String),
    /// Unary minus applied to a sub-expression.
    Negate(Box<Expr>),
    /// A binary operation over two sub-expressions.
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// A relational comparison over two sub-expressions.
    Compare {
        op: ComparisonOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// A cell reference resolved through the evaluation context.
    Cell(CellRef),
    /// A function call: `name` is upper-cased; `args` may include ranges.
    Call { name: String, args: Vec<Expr> },
    /// An inclusive same-column cell range such as `A1:A10`.
    Range { start: CellRef, end: CellRef },
}

/// A formula error, surfaced as a typed value that propagates through the AST
/// rather than panicking (aligns with the crate-wide `panic = deny` policy).
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    /// Division by zero — Excel's `#DIV/0!`.
    DivByZero,
    /// Type mismatch — Excel's `#VALUE!` (e.g. comparing or adding a boolean).
    ValueError,
    /// Invalid or unresolvable cell reference — Excel's `#REF!`.
    RefError,
    /// Unknown function name — Excel's `#NAME?`.
    NameError,
    /// Lookup value not found — Excel's `#N/A`.
    NotAvailable,
}

/// The typed result of evaluating a formula.
///
/// Arithmetic yields [`Value::Number`], text yields [`Value::Text`], and
/// dates yield [`Value::Date`]; runtime problems (e.g. division by zero)
/// yield [`Value::Error`], which propagates up the expression tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
    /// Text (an Excel string), produced by string literals and text columns.
    Text(String),
    /// A date as an Excel serial number: days since 1899-12-30, where the
    /// fractional part holds the time of day. Dates coming from storage
    /// (Unix days) are converted to this representation at the resolver.
    Date(f64),
    /// Dynamic-array result produced by `FILTER`, `SORT`, or `UNIQUE`.
    Array(Vec<Value>),
    Error(FormulaError),
}

#[cfg(test)]
mod tests {
    use super::CellRef;

    #[test]
    fn parse_uppercases_column() {
        assert_eq!(
            CellRef::parse("a1"),
            Some(CellRef {
                column: "A".to_owned(),
                row: 1
            })
        );
    }

    #[test]
    fn parse_multi_letter_column() {
        assert_eq!(
            CellRef::parse("bc23"),
            Some(CellRef {
                column: "BC".to_owned(),
                row: 23
            })
        );
    }

    #[test]
    fn parse_rejects_missing_column() {
        assert_eq!(CellRef::parse("123"), None);
    }

    #[test]
    fn parse_rejects_missing_row() {
        assert_eq!(CellRef::parse("ABC"), None);
    }

    #[test]
    fn parse_rejects_zero_row() {
        assert_eq!(CellRef::parse("A0"), None);
    }

    #[test]
    fn parse_rejects_interleaved_text() {
        assert_eq!(CellRef::parse("A1B"), None);
    }

    #[test]
    fn parse_accepts_max_excel_row() {
        assert_eq!(
            CellRef::parse("A1048576"),
            Some(CellRef {
                column: "A".to_owned(),
                row: 1_048_576
            })
        );
    }

    #[test]
    fn parse_rejects_row_overflow() {
        assert_eq!(CellRef::parse("A99999999999"), None);
    }
}
