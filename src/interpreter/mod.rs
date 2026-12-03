//! Temporary tree-walking interpreter used by the first milestone so that
//! programs can be executed and tested end to end.
//!
//! This is NOT the ScriptForge VM and NOT a backend: the bytecode format, the
//! VM (`sf run main.sfb`), the native backend and the web backend are still to
//! be designed and implemented (SPEC.md sections 7.1 - 7.3).
//!
//! It only runs programs that passed the type checker, so type errors cannot
//! occur here. Integer arithmetic wraps on overflow (Java semantics, to be
//! confirmed as part of the open "numeric overflow" decision).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::io::Write;

use crate::ast::{BinOp, Expr, ExprKind, Program, Stmt, StmtKind};
use crate::diagnostics::{Diagnostic, Span};
use crate::types::Type;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Char(char),
    Bool(bool),
    Str(String),
}

impl Value {
    fn coerce(self, target: Type) -> Value {
        match (self, target) {
            (Value::Int(v), Type::Byte) => Value::Byte(v as i8),
            (Value::Int(v), Type::Short) => Value::Short(v as i16),
            (v, _) => v,
        }
    }

    fn ty(&self) -> Type {
        match self {
            Value::Byte(_) => Type::Byte,
            Value::Short(_) => Type::Short,
            Value::Int(_) => Type::Int,
            Value::Long(_) => Type::Long,
            Value::Float(_) => Type::Float,
            Value::Double(_) => Type::Double,
            Value::Char(_) => Type::Char,
            Value::Bool(_) => Type::Boolean,
            Value::Str(_) => Type::String,
        }
    }
}

fn fmt_float(f: &mut fmt::Formatter<'_>, v: f64, text: String) -> fmt::Result {
    if v.is_infinite() {
        f.write_str(if v > 0.0 { "Infinity" } else { "-Infinity" })
    } else {
        f.write_str(&text)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Byte(v) => write!(f, "{v}"),
            Value::Short(v) => write!(f, "{v}"),
            Value::Int(v) => write!(f, "{v}"),
            Value::Long(v) => write!(f, "{v}"),
            Value::Float(v) => fmt_float(f, *v as f64, format!("{v:?}")),
            Value::Double(v) => fmt_float(f, *v, format!("{v:?}")),
            Value::Char(c) => write!(f, "{c}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Str(s) => f.write_str(s),
        }
    }
}

#[derive(PartialEq)]
enum Flow {
    Normal,
    Break,
    Continue,
}

type RResult<T> = Result<T, Diagnostic>;

pub fn run(program: &Program, out: &mut dyn Write) -> Result<(), Diagnostic> {
    let mut interp = Interpreter {
        scopes: vec![HashMap::new()],
        out,
    };
    interp.exec_stmts(&program.stmts)?;
    Ok(())
}

struct Interpreter<'a> {
    scopes: Vec<HashMap<String, Value>>,
    out: &'a mut dyn Write,
}

