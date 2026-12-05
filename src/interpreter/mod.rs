//! Temporary tree-walking interpreter used so that programs can be executed
//! and tested end to end.
//!
//! This is NOT the ScriptForge VM and NOT a backend: the bytecode format, the
//! VM (`sf run main.sfb`) and the native backend are still to be designed and
//! implemented (SPEC.md sections 7.2 and 7.3).
//!
//! It only runs programs that passed the type checker, so type errors cannot
//! occur here. Integer arithmetic wraps on overflow (Java semantics, to be
//! confirmed as part of the open "numeric overflow" decision). Web programs
//! cannot be run here; they are built with `--target web`.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::io::Write;

use crate::ast::{collect_functions, BinOp, Expr, ExprKind, FuncDecl, Program, Stmt, StmtKind};
use crate::diagnostics::{Diagnostic, Span};
use crate::types::Type;

/// Maximum call depth before a runtime error is reported.
const MAX_CALL_DEPTH: usize = 5000;
/// The interpreter runs on a thread with a large stack so deep recursion works.
const STACK_SIZE: usize = 256 * 1024 * 1024;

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
    /// Result of a function that returns nothing.
    Unit,
}

impl Value {
    fn coerce(self, target: Type) -> Value {
        match (self, target) {
            (Value::Int(v), Type::Byte) => Value::Byte(v as i8),
            (Value::Int(v), Type::Short) => Value::Short(v as i16),
            (v, _) => v,
        }
    }

    /// Integer view of integer types and `char` (as code point).
    fn as_int(&self) -> Option<i64> {
        match self {
            Value::Byte(v) => Some(*v as i64),
            Value::Short(v) => Some(*v as i64),
            Value::Int(v) => Some(*v as i64),
            Value::Long(v) => Some(*v),
            Value::Char(c) => Some(*c as i64),
            _ => None,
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
            Value::Unit => Ok(()),
        }
    }
}

/// Explicit conversion `T(x)`; the type checker guarantees the pair is allowed.
pub fn cast(v: Value, to: Type) -> Value {
    if to == Type::String {
        return Value::Str(v.to_string());
    }
    // Float -> integer conversions saturate and map NaN to 0 (like Java);
    // byte and short go through int.
    let float = match &v {
        Value::Float(f) => Some(*f as f64),
        Value::Double(d) => Some(*d),
        _ => None,
    };
    if let Some(f) = float {
        return match to {
            Type::Int => Value::Int(f as i32),
            Type::Short => Value::Short((f as i32) as i16),
            Type::Byte => Value::Byte((f as i32) as i8),
            Type::Long => Value::Long(f as i64),
            Type::Float => Value::Float(f as f32),
            Type::Double => Value::Double(f),
            _ => v,
        };
    }
    let Some(i) = v.as_int() else { return v };
    match to {
        Type::Byte => Value::Byte(i as i8),
        Type::Short => Value::Short(i as i16),
        Type::Int => Value::Int(i as i32),
        Type::Long => Value::Long(i),
        Type::Float => Value::Float(i as f32),
        Type::Double => Value::Double(i as f64),
        Type::Char => Value::Char(char::from_u32((i as u32) & 0xFFFF).unwrap_or('\u{FFFD}')),
        _ => v,
    }
}

enum Flow {
    Normal,
    Break,
    Continue,
    Return(Value),
}

type RResult<T> = Result<T, Diagnostic>;

fn runtime_error(message: impl Into<String>, span: Span) -> Diagnostic {
    Diagnostic::error(format!("runtime error: {}", message.into()), span)
}

pub fn run(program: &Program, out: &mut (dyn Write + Send)) -> Result<(), Diagnostic> {
    std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn_scoped(scope, || {
                let mut funcs = HashMap::new();
                for f in collect_functions(&program.stmts) {
                    funcs.entry(f.name.as_str()).or_insert(f);
                }
                let mut interp = Interpreter {
                    frames: vec![vec![HashMap::new()]],
                    funcs,
                    out,
                };
                interp.exec_stmts(&program.stmts).map(|_| ())
            });
        match handle {
            Ok(h) => h.join().unwrap_or_else(|_| {
                Err(runtime_error(
                    "the interpreter stopped unexpectedly",
                    Span::new(1, 1, 1),
                ))
            }),
            Err(e) => Err(runtime_error(
                format!("cannot start the interpreter thread: {e}"),
                Span::new(1, 1, 1),
            )),
        }
    })
}

