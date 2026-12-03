//! Semantic analysis: scopes, name resolution and static type checking.
//!
//! Rules implemented (see README.md for the open questions behind them):
//! * every declaration has an explicit type; there is no type inference,
//! * a variable's type never changes; assignments are checked against it,
//! * there are NO implicit conversions. The only exception is the Java-style
//!   rule that an `int` *constant* may initialize/assign a `byte` or `short`
//!   if its value fits,
//! * operators need two operands of the same type,
//! * a redeclaration in the same scope is an error.

use std::collections::HashMap;

use crate::ast::{BinOp, Expr, ExprKind, Program, Stmt, StmtKind};
use crate::diagnostics::{Diagnostic, Span};
use crate::types::Type;

pub fn check(program: &Program) -> Vec<Diagnostic> {
    let mut checker = Checker {
        scopes: vec![HashMap::new()],
        loop_depth: 0,
        diags: Vec::new(),
    };
    checker.check_stmts(&program.stmts);
    checker.diags
}

struct VarInfo {
    /// `None` when the declared type was invalid (avoids follow-up errors).
    ty: Option<Type>,
    line: usize,
}

struct Checker {
    scopes: Vec<HashMap<String, VarInfo>>,
    loop_depth: usize,
    diags: Vec<Diagnostic>,
}

