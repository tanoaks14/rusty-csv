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
    LParen,
    RParen,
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
            '+' => {
                chars.next();
                tokens.push(Token::Plus);
            }
            '-' => {
                chars.next();
                tokens.push(Token::Minus);
            }
            '*' => {
                chars.next();
                tokens.push(Token::Star);
            }
            '/' => {
                chars.next();
                tokens.push(Token::Slash);
            }
            '(' => {
                chars.next();
                tokens.push(Token::LParen);
            }
            ')' => {
                chars.next();
                tokens.push(Token::RParen);
            }
            other => {
                return Err(AppError::InvalidInput(format!(
                    "unexpected character '{other}' in formula"
                )));
            }
        }
    }
    Ok(tokens)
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
        .map(Token::Number)
        .map_err(|_| AppError::InvalidInput(format!("malformed number '{text}' in formula")))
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
        assert!(lex("1 & 2").is_err());
    }

    #[test]
    fn rejects_malformed_number() {
        assert!(lex("1.2.3").is_err());
    }
}
