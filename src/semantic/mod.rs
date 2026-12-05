//! Semantic analysis: scopes, name resolution and static type checking.
//!
//! Rules implemented (see README.md for the open questions behind them):
//! * every declaration has an explicit type; there is no type inference,
//! * a variable's type never changes; assignments are checked against it,
//! * there are NO implicit conversions. The only exception is the Java-style
//!   rule that an `int` *constant* may initialize/assign/be passed as a
//!   `byte` or `short` if its value fits. Explicit conversions use `int(x)`,
//!   `double(x)`, `String(x)`, ...
//! * operators need two operands of the same type,
//! * functions see their own parameters/locals plus the module-level
//!   variables that were declared *before* the function in the file,
//! * a redeclaration in the same scope is an error.

mod web;

use std::collections::{HashMap, HashSet};

use crate::ast::{
    collect_functions, BinOp, Expr, ExprKind, FuncDecl, ImportDecl, ImportKind, Program, Stmt,
    StmtKind, WebBlock, WebBody,
};
use crate::diagnostics::{Diagnostic, Span};
use crate::types::Type;

/// Functions provided by `scriptforge.web`: name, parameter types, return type.
pub const WEB_FUNCTIONS: &[(&str, &[Type], Option<Type>)] = &[
    ("set_text", &[Type::String, Type::String], None),
    ("get_text", &[Type::String], Some(Type::String)),
    ("get_value", &[Type::String], Some(Type::String)),
    ("alert", &[Type::String], None),
];