struct Interpreter<'p, 'o> {
    /// One entry per call frame; frame 0 is the module level.
    frames: Vec<Vec<HashMap<String, Value>>>,
    funcs: HashMap<&'p str, &'p FuncDecl>,
    out: &'o mut (dyn Write + Send),
}

impl<'p> Interpreter<'p, '_> {
    fn push_scope(&mut self) {
        self.frames.last_mut().unwrap().push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.frames.last_mut().unwrap().pop();
    }

    fn declare(&mut self, name: &str, value: Value) {
        self.frames
            .last_mut()
            .unwrap()
            .last_mut()
            .unwrap()
            .insert(name.to_string(), value);
    }

    fn find(&self, name: &str) -> Option<&Value> {
        let current = self.frames.last().unwrap();
        if let Some(v) = current.iter().rev().find_map(|s| s.get(name)) {
            return Some(v);
        }
        if self.frames.len() > 1 {
            return self.frames[0][0].get(name);
        }
        None
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Value> {
        let cur = self.frames.len() - 1;
        for si in (0..self.frames[cur].len()).rev() {
            if self.frames[cur][si].contains_key(name) {
                return self.frames[cur][si].get_mut(name);
            }
        }
        if cur > 0 {
            return self.frames[0][0].get_mut(name);
        }
        None
    }

    fn uninitialized(name: &str, span: Span) -> Diagnostic {
        runtime_error(
            format!("variable `{name}` is used before it was initialized"),
            span,
        )
        .with_label("not initialized yet")
        .with_note("a function ran before the module-level variable it uses was declared")
    }

    fn exec_block(&mut self, stmts: &'p [Stmt]) -> RResult<Flow> {
        self.push_scope();
        let result = self.exec_stmts(stmts);
        self.pop_scope();
        result
    }

    fn exec_stmts(&mut self, stmts: &'p [Stmt]) -> RResult<Flow> {
        for stmt in stmts {
            match self.exec_stmt(stmt)? {
                Flow::Normal => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_stmt(&mut self, stmt: &'p Stmt) -> RResult<Flow> {
        match &stmt.kind {
            StmtKind::Decl {
                ty_name,
                name,
                init,
                ..
            } => {
                let ty = Type::from_name(ty_name).expect("checked by semantic analysis");
                let value = self.eval(init)?.coerce(ty);
                self.declare(name, value);
            }
            StmtKind::Assign {
                name,
                name_span,
                value,
            } => {
                let new = self.eval(value)?;
                match self.find_mut(name) {
                    Some(slot) => {
                        let ty = value_type(slot);
                        *slot = new.coerce(ty);
                    }
                    None => return Err(Self::uninitialized(name, *name_span)),
                }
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
                    match self.exec_block(body)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::Normal | Flow::Continue => {}
                    }
                }
            }
            StmtKind::For {
                ty_name,
                var,
                start,
                end,
                step,
                body,
                ..
            } => {
                let ty = Type::from_name(ty_name).expect("checked by semantic analysis");
                let first = self.eval_int(start)?;
                let last = self.eval_int(end)?;
                let step = match step {
                    Some(e) => self.eval_int(e)?,
                    None => 1,
                };
                if step == 0 {
                    return Err(runtime_error(
                        "the step of `range` must not be zero",
                        stmt.span,
                    ));
                }
                let mut cur = first;
                while (step > 0 && cur < last) || (step < 0 && cur > last) {
                    self.push_scope();
                    let value = if ty == Type::Long {
                        Value::Long(cur as i64)
                    } else {
                        Value::Int(cur as i32)
                    };
                    self.declare(var, value);
                    let flow = self.exec_block(body);
                    self.pop_scope();
                    match flow? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::Normal | Flow::Continue => {}
                    }
                    cur += step;
                }
            }
            StmtKind::Break => return Ok(Flow::Break),
            StmtKind::Continue => return Ok(Flow::Continue),
            StmtKind::FuncDef(_) | StmtKind::Import(_) => {}
            StmtKind::Return(value) => {
                let v = match value {
                    Some(e) => self.eval(e)?,
                    None => Value::Unit,
                };
                return Ok(Flow::Return(v));
            }
            StmtKind::ExprStmt(expr) => {
                self.eval(expr)?;
            }
            StmtKind::Web(block) => {
                return Err(runtime_error(
                    format!("`{}:` blocks cannot be executed", block.name),
                    block.name_span,
                )
                .with_note("web modules are built with `sf build --target web`"));
            }
        }
        Ok(Flow::Normal)
    }

    fn eval_bool(&mut self, expr: &'p Expr) -> RResult<bool> {
        match self.eval(expr)? {
            Value::Bool(b) => Ok(b),
            _ => unreachable!("type checker guarantees a boolean"),
        }
    }

    fn eval_int(&mut self, expr: &'p Expr) -> RResult<i128> {
        match self.eval(expr)? {
            Value::Int(v) => Ok(v as i128),
            Value::Long(v) => Ok(v as i128),
            _ => unreachable!("type checker guarantees int or long range values"),
        }
    }

    fn eval(&mut self, expr: &'p Expr) -> RResult<Value> {
        Ok(match &expr.kind {
            ExprKind::Int(v) => Value::Int(*v as i32),
            ExprKind::Long(v) => Value::Long(*v as i64),
            ExprKind::Float(v) => Value::Float(*v as f32),
            ExprKind::Double(v) => Value::Double(*v),
            ExprKind::Char(c) => Value::Char(*c),
            ExprKind::Str(s) => Value::Str(s.clone()),
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Var(name) => match self.find(name) {
                Some(v) => v.clone(),
                None => return Err(Self::uninitialized(name, expr.span)),
            },
            ExprKind::Neg(inner) => match self.eval(inner)? {
                Value::Byte(v) => Value::Byte(v.wrapping_neg()),
                Value::Short(v) => Value::Short(v.wrapping_neg()),
                Value::Int(v) => Value::Int(v.wrapping_neg()),
                Value::Long(v) => Value::Long(v.wrapping_neg()),
                Value::Float(v) => Value::Float(-v),
                Value::Double(v) => Value::Double(-v),
                _ => unreachable!("type checker guarantees a numeric operand"),
            },
            ExprKind::Not(inner) => Value::Bool(!self.eval_bool(inner)?),
            ExprKind::Binary { op, lhs, rhs } => {
                if op.is_logical() {
                    let l = self.eval_bool(lhs)?;
                    // short-circuit evaluation
                    let result = match op {
                        BinOp::And => l && self.eval_bool(rhs)?,
                        _ => l || self.eval_bool(rhs)?,
                    };
                    return Ok(Value::Bool(result));
                }
                let l = self.eval(lhs)?;
                let r = self.eval(rhs)?;
                if op.is_comparison() {
                    Value::Bool(compare(*op, &l, &r))
                } else {
                    arith(*op, l, r, expr.span)?
                }
            }
            ExprKind::Call { name, args } => {
                let mut values = Vec::with_capacity(args.len());
                for a in args {
                    values.push(self.eval(a)?);
                }
                if let Some(to) = Type::from_name(name) {
                    cast(values.remove(0), to)
                } else {
                    self.call(name, values, expr.span)?
                }
            }
        })
    }

    fn call(&mut self, name: &str, args: Vec<Value>, span: Span) -> RResult<Value> {
        let Some(&func) = self.funcs.get(name) else {
            return Err(runtime_error(
                format!("function `{name}` is only available in web builds"),
                span,
            ));
        };
        if self.frames.len() > MAX_CALL_DEPTH {
            return Err(runtime_error(
                format!("call depth exceeded {MAX_CALL_DEPTH} (infinite recursion?)"),
                span,
            ));
        }
        let mut scope = HashMap::new();
        for (param, value) in func.params.iter().zip(args) {
            let ty = Type::from_name(&param.ty_name).expect("checked by semantic analysis");
            scope.insert(param.name.clone(), value.coerce(ty));
        }
        self.frames.push(vec![scope]);
        let result = self.exec_stmts(&func.body);
        self.frames.pop();
        let value = match result? {
            Flow::Return(v) => v,
            _ => Value::Unit,
        };
        Ok(match &func.ret {
            Some((ty_name, _)) => value.coerce(Type::from_name(ty_name).unwrap_or(Type::Int)),
            None => value,
        })
    }
}

fn value_type(v: &Value) -> Type {
    match v {
        Value::Byte(_) => Type::Byte,
        Value::Short(_) => Type::Short,
        Value::Int(_) => Type::Int,
        Value::Long(_) => Type::Long,
        Value::Float(_) => Type::Float,
        Value::Double(_) => Type::Double,
        Value::Char(_) => Type::Char,
        Value::Bool(_) => Type::Boolean,
        Value::Str(_) | Value::Unit => Type::String,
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
    runtime_error("division by zero", span).with_label("divisor is 0")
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
