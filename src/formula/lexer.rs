//! Tokenizer for formula source text.

use std::iter::Peekable;
use std::str::Chars;

use crate::error::{AppError, AppResult};

/// A lexical token in a formula.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token {
    Number(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Ampersand,
    Percent,
    Eq,
    NotEq,
    Lt,
    Gt,
    Le,
    Ge,
    LParen,
    RParen,
    True,
    False,
    /// An A1-style cell reference, held as its raw source text (e.g. `"A1"`).
    CellRef(String),
    Colon,
    Comma,
    Hash,
    At,
    /// An identifier that is not `TRUE`/`FALSE` or a cell reference — a
    /// function-name candidate, held as its raw source text (e.g. `"SUM"`).
    Ident(String),
    /// A string literal (e.g. `"hello"`), held without the surrounding quotes.
    String(String),
}

/// Split `src` into tokens, skipping whitespace.
///
/// Returns [`AppError::InvalidInput`] on an unrecognized character or a
/// malformed number literal.
pub(crate) fn lex(src: &str) -> AppResult<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        match c {
            '0'..='9' | '.' => tokens.push(lex_number(&mut chars)?),
            'a'..='z' | 'A'..='Z' | '$' => tokens.push(lex_ident(&mut chars)),
            '"' => tokens.push(lex_string(&mut chars)?),
            '<' | '>' => tokens.push(lex_relational(&mut chars)?),
            _ => {
                let tok = op_token(c).ok_or_else(|| {
                    AppError::InvalidInput(format!("unexpected character '{c}' in formula"))
                })?;
                chars.next();
                tokens.push(tok);
            }
        }
    }
    Ok(tokens)
}

/// Map a single-character operator to its [`Token`], or `None` when `c` is not
/// a recognized single-character operator.
fn op_token(c: char) -> Option<Token> {
    match c {
        '+' => Some(Token::Plus),
        '-' => Some(Token::Minus),
        '*' => Some(Token::Star),
        '/' => Some(Token::Slash),
        '^' => Some(Token::Caret),
        '&' => Some(Token::Ampersand),
        '%' => Some(Token::Percent),
        '=' => Some(Token::Eq),
        '(' => Some(Token::LParen),
        ')' => Some(Token::RParen),
        ':' => Some(Token::Colon),
        ',' => Some(Token::Comma),
        '#' => Some(Token::Hash),
        '@' => Some(Token::At),
        _ => None,
    }
}

/// Lex a relational operator (`<`, `<=`, `<>`, `>`, `>=`), consuming the first
/// character and any two-character suffix.
fn lex_relational(chars: &mut Peekable<Chars<'_>>) -> AppResult<Token> {
    let first = chars
        .next()
        .ok_or_else(|| AppError::InvalidInput("unexpected end of formula".to_owned()))?;
    let token = match first {
        '<' => match chars.peek().copied() {
            Some('>') => {
                chars.next();
                Token::NotEq
            }
            Some('=') => {
                chars.next();
                Token::Le
            }
            _ => Token::Lt,
        },
        '>' => match chars.peek().copied() {
            Some('=') => {
                chars.next();
                Token::Ge
            }
            _ => Token::Gt,
        },
        other => {
            return Err(AppError::InvalidInput(format!(
                "unexpected character '{other}' in formula"
            )));
        }
    };
    Ok(token)
}

/// Consume a numeric literal (digits with at most one decimal point) starting
/// at the cursor, and parse it into a [`Token::Number`].
fn lex_number(chars: &mut Peekable<Chars<'_>>) -> AppResult<Token> {
    let mut text = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() || c == '.' {
            text.push(c);
            chars.next();
        } else {
            break;
        }
    }
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(Token::Number)
        .ok_or_else(|| AppError::InvalidInput(format!("malformed number '{text}' in formula")))
}

