//! Recursive-descent parser: tokens -> expression AST.
//!
//! Grammar (comparison binds loosest, then arithmetic, then atoms):
//!
//! ```text
//! cmp     := add (('=' | '<>' | '<' | '>' | '<=' | '>=') add)*
//! add     := term (('+' | '-') term)*
//! term    := factor (('*' | '/') factor)*
//! factor  := '-' factor | primary
//! primary := STRING | NUMBER | TRUE | FALSE | range | call | '(' cmp ')'
//! range   := cellref ':' cellref
//! call    := IDENT '(' [cmp (',' cmp)*] ')'
//! cellref := LETTERS DIGITS
//! ```

use crate::domain::formula::{BinaryOp, CellRef, ComparisonOp, Expr};
use crate::error::{AppError, AppResult};
use crate::formula::lexer::Token;

/// Parse `tokens` into a single expression, consuming every token.
///
/// Returns [`AppError::InvalidInput`] on unexpected tokens, an unclosed
/// parenthesis, or trailing input.
pub(crate) fn parse(tokens: &[Token]) -> AppResult<Expr> {
    let mut parser = Parser {
        tokens,
        pos: 0,
        let_depth: 0,
    };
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
    let_depth: usize,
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
        let mut lhs = self.parse_concat()?;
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
            let rhs = self.parse_concat()?;
            lhs = Expr::Compare {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_concat(&mut self) -> AppResult<Expr> {
        let mut lhs = self.parse_add()?;
        while matches!(self.peek(), Some(Token::Ampersand)) {
            self.pos += 1;
            let rhs = self.parse_add()?;
            lhs = Expr::Binary {
                op: BinaryOp::Concat,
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
        let mut lhs = self.parse_power()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => BinaryOp::Multiply,
                Some(Token::Slash) => BinaryOp::Divide,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_power()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> AppResult<Expr> {
        let lhs = self.parse_factor()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            let rhs = self.parse_power()?; // right-associative
            return Ok(Expr::Binary {
                op: BinaryOp::Power,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            });
        }
        Ok(lhs)
    }

    fn parse_factor(&mut self) -> AppResult<Expr> {
        if matches!(self.peek(), Some(Token::Minus)) {
            self.pos += 1;
            let operand = self.parse_factor()?;
            return Ok(Expr::Negate(Box::new(operand)));
        }
        let mut expr = self.parse_primary()?;
        while matches!(self.peek(), Some(Token::Percent)) {
            self.pos += 1;
            expr = Expr::Binary {
                op: BinaryOp::Divide,
                lhs: Box::new(expr),
                rhs: Box::new(Expr::Number(100.0)),
            };
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> AppResult<Expr> {
        match self.advance()? {
            Token::Number(n) => Ok(Expr::Number(*n)),
            Token::True => Ok(Expr::Bool(true)),
            Token::False => Ok(Expr::Bool(false)),
            Token::String(text) => Ok(Expr::Text(text.clone())),
            Token::At => {
                let inner = self.parse_primary()?;
                Ok(Expr::Call {
                    name: "IMPLICIT_AT".to_owned(),
                    args: vec![inner],
                })
            }
            Token::CellRef(text) => {
                let expr = self.parse_cell_or_range(text)?;
                if matches!(self.peek(), Some(Token::Hash)) {
                    self.pos += 1;
                    Ok(Expr::Call {
                        name: "SPILL_REF".to_owned(),
                        args: vec![expr],
                    })
                } else {
                    Ok(expr)
                }
            }
            Token::Ident(name) => self.parse_ident_expr(name),
            Token::LParen => {
                let inner = self.parse_cmp()?;
                match self.advance()? {
                    Token::RParen => Ok(inner),
                    _ => Err(AppError::InvalidInput("expected ')' in formula".to_owned())),
                }
            }
            _ => Err(AppError::InvalidInput(
                "expected a number, string, '(', TRUE, FALSE or a function name in formula"
                    .to_owned(),
            )),
        }
    }

    fn parse_ident_expr(&mut self, name: &str) -> AppResult<Expr> {
        if !matches!(self.peek(), Some(Token::LParen)) {
            if self.let_depth > 0 {
                return Ok(Expr::Call {
                    name: format!(
                        "{}{}",
                        crate::formula::meta_fns::LET_PREFIX,
                        name.to_ascii_uppercase()
                    ),
                    args: Vec::new(),
                });
            }
            return Err(AppError::InvalidInput(format!(
                "unknown identifier '{name}' in formula"
            )));
        }
        self.parse_call(name)
    }

    /// Parse a cell reference, extending it to `start:end` when a `:` follows.
    fn parse_cell_or_range(&mut self, text: &str) -> AppResult<Expr> {
        let clean_start = text.replace('$', "");
        let start = CellRef::parse(&clean_start).ok_or_else(|| {
            AppError::InvalidInput(format!("invalid cell reference '{text}' in formula"))
        })?;
        if !matches!(self.peek(), Some(Token::Colon)) {
            return Ok(Expr::Cell(start));
        }
        self.pos += 1;
        let Token::CellRef(end_text) = self.advance()? else {
            return Err(AppError::InvalidInput(
                "expected a cell reference after ':' in formula".to_owned(),
            ));
        };
        let clean_end = end_text.replace('$', "");
        let end = CellRef::parse(&clean_end).ok_or_else(|| {
            AppError::InvalidInput(format!("invalid cell reference '{end_text}' in formula"))
        })?;
        Ok(Expr::Range { start, end })
    }

    /// Parse a function call; the opening `(` has already been verified.
    fn parse_call(&mut self, name: &str) -> AppResult<Expr> {
        self.advance()?;
        let is_let = name.eq_ignore_ascii_case("LET") || name.eq_ignore_ascii_case("LAMBDA");
        if is_let {
            self.let_depth += 1;
        }
        let mut args = Vec::new();
        if !matches!(self.peek(), Some(Token::RParen)) {
            loop {
                args.push(self.parse_cmp()?);
                match self.peek() {
                    Some(Token::Comma) => self.pos += 1,
                    Some(Token::RParen) => break,
                    _ => {
                        if is_let {
                            self.let_depth -= 1;
                        }
                        return Err(AppError::InvalidInput(
                            "expected ',' or ')' in formula".to_owned(),
                        ));
                    }
                }
            }
        }
        if is_let {
            self.let_depth -= 1;
        }
        match self.advance()? {
            Token::RParen => Ok(Expr::Call {
                name: name.to_ascii_uppercase(),
                args,
            }),
            _ => Err(AppError::InvalidInput("expected ')' in formula".to_owned())),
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

    #[test]
    fn parses_range() -> AppResult<()> {
        assert_eq!(
            ast("A1:A3")?,
            Expr::Range {
                start: CellRef {
                    column: "A".to_owned(),
                    row: 1,
                },
                end: CellRef {
                    column: "A".to_owned(),
                    row: 3,
                },
            }
        );
        Ok(())
    }

    #[test]
    fn parses_function_call_over_range() -> AppResult<()> {
        assert_eq!(
            ast("SUM(A1:A3)")?,
            Expr::Call {
                name: "SUM".to_owned(),
                args: vec![Expr::Range {
                    start: CellRef {
                        column: "A".to_owned(),
                        row: 1,
                    },
                    end: CellRef {
                        column: "A".to_owned(),
                        row: 3,
                    },
                }],
            }
        );
        Ok(())
    }

    #[test]
    fn parses_nested_call_and_scalar_args() -> AppResult<()> {
        assert_eq!(
            ast("SUM(SUM(A1), 2)")?,
            Expr::Call {
                name: "SUM".to_owned(),
                args: vec![
                    Expr::Call {
                        name: "SUM".to_owned(),
                        args: vec![Expr::Cell(CellRef {
                            column: "A".to_owned(),
                            row: 1,
                        })],
                    },
                    Expr::Number(2.0),
                ],
            }
        );
        Ok(())
    }

    #[test]
    fn parses_call_with_no_args() -> AppResult<()> {
        assert_eq!(
            ast("AVERAGE()")?,
            Expr::Call {
                name: "AVERAGE".to_owned(),
                args: vec![],
            }
        );
        Ok(())
    }

    #[test]
    fn uppercases_function_name() -> AppResult<()> {
        assert_eq!(
            ast("sum(1)")?,
            Expr::Call {
                name: "SUM".to_owned(),
                args: vec![Expr::Number(1.0)],
            }
        );
        Ok(())
    }

    #[test]
    fn parses_string_literal() -> AppResult<()> {
        assert_eq!(ast("\"hello\"")?, Expr::Text("hello".to_owned()));
        Ok(())
    }

    #[test]
    fn parses_concat_of_string_literals() -> AppResult<()> {
        assert_eq!(
            ast("CONCAT(\"a\", \"b\")")?,
            Expr::Call {
                name: "CONCAT".to_owned(),
                args: vec![Expr::Text("a".to_owned()), Expr::Text("b".to_owned())],
            }
        );
        Ok(())
    }

    #[test]
    fn rejects_bare_unknown_identifier() {
        assert!(ast("foo").is_err());
    }

    #[test]
    fn rejects_colon_outside_range() {
        assert!(ast("1:2").is_err());
    }

    #[test]
    fn rejects_malformed_range() {
        assert!(ast("A1:").is_err());
        assert!(ast("A1:1").is_err());
    }
}