impl Checker {
    fn error(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn lookup(&self, name: &str) -> Option<&VarInfo> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    fn check_block(&mut self, stmts: &[Stmt]) {
        self.scopes.push(HashMap::new());
        self.check_stmts(stmts);
        self.scopes.pop();
    }

    fn check_stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.check_stmt(stmt);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Decl {
                ty_name,
                ty_span,
                name,
                name_span,
                init,
            } => self.check_decl(ty_name, *ty_span, name, *name_span, init),
            StmtKind::Assign {
                name,
                name_span,
                value,
            } => self.check_assign(name, *name_span, value),
            StmtKind::Print(expr) => {
                self.check_expr(expr);
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                for (cond, body) in branches {
                    self.check_condition(cond);
                    self.check_block(body);
                }
                if let Some(body) = else_body {
                    self.check_block(body);
                }
            }
            StmtKind::While { cond, body } => {
                self.check_condition(cond);
                self.loop_depth += 1;
                self.check_block(body);
                self.loop_depth -= 1;
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        Diagnostic::error(format!("`{word}` outside of a loop"), stmt.span)
                            .with_label("only allowed inside `while`"),
                    );
                }
            }
        }
    }

    fn check_decl(
        &mut self,
        ty_name: &str,
        ty_span: Span,
        name: &str,
        name_span: Span,
        init: &Expr,
    ) {
        let declared = Type::from_name(ty_name);
        if declared.is_none() {
            let mut d = Diagnostic::error(format!("unknown type `{ty_name}`"), ty_span)
                .with_label("not a known type");
            if let Some(s) = suggest_type(ty_name) {
                d = d.with_note(format!("did you mean `{s}`?"));
            } else {
                d = d.with_note(
                    "built-in types: byte, short, int, long, float, double, char, boolean, String",
                );
            }
            self.error(d);
        }

        let found = self.check_expr(init);

        if name == "print" {
            self.error(Diagnostic::error(
                "`print` is a built-in and cannot be used as a variable name",
                name_span,
            ));
            return;
        }

        if let (Some(target), Some(found)) = (declared, found) {
            self.check_assignable(target, init, found, name, true);
        }

        if let Some(prev) = self.scopes.last().unwrap().get(name) {
            let prev_line = prev.line;
            self.error(
                Diagnostic::error(format!("variable `{name}` is already declared in this scope"), name_span)
                    .with_label("duplicate declaration")
                    .with_note(format!("first declared on line {prev_line}; to change its value, assign without a type: `{name} = ...`")),
            );
            return;
        }
        self.scopes.last_mut().unwrap().insert(
            name.to_string(),
            VarInfo {
                ty: declared,
                line: name_span.line,
            },
        );
    }

    fn check_assign(&mut self, name: &str, name_span: Span, value: &Expr) {
        let found = self.check_expr(value);
        let target = match self.lookup(name) {
            Some(info) => info.ty,
            None => {
                self.error(
                    Diagnostic::error(format!("unknown variable `{name}`"), name_span)
                        .with_label("not declared")
                        .with_note(format!(
                            "variables must be declared with an explicit type before use, e.g. `int {name} = ...`"
                        )),
                );
                return;
            }
        };
        if let (Some(target), Some(found)) = (target, found) {
            self.check_assignable(target, value, found, name, false);
        }
    }

    /// Checks `found` against `target`; allows only exact matches plus the
    /// `int` constant -> `byte`/`short` rule.
    fn check_assignable(
        &mut self,
        target: Type,
        expr: &Expr,
        found: Type,
        var: &str,
        is_decl: bool,
    ) {
        if found == target {
            return;
        }
        if found == Type::Int {
            if let Some((min, max)) = target.small_int_range() {
                if let ExprKind::Int(v) = expr.kind {
                    if v < min || v > max {
                        self.error(
                            Diagnostic::error(
                                format!("value {v} does not fit into `{target}`"),
                                expr.span,
                            )
                            .with_label(format!("valid range is {min} to {max}")),
                        );
                    }
                    return;
                }
            }
        }
        let message = if is_decl {
            format!("mismatched types: cannot initialize `{target}` variable `{var}` with a `{found}` value")
        } else {
            format!("mismatched types: variable `{var}` has type `{target}`, but the value has type `{found}`")
        };
        let mut d = Diagnostic::error(message, expr.span)
            .with_label(format!("expected `{target}`, found `{found}`"));
        if !is_decl {
            d = d.with_note("a variable's declared type cannot change");
        }
        d = d.with_note("there are no implicit conversions yet");
        self.error(d);
    }

    fn check_condition(&mut self, cond: &Expr) {
        if let Some(t) = self.check_expr(cond) {
            if t != Type::Boolean {
                self.error(
                    Diagnostic::error(
                        format!("condition must be `boolean`, found `{t}`"),
                        cond.span,
                    )
                    .with_label("expected `boolean`"),
                );
            }
        }
    }

    /// Returns the expression's type, or `None` if an error was already reported.
    fn check_expr(&mut self, expr: &Expr) -> Option<Type> {
        match &expr.kind {
            ExprKind::Int(v) => {
                if *v < i32::MIN as i128 || *v > i32::MAX as i128 {
                    self.error(
                        Diagnostic::error(
                            format!("integer literal {v} does not fit into `int`"),
                            expr.span,
                        )
                        .with_label("out of range for `int`")
                        .with_note("add an `L` suffix to write a `long` literal, e.g. 5000000000L"),
                    );
                    return None;
                }
                Some(Type::Int)
            }
            ExprKind::Long(v) => {
                if *v < i64::MIN as i128 || *v > i64::MAX as i128 {
                    self.error(
                        Diagnostic::error(
                            format!("integer literal {v} does not fit into `long`"),
                            expr.span,
                        )
                        .with_label("out of range for `long`"),
                    );
                    return None;
                }
                Some(Type::Long)
            }
            ExprKind::Float(_) => Some(Type::Float),
            ExprKind::Double(_) => Some(Type::Double),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Str(_) => Some(Type::String),
            ExprKind::Bool(_) => Some(Type::Boolean),
            ExprKind::Var(name) => match self.lookup(name) {
                Some(info) => info.ty,
                None => {
                    self.error(
                        Diagnostic::error(format!("unknown variable `{name}`"), expr.span)
                            .with_label("not declared in this scope"),
                    );
                    None
                }
            },
            ExprKind::Neg(inner) => {
                let t = self.check_expr(inner)?;
                if !t.is_numeric() {
                    self.error(
                        Diagnostic::error(
                            format!("cannot negate a value of type `{t}`"),
                            expr.span,
                        )
                        .with_label("expected a number"),
                    );
                    return None;
                }
                Some(t)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.check_expr(lhs);
                let r = self.check_expr(rhs);
                let (l, r) = (l?, r?);
                self.check_binary(*op, l, r, expr.span)
            }
        }
    }

    fn check_binary(&mut self, op: BinOp, l: Type, r: Type, span: Span) -> Option<Type> {
        if l != r {
            self.error(
                Diagnostic::error(
                    format!(
                        "operator `{}` cannot be applied to `{l}` and `{r}`",
                        op.symbol()
                    ),
                    span,
                )
                .with_label("operand types differ")
                .with_note(
                    "both operands must have the same type; there are no implicit conversions yet",
                ),
            );
            return None;
        }
        let ok = if op.is_ordering() {
            l.is_numeric() || l == Type::Char
        } else if op.is_comparison() {
            true
        } else if op == BinOp::Add {
            l.is_numeric() || l == Type::String
        } else {
            l.is_numeric()
        };
        if !ok {
            self.error(
                Diagnostic::error(
                    format!(
                        "operator `{}` cannot be applied to `{l}` values",
                        op.symbol()
                    ),
                    span,
                )
                .with_label("unsupported operand type"),
            );
            return None;
        }
        Some(if op.is_comparison() { Type::Boolean } else { l })
    }
}

fn suggest_type(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    match lower.as_str() {
        "bool" => Some("boolean"),
        "str" => Some("String"),
        "integer" => Some("int"),
        "character" => Some("char"),
        _ => Type::ALL
            .iter()
            .find(|t| t.name().to_lowercase() == lower)
            .map(|t| t.name()),
    }
}
