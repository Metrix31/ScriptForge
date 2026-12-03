//! Recursive-descent parser for the current ScriptForge subset.
//!
//! Grammar (temporary subset, see README.md):
//!
//! ```text
//! program    := statement*
//! statement  := Type name '=' expr NEWLINE          // declaration
//!             | name '=' expr NEWLINE               // assignment
//!             | 'print' '(' expr ')' NEWLINE
//!             | 'if' expr ':' block ('elif' expr ':' block)* ('else' ':' block)?
//!             | 'while' expr ':' block
//!             | 'break' NEWLINE | 'continue' NEWLINE
//! block      := NEWLINE INDENT statement+ DEDENT
//! expr       := additive (('==' | '!=' | '<' | '<=' | '>' | '>=') additive)?
//! additive   := term (('+' | '-') term)*
//! term       := unary (('*' | '/' | '%') unary)*
//! unary      := '-' unary | primary
//! primary    := literal | name | '(' expr ')'
//! ```

use crate::ast::{BinOp, Expr, ExprKind, Program, Stmt, StmtKind};
use crate::diagnostics::{Diagnostic, Span};
use crate::lexer::{Keyword, Token, TokenKind};

pub fn parse(tokens: Vec<Token>) -> Result<Program, Diagnostic> {
    Parser { tokens, pos: 0 }.parse_program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

type PResult<T> = Result<T, Diagnostic>;

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_kind_at(&self, n: usize) -> &TokenKind {
        let i = (self.pos + n).min(self.tokens.len() - 1);
        &self.tokens[i].kind
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn unexpected(&self, expected: &str) -> Diagnostic {
        let tok = self.peek();
        Diagnostic::error(
            format!("expected {expected}, found {}", tok.kind.describe()),
            tok.span,
        )
        .with_label(format!("expected {expected}"))
    }

    fn expect(&mut self, kind: TokenKind, what: &str) -> PResult<Token> {
        if self.peek().kind == kind {
            Ok(self.advance())
        } else {
            Err(self.unexpected(what))
        }
    }

    fn end_simple(&mut self) -> PResult<()> {
        self.expect(TokenKind::Newline, "end of line")?;
        Ok(())
    }

    fn parse_program(mut self) -> PResult<Program> {
        let mut stmts = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_stmt()?);
        }
        Ok(Program { stmts })
    }

    fn parse_stmt(&mut self) -> PResult<Stmt> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Indent => Err(Diagnostic::error("unexpected indentation", tok.span)
                .with_label("this line is indented but no block was opened")
                .with_note("a block starts after a line ending with `:`")),
            TokenKind::Keyword(Keyword::If) => self.parse_if(),
            TokenKind::Keyword(Keyword::While) => self.parse_while(),
            TokenKind::Keyword(Keyword::Break) => {
                self.advance();
                self.end_simple()?;
                Ok(Stmt {
                    kind: StmtKind::Break,
                    span: tok.span,
                })
            }
            TokenKind::Keyword(Keyword::Continue) => {
                self.advance();
                self.end_simple()?;
                Ok(Stmt {
                    kind: StmtKind::Continue,
                    span: tok.span,
                })
            }
            TokenKind::Keyword(Keyword::Elif) | TokenKind::Keyword(Keyword::Else) => {
                Err(Diagnostic::error(
                    format!(
                        "`{}` without a matching `if`",
                        match &tok.kind {
                            TokenKind::Keyword(k) => k.as_str(),
                            _ => "?",
                        }
                    ),
                    tok.span,
                ))
            }
            TokenKind::Keyword(k) => Err(Diagnostic::error(
                format!("`{}` is reserved but not supported yet", k.as_str()),
                tok.span,
            )
            .with_label("not implemented in this compiler version")),
            TokenKind::Ident(name) => self.parse_ident_stmt(name.clone(), tok.span),
            _ => Err(self.unexpected("a statement")),
        }
    }

    fn parse_ident_stmt(&mut self, name: String, span: Span) -> PResult<Stmt> {
        match self.peek_kind_at(1).clone() {
            // `Type name = expr`
            TokenKind::Ident(var_name) => {
                self.advance();
                let name_tok = self.advance();
                if self.peek().kind != TokenKind::Assign {
                    return Err(Diagnostic::error(
                        format!("variable `{var_name}` needs an initial value"),
                        name_tok.span,
                    )
                    .with_label("expected `= value` here")
                    .with_note(format!("declarations look like `{name} {var_name} = ...`")));
                }
                self.advance();
                let init = self.parse_expr()?;
                self.end_simple()?;
                let full = span.to(init.span);
                Ok(Stmt {
                    kind: StmtKind::Decl {
                        ty_name: name,
                        ty_span: span,
                        name: var_name,
                        name_span: name_tok.span,
                        init,
                    },
                    span: full,
                })
            }
            // `name = expr`
            TokenKind::Assign => {
                self.advance();
                self.advance();
                let value = self.parse_expr()?;
                self.end_simple()?;
                let full = span.to(value.span);
                Ok(Stmt {
                    kind: StmtKind::Assign {
                        name,
                        name_span: span,
                        value,
                    },
                    span: full,
                })
            }
            // `print(expr)`
            TokenKind::LParen if name == "print" => {
                self.advance();
                self.advance();
                let value = self.parse_expr()?;
                let close = self.expect(TokenKind::RParen, "`)`")?;
                self.end_simple()?;
                Ok(Stmt {
                    kind: StmtKind::Print(value),
                    span: span.to(close.span),
                })
            }
            TokenKind::LParen => Err(Diagnostic::error(
                format!("cannot call `{name}`: functions are not supported yet"),
                span,
            )),
            _ => Err(Diagnostic::error(
                format!("unexpected `{name}` at the start of a statement"),
                span,
            )
            .with_label("expected a declaration, an assignment or `print(...)`")
            .with_note("declarations need an explicit type, e.g. `int x = 1`")),
        }
    }

    fn parse_if(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let cond = self.parse_expr()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let body = self.parse_block()?;
        let mut branches = vec![(cond, body)];
        let mut else_body = None;
        loop {
            match self.peek().kind.clone() {
                TokenKind::Keyword(Keyword::Elif) => {
                    self.advance();
                    let cond = self.parse_expr()?;
                    self.expect(TokenKind::Colon, "`:`")?;
                    let body = self.parse_block()?;
                    branches.push((cond, body));
                }
                TokenKind::Keyword(Keyword::Else) => {
                    self.advance();
                    self.expect(TokenKind::Colon, "`:`")?;
                    else_body = Some(self.parse_block()?);
                    break;
                }
                _ => break,
            }
        }
        Ok(Stmt {
            kind: StmtKind::If {
                branches,
                else_body,
            },
            span: start,
        })
    }

    fn parse_while(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let cond = self.parse_expr()?;
        self.expect(TokenKind::Colon, "`:`")?;
        let body = self.parse_block()?;
        Ok(Stmt {
            kind: StmtKind::While { cond, body },
            span: start,
        })
    }

    fn parse_block(&mut self) -> PResult<Vec<Stmt>> {
        if self.peek().kind != TokenKind::Newline {
            let tok = self.peek();
            return Err(
                Diagnostic::error("the block must start on a new line", tok.span)
                    .with_label("move this to the next line, indented")
                    .with_note("one-line blocks are not supported yet"),
            );
        }
        self.advance();
        if self.peek().kind != TokenKind::Indent {
            let tok = self.peek();
            return Err(Diagnostic::error("expected an indented block", tok.span)
                .with_label("this line must be indented")
                .with_note("a line ending with `:` must be followed by an indented block"));
        }
        self.advance();
        let mut stmts = Vec::new();
        while !matches!(self.peek().kind, TokenKind::Dedent | TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        if self.peek().kind == TokenKind::Dedent {
            self.advance();
        }
        Ok(stmts)
    }

    // ----- expressions -----

    fn parse_expr(&mut self) -> PResult<Expr> {
        let lhs = self.parse_additive()?;
        let op = match self.peek().kind {
            TokenKind::EqEq => BinOp::Eq,
            TokenKind::NotEq => BinOp::Ne,
            TokenKind::Lt => BinOp::Lt,
            TokenKind::Le => BinOp::Le,
            TokenKind::Gt => BinOp::Gt,
            TokenKind::Ge => BinOp::Ge,
            _ => return Ok(lhs),
        };
        self.advance();
        let rhs = self.parse_additive()?;
        Ok(binary(op, lhs, rhs))
    }

    fn parse_additive(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_term()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => return Ok(lhs),
            };
            self.advance();
            let rhs = self.parse_term()?;
            lhs = binary(op, lhs, rhs);
        }
    }

    fn parse_term(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Rem,
                _ => return Ok(lhs),
            };
            self.advance();
            let rhs = self.parse_unary()?;
            lhs = binary(op, lhs, rhs);
        }
    }

    fn parse_unary(&mut self) -> PResult<Expr> {
        if self.peek().kind != TokenKind::Minus {
            return self.parse_primary();
        }
        let minus = self.advance();
        // Fold `-` directly into numeric literals so that e.g. -2147483648
        // is a valid `int` literal.
        let next = self.peek().clone();
        let folded = match next.kind {
            TokenKind::Int(v) => Some(ExprKind::Int(-(v as i128))),
            TokenKind::Long(v) => Some(ExprKind::Long(-(v as i128))),
            TokenKind::Float(v) => Some(ExprKind::Float(-v)),
            TokenKind::Double(v) => Some(ExprKind::Double(-v)),
            _ => None,
        };
        if let Some(kind) = folded {
            self.advance();
            return Ok(Expr {
                kind,
                span: minus.span.to(next.span),
            });
        }
        let inner = self.parse_unary()?;
        let span = minus.span.to(inner.span);
        Ok(Expr {
            kind: ExprKind::Neg(Box::new(inner)),
            span,
        })
    }

    fn parse_primary(&mut self) -> PResult<Expr> {
        let tok = self.peek().clone();
        let kind = match tok.kind {
            TokenKind::Int(v) => ExprKind::Int(v as i128),
            TokenKind::Long(v) => ExprKind::Long(v as i128),
            TokenKind::Float(v) => ExprKind::Float(v),
            TokenKind::Double(v) => ExprKind::Double(v),
            TokenKind::Char(c) => ExprKind::Char(c),
            TokenKind::Str(s) => ExprKind::Str(s),
            TokenKind::True => ExprKind::Bool(true),
            TokenKind::False => ExprKind::Bool(false),
            TokenKind::Ident(name) => {
                if self.peek_kind_at(1) == &TokenKind::LParen {
                    return Err(Diagnostic::error(
                        format!("cannot call `{name}`: functions are not supported yet"),
                        tok.span,
                    ));
                }
                ExprKind::Var(name)
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                let close = self.expect(TokenKind::RParen, "`)`")?;
                return Ok(Expr {
                    kind: inner.kind,
                    span: tok.span.to(close.span),
                });
            }
            _ => return Err(self.unexpected("an expression")),
        };
        self.advance();
        Ok(Expr {
            kind,
            span: tok.span,
        })
    }
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span.to(rhs.span);
    Expr {
        kind: ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::source::Source;

    fn parse_text(text: &str) -> PResult<Program> {
        parse(lex(&Source::new("t.sf", text)).unwrap())
    }

    fn err(text: &str) -> String {
        parse_text(text).unwrap_err().message
    }

    #[test]
    fn parses_declaration_assignment_and_print() {
        let p = parse_text("int age = 31\nage = 32\nprint(age)\n").unwrap();
        assert_eq!(p.stmts.len(), 3);
        assert!(matches!(p.stmts[0].kind, StmtKind::Decl { .. }));
        assert!(matches!(p.stmts[1].kind, StmtKind::Assign { .. }));
        assert!(matches!(p.stmts[2].kind, StmtKind::Print(_)));
    }

    #[test]
    fn parses_blocks() {
        let p =
            parse_text("if true:\n    print(1)\nelif false:\n    print(2)\nelse:\n    print(3)\n")
                .unwrap();
        match &p.stmts[0].kind {
            StmtKind::If {
                branches,
                else_body,
            } => {
                assert_eq!(branches.len(), 2);
                assert!(else_body.is_some());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn operator_precedence() {
        let p = parse_text("int x = 1 + 2 * 3\n").unwrap();
        if let StmtKind::Decl { init, .. } = &p.stmts[0].kind {
            match &init.kind {
                ExprKind::Binary { op, rhs, .. } => {
                    assert_eq!(*op, BinOp::Add);
                    assert!(matches!(rhs.kind, ExprKind::Binary { op: BinOp::Mul, .. }));
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    #[test]
    fn negative_literals_are_folded() {
        let p = parse_text("int x = -5\n").unwrap();
        if let StmtKind::Decl { init, .. } = &p.stmts[0].kind {
            assert!(matches!(init.kind, ExprKind::Int(-5)));
        }
    }

    #[test]
    fn rejects_invalid_syntax() {
        assert!(err("int x\n").contains("needs an initial value"));
        assert!(err("int x = \n").contains("expected an expression"));
        assert!(err("if true:\nprint(1)\n").contains("indented block"));
        assert!(err("    print(1)\n").contains("unexpected indentation"));
        assert!(err("else:\n    print(1)\n").contains("without a matching"));
        assert!(err("for x:\n    print(1)\n").contains("reserved"));
        assert!(err("int x = 1 2\n").contains("expected end of line"));
        assert!(err("if true: print(1)\n").contains("new line"));
    }
}
