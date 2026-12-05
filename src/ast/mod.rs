use std::sync::OnceLock;

use crate::diagnostics::Span;
use crate::types::Type;

#[derive(Debug, Clone)]
pub struct Program {
    pub stmts: Vec<Stmt>,
}

impl Program {
    /// True if any statement imports from the `scriptforge.web` module.
    pub fn imports_web(&self) -> bool {
        self.stmts.iter().any(|s| match &s.kind {
            StmtKind::Import(i) => i.module_name() == "scriptforge.web",
            _ => false,
        })
    }

    /// True if the program starts a web module with `from scriptforge.web import *`.
    pub fn uses_web(&self) -> bool {
        self.stmts.iter().any(|s| match &s.kind {
            StmtKind::Import(i) => i.is_web_wildcard(),
            _ => false,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    /// `Type name = expr`
    Decl {
        ty_name: String,
        ty_span: Span,
        name: String,
        name_span: Span,
        init: Expr,
    },
    /// `name = expr` (never repeats the type). `x += e` is desugared to this.
    Assign {
        name: String,
        name_span: Span,
        value: Expr,
    },
    /// `print(expr)`
    Print(Expr),
    /// `if` / `elif` / `else`
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    /// `for Type name in range(start, end[, step]):`
    For {
        ty_name: String,
        ty_span: Span,
        var: String,
        var_span: Span,
        start: Expr,
        end: Expr,
        step: Option<Expr>,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    /// `def name(Type a, Type b) -> Type:`
    FuncDef(FuncDecl),
    /// `return` / `return expr`
    Return(Option<Expr>),
    /// A call used as a statement.
    ExprStmt(Expr),
    /// `import a.b` / `from a.b import *` / `from a.b import x, y`
    Import(ImportDecl),
    /// `title:`, `style:`, `script:` and element blocks (web target).
    Web(WebBlock),
}

#[derive(Debug, Clone)]
pub struct FuncDecl {
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    /// `None` means the function returns nothing (void).
    pub ret: Option<(String, Span)>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub ty_name: String,
    pub ty_span: Span,
    pub name: String,
    pub name_span: Span,
}

#[derive(Debug, Clone)]
pub struct ImportDecl {
    pub module: Vec<String>,
    pub kind: ImportKind,
}

#[derive(Debug, Clone)]
pub enum ImportKind {
    /// `import a.b`
    Module,
    /// `from a.b import *`
    Wildcard,
    /// `from a.b import x, y`
    Names(Vec<(String, Span)>),
}

impl ImportDecl {
    pub fn module_name(&self) -> String {
        self.module.join(".")
    }

    pub fn is_web_wildcard(&self) -> bool {
        matches!(self.kind, ImportKind::Wildcard) && self.module_name() == "scriptforge.web"
    }
}

#[derive(Debug, Clone)]
pub struct WebBlock {
    pub name: String,
    pub name_span: Span,
    pub body: WebBody,
}

#[derive(Debug, Clone)]
pub enum WebBody {
    /// `title:` followed by one expression line
    Title(Expr),
    /// `script:` followed by ordinary statements
    Script(Vec<Stmt>),
    /// `style:` and element blocks: `name = value` lines and nested blocks
    Props {
        props: Vec<Prop>,
        blocks: Vec<WebBlock>,
    },
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub name_span: Span,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// Filled in by the type checker; read by the backends.
    pub ty: OnceLock<Type>,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Expr {
            kind,
            span,
            ty: OnceLock::new(),
        }
    }

    /// The type determined by the type checker (only valid after checking).
    pub fn ty(&self) -> Option<Type> {
        self.ty.get().copied()
    }
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    /// `int` literal (value kept wide so range errors can be reported).
    Int(i128),
    /// `long` literal, written with an `L` suffix.
    Long(i128),
    /// `float` literal, written with an `f` suffix.
    Float(f64),
    /// `double` literal.
    Double(f64),
    Char(char),
    Str(String),
    Bool(bool),
    Var(String),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Function call, built-in call or type conversion such as `int(x)`.
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "and",
            BinOp::Or => "or",
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }

    pub fn is_ordering(self) -> bool {
        matches!(self, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }

    pub fn is_logical(self) -> bool {
        matches!(self, BinOp::And | BinOp::Or)
    }
}

/// Collects the function definitions of a statement list (top level only),
/// including those inside `script:` blocks.
pub fn collect_functions(stmts: &[Stmt]) -> Vec<&FuncDecl> {
    let mut out = Vec::new();
    for s in stmts {
        match &s.kind {
            StmtKind::FuncDef(f) => out.push(f),
            StmtKind::Web(WebBlock {
                body: WebBody::Script(body),
                ..
            }) => out.extend(collect_functions(body)),
            _ => {}
        }
    }
    out
}
