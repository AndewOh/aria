//! 트리워킹 인터프리터 — 0.1 수직 슬라이스.
//!
//! 지원 (실행):
//!   - 리터럴: Int, Float, String, Bool, Char, Unit
//!   - 산술/비교/논리/concat 이항 연산
//!   - 단항: -, !
//!   - let / let mut, 변수 참조, 대입
//!   - if / else
//!   - while
//!   - for x in start..end (정수 range)
//!   - block (trailing expression)
//!   - 함수 정의/호출 (인자 + 반환)
//!   - return / break / continue
//!   - tuple
//!   - 빌트인: io.println, io.print
//!
//! 의도적 누락 (0.1):
//!   - ADT, match (기본 패턴 외)
//!   - method call (수신자 메서드 디스패치 — io.println만 예외)
//!   - effects, spec, ownership, async, await, scope
//!   - 트레이트, 제네릭
//!   - 메모리 모드(주석은 무시)
//!
//! 미지원 식이 실행 경로에 들어오면 EvalError로 명확히 보고.

use std::collections::HashMap;
use std::rc::Rc;
use std::cell::RefCell;
use std::fmt::Write as _;

use crate::ast::*;
use crate::diag::{Diagnostic, DiagKind, Span};
use crate::typer::SymbolTable;

#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Char(char),
    Unit,
    Tuple(Vec<Value>),
    Range { start: i64, end: i64, inclusive: bool },
    /// 사용자 정의 함수 (이름 → AST 노드 인덱스로 lookup)
    Fn(String),
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "Int", Value::Float(_) => "Float",
            Value::Str(_) => "String", Value::Bool(_) => "Bool",
            Value::Char(_) => "Char", Value::Unit => "Unit",
            Value::Tuple(_) => "Tuple", Value::Range { .. } => "Range",
            Value::Fn(_) => "Fn",
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Str(s) => write!(f, "{s}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Char(c) => write!(f, "{c}"),
            Value::Unit => f.write_str("()"),
            Value::Tuple(items) => {
                let mut s = String::from("(");
                for (i, v) in items.iter().enumerate() {
                    if i > 0 { s.push_str(", "); }
                    let _ = write!(s, "{v}");
                }
                s.push(')');
                f.write_str(&s)
            }
            Value::Range { start, end, inclusive } => {
                if *inclusive { write!(f, "{start}..={end}") } else { write!(f, "{start}..{end}") }
            }
            Value::Fn(n) => write!(f, "<fn {n}>"),
        }
    }
}

#[derive(Default, Clone)]
pub struct Env {
    scopes: Vec<Rc<RefCell<HashMap<String, Value>>>>,
}

impl Env {
    fn push(&mut self) { self.scopes.push(Rc::new(RefCell::new(HashMap::new()))); }
    fn pop(&mut self) { self.scopes.pop(); }
    fn bind(&mut self, name: String, v: Value) {
        self.scopes.last().expect("env scope").borrow_mut().insert(name, v);
    }
    fn assign(&mut self, name: &str, v: Value) -> bool {
        for s in self.scopes.iter().rev() {
            if s.borrow().contains_key(name) {
                s.borrow_mut().insert(name.to_string(), v);
                return true;
            }
        }
        false
    }
    fn lookup(&self, name: &str) -> Option<Value> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.borrow().get(name) { return Some(v.clone()); }
        }
        None
    }
}

/// 제어 흐름 신호 (return/break/continue를 Result 폴리에 얹음).
enum Control {
    Normal(Value),
    Return(Value),
    Break(Value),
    Continue,
}

pub struct Interp<'m> {
    module: &'m Module,
    symbols: SymbolTable,
    /// stdout 캡처 — 기본은 println에 그대로 출력. 테스트는 buffer 사용.
    out: Box<dyn FnMut(&str)>,
}

pub fn run(module: &Module, symbols: SymbolTable) -> Result<Value, Diagnostic> {
    let mut interp = Interp::new(module, symbols, Box::new(|s| { print!("{s}"); }));
    interp.run_main()
}

pub fn run_capture(module: &Module, symbols: SymbolTable) -> Result<(Value, String), Diagnostic> {
    let buf = Rc::new(RefCell::new(String::new()));
    let buf2 = Rc::clone(&buf);
    let mut interp = Interp::new(module, symbols, Box::new(move |s: &str| {
        buf2.borrow_mut().push_str(s);
    }));
    let v = interp.run_main()?;
    let out = buf.borrow().clone();
    Ok((v, out))
}

