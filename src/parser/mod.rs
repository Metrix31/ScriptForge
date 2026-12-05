//! Recursive-descent parser for the current ScriptForge subset.
//!
//! Grammar (see README.md; items marked * are proposals awaiting approval):
//!
//! ```text
//! program    := statement*
//! statement  := Type name '=' expr NEWLINE                      // declaration
//!             | name '=' expr NEWLINE                           // assignment
//!             | name ('+=' | '-=' | '*=' | '/=' | '%=') expr NEWLINE
//!             | 'print' '(' expr ')' NEWLINE
//!             | call NEWLINE                                    // call statement
//!             | 'if' expr ':' block ('elif' expr ':' block)* ('else' ':' block)?
//!             | 'while' expr ':' block
//!             | 'for' Type name 'in' 'range' '(' expr ',' expr (',' expr)? ')' ':' block
//!             | 'def' name '(' (Type name (',' Type name)*)? ')' ('->' Type)? ':' block
//!             | 'return' expr? NEWLINE
//!             | 'break' NEWLINE | 'continue' NEWLINE
//!             | 'import' dotted NEWLINE
//!             | 'from' dotted 'import' ('*' | name (',' name)*) NEWLINE
//!             | web_block                                        // *
//! web_block  := name ':' NEWLINE INDENT (name '=' expr NEWLINE | web_block)+ DEDENT
//!             | 'title' ':' NEWLINE INDENT expr NEWLINE DEDENT
//!             | 'script' ':' block
//! block      := NEWLINE INDENT statement+ DEDENT
//! expr       := or_expr
//! or_expr    := and_expr ('or' and_expr)*
//! and_expr   := not_expr ('and' not_expr)*
//! not_expr   := 'not' not_expr | comparison
//! comparison := additive (('==' | '!=' | '<' | '<=' | '>' | '>=') additive)?
//! additive   := term (('+' | '-') term)*
//! term       := unary (('*' | '/' | '%') unary)*
//! unary      := '-' unary | primary
//! primary    := literal | name | name '(' (expr (',' expr)*)? ')' | '(' expr ')'
//! ```