pub fn check(program: &Program) -> Vec<Diagnostic> {
    let mut c = Checker::new();
    c.collect_signatures(&program.stmts);
    web::collect_element_ids(&mut c, &program.stmts);
    for stmt in &program.stmts {
        if c.web_module && !matches!(stmt.kind, StmtKind::Import(_) | StmtKind::Web(_)) {
            c.error(
                Diagnostic::error(
                    "code in a web module must be inside a `script:` block",
                    stmt.span,
                )
                .with_label("not allowed at the top level of a web module")
                .with_note("a web module only contains imports, `title:`, `style:`, `script:` and element blocks"),
            );
            continue;
        }
        c.check_stmt(stmt);
    }
    c.diags
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Ret {
    Void,
    Ty(Type),
    Invalid,
}

#[derive(Debug, Clone)]
pub(crate) struct FuncSig {
    pub params: Vec<Option<Type>>,
    pub ret: Ret,
    pub line: usize,
    pub builtin: bool,
}

pub(crate) struct VarInfo {
    /// `None` when the declared type was invalid (avoids follow-up errors).
    pub ty: Option<Type>,
    pub line: usize,
}

enum Ctx<'a> {
    Decl(&'a str),
    Assign(&'a str),
    Arg { func: &'a str, index: usize },
    Return(&'a str),
    Range,
}

pub(crate) struct Checker {
    /// One entry per call frame; frame 0 is the module level and its first
    /// scope holds the module-level variables.
    pub(crate) frames: Vec<Vec<HashMap<String, VarInfo>>>,
    pub(crate) funcs: HashMap<String, FuncSig>,
    loop_depth: usize,
    cur_func: Option<(String, Ret)>,
    pub(crate) in_script: bool,
    /// `from scriptforge.web import *` has been seen.
    pub(crate) web_module: bool,
    pub(crate) element_ids: HashSet<String>,
    pub(crate) seen_ids: HashSet<String>,
    pub(crate) has_title: bool,
    pub(crate) diags: Vec<Diagnostic>,
}

impl Checker {
    fn new() -> Self {
        Checker {
            frames: vec![vec![HashMap::new()]],
            funcs: HashMap::new(),
            loop_depth: 0,
            cur_func: None,
            in_script: false,
            web_module: false,
            element_ids: HashSet::new(),
            seen_ids: HashSet::new(),
            has_title: false,
            diags: Vec::new(),
        }
    }

    pub(crate) fn error(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn is_top_level(&self) -> bool {
        self.frames.len() == 1 && self.frames[0].len() == 1
    }

    fn lookup(&self, name: &str) -> Option<&VarInfo> {
        let current = self.frames.last().unwrap();
        if let Some(v) = current.iter().rev().find_map(|s| s.get(name)) {
            return Some(v);
        }
        if self.frames.len() > 1 {
            return self.frames[0][0].get(name);
        }
        None
    }

    fn push_scope(&mut self) {
        self.frames.last_mut().unwrap().push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.frames.last_mut().unwrap().pop();
    }

    fn check_block(&mut self, stmts: &[Stmt]) {
        self.push_scope();
        self.check_stmts(stmts);
        self.pop_scope();
    }

    fn check_stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.check_stmt(stmt);
        }
    }

    // ----- function signatures (pre-pass) -----

    fn collect_signatures(&mut self, stmts: &[Stmt]) {
        for f in collect_functions(stmts) {
            if Type::from_name(&f.name).is_some() || f.name == "print" {
                self.error(Diagnostic::error(
                    format!(
                        "`{}` is built into the language and cannot be used as a function name",
                        f.name
                    ),
                    f.name_span,
                ));
                continue;
            }
            if let Some(prev) = self.funcs.get(&f.name) {
                let line = prev.line;
                self.error(
                    Diagnostic::error(
                        format!("function `{}` is already defined", f.name),
                        f.name_span,
                    )
                    .with_label("duplicate definition")
                    .with_note(format!("first defined on line {line}")),
                );
                continue;
            }
            let params = f
                .params
                .iter()
                .map(|p| self.resolve_type(&p.ty_name, p.ty_span))
                .collect();
            let ret = match &f.ret {
                None => Ret::Void,
                Some((name, span)) => match self.resolve_type(name, *span) {
                    Some(t) => Ret::Ty(t),
                    None => Ret::Invalid,
                },
            };
            self.funcs.insert(
                f.name.clone(),
                FuncSig {
                    params,
                    ret,
                    line: f.name_span.line,
                    builtin: false,
                },
            );
        }
    }

    /// Resolves a type name, reporting an "unknown type" error if needed.
    fn resolve_type(&mut self, name: &str, span: Span) -> Option<Type> {
        let t = Type::from_name(name);
        if t.is_none() {
            let mut d = Diagnostic::error(format!("unknown type `{name}`"), span)
                .with_label("not a known type");
            if let Some(s) = suggest_type(name) {
                d = d.with_note(format!("did you mean `{s}`?"));
            } else {
                d = d.with_note(
                    "built-in types: byte, short, int, long, float, double, char, boolean, String",
                );
            }
            self.error(d);
        }
        t
    }

    // ----- statements -----

    pub(crate) fn check_stmt(&mut self, stmt: &Stmt) {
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
            StmtKind::For {
                ty_name,
                ty_span,
                var,
                var_span,
                start,
                end,
                step,
                body,
            } => self.check_for(
                ty_name,
                *ty_span,
                var,
                *var_span,
                start,
                end,
                step.as_ref(),
                body,
            ),
            StmtKind::Break | StmtKind::Continue => {
                if self.loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(
                        Diagnostic::error(format!("`{word}` outside of a loop"), stmt.span)
                            .with_label("only allowed inside `while` and `for`"),
                    );
                }
            }
            StmtKind::FuncDef(f) => self.check_func(f),
            StmtKind::Return(value) => self.check_return(value.as_ref(), stmt.span),
            StmtKind::ExprStmt(expr) => {
                if let ExprKind::Call { name, args } = &expr.kind {
                    self.check_call(name, args, expr.span, false);
                }
            }
            StmtKind::Import(imp) => self.check_import(imp, stmt.span),
            StmtKind::Web(block) => self.check_web_stmt(block),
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
        let declared = self.resolve_type(ty_name, ty_span);
        let found = self.check_expr(init);

        if name == "print" {
            self.error(Diagnostic::error(
                "`print` is a built-in and cannot be used as a variable name",
                name_span,
            ));
            return;
        }

        if let (Some(target), Some(found)) = (declared, found) {
            self.check_assignable(target, init, found, Ctx::Decl(name));
        }
        self.declare_var(name, declared, name_span);
    }

    /// Declares a variable in the current scope; reports duplicates.
    fn declare_var(&mut self, name: &str, ty: Option<Type>, name_span: Span) {
        let scope = self.frames.last().unwrap().last().unwrap();
        if let Some(prev) = scope.get(name) {
            let prev_line = prev.line;
            self.error(
                Diagnostic::error(
                    format!("variable `{name}` is already declared in this scope"),
                    name_span,
                )
                .with_label("duplicate declaration")
                .with_note(format!(
                    "first declared on line {prev_line}; to change its value, assign without a type: `{name} = ...`"
                )),
            );
            return;
        }
        self.frames.last_mut().unwrap().last_mut().unwrap().insert(
            name.to_string(),
            VarInfo {
                ty,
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
            self.check_assignable(target, value, found, Ctx::Assign(name));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_for(
        &mut self,
        ty_name: &str,
        ty_span: Span,
        var: &str,
        var_span: Span,
        start: &Expr,
        end: &Expr,
        step: Option<&Expr>,
        body: &[Stmt],
    ) {
        let ty = self.resolve_type(ty_name, ty_span);
        if let Some(t) = ty {
            if !matches!(t, Type::Int | Type::Long) {
                self.error(
                    Diagnostic::error(
                        format!("range loops support only `int` and `long` variables, not `{t}`"),
                        ty_span,
                    )
                    .with_label("use `int` or `long`"),
                );
            }
        }
        for e in [Some(start), Some(end), step].into_iter().flatten() {
            if let (Some(target), Some(found)) = (ty, self.check_expr(e)) {
                self.check_assignable(target, e, found, Ctx::Range);
            }
        }
        self.push_scope();
        self.declare_var(var, ty, var_span);
        self.loop_depth += 1;
        self.check_block(body);
        self.loop_depth -= 1;
        self.pop_scope();
    }

    fn check_func(&mut self, f: &FuncDecl) {
        if !self.is_top_level() {
            self.error(
                Diagnostic::error(
                    format!("function `{}` must be defined at the top level", f.name),
                    f.name_span,
                )
                .with_label("nested functions are not supported")
                .with_note("define functions outside of blocks and other functions"),
            );
            return;
        }
        let ret = match &f.ret {
            None => Ret::Void,
            Some((name, _)) => match Type::from_name(name) {
                Some(t) => Ret::Ty(t),
                None => Ret::Invalid,
            },
        };
        self.frames.push(vec![HashMap::new()]);
        for p in &f.params {
            let ty = Type::from_name(&p.ty_name);
            self.declare_var(&p.name, ty, p.name_span);
        }
        let saved_loop = std::mem::replace(&mut self.loop_depth, 0);
        let saved_func = self.cur_func.replace((f.name.clone(), ret));
        self.check_stmts(&f.body);
        if matches!(ret, Ret::Ty(_)) && !always_returns(&f.body) {
            self.error(
                Diagnostic::error(
                    format!("function `{}` does not return a value on every path", f.name),
                    f.name_span,
                )
                .with_label("a path can reach the end without `return`")
                .with_note("end every path with `return <value>`; an `if` needs an `else` that also returns"),
            );
        }
        self.cur_func = saved_func;
        self.loop_depth = saved_loop;
        self.frames.pop();
    }

    fn check_return(&mut self, value: Option<&Expr>, span: Span) {
        let Some((fname, ret)) = self.cur_func.clone() else {
            self.error(
                Diagnostic::error("`return` outside of a function", span)
                    .with_label("only allowed inside `def`"),
            );
            return;
        };
        match (ret, value) {
            (Ret::Void, Some(v)) => {
                self.check_expr(v);
                self.error(
                    Diagnostic::error(
                        format!("function `{fname}` returns nothing, so it cannot return a value"),
                        v.span,
                    )
                    .with_label("remove this value")
                    .with_note("declare a return type with `-> type` to return a value"),
                );
            }
            (Ret::Ty(t), None) => self.error(
                Diagnostic::error(
                    format!("function `{fname}` must return a value of type `{t}`"),
                    span,
                )
                .with_label(format!("expected a `{t}` value after `return`")),
            ),
            (Ret::Ty(t), Some(v)) => {
                if let Some(found) = self.check_expr(v) {
                    self.check_assignable(t, v, found, Ctx::Return(&fname));
                }
            }
            (Ret::Invalid, Some(v)) => {
                self.check_expr(v);
            }
            (_, None) => {}
        }
    }

    fn check_import(&mut self, imp: &ImportDecl, span: Span) {
        if !self.is_top_level() {
            self.error(
                Diagnostic::error("imports must be at the top level", span)
                    .with_label("move this import out of the block"),
            );
            return;
        }
        let module = imp.module_name();
        let is_web = module == "scriptforge.web";
        if !is_web && module != "scriptforge" {
            self.error(
                Diagnostic::error(format!("module `{module}` not found"), span)
                    .with_label("unknown module")
                    .with_note("available modules: scriptforge, scriptforge.web"),
            );
            return;
        }
        match &imp.kind {
            ImportKind::Module => self.error(
                Diagnostic::error(format!("`import {module}` is not supported yet"), span)
                    .with_label("module attribute access does not exist yet")
                    .with_note(format!(
                        "use `from {module} import *` or `from {module} import name`"
                    )),
            ),
            ImportKind::Wildcard => {
                if is_web {
                    self.web_module = true;
                    for (name, ..) in WEB_FUNCTIONS {
                        self.import_builtin(name, span);
                    }
                }
            }
            ImportKind::Names(names) => {
                for (name, name_span) in names {
                    if is_web && WEB_FUNCTIONS.iter().any(|(n, ..)| n == name) {
                        self.import_builtin(name, *name_span);
                    } else {
                        self.error(
                            Diagnostic::error(
                                format!("module `{module}` has no member `{name}`"),
                                *name_span,
                            )
                            .with_label("not found in this module"),
                        );
                    }
                }
            }
        }
    }

    fn import_builtin(&mut self, name: &str, span: Span) {
        let Some((_, params, ret)) = WEB_FUNCTIONS.iter().find(|(n, ..)| *n == name) else {
            return;
        };
        if let Some(existing) = self.funcs.get(name) {
            if !existing.builtin {
                let line = existing.line;
                self.error(
                    Diagnostic::error(
                        format!("imported function `{name}` conflicts with the function defined on line {line}"),
                        span,
                    )
                    .with_note("rename your function or import only the names you need"),
                );
            }
            return;
        }
        self.funcs.insert(
            name.to_string(),
            FuncSig {
                params: params.iter().map(|t| Some(*t)).collect(),
                ret: match ret {
                    Some(t) => Ret::Ty(*t),
                    None => Ret::Void,
                },
                line: 0,
                builtin: true,
            },
        );
    }

    fn check_web_stmt(&mut self, block: &WebBlock) {
        if !self.is_top_level() || self.in_script {
            self.error(
                Diagnostic::error(
                    format!("`{}:` blocks can only appear at the top level", block.name),
                    block.name_span,
                )
                .with_label("not allowed here"),
            );
            return;
        }
        if !self.web_module {
            self.error(
                Diagnostic::error(
                    format!(
                        "`{}:` is a web block, but the web module is not imported",
                        block.name
                    ),
                    block.name_span,
                )
                .with_label("needs `from scriptforge.web import *` before this line")
                .with_note("web blocks are only available in web modules"),
            );
            return;
        }
        if let WebBody::Script(body) = &block.body {
            self.in_script = true;
            self.check_stmts(body);
            self.in_script = false;
            return;
        }
        web::check_block(self, block, true);
    }

    // ----- types -----

    /// Checks `found` against the target of an assignment-like operation;
    /// allows only exact matches plus the `int` constant -> `byte`/`short` rule.
    fn check_assignable(&mut self, target: Type, expr: &Expr, found: Type, ctx: Ctx) {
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
        let message = match ctx {
            Ctx::Decl(var) => format!(
                "mismatched types: cannot initialize `{target}` variable `{var}` with a `{found}` value"
            ),
            Ctx::Assign(var) => format!(
                "mismatched types: variable `{var}` has type `{target}`, but the value has type `{found}`"
            ),
            Ctx::Arg { func, index } => format!(
                "mismatched types: argument {} of `{func}` expects `{target}`, found `{found}`",
                index + 1
            ),
            Ctx::Return(func) => format!(
                "mismatched types: function `{func}` returns `{target}`, but the value has type `{found}`"
            ),
            Ctx::Range => format!(
                "mismatched types: range values must be `{target}` like the loop variable, found `{found}`"
            ),
        };
        let mut d = Diagnostic::error(message, expr.span)
            .with_label(format!("expected `{target}`, found `{found}`"));
        if matches!(ctx, Ctx::Assign(_)) {
            d = d.with_note("a variable's declared type cannot change");
        }
        d = d.with_note(if target.is_numeric() && found.is_numeric() {
            format!("there are no implicit conversions; convert explicitly with `{target}(...)`")
        } else {
            "there are no implicit conversions yet".to_string()
        });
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
    /// The result is also stored in `expr.ty` for the backends.
    pub(crate) fn check_expr(&mut self, expr: &Expr) -> Option<Type> {
        let t = self.check_expr_inner(expr);
        if let Some(t) = t {
            let _ = expr.ty.set(t);
        }
        t
    }

    fn check_expr_inner(&mut self, expr: &Expr) -> Option<Type> {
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
                    let mut d = Diagnostic::error(format!("unknown variable `{name}`"), expr.span)
                        .with_label("not declared in this scope");
                    if self.funcs.contains_key(name) {
                        d = d.with_note(format!(
                            "`{name}` is a function; call it with `{name}(...)`"
                        ));
                    }
                    self.error(d);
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
            ExprKind::Not(inner) => {
                let t = self.check_expr(inner)?;
                if t != Type::Boolean {
                    self.error(
                        Diagnostic::error(
                            format!("`not` needs a `boolean`, found `{t}`"),
                            expr.span,
                        )
                        .with_label("expected `boolean`"),
                    );
                    return None;
                }
                Some(Type::Boolean)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.check_expr(lhs);
                let r = self.check_expr(rhs);
                let (l, r) = (l?, r?);
                self.check_binary(*op, l, r, expr.span)
            }
            ExprKind::Call { name, args } => self.check_call(name, args, expr.span, true),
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
                    "both operands must have the same type; convert explicitly, e.g. `double(x)`",
                ),
            );
            return None;
        }
        let ok = if op.is_logical() {
            l == Type::Boolean
        } else if op.is_ordering() {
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
        Some(if op.is_comparison() || op.is_logical() {
            Type::Boolean
        } else {
            l
        })
    }

    /// Checks a call, a built-in call or a conversion such as `int(x)`.
    fn check_call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
        want_value: bool,
    ) -> Option<Type> {
        // explicit conversions: int(x), double(x), String(x), ...
        if let Some(to) = Type::from_name(name) {
            let found: Vec<Option<Type>> = args.iter().map(|a| self.check_expr(a)).collect();
            if args.len() != 1 {
                self.error(
                    Diagnostic::error(
                        format!(
                            "conversion `{name}(...)` takes exactly 1 argument, found {}",
                            args.len()
                        ),
                        span,
                    )
                    .with_label("expected one value to convert"),
                );
                return None;
            }
            if let Some(from) = found[0] {
                if !cast_allowed(from, to) {
                    self.error(
                        Diagnostic::error(format!("cannot convert `{from}` to `{to}`"), span)
                            .with_label("conversion not supported")
                            .with_note(conversion_hint(from, to)),
                    );
                }
            }
            return Some(to);
        }

        if name == "print" {
            self.error(
                Diagnostic::error(
                    "`print(...)` is a statement and cannot be used as a value",
                    span,
                )
                .with_label("use it on its own line"),
            );
            return None;
        }

        let Some(sig) = self.funcs.get(name).cloned() else {
            for a in args {
                self.check_expr(a);
            }
            let mut d = Diagnostic::error(format!("unknown function `{name}`"), span)
                .with_label("not defined");
            if self.lookup(name).is_some() {
                d = d.with_note(format!("`{name}` is a variable, not a function"));
            }
            self.error(d);
            return None;
        };

        let found: Vec<Option<Type>> = args.iter().map(|a| self.check_expr(a)).collect();
        if args.len() != sig.params.len() {
            self.error(
                Diagnostic::error(
                    format!(
                        "function `{name}` expects {} argument{}, found {}",
                        sig.params.len(),
                        if sig.params.len() == 1 { "" } else { "s" },
                        args.len()
                    ),
                    span,
                )
                .with_label("wrong number of arguments"),
            );
        } else {
            for (i, ((arg, found), param)) in args.iter().zip(&found).zip(&sig.params).enumerate() {
                if let (Some(found), Some(param)) = (found, param) {
                    self.check_assignable(
                        *param,
                        arg,
                        *found,
                        Ctx::Arg {
                            func: name,
                            index: i,
                        },
                    );
                }
            }
        }
        if sig.builtin && matches!(name, "set_text" | "get_text" | "get_value") {
            if let Some(Expr {
                kind: ExprKind::Str(id),
                span: id_span,
                ..
            }) = args.first()
            {
                self.check_element_id(id, *id_span);
            }
        }

        match sig.ret {
            Ret::Ty(t) => Some(t),
            Ret::Void => {
                if want_value {
                    self.error(
                        Diagnostic::error(
                            format!("`{name}` returns nothing and cannot be used as a value"),
                            span,
                        )
                        .with_label("this call has no value"),
                    );
                }
                None
            }
            Ret::Invalid => None,
        }
    }

    fn check_element_id(&mut self, id: &str, span: Span) {
        if self.element_ids.contains(id) {
            return;
        }
        let mut known: Vec<&String> = self.element_ids.iter().collect();
        known.sort();
        let note = if known.is_empty() {
            "no element has an id yet; give one with `id = \"name\"` inside an element block"
                .to_string()
        } else {
            format!(
                "known ids: {}",
                known
                    .iter()
                    .map(|s| format!("`{s}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        self.error(
            Diagnostic::error(format!("no element with id `{id}`"), span)
                .with_label("unknown element id")
                .with_note(note),
        );
    }
}

/// True if every path through `stmts` ends in a `return`.
fn always_returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::If {
            branches,
            else_body: Some(else_body),
        } => branches.iter().all(|(_, b)| always_returns(b)) && always_returns(else_body),
        _ => false,
    })
}

/// Which explicit conversions `T(x)` exist.
pub fn cast_allowed(from: Type, to: Type) -> bool {
    if to == Type::String || from == to {
        return true;
    }
    match (from, to) {
        (Type::Char, Type::Byte | Type::Short | Type::Int | Type::Long) => true,
        (Type::Byte | Type::Short | Type::Int | Type::Long, Type::Char) => true,
        _ => from.is_numeric() && to.is_numeric(),
    }
}

fn conversion_hint(from: Type, to: Type) -> String {
    if from == Type::String {
        "parsing text into numbers is not supported yet".to_string()
    } else if from == Type::Boolean || to == Type::Boolean {
        "`boolean` can only be converted to `String`".to_string()
    } else {
        "numbers convert to each other; `char` converts to and from integer types".to_string()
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