impl<'m> Interp<'m> {
    fn new(module: &'m Module, symbols: SymbolTable, out: Box<dyn FnMut(&str)>) -> Self {
        Self { module, symbols, out }
    }

    fn run_main(&mut self) -> Result<Value, Diagnostic> {
        let main = self.find_fn("main").ok_or_else(|| Diagnostic::new(
            DiagKind::EvalError, "no `main` function found", Span::empty(),
        ))?;
        if main.params.len() != 0 {
            return Err(Diagnostic::new(DiagKind::EvalError,
                "`main` must take no parameters", main.span));
        }
        let mut env = Env::default();
        env.push();
        let r = self.eval_fn_body(&mut env, &main.body)?;
        Ok(match r {
            Control::Normal(v) | Control::Return(v) => v,
            Control::Break(_) => return Err(Diagnostic::new(DiagKind::EvalError,
                "`break` outside of loop", main.span)),
            Control::Continue => return Err(Diagnostic::new(DiagKind::EvalError,
                "`continue` outside of loop", main.span)),
        })
    }

    fn find_fn(&self, name: &str) -> Option<&'m FnDecl> {
        for it in &self.module.items {
            match it {
                Item::Fn(f) if f.name == name => return Some(f),
                Item::Module(md) => {
                    for it in &md.items {
                        if let Item::Fn(f) = it { if f.name == name { return Some(f); } }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn eval_fn_body(&mut self, env: &mut Env, body: &FnBody) -> Result<Control, Diagnostic> {
        match body {
            FnBody::Block(b) => self.eval_block(env, b),
            FnBody::Expr(e) => self.eval_expr(env, e),
        }
    }

    fn eval_block(&mut self, env: &mut Env, b: &Block) -> Result<Control, Diagnostic> {
        env.push();
        let result = (|| {
            for s in &b.stmts {
                match self.eval_stmt(env, s)? {
                    Control::Normal(_) => {}
                    other => return Ok(other),
                }
            }
            if let Some(e) = &b.trailing { self.eval_expr(env, e) }
            else { Ok(Control::Normal(Value::Unit)) }
        })();
        env.pop();
        result
    }

    fn eval_stmt(&mut self, env: &mut Env, s: &Stmt) -> Result<Control, Diagnostic> {
        match s {
            Stmt::Let { pattern, value, .. } => {
                let v = match self.eval_expr(env, value)? {
                    Control::Normal(v) => v,
                    other => return Ok(other),
                };
                bind_pat(env, pattern, v, value.span)?;
                Ok(Control::Normal(Value::Unit))
            }
            Stmt::Expr(e) => self.eval_expr(env, e),
            Stmt::Return(opt, _) => {
                let v = if let Some(e) = opt {
                    match self.eval_expr(env, e)? {
                        Control::Normal(v) => v,
                        other => return Ok(other),
                    }
                } else { Value::Unit };
                Ok(Control::Return(v))
            }
            Stmt::Break(opt, _) => {
                let v = if let Some(e) = opt {
                    match self.eval_expr(env, e)? {
                        Control::Normal(v) => v,
                        other => return Ok(other),
                    }
                } else { Value::Unit };
                Ok(Control::Break(v))
            }
            Stmt::Continue(_) => Ok(Control::Continue),
            Stmt::Assign { lhs, op, rhs, span } => {
                // 0.1: simple ident assignment only
                let name = match &*lhs.kind {
                    ExprKind::Path(p) if p.len() == 1 => p[0].clone(),
                    _ => return Err(Diagnostic::new(DiagKind::EvalError,
                        "0.1 only supports assignment to plain identifiers", *span)),
                };
                let new = match self.eval_expr(env, rhs)? {
                    Control::Normal(v) => v,
                    other => return Ok(other),
                };
                let to_store = if matches!(op, AssignOp::Eq) {
                    new
                } else {
                    let old = env.lookup(&name).ok_or_else(|| Diagnostic::new(
                        DiagKind::EvalError, format!("`{name}` not bound"), *span))?;
                    apply_compound(*op, &old, &new, *span)?
                };
                if !env.assign(&name, to_store) {
                    return Err(Diagnostic::new(DiagKind::EvalError,
                        format!("`{name}` not bound"), *span));
                }
                Ok(Control::Normal(Value::Unit))
            }
        }
    }

    fn eval_expr(&mut self, env: &mut Env, e: &Expr) -> Result<Control, Diagnostic> {
        let v = self.eval_expr_value(env, e);
        v
    }

    fn eval_expr_value(&mut self, env: &mut Env, e: &Expr) -> Result<Control, Diagnostic> {
        match &*e.kind {
            ExprKind::Lit(l) => Ok(Control::Normal(lit_value(l))),
            ExprKind::Path(p) => {
                if p.len() == 1 {
                    if let Some(v) = env.lookup(&p[0]) { return Ok(Control::Normal(v)); }
                    if self.symbols.fns.contains_key(&p[0]) {
                        return Ok(Control::Normal(Value::Fn(p[0].clone())));
                    }
                    Err(Diagnostic::new(DiagKind::EvalError,
                        format!("undefined name `{}`", p[0]), e.span))
                } else {
                    // 0.1: path like io.println은 호출 위치에서 처리. 여기선 노출.
                    Ok(Control::Normal(Value::Fn(p.join("."))))
                }
            }
            ExprKind::Block(b) => self.eval_block(env, b),
            ExprKind::If { cond, then, else_ } => {
                let c = match cond {
                    IfCond::Expr(c) => match self.eval_expr(env, c)? {
                        Control::Normal(Value::Bool(b)) => b,
                        Control::Normal(v) => return Err(Diagnostic::new(DiagKind::EvalError,
                            format!("if condition must be Bool, got {}", v.type_name()), e.span)),
                        other => return Ok(other),
                    },
                    IfCond::Let { .. } => return Err(Diagnostic::new(DiagKind::EvalError,
                        "0.1 does not support `if let`", e.span)),
                };
                if c { self.eval_block(env, then) }
                else if let Some(eb) = else_ {
                    match eb {
                        ElseBranch::If(e2) => self.eval_expr(env, e2),
                        ElseBranch::Block(b) => self.eval_block(env, b),
                    }
                } else { Ok(Control::Normal(Value::Unit)) }
            }
            ExprKind::While { cond, body } => {
                loop {
                    let c = match cond {
                        WhileCond::Expr(c) => match self.eval_expr(env, c)? {
                            Control::Normal(Value::Bool(b)) => b,
                            Control::Normal(v) => return Err(Diagnostic::new(DiagKind::EvalError,
                                format!("while condition must be Bool, got {}", v.type_name()), e.span)),
                            other => return Ok(other),
                        },
                        WhileCond::Let { .. } => return Err(Diagnostic::new(DiagKind::EvalError,
                            "0.1 does not support `while let`", e.span)),
                    };
                    if !c { break; }
                    match self.eval_block(env, body)? {
                        Control::Normal(_) | Control::Continue => {},
                        Control::Break(_) => break,
                        Control::Return(v) => return Ok(Control::Return(v)),
                    }
                }
                Ok(Control::Normal(Value::Unit))
            }
            ExprKind::For { pattern, iter, body } => {
                let r = match self.eval_expr(env, iter)? {
                    Control::Normal(Value::Range { start, end, inclusive }) => (start, end, inclusive),
                    Control::Normal(v) => return Err(Diagnostic::new(DiagKind::EvalError,
                        format!("for-loop over {} not supported in 0.1 (only Int range)", v.type_name()), e.span)),
                    other => return Ok(other),
                };
                let (start, end, inclusive) = r;
                let last = if inclusive { end + 1 } else { end };
                let mut i = start;
                while i < last {
                    env.push();
                    bind_pat(env, pattern, Value::Int(i), iter.span)?;
                    let r = self.eval_block(env, body);
                    env.pop();
                    match r? {
                        Control::Normal(_) | Control::Continue => {}
                        Control::Break(_) => return Ok(Control::Normal(Value::Unit)),
                        Control::Return(v) => return Ok(Control::Return(v)),
                    }
                    i += 1;
                }
                Ok(Control::Normal(Value::Unit))
            }
            ExprKind::Loop { body, .. } => {
                loop {
                    match self.eval_block(env, body)? {
                        Control::Normal(_) | Control::Continue => {}
                        Control::Break(v) => return Ok(Control::Normal(v)),
                        Control::Return(v) => return Ok(Control::Return(v)),
                    }
                }
            }
            ExprKind::Range { lhs, inclusive, rhs } => {
                let (s, e2) = match (lhs, rhs) {
                    (Some(a), Some(b)) => {
                        let s = self.eval_int(env, a)?;
                        let e2 = self.eval_int(env, b)?;
                        (s, e2)
                    }
                    _ => return Err(Diagnostic::new(DiagKind::EvalError,
                        "0.1 supports only closed Int ranges (start..end)", e.span)),
                };
                Ok(Control::Normal(Value::Range { start: s, end: e2, inclusive: *inclusive }))
            }
            ExprKind::Tuple(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    match self.eval_expr(env, it)? {
                        Control::Normal(v) => out.push(v),
                        other => return Ok(other),
                    }
                }
                Ok(Control::Normal(Value::Tuple(out)))
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::And) {
                    let l = self.eval_bool(env, lhs)?;
                    if !l { return Ok(Control::Normal(Value::Bool(false))); }
                    let r = self.eval_bool(env, rhs)?;
                    return Ok(Control::Normal(Value::Bool(r)));
                }
                if matches!(op, BinOp::Or) {
                    let l = self.eval_bool(env, lhs)?;
                    if l { return Ok(Control::Normal(Value::Bool(true))); }
                    let r = self.eval_bool(env, rhs)?;
                    return Ok(Control::Normal(Value::Bool(r)));
                }
                let l = match self.eval_expr(env, lhs)? { Control::Normal(v) => v, o => return Ok(o) };
                let r = match self.eval_expr(env, rhs)? { Control::Normal(v) => v, o => return Ok(o) };
                Ok(Control::Normal(apply_binop(*op, &l, &r, e.span)?))
            }
            ExprKind::Unary { op, expr } => {
                let v = match self.eval_expr(env, expr)? { Control::Normal(v) => v, o => return Ok(o) };
                Ok(Control::Normal(apply_unop(*op, &v, e.span)?))
            }
            ExprKind::Call { callee, args } => self.eval_call(env, callee, args, e.span),
            ExprKind::Method { receiver, name, args } => {
                // 0.1 builtin: io.println / io.print 만 지원하며 Method 형태로도 진입 가능.
                let recv = match self.eval_expr(env, receiver)? { Control::Normal(v) => v, o => return Ok(o) };
                let mut argv = Vec::with_capacity(args.len());
                for a in args {
                    match self.eval_expr(env, a)? { Control::Normal(v) => argv.push(v), o => return Ok(o) };
                }
                if let Value::Fn(path) = &recv {
                    let full = format!("{path}.{name}");
                    if let Some(v) = self.call_builtin(&full, &argv, e.span)? {
                        return Ok(Control::Normal(v));
                    }
                }
                Err(Diagnostic::new(DiagKind::EvalError,
                    format!("0.1 does not support method call `.{name}` on {}", recv.type_name()),
                    e.span))
            }
            ExprKind::Return(opt) => {
                let v = if let Some(e2) = opt {
                    match self.eval_expr(env, e2)? { Control::Normal(v) => v, o => return Ok(o) }
                } else { Value::Unit };
                Ok(Control::Return(v))
            }
            ExprKind::BreakExpr(opt) => {
                let v = if let Some(e2) = opt {
                    match self.eval_expr(env, e2)? { Control::Normal(v) => v, o => return Ok(o) }
                } else { Value::Unit };
                Ok(Control::Break(v))
            }
            ExprKind::ContinueExpr => Ok(Control::Continue),
            ExprKind::Cast { expr, ty } => {
                let v = match self.eval_expr(env, expr)? { Control::Normal(v) => v, o => return Ok(o) };
                Ok(Control::Normal(apply_cast(&v, ty, e.span)?))
            }
            // 0.1에서 미지원 식
            ExprKind::Match { .. }
            | ExprKind::Scope { .. }
            | ExprKind::Lambda { .. }
            | ExprKind::PipedLambda { .. }
            | ExprKind::AsyncBlock(_)
            | ExprKind::Record { .. }
            | ExprKind::Array(_)
            | ExprKind::Field { .. }
            | ExprKind::Index { .. }
            | ExprKind::Await(_)
            | ExprKind::Try(_)
            | ExprKind::Unsafe(_) => {
                Err(Diagnostic::new(DiagKind::EvalError,
                    format!("expression not supported in 0.1 interpreter (defer to 0.3+)"),
                    e.span))
            }
        }
    }

    fn eval_call(&mut self, env: &mut Env, callee: &Expr, args: &[Expr], span: Span) -> Result<Control, Diagnostic> {
        // 사용자 정의 함수 직접 호출 또는 빌트인.
        if let ExprKind::Path(p) = &*callee.kind {
            let mut argv = Vec::with_capacity(args.len());
            for a in args {
                match self.eval_expr(env, a)? { Control::Normal(v) => argv.push(v), o => return Ok(o) }
            }
            if p.len() == 1 {
                if let Some(f) = self.find_fn(&p[0]) {
                    return self.call_user_fn(f, argv, span);
                }
            }
            // builtin path
            let name = p.join(".");
            if let Some(v) = self.call_builtin(&name, &argv, span)? {
                return Ok(Control::Normal(v));
            }
            return Err(Diagnostic::new(DiagKind::EvalError,
                format!("undefined function `{name}`"), span));
        }
        Err(Diagnostic::new(DiagKind::EvalError,
            "0.1 supports only direct function calls (path or builtin)", span))
    }

    fn call_user_fn(&mut self, f: &'m FnDecl, args: Vec<Value>, span: Span) -> Result<Control, Diagnostic> {
        if args.len() != f.params.len() {
            return Err(Diagnostic::new(DiagKind::EvalError,
                format!("`{}` expects {} args, got {}", f.name, f.params.len(), args.len()), span));
        }
        let mut env = Env::default();
        env.push();
        for (p, v) in f.params.iter().zip(args.into_iter()) {
            if let Param::Named { name, .. } = p { env.bind(name.clone(), v); }
        }
        match self.eval_fn_body(&mut env, &f.body)? {
            Control::Normal(v) | Control::Return(v) => Ok(Control::Normal(v)),
            Control::Break(_) => Err(Diagnostic::new(DiagKind::EvalError,
                "`break` escaped function", f.span)),
            Control::Continue => Err(Diagnostic::new(DiagKind::EvalError,
                "`continue` escaped function", f.span)),
        }
    }

    fn call_builtin(&mut self, name: &str, args: &[Value], span: Span) -> Result<Option<Value>, Diagnostic> {
        match name {
            "io.println" => {
                if args.len() != 1 {
                    return Err(Diagnostic::new(DiagKind::EvalError,
                        format!("io.println expects 1 arg, got {}", args.len()), span));
                }
                let mut s = format!("{}", args[0]);
                s.push('\n');
                (self.out)(&s);
                Ok(Some(Value::Unit))
            }
            "io.print" => {
                if args.len() != 1 {
                    return Err(Diagnostic::new(DiagKind::EvalError,
                        format!("io.print expects 1 arg, got {}", args.len()), span));
                }
                (self.out)(&format!("{}", args[0]));
                Ok(Some(Value::Unit))
            }
            _ => Ok(None),
        }
    }

    fn eval_int(&mut self, env: &mut Env, e: &Expr) -> Result<i64, Diagnostic> {
        match self.eval_expr(env, e)? {
            Control::Normal(Value::Int(n)) => Ok(n),
            Control::Normal(v) => Err(Diagnostic::new(DiagKind::EvalError,
                format!("expected Int, got {}", v.type_name()), e.span)),
            _ => Err(Diagnostic::new(DiagKind::EvalError, "control flow in numeric position", e.span)),
        }
    }

    fn eval_bool(&mut self, env: &mut Env, e: &Expr) -> Result<bool, Diagnostic> {
        match self.eval_expr(env, e)? {
            Control::Normal(Value::Bool(b)) => Ok(b),
            Control::Normal(v) => Err(Diagnostic::new(DiagKind::EvalError,
                format!("expected Bool, got {}", v.type_name()), e.span)),
            _ => Err(Diagnostic::new(DiagKind::EvalError, "control flow in boolean position", e.span)),
        }
    }
}

fn lit_value(l: &Lit) -> Value {
    match l {
        Lit::Int(n) => Value::Int(*n),
        Lit::Float(x) => Value::Float(*x),
        Lit::Str(s) => Value::Str(s.clone()),
        Lit::Bool(b) => Value::Bool(*b),
        Lit::Char(c) => Value::Char(*c),
        Lit::Unit => Value::Unit,
    }
}

fn apply_binop(op: BinOp, l: &Value, r: &Value, span: Span) -> Result<Value, Diagnostic> {
    use BinOp::*;
    use Value::*;
    let err = || Diagnostic::new(DiagKind::EvalError,
        format!("cannot apply {op:?} to {} and {}", l.type_name(), r.type_name()), span);
    Ok(match (op, l, r) {
        (Add, Int(a), Int(b)) => Int(a + b),
        (Sub, Int(a), Int(b)) => Int(a - b),
        (Mul, Int(a), Int(b)) => Int(a * b),
        (Div, Int(a), Int(b)) => {
            if *b == 0 { return Err(Diagnostic::new(DiagKind::EvalError, "division by zero", span)); }
            Int(a / b)
        }
        (Mod, Int(a), Int(b)) => {
            if *b == 0 { return Err(Diagnostic::new(DiagKind::EvalError, "modulo by zero", span)); }
            Int(a % b)
        }
        (Add, Float(a), Float(b)) => Float(a + b),
        (Sub, Float(a), Float(b)) => Float(a - b),
        (Mul, Float(a), Float(b)) => Float(a * b),
        (Div, Float(a), Float(b)) => Float(a / b),
        (Eq, _, _) => Bool(eq_value(l, r)),
        (Ne, _, _) => Bool(!eq_value(l, r)),
        (Lt, Int(a), Int(b)) => Bool(a < b),
        (Gt, Int(a), Int(b)) => Bool(a > b),
        (Le, Int(a), Int(b)) => Bool(a <= b),
        (Ge, Int(a), Int(b)) => Bool(a >= b),
        (Lt, Float(a), Float(b)) => Bool(a < b),
        (Gt, Float(a), Float(b)) => Bool(a > b),
        (Le, Float(a), Float(b)) => Bool(a <= b),
        (Ge, Float(a), Float(b)) => Bool(a >= b),
        (Concat, Str(a), Str(b)) => Str(format!("{a}{b}")),
        (BitAnd, Int(a), Int(b)) => Int(a & b),
        (BitOr,  Int(a), Int(b)) => Int(a | b),
        (BitXor, Int(a), Int(b)) => Int(a ^ b),
        _ => return Err(err()),
    })
}

fn apply_unop(op: UnOp, v: &Value, span: Span) -> Result<Value, Diagnostic> {
    use UnOp::*;
    Ok(match (op, v) {
        (Neg, Value::Int(n)) => Value::Int(-n),
        (Neg, Value::Float(x)) => Value::Float(-x),
        (Not, Value::Bool(b)) => Value::Bool(!b),
        _ => return Err(Diagnostic::new(DiagKind::EvalError,
            format!("cannot apply {op:?} to {}", v.type_name()), span)),
    })
}

fn apply_compound(op: AssignOp, old: &Value, new: &Value, span: Span) -> Result<Value, Diagnostic> {
    let bop = match op {
        AssignOp::Eq => return Ok(new.clone()),
        AssignOp::AddEq => BinOp::Add,
        AssignOp::SubEq => BinOp::Sub,
        AssignOp::MulEq => BinOp::Mul,
        AssignOp::DivEq => BinOp::Div,
        AssignOp::ModEq => BinOp::Mod,
    };
    apply_binop(bop, old, new, span)
}

fn apply_cast(v: &Value, ty: &Type, span: Span) -> Result<Value, Diagnostic> {
    let label = match &ty.kind {
        TypeKind::Path { path, .. } => path.join("."),
        _ => return Err(Diagnostic::new(DiagKind::EvalError,
            "cast target type not supported in 0.1", span)),
    };
    Ok(match (v, label.as_str()) {
        (Value::Int(n), "Float") => Value::Float(*n as f64),
        (Value::Float(x), "Int") => Value::Int(*x as i64),
        (Value::Int(_), "Int") | (Value::Float(_), "Float") | (Value::Bool(_), "Bool")
        | (Value::Str(_), "String") | (Value::Char(_), "Char") => v.clone(),
        _ => return Err(Diagnostic::new(DiagKind::EvalError,
            format!("cast from {} to {label} not supported in 0.1", v.type_name()), span)),
    })
}

fn eq_value(a: &Value, b: &Value) -> bool {
    use Value::*;
    match (a, b) {
        (Int(x), Int(y)) => x == y,
        (Float(x), Float(y)) => x == y,
        (Bool(x), Bool(y)) => x == y,
        (Str(x), Str(y)) => x == y,
        (Char(x), Char(y)) => x == y,
        (Unit, Unit) => true,
        _ => false,
    }
}

fn bind_pat(env: &mut Env, p: &Pattern, v: Value, span: Span) -> Result<(), Diagnostic> {
    match (&*p.kind, &v) {
        (PatKind::Ident(n), _) => { env.bind(n.clone(), v); Ok(()) }
        (PatKind::Wild, _) => Ok(()),
        (PatKind::Tuple(pats), Value::Tuple(items)) => {
            if pats.len() != items.len() {
                return Err(Diagnostic::new(DiagKind::EvalError,
                    format!("tuple pattern arity mismatch: {} vs {}", pats.len(), items.len()), span));
            }
            for (p, v) in pats.iter().zip(items.iter().cloned()) { bind_pat(env, p, v, span)?; }
            Ok(())
        }
        (PatKind::Lit(l), v) => {
            if eq_value(&lit_value(l), v) { Ok(()) }
            else { Err(Diagnostic::new(DiagKind::EvalError,
                format!("pattern literal does not match value"), span)) }
        }
        _ => Err(Diagnostic::new(DiagKind::EvalError,
            "0.1 only supports ident/wild/tuple/lit patterns", span)),
    }
}


// ─── tests ──────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use crate::typer;

    fn run_src(src: &str) -> (Value, String) {
        let m = parse(src).unwrap_or_else(|e| panic!("parse: {e}\nsrc:\n{src}"));
        let st = typer::check(&m).unwrap_or_else(|e| panic!("type: {e}"));
        run_capture(&m, st).unwrap_or_else(|e| panic!("eval: {e}"))
    }

    fn run_err(src: &str) -> Diagnostic {
        let m = parse(src).expect("parse");
        let st = typer::check(&m).expect("type");
        run_capture(&m, st).expect_err("expected eval error")
    }

    #[test]
    fn hello_world() {
        let (_, out) = run_src(r#"
            fn main() { io.println("Hello, Aria") }
        "#);
        assert_eq!(out, "Hello, Aria\n");
    }

    #[test]
    fn arithmetic_and_let() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let x = 1 + 2 * 3
                let y = (10 - 4) / 2
                x + y
            }
        "#);
        assert!(matches!(v, Value::Int(10)));
    }