impl Interpreter<'_> {
    fn exec_block(&mut self, stmts: &[Stmt]) -> RResult<Flow> {
        self.scopes.push(HashMap::new());
        let result = self.exec_stmts(stmts);
        self.scopes.pop();
        result
    }

    fn exec_stmts(&mut self, stmts: &[Stmt]) -> RResult<Flow> {
        for stmt in stmts {
            match self.exec_stmt(stmt)? {
                Flow::Normal => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> RResult<Flow> {
        match &stmt.kind {
            StmtKind::Decl {
                ty_name,
                name,
                init,
                ..
            } => {
                let ty = Type::from_name(ty_name).expect("checked by semantic analysis");
                let value = self.eval(init)?.coerce(ty);
                self.scopes.last_mut().unwrap().insert(name.clone(), value);
            }
            StmtKind::Assign { name, value, .. } => {
                let new = self.eval(value)?;
                let slot = self
                    .scopes
                    .iter_mut()
                    .rev()
                    .find_map(|s| s.get_mut(name))
                    .expect("checked by semantic analysis");
                *slot = new.coerce(slot.ty());
            }
            StmtKind::Print(expr) => {
                let value = self.eval(expr)?;
                writeln!(self.out, "{value}").map_err(|e| {
                    Diagnostic::error(format!("failed to write output: {e}"), stmt.span)
                })?;
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                for (cond, body) in branches {
                    if self.eval_bool(cond)? {
                        return self.exec_block(body);
                    }
                }
                if let Some(body) = else_body {
                    return self.exec_block(body);
                }
            }
            StmtKind::While { cond, body } => {
                while self.eval_bool(cond)? {
                    if self.exec_block(body)? == Flow::Break {
                        break;
                    }
                }
            }
            StmtKind::Break => return Ok(Flow::Break),
            StmtKind::Continue => return Ok(Flow::Continue),
        }
        Ok(Flow::Normal)
    }

    fn eval_bool(&mut self, expr: &Expr) -> RResult<bool> {
        match self.eval(expr)? {
            Value::Bool(b) => Ok(b),
            _ => unreachable!("type checker guarantees a boolean condition"),
        }
    }

    fn eval(&mut self, expr: &Expr) -> RResult<Value> {
        Ok(match &expr.kind {
            ExprKind::Int(v) => Value::Int(*v as i32),
            ExprKind::Long(v) => Value::Long(*v as i64),
            ExprKind::Float(v) => Value::Float(*v as f32),
            ExprKind::Double(v) => Value::Double(*v),
            ExprKind::Char(c) => Value::Char(*c),
            ExprKind::Str(s) => Value::Str(s.clone()),
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Var(name) => self
                .scopes
                .iter()
                .rev()
                .find_map(|s| s.get(name))
                .cloned()
                .expect("checked by semantic analysis"),
            ExprKind::Neg(inner) => match self.eval(inner)? {
                Value::Byte(v) => Value::Byte(v.wrapping_neg()),
                Value::Short(v) => Value::Short(v.wrapping_neg()),
                Value::Int(v) => Value::Int(v.wrapping_neg()),
                Value::Long(v) => Value::Long(v.wrapping_neg()),
                Value::Float(v) => Value::Float(-v),
                Value::Double(v) => Value::Double(-v),
                _ => unreachable!("type checker guarantees a numeric operand"),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.eval(lhs)?;
                let r = self.eval(rhs)?;
                if op.is_comparison() {
                    Value::Bool(compare(*op, &l, &r))
                } else {
                    arith(*op, l, r, expr.span)?
                }
            }
        })
    }
}

fn compare(op: BinOp, l: &Value, r: &Value) -> bool {
    use Value::*;
    let ord: Option<Ordering> = match (l, r) {
        (Byte(a), Byte(b)) => a.partial_cmp(b),
        (Short(a), Short(b)) => a.partial_cmp(b),
        (Int(a), Int(b)) => a.partial_cmp(b),
        (Long(a), Long(b)) => a.partial_cmp(b),
        (Float(a), Float(b)) => a.partial_cmp(b),
        (Double(a), Double(b)) => a.partial_cmp(b),
        (Char(a), Char(b)) => a.partial_cmp(b),
        (Bool(a), Bool(b)) => a.partial_cmp(b),
        (Str(a), Str(b)) => a.partial_cmp(b),
        _ => unreachable!("type checker guarantees equal operand types"),
    };
    match op {
        BinOp::Eq => ord == Some(Ordering::Equal),
        BinOp::Ne => ord != Some(Ordering::Equal),
        BinOp::Lt => ord == Some(Ordering::Less),
        BinOp::Le => matches!(ord, Some(Ordering::Less | Ordering::Equal)),
        BinOp::Gt => ord == Some(Ordering::Greater),
        BinOp::Ge => matches!(ord, Some(Ordering::Greater | Ordering::Equal)),
        _ => unreachable!(),
    }
}

fn div_by_zero(span: Span) -> Diagnostic {
    Diagnostic::error("runtime error: division by zero", span).with_label("divisor is 0")
}

macro_rules! int_arith {
    ($variant:ident, $a:expr, $b:expr, $op:expr, $span:expr) => {{
        let (a, b) = ($a, $b);
        match $op {
            BinOp::Add => Value::$variant(a.wrapping_add(b)),
            BinOp::Sub => Value::$variant(a.wrapping_sub(b)),
            BinOp::Mul => Value::$variant(a.wrapping_mul(b)),
            BinOp::Div => {
                if b == 0 {
                    return Err(div_by_zero($span));
                }
                Value::$variant(a.wrapping_div(b))
            }
            BinOp::Rem => {
                if b == 0 {
                    return Err(div_by_zero($span));
                }
                Value::$variant(a.wrapping_rem(b))
            }
            _ => unreachable!(),
        }
    }};
}

macro_rules! float_arith {
    ($variant:ident, $a:expr, $b:expr, $op:expr) => {{
        let (a, b) = ($a, $b);
        match $op {
            BinOp::Add => Value::$variant(a + b),
            BinOp::Sub => Value::$variant(a - b),
            BinOp::Mul => Value::$variant(a * b),
            BinOp::Div => Value::$variant(a / b),
            BinOp::Rem => Value::$variant(a % b),
            _ => unreachable!(),
        }
    }};
}

fn arith(op: BinOp, l: Value, r: Value, span: Span) -> RResult<Value> {
    use Value::*;
    Ok(match (l, r) {
        (Byte(a), Byte(b)) => int_arith!(Byte, a, b, op, span),
        (Short(a), Short(b)) => int_arith!(Short, a, b, op, span),
        (Int(a), Int(b)) => int_arith!(Int, a, b, op, span),
        (Long(a), Long(b)) => int_arith!(Long, a, b, op, span),
        (Float(a), Float(b)) => float_arith!(Float, a, b, op),
        (Double(a), Double(b)) => float_arith!(Double, a, b, op),
        (Str(a), Str(b)) if op == BinOp::Add => Str(a + &b),
        _ => unreachable!("type checker guarantees valid operands"),
    })
}