/// Consume a run of ASCII letters. If the letters are immediately followed by
/// a digit, the whole run is an A1-style cell reference (digits consumed too);
/// otherwise `TRUE`/`FALSE` (case-insensitive) map to boolean literals and
/// anything else becomes a [`Token::Ident`] (a function-name candidate).
fn lex_ident(chars: &mut Peekable<Chars<'_>>) -> Token {
    let mut text = String::new();
    let has_col_lock = chars.peek() == Some(&'$');
    if has_col_lock {
        text.push('$');
        chars.next();
    }
    while let Some(&c) = chars.peek() {
        if c.is_ascii_alphabetic() || (c == '.' && !text.is_empty() && !has_col_lock) {
            text.push(c);
            chars.next();
        } else {
            break;
        }
    }
    let has_row_lock = chars.peek() == Some(&'$');
    if has_row_lock {
        text.push('$');
        chars.next();
    }
    let digit_start = text.len();
    while let Some(&d) = chars.peek() {
        if d.is_ascii_digit() {
            text.push(d);
            chars.next();
        } else {
            break;
        }
    }
    // If letters/dots follow digits (e.g. `SUMX2MY2`, `T.DIST.2T`), it is a
    // function name or identifier — finish consuming it as `Ident`.
    if !has_col_lock
        && !has_row_lock
        && chars
            .peek()
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == '.' || *c == '_')
    {
        return consume_ident_tail(text, chars);
    }
    // A token followed immediately by `(` is a function call (e.g. `ATAN2(...)`,
    // `LOG10(...)`), never a cell reference.
    if text.len() > digit_start && (!has_col_lock || digit_start > 1) && chars.peek() != Some(&'(')
    {
        return Token::CellRef(text);
    }
    if chars.peek() != Some(&'(') && text.eq_ignore_ascii_case("TRUE") {
        Token::True
    } else if chars.peek() != Some(&'(') && text.eq_ignore_ascii_case("FALSE") {
        Token::False
    } else {
        Token::Ident(text)
    }
}

fn consume_ident_tail(mut text: String, chars: &mut Peekable<Chars<'_>>) -> Token {
    while let Some(&c) = chars.peek() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            text.push(c);
            chars.next();
        } else {
            break;
        }
    }
    Token::Ident(text)
}

/// Consume a string literal starting at the opening `"`. Doubled quotes `""`
/// decode to a literal `"` character (Excel/RFC-4180 convention).
fn lex_string(chars: &mut Peekable<Chars<'_>>) -> AppResult<Token> {
    chars.next(); // opening quote
    let mut text = String::new();
    loop {
        match chars.next() {
            Some('"') => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    text.push('"');
                } else {
                    break;
                }
            }
            Some(c) => text.push(c),
            None => {
                return Err(AppError::InvalidInput(
                    "unterminated string literal in formula".to_owned(),
                ));
            }
        }
    }
    Ok(Token::String(text))
}

#[cfg(test)]
mod tests {
    use super::{Token, lex};
    use crate::error::AppResult;

    #[test]
    fn lexes_operators_and_numbers() -> AppResult<()> {
        assert_eq!(
            lex("1+2")?,
            vec![Token::Number(1.0), Token::Plus, Token::Number(2.0)]
        );
        Ok(())
    }

    #[test]
    fn lexes_decimal_numbers() -> AppResult<()> {
        assert_eq!(
            lex("1.5*2")?,
            vec![Token::Number(1.5), Token::Star, Token::Number(2.0)]
        );
        Ok(())
    }

    #[test]
    fn skips_whitespace() -> AppResult<()> {
        assert_eq!(
            lex(" 1 + 2 ")?,
            vec![Token::Number(1.0), Token::Plus, Token::Number(2.0)]
        );
        Ok(())
    }

    #[test]
    fn lexes_parentheses() -> AppResult<()> {
        assert_eq!(
            lex("(1)")?,
            vec![Token::LParen, Token::Number(1.0), Token::RParen]
        );
        Ok(())
    }