use crate::ast::{
    BinOp, Expr, ExprKind, FuncDecl, ImportDecl, ImportKind, Param, Program, Prop, Stmt, StmtKind,
    WebBlock, WebBody,
};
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

    fn ident(&mut self, what: &str) -> PResult<(String, Span)> {
        match self.peek().kind.clone() {
            TokenKind::Ident(name) => {
                let tok = self.advance();
                Ok((name, tok.span))
            }
            _ => Err(self.unexpected(what)),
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
            TokenKind::Keyword(Keyword::For) => self.parse_for(),
            TokenKind::Keyword(Keyword::Def) => self.parse_def(),
            TokenKind::Keyword(Keyword::Return) => {
                self.advance();
                let value = if self.peek().kind == TokenKind::Newline {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.end_simple()?;
                Ok(Stmt {
                    kind: StmtKind::Return(value),
                    span: tok.span,
                })
            }
            TokenKind::Keyword(Keyword::Import) | TokenKind::Keyword(Keyword::From) => {
                self.parse_import()
            }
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
                let word = match &tok.kind {
                    TokenKind::Keyword(k) => k.as_str(),
                    _ => "?",
                };
                Err(Diagnostic::error(
                    format!("`{word}` without a matching `if`"),
                    tok.span,
                ))
            }
            TokenKind::Keyword(Keyword::Class) => Err(Diagnostic::error(
                "`class` is reserved but not supported yet",
                tok.span,
            )
            .with_label("not implemented in this compiler version")),
            TokenKind::Keyword(k) => Err(Diagnostic::error(
                format!("unexpected keyword `{}`", k.as_str()),
                tok.span,
            )
            .with_label("a statement cannot start with this keyword")),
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
            // `name += expr` and friends, desugared to `name = name + expr`
            TokenKind::PlusAssign
            | TokenKind::MinusAssign
            | TokenKind::StarAssign
            | TokenKind::SlashAssign
            | TokenKind::PercentAssign => {
                self.advance();
                let op_tok = self.advance();
                let op = match op_tok.kind {
                    TokenKind::PlusAssign => BinOp::Add,
                    TokenKind::MinusAssign => BinOp::Sub,
                    TokenKind::StarAssign => BinOp::Mul,
                    TokenKind::SlashAssign => BinOp::Div,
                    _ => BinOp::Rem,
                };
                let rhs = self.parse_expr()?;
                self.end_simple()?;
                let full = span.to(rhs.span);
                let lhs = Expr::new(ExprKind::Var(name.clone()), span);
                Ok(Stmt {
                    kind: StmtKind::Assign {
                        name,
                        name_span: span,
                        value: binary(op, lhs, rhs),
                    },
                    span: full,
                })
            }
            // web block: `name:`
            TokenKind::Colon => {
                let block = self.parse_web_block()?;
                Ok(Stmt {
                    span: block.name_span,
                    kind: StmtKind::Web(block),
                })
            }
            // `print(expr)` or a call statement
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
            TokenKind::LParen => {
                let expr = self.parse_expr()?;
                if !matches!(expr.kind, ExprKind::Call { .. }) {
                    return Err(Diagnostic::error(
                        "only function calls can be used as statements",
                        expr.span,
                    )
                    .with_label("this value is computed and then ignored"));
                }
                self.end_simple()?;
                Ok(Stmt {
                    span: expr.span,
                    kind: StmtKind::ExprStmt(expr),
                })
            }
            _ => Err(Diagnostic::error(
                format!("unexpected `{name}` at the start of a statement"),
                span,
            )
            .with_label("expected a declaration, an assignment, a call or `print(...)`")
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

    /// `for Type name in range(start, end[, step]):`
    fn parse_for(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let (ty_name, ty_span) =
            self.ident("a loop variable type, e.g. `for int i in range(0, 10):`")?;
        let (var, var_span) = self.ident("a loop variable name")?;
        self.expect(TokenKind::Keyword(Keyword::In), "`in`")?;
        let (func, func_span) = self.ident("`range(...)`")?;
        if func != "range" {
            return Err(Diagnostic::error(
                format!("cannot loop over `{func}`: only `range(...)` is supported"),
                func_span,
            )
            .with_label("expected `range(start, end)`"));
        }
        self.expect(TokenKind::LParen, "`(`")?;
        let first = self.parse_expr()?;
        self.expect(TokenKind::Comma, "`,` (range needs a start and an end)")?;
        let end = self.parse_expr()?;
        let step = if self.peek().kind == TokenKind::Comma {
            self.advance();
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::RParen, "`)`")?;
        self.expect(TokenKind::Colon, "`:`")?;
        let body = self.parse_block()?;
        Ok(Stmt {
            kind: StmtKind::For {
                ty_name,
                ty_span,
                var,
                var_span,
                start: first,
                end,
                step,
                body,
            },
            span: start,
        })
    }

    /// `def name(Type a, Type b) -> Type:`
    fn parse_def(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let (name, name_span) = self.ident("a function name")?;
        self.expect(TokenKind::LParen, "`(`")?;
        let mut params = Vec::new();
        if self.peek().kind != TokenKind::RParen {
            loop {
                let (ty_name, ty_span) = self.ident("a parameter type, e.g. `int a`")?;
                let (pname, pspan) = self.ident("a parameter name")?;
                params.push(Param {
                    ty_name,
                    ty_span,
                    name: pname,
                    name_span: pspan,
                });
                if self.peek().kind == TokenKind::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, "`)`")?;
        let ret = if self.peek().kind == TokenKind::Arrow {
            self.advance();
            Some(self.ident("a return type")?)
        } else {
            None
        };
        self.expect(TokenKind::Colon, "`:`")?;
        let body = self.parse_block()?;
        Ok(Stmt {
            kind: StmtKind::FuncDef(FuncDecl {
                name,
                name_span,
                params,
                ret,
                body,
            }),
            span: start.to(name_span),
        })
    }

    fn parse_dotted(&mut self) -> PResult<Vec<String>> {
        let mut parts = vec![self.ident("a module name")?.0];
        while self.peek().kind == TokenKind::Dot {
            self.advance();
            parts.push(self.ident("a module name")?.0);
        }
        Ok(parts)
    }

    fn parse_import(&mut self) -> PResult<Stmt> {
        let first = self.advance();
        let (module, kind) = if first.kind == TokenKind::Keyword(Keyword::Import) {
            (self.parse_dotted()?, ImportKind::Module)
        } else {
            let module = self.parse_dotted()?;
            self.expect(TokenKind::Keyword(Keyword::Import), "`import`")?;
            if self.peek().kind == TokenKind::Star {
                self.advance();
                (module, ImportKind::Wildcard)
            } else {
                let mut names = vec![self.ident("a name to import, or `*`")?];
                while self.peek().kind == TokenKind::Comma {
                    self.advance();
                    names.push(self.ident("a name to import")?);
                }
                (module, ImportKind::Names(names))
            }
        };
        if self.peek().kind == TokenKind::Keyword(Keyword::As) {
            return Err(Diagnostic::error(
                "import aliases (`as`) are not supported yet",
                self.peek().span,
            ));
        }
        self.end_simple()?;
        Ok(Stmt {
            kind: StmtKind::Import(ImportDecl { module, kind }),
            span: first.span,
        })
    }

    // ----- web blocks -----

    fn parse_web_block(&mut self) -> PResult<WebBlock> {
        let (name, name_span) = self.ident("a block name")?;
        self.expect(TokenKind::Colon, "`:`")?;
        let body = match name.as_str() {
            "title" => {
                self.expect_block_start()?;
                let expr = self.parse_expr()?;
                self.end_simple()?;
                self.expect(
                    TokenKind::Dedent,
                    "end of the `title:` block (it holds exactly one line)",
                )?;
                WebBody::Title(expr)
            }
            "script" => WebBody::Script(self.parse_block()?),
            _ => {
                self.expect_block_start()?;
                let mut props = Vec::new();
                let mut blocks = Vec::new();
                while !matches!(self.peek().kind, TokenKind::Dedent | TokenKind::Eof) {
                    let is_ident = matches!(self.peek().kind, TokenKind::Ident(_));
                    match (is_ident, self.peek_kind_at(1).clone()) {
                        (true, TokenKind::Assign) => {
                            let (pname, pspan) = self.ident("a property name")?;
                            self.advance();
                            let value = self.parse_expr()?;
                            self.end_simple()?;
                            props.push(Prop {
                                name: pname,
                                name_span: pspan,
                                value,
                            });
                        }
                        (true, TokenKind::Colon) => blocks.push(self.parse_web_block()?),
                        _ => {
                            return Err(self.unexpected(
                                "a property (`name = value`) or a nested block (`name:`)",
                            ))
                        }
                    }
                }
                if self.peek().kind == TokenKind::Dedent {
                    self.advance();
                }
                WebBody::Props { props, blocks }
            }
        };
        Ok(WebBlock {
            name,
            name_span,
            body,
        })
    }

    /// Consumes `NEWLINE INDENT` at the start of a block body.
    fn expect_block_start(&mut self) -> PResult<()> {
        if self.peek().kind != TokenKind::Newline {
            return Err(
                Diagnostic::error("the block must start on a new line", self.peek().span)
                    .with_label("move this to the next line, indented")
                    .with_note("one-line blocks are not supported yet"),
            );
        }
        self.advance();
        if self.peek().kind != TokenKind::Indent {
            return Err(
                Diagnostic::error("expected an indented block", self.peek().span)
                    .with_label("this line must be indented")
                    .with_note("a line ending with `:` must be followed by an indented block"),
            );
        }
        self.advance();
        Ok(())
    }

    fn parse_block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect_block_start()?;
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
        self.parse_or()
    }

    fn parse_or(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_and()?;
        while self.peek().kind == TokenKind::Keyword(Keyword::Or) {
            self.advance();
            let rhs = self.parse_and()?;
            lhs = binary(BinOp::Or, lhs, rhs);
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> PResult<Expr> {
        let mut lhs = self.parse_not()?;
        while self.peek().kind == TokenKind::Keyword(Keyword::And) {
            self.advance();
            let rhs = self.parse_not()?;
            lhs = binary(BinOp::And, lhs, rhs);
        }
        Ok(lhs)
    }

    fn parse_not(&mut self) -> PResult<Expr> {
        if self.peek().kind == TokenKind::Keyword(Keyword::Not) {
            let tok = self.advance();
            let inner = self.parse_not()?;
            let span = tok.span.to(inner.span);
            return Ok(Expr::new(ExprKind::Not(Box::new(inner)), span));
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> PResult<Expr> {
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
            return Ok(Expr::new(kind, minus.span.to(next.span)));
        }
        let inner = self.parse_unary()?;
        let span = minus.span.to(inner.span);
        Ok(Expr::new(ExprKind::Neg(Box::new(inner)), span))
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
                    return self.parse_call(name, tok.span);
                }
                ExprKind::Var(name)
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                let close = self.expect(TokenKind::RParen, "`)`")?;
                return Ok(Expr::new(inner.kind, tok.span.to(close.span)));
            }
            _ => return Err(self.unexpected("an expression")),
        };
        self.advance();
        Ok(Expr::new(kind, tok.span))
    }

    fn parse_call(&mut self, name: String, name_span: Span) -> PResult<Expr> {
        self.advance(); // name
        self.advance(); // (
        let mut args = Vec::new();
        if self.peek().kind != TokenKind::RParen {
            loop {
                args.push(self.parse_expr()?);
                if self.peek().kind == TokenKind::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        let close = self.expect(TokenKind::RParen, "`)` or `,`")?;
        Ok(Expr::new(
            ExprKind::Call { name, args },
            name_span.to(close.span),
        ))
    }
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span.to(rhs.span);
    Expr::new(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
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
    fn logical_precedence_or_below_and_below_not() {
        let p = parse_text("boolean b = true or false and not false\n").unwrap();
        if let StmtKind::Decl { init, .. } = &p.stmts[0].kind {
            match &init.kind {
                ExprKind::Binary { op, rhs, .. } => {
                    assert_eq!(*op, BinOp::Or);
                    assert!(matches!(rhs.kind, ExprKind::Binary { op: BinOp::And, .. }));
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
    fn compound_assignment_is_desugared() {
        let p = parse_text("int x = 1\nx += 2\n").unwrap();
        match &p.stmts[1].kind {
            StmtKind::Assign { value, .. } => assert!(matches!(
                value.kind,
                ExprKind::Binary { op: BinOp::Add, .. }
            )),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_functions_calls_and_return() {
        let p = parse_text(
            "def add(int a, int b) -> int:\n    return a + b\n\ndef hello():\n    print(1)\n\nint x = add(1, 2)\nhello()\n",
        )
        .unwrap();
        assert_eq!(p.stmts.len(), 4);
        match &p.stmts[0].kind {
            StmtKind::FuncDef(f) => {
                assert_eq!(f.params.len(), 2);
                assert!(f.ret.is_some());
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(&p.stmts[1].kind, StmtKind::FuncDef(f) if f.ret.is_none()));
        assert!(matches!(p.stmts[3].kind, StmtKind::ExprStmt(_)));
    }

    #[test]
    fn parses_for_range_and_imports() {
        let p = parse_text(
            "from scriptforge.web import *\nfrom math import sqrt, pow\nimport math\nfor int i in range(0, 10, 2):\n    print(i)\n",
        )
        .unwrap();
        assert!(matches!(&p.stmts[0].kind, StmtKind::Import(i) if i.is_web_wildcard()));
        assert!(
            matches!(&p.stmts[1].kind, StmtKind::Import(i) if matches!(&i.kind, ImportKind::Names(n) if n.len() == 2))
        );
        assert!(matches!(
            p.stmts[3].kind,
            StmtKind::For { step: Some(_), .. }
        ));
    }

    #[test]
    fn parses_web_blocks() {
        let p = parse_text(
            "title:\n    \"T\"\n\nstyle:\n    color = \"red\"\n\nbutton:\n    text = \"Go\"\n    style:\n        color = \"blue\"\n",
        )
        .unwrap();
        assert_eq!(p.stmts.len(), 3);
        match &p.stmts[2].kind {
            StmtKind::Web(WebBlock {
                body: WebBody::Props { props, blocks },
                ..
            }) => {
                assert_eq!(props.len(), 1);
                assert_eq!(blocks.len(), 1);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rejects_invalid_syntax() {
        assert!(err("int x\n").contains("needs an initial value"));
        assert!(err("int x = \n").contains("expected an expression"));
        assert!(err("if true:\nprint(1)\n").contains("indented block"));
        assert!(err("    print(1)\n").contains("unexpected indentation"));
        assert!(err("else:\n    print(1)\n").contains("without a matching"));
        assert!(err("class x:\n    print(1)\n").contains("reserved"));
        assert!(err("int x = 1 2\n").contains("expected end of line"));
        assert!(err("if true: print(1)\n").contains("new line"));
        assert!(err("for int i in items:\n    print(1)\n").contains("only `range"));
        assert!(err("for int i in range(5):\n    print(1)\n").contains("start and an end"));
        assert!(err("from m import x as y\n").contains("aliases"));
        assert!(err("1 + 2\n").contains("expected a statement"));
        assert!(err("foo(1) + 2\n").contains("only function calls"));
        assert!(err("button:\n    1 + 2\n").contains("a property"));
    }
}
