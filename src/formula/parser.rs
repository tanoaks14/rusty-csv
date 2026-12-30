//! Recursive-descent parser: tokens -> expression AST.
//!
//! Grammar (standard arithmetic precedence):
//!
//! ```text
//! expr    := term (('+' | '-') term)*
//! term    := factor (('*' | '/') factor)*
//! factor  := '-' factor | primary
//! primary := NUMBER | '(' expr ')'
//! ```

use crate::domain::formula::{BinaryOp, CellRef, ComparisonOp, Expr};
use crate::error::{AppError, AppResult};
use crate::formula::lexer::Token;

/// Parse `tokens` into a single expression, consuming every token.
///
/// Returns [`AppError::InvalidInput`] on unexpected tokens, an unclosed
/// parenthesis, or trailing input.
pub(crate) fn parse(tokens: &[Token]) -> AppResult<Expr> {
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_cmp()?;
    if parser.pos < tokens.len() {
        return Err(AppError::InvalidInput(
            "trailing input after formula".to_owned(),
        ));
    }
    Ok(expr)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) -> AppResult<&'a Token> {
        let tok = self
            .tokens
            .get(self.pos)
            .ok_or_else(|| AppError::InvalidInput("unexpected end of formula".to_owned()))?;
        self.pos += 1;
        Ok(tok)
    }

    fn parse_cmp(&mut self) -> AppResult<Expr> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Token::Eq) => ComparisonOp::Eq,
                Some(Token::NotEq) => ComparisonOp::NotEq,
                Some(Token::Lt) => ComparisonOp::Lt,
                Some(Token::Gt) => ComparisonOp::Gt,
                Some(Token::Le) => ComparisonOp::Le,
                Some(Token::Ge) => ComparisonOp::Ge,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_add()?;
            lhs = Expr::Compare {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> AppResult<Expr> {
        let mut lhs = self.parse_term()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => BinaryOp::Add,
                Some(Token::Minus) => BinaryOp::Subtract,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_term()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> AppResult<Expr> {
        let mut lhs = self.parse_factor()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => BinaryOp::Multiply,
                Some(Token::Slash) => BinaryOp::Divide,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_factor()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_factor(&mut self) -> AppResult<Expr> {
        if matches!(self.peek(), Some(Token::Minus)) {
            self.pos += 1;
            let operand = self.parse_factor()?;
            return Ok(Expr::Negate(Box::new(operand)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> AppResult<Expr> {
        match self.advance()? {
            Token::Number(n) => Ok(Expr::Number(*n)),
            Token::True => Ok(Expr::Bool(true)),
            Token::False => Ok(Expr::Bool(false)),
            Token::CellRef(text) => match CellRef::parse(text) {
                Some(reference) => Ok(Expr::Cell(reference)),
                None => Err(AppError::InvalidInput(format!(
                    "invalid cell reference '{text}' in formula"
                ))),
            },
            Token::LParen => {
                let inner = self.parse_cmp()?;
                match self.advance()? {
                    Token::RParen => Ok(inner),
                    _ => Err(AppError::InvalidInput("expected ')' in formula".to_owned())),
                }
            }
            _ => Err(AppError::InvalidInput(
                "expected a number, '(', TRUE or FALSE in formula".to_owned(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::domain::formula::{BinaryOp, CellRef, ComparisonOp, Expr};
    use crate::error::AppResult;
    use crate::formula::lexer::lex;

    /// Lex then parse `src` into an AST.
    fn ast(src: &str) -> AppResult<Expr> {
        parse(&lex(src)?)
    }

    #[test]
    fn parses_addition() -> AppResult<()> {
        assert_eq!(
            ast("1+2")?,
            Expr::Binary {
                op: BinaryOp::Add,
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Number(2.0)),
            }
        );
        Ok(())
    }

    #[test]
    fn multiplication_binds_tighter_than_addition() -> AppResult<()> {
        assert_eq!(
            ast("1+2*3")?,
            Expr::Binary {
                op: BinaryOp::Add,
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Binary {
                    op: BinaryOp::Multiply,
                    lhs: Box::new(Expr::Number(2.0)),
                    rhs: Box::new(Expr::Number(3.0)),
                }),
            }
        );
        Ok(())
    }

    #[test]
    fn parentheses_override_precedence() -> AppResult<()> {
        assert_eq!(
            ast("(1+2)*3")?,
            Expr::Binary {
                op: BinaryOp::Multiply,
                lhs: Box::new(Expr::Binary {
                    op: BinaryOp::Add,
                    lhs: Box::new(Expr::Number(1.0)),
                    rhs: Box::new(Expr::Number(2.0)),
                }),
                rhs: Box::new(Expr::Number(3.0)),
            }
        );
        Ok(())
    }

    #[test]
    fn parses_unary_minus() -> AppResult<()> {
        assert_eq!(ast("-3")?, Expr::Negate(Box::new(Expr::Number(3.0))));
        Ok(())
    }

    #[test]
    fn rejects_trailing_operator() {
        assert!(ast("1+").is_err());
    }

    #[test]
    fn rejects_unclosed_paren() {
        assert!(ast("(1+2").is_err());
    }

    #[test]
    fn rejects_trailing_input() {
        assert!(ast("1 2").is_err());
    }

    #[test]
    fn rejects_empty_formula() {
        assert!(ast("").is_err());
    }

    #[test]
    fn parses_comparison() -> AppResult<()> {
        assert_eq!(
            ast("1<2")?,
            Expr::Compare {
                op: ComparisonOp::Lt,
                lhs: Box::new(Expr::Number(1.0)),
                rhs: Box::new(Expr::Number(2.0)),
            }
        );
        Ok(())
    }

    #[test]
    fn comparison_binds_looser_than_arithmetic() -> AppResult<()> {
        assert_eq!(
            ast("1+2=3")?,
            Expr::Compare {
                op: ComparisonOp::Eq,
                lhs: Box::new(Expr::Binary {
                    op: BinaryOp::Add,
                    lhs: Box::new(Expr::Number(1.0)),
                    rhs: Box::new(Expr::Number(2.0)),
                }),
                rhs: Box::new(Expr::Number(3.0)),
            }
        );
        Ok(())
    }

    #[test]
    fn parses_bool_literals() -> AppResult<()> {
        assert_eq!(ast("TRUE")?, Expr::Bool(true));
        assert_eq!(ast("FALSE")?, Expr::Bool(false));
        Ok(())
    }

    #[test]
    fn parses_cell_reference() -> AppResult<()> {
        assert_eq!(
            ast("A1")?,
            Expr::Cell(CellRef {
                column: "A".to_owned(),
                row: 1
            })
        );
        Ok(())
    }

    #[test]
    fn parses_cell_reference_in_expression() -> AppResult<()> {
        assert_eq!(
            ast("A1 + 1")?,
            Expr::Binary {
                op: BinaryOp::Add,
                lhs: Box::new(Expr::Cell(CellRef {
                    column: "A".to_owned(),
                    row: 1
                })),
                rhs: Box::new(Expr::Number(1.0)),
            }
        );
        Ok(())
    }

    #[test]
    fn parses_lowercase_cell_reference_uppercased() -> AppResult<()> {
        assert_eq!(
            ast("bc23")?,
            Expr::Cell(CellRef {
                column: "BC".to_owned(),
                row: 23
            })
        );
        Ok(())
    }
}