    #[test]
    fn rejects_unrecognized_character() {
        assert!(lex("1 ? 2").is_err());
    }

    #[test]
    fn rejects_malformed_number() {
        assert!(lex("1.2.3").is_err());
    }

    #[test]
    fn lexes_comparison_operators() -> AppResult<()> {
        assert_eq!(
            lex("1=2")?,
            vec![Token::Number(1.0), Token::Eq, Token::Number(2.0)]
        );
        assert_eq!(
            lex("1<>2")?,
            vec![Token::Number(1.0), Token::NotEq, Token::Number(2.0)]
        );
        assert_eq!(
            lex("1<=2")?,
            vec![Token::Number(1.0), Token::Le, Token::Number(2.0)]
        );
        assert_eq!(
            lex("1>=2")?,
            vec![Token::Number(1.0), Token::Ge, Token::Number(2.0)]
        );
        assert_eq!(
            lex("1<2")?,
            vec![Token::Number(1.0), Token::Lt, Token::Number(2.0)]
        );
        assert_eq!(
            lex("1>2")?,
            vec![Token::Number(1.0), Token::Gt, Token::Number(2.0)]
        );
        Ok(())
    }

    #[test]
    fn lexes_bool_literals_case_insensitively() -> AppResult<()> {
        assert_eq!(lex("TRUE")?, vec![Token::True]);
        assert_eq!(lex("false")?, vec![Token::False]);
        Ok(())
    }

    #[test]
    fn lexes_unknown_identifier_as_ident() -> AppResult<()> {
        assert_eq!(lex("foo")?, vec![Token::Ident("foo".to_owned())]);
        Ok(())
    }

    #[test]
    fn lexes_colon_and_comma() -> AppResult<()> {
        assert_eq!(
            lex("A1:B2,3")?,
            vec![
                Token::CellRef("A1".to_owned()),
                Token::Colon,
                Token::CellRef("B2".to_owned()),
                Token::Comma,
                Token::Number(3.0),
            ]
        );
        Ok(())
    }

    #[test]
    fn lexes_function_name_as_ident() -> AppResult<()> {
        assert_eq!(
            lex("SUM(A1)")?,
            vec![
                Token::Ident("SUM".to_owned()),
                Token::LParen,
                Token::CellRef("A1".to_owned()),
                Token::RParen,
            ]
        );
        Ok(())
    }

    #[test]
    fn lexes_string_literal() -> AppResult<()> {
        assert_eq!(lex("\"hello\"")?, vec![Token::String("hello".to_owned())]);
        Ok(())
    }

    #[test]
    fn lexes_empty_string_literal() -> AppResult<()> {
        assert_eq!(lex("\"\"")?, vec![Token::String(String::new())]);
        Ok(())
    }

    #[test]
    fn rejects_unterminated_string() {
        assert!(lex("\"abc").is_err());
    }

    #[test]
    fn lexes_cell_reference() -> AppResult<()> {
        assert_eq!(lex("A1")?, vec![Token::CellRef("A1".to_owned())]);
        Ok(())
    }

    #[test]
    fn lexes_cell_reference_preserving_source_case() -> AppResult<()> {
        assert_eq!(lex("bc23")?, vec![Token::CellRef("bc23".to_owned())]);
        Ok(())
    }

    #[test]
    fn lexes_cell_reference_in_expression() -> AppResult<()> {
        assert_eq!(
            lex("A1+1")?,
            vec![
                Token::CellRef("A1".to_owned()),
                Token::Plus,
                Token::Number(1.0)
            ]
        );
        Ok(())
    }

    #[test]
    fn lexes_cell_reference_before_comparison() -> AppResult<()> {
        assert_eq!(
            lex("A1<2")?,
            vec![
                Token::CellRef("A1".to_owned()),
                Token::Lt,
                Token::Number(2.0)
            ]
        );
        Ok(())
    }
}