    #[test]
    fn fn_call_and_return() {
        let (v, _) = run_src(r#"
            fn add(a: Int, b: Int) -> Int = a + b
            fn main() -> Int = add(3, 4)
        "#);
        assert!(matches!(v, Value::Int(7)));
    }

    #[test]
    fn if_else_branch() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let n = 5
                if n > 3 { n * 2 } else { n + 100 }
            }
        "#);
        assert!(matches!(v, Value::Int(10)));
    }

    #[test]
    fn while_and_mut() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut i = 0
                let mut acc = 0
                while i < 5 {
                    acc = acc + i
                    i = i + 1
                }
                acc
            }
        "#);
        assert!(matches!(v, Value::Int(10))); // 0+1+2+3+4
    }

    #[test]
    fn for_range() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut sum = 0
                for i in 1..5 {
                    sum = sum + i
                }
                sum
            }
        "#);
        assert!(matches!(v, Value::Int(10))); // 1+2+3+4
    }

    #[test]
    fn early_return() {
        let (v, _) = run_src(r#"
            fn first_even(a: Int, b: Int) -> Int {
                if a % 2 == 0 { return a }
                if b % 2 == 0 { return b }
                -1
            }
            fn main() -> Int = first_even(3, 8)
        "#);
        assert!(matches!(v, Value::Int(8)));
    }

    #[test]
    fn break_from_loop() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut i = 0
                loop {
                    if i == 3 { break i * 10 }
                    i = i + 1
                }
            }
        "#);
        assert!(matches!(v, Value::Int(30)));
    }

    #[test]
    fn short_circuit() {
        // 두 번째 피연산자에서 div-by-zero가 일어나지 않아야 함 (단락 평가)
        let (v, _) = run_src(r#"
            fn main() -> Bool {
                let x = 0
                if x == 0 || (10 / x) > 0 { true } else { false }
            }
        "#);
        assert!(matches!(v, Value::Bool(true)));
    }

    #[test]
    fn division_by_zero_errors() {
        let e = run_err(r#"
            fn main() -> Int { 10 / 0 }
        "#);
        assert!(e.message.contains("division by zero"), "msg: {}", e.message);
    }

    #[test]
    fn undefined_name_errors() {
        let e = run_err(r#"
            fn main() -> Int { x }
        "#);
        assert!(e.message.contains("undefined name"), "msg: {}", e.message);
    }

    #[test]
    fn bitand_eval() {
        let (v, _) = run_src(r#"
            fn main() -> Int { 0xF0 & 0x33 }
        "#);
        assert!(matches!(v, Value::Int(0x30)));
    }

    #[test]
    fn string_concat() {
        let (v, _) = run_src(r#"
            fn main() -> String { "Hello, " ++ "World" }
        "#);
        match v { Value::Str(s) => assert_eq!(s, "Hello, World"), _ => panic!() }
    }

    #[test]
    fn missing_main_errors() {
        let e = run_err("fn other() {}");
        assert!(e.message.contains("`main`"), "msg: {}", e.message);
    }

    // ─── new evaluator edge-case tests ─────────────────────

    #[test]
    fn for_empty_range_does_not_iterate() {
        // 1..1 is an empty range — body should never run, sum stays 0.
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut sum = 0
                for i in 1..1 {
                    sum = sum + i
                }
                sum
            }
        "#);
        assert!(matches!(v, Value::Int(0)));
    }

    #[test]
    fn for_reverse_range_does_not_iterate() {
        // 5..1 — start > end, so while i < last is immediately false.
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut sum = 0
                for i in 5..1 {
                    sum = sum + i
                }
                sum
            }
        "#);
        assert!(matches!(v, Value::Int(0)));
    }

    #[test]
    fn for_inclusive_range_includes_end() {
        // 1..=3 should iterate 1, 2, 3 (sum = 6).
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut sum = 0
                for i in 1..=3 {
                    sum = sum + i
                }
                sum
            }
        "#);
        assert!(matches!(v, Value::Int(6)));
    }

    #[test]
    fn modulo_by_zero_errors() {
        let e = run_err(r#"fn main() -> Int { 10 % 0 }"#);
        assert!(e.message.contains("modulo by zero"), "msg: {}", e.message);
    }

    #[test]
    fn compound_assign_add() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut x = 10
                x += 5
                x
            }
        "#);
        assert!(matches!(v, Value::Int(15)));
    }

    #[test]
    fn compound_assign_mul() {
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let mut x = 3
                x *= 4
                x
            }
        "#);
        assert!(matches!(v, Value::Int(12)));
    }

    #[test]
    fn mutable_variable_shadowing_inner_scope() {
        // Inner block let should not affect outer binding.
        let (v, _) = run_src(r#"
            fn main() -> Int {
                let x = 10
                {
                    let x = 99
                    let _ = x
                }
                x
            }
        "#);
        assert!(matches!(v, Value::Int(10)));
    }

    #[test]
    fn if_as_expression_returning_value() {
        // Both branches return a value; no else returns Unit.
        let (v, _) = run_src(r#"
            fn max(a: Int, b: Int) -> Int {
                if a > b { a } else { b }
            }
            fn main() -> Int = max(3, 7)
        "#);
        assert!(matches!(v, Value::Int(7)));
    }

    #[test]
    fn float_division_by_zero_gives_inf() {
        // Float / 0.0 is not an error in 0.1 — it yields inf (IEEE 754).
        let (v, _) = run_src(r#"fn main() -> Float { 1.0 / 0.0 }"#);
        match v {
            Value::Float(x) => assert!(x.is_infinite(), "expected inf, got {x}"),
            other => panic!("expected Float, got {other:?}"),
        }
    }

    #[test]
    fn recursion_basic() {
        // Recursive factorial to verify call stack works.
        let (v, _) = run_src(r#"
            fn fact(n: Int) -> Int {
                if n <= 1 { 1 } else { n * fact(n - 1) }
            }
            fn main() -> Int = fact(6)
        "#);
        assert!(matches!(v, Value::Int(720)));
    }

    #[test]
    fn cast_int_to_float() {
        let (v, _) = run_src(r#"fn main() -> Float { 3 as Float }"#);
        match v {
            Value::Float(x) => assert!((x - 3.0).abs() < 1e-9),
            other => panic!("expected Float, got {other:?}"),
        }
    }

    #[test]
    fn cast_float_to_int_truncates() {
        let (v, _) = run_src(r#"fn main() -> Int { 3.9 as Int }"#);
        assert!(matches!(v, Value::Int(3)));
    }

    #[test]
    fn io_print_no_newline() {
        // io.print (unlike io.println) does not append a newline.
        // Semicolons required in statement position since it is not block-like.
        let (_, out) = run_src(r#"
            fn main() {
                io.print("a");
                io.print("b");
                io.print("c")
            }
        "#);
        assert_eq!(out, "abc");
    }

    // ─── ignored tests for known bugs ──────────────────────

    #[test]
    #[ignore = "Bug: i64 arithmetic overflow panics in debug builds instead of returning EvalError. Design decision needed: wrapping vs checked-with-error."]
    fn integer_overflow_should_not_panic() {
        // i64::MAX + 1 currently panics with 'attempt to add with overflow'.
        let _ = run_err(r#"fn main() -> Int { 9223372036854775807 + 1 }"#);
    }

    #[test]
    #[ignore = "Bug: i64::MIN / -1 panics in debug builds (arithmetic overflow). Same design decision needed."]
    fn i64_min_div_minus_one_should_not_panic() {
        let _ = run_err(r#"fn main() -> Int { -9223372036854775807 / -1 }"#);
    }
}
