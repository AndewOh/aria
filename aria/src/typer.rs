//! 0.1 타입 검사기 — 의도적으로 *최소*.
//!
//! 0.1 범위 (per Phase D / advisor):
//!   - 함수 시그니처 수집 (이름 → 파라미터 수, 선언된 반환 타입 메타)
//!   - 이름 해결 (let 바인딩 + 함수 인자 + 톱레벨 함수)
//!   - 리터럴 타입 분류 (Int/Float/String/Bool/Unit)
//!   - 명백한 산술 타입 검증 (Int+Int=Int, ...)
//!   - 그 외(method call, path, generics, ADT, trait, async, await, refinement, effect, spec)는
//!     의도적으로 *통과*시킴 (Unknown). 의미 검증은 0.3+ 단계.
//!
//! 산출:
//!   - Ok(SymbolTable) → eval 단계로 전달
//!   - Err(Diagnostic)  → 보고

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::{Diagnostic, DiagKind, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Str,
    Bool,
    Char,
    Unit,
    /// 0.1에서 정확한 타입을 결정하지 않고 허용.
    Unknown,
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Ty::Int => "Int", Ty::Float => "Float", Ty::Str => "String",
            Ty::Bool => "Bool", Ty::Char => "Char", Ty::Unit => "Unit",
            Ty::Unknown => "?",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Default, Clone)]
pub struct SymbolTable {
    /// 톱레벨 함수: 이름 → (파라미터 수, 선언된 반환 표면 타입의 라벨)
    pub fns: HashMap<String, FnSig>,
}

#[derive(Debug, Clone)]
pub struct FnSig {
    pub arity: usize,
    pub ret_label: Option<String>, // 사람용 표시 — 0.1에서 의미적 비교는 안 함
    pub span: Span,
}

pub fn check(module: &Module) -> Result<SymbolTable, Diagnostic> {
    let mut t = Typer::new();
    t.collect_sigs(module);
    t.check_module(module)?;
    Ok(t.symbols)
}

struct Typer {
    symbols: SymbolTable,
}

impl Typer {
    fn new() -> Self { Self { symbols: SymbolTable::default() } }

    fn collect_sigs(&mut self, m: &Module) {
        for it in &m.items {
            match it {
                Item::Fn(f) => {
                    self.symbols.fns.insert(f.name.clone(), FnSig {
                        arity: f.params.len(),
                        ret_label: f.ret.as_ref().map(type_label),
                        span: f.span,
                    });
                }
                Item::Module(md) => {
                    // 톱레벨에 한해 한 단계만 풀어 등록 (이름 충돌 시 마지막 승)
                    for it in &md.items {
                        if let Item::Fn(f) = it {
                            self.symbols.fns.insert(f.name.clone(), FnSig {
                                arity: f.params.len(),
                                ret_label: f.ret.as_ref().map(type_label),
                                span: f.span,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn check_module(&self, m: &Module) -> Result<(), Diagnostic> {
        for it in &m.items {
            self.check_item(it)?;
        }
        Ok(())
    }

    fn check_item(&self, it: &Item) -> Result<(), Diagnostic> {
        match it {
            Item::Fn(f) => self.check_fn(f),
            Item::Module(md) => {
                for it in &md.items { self.check_item(it)?; }
                Ok(())
            }
            // 다른 항목은 0.1에서 검증 통과
            _ => Ok(()),
        }
    }

    fn check_fn(&self, f: &FnDecl) -> Result<(), Diagnostic> {
        let mut env = Env::new();
        for p in &f.params {
            if let Param::Named { name, .. } = p {
                env.bind(name.clone(), Ty::Unknown);
            }
        }
        match &f.body {
            FnBody::Block(b) => { self.check_block(&env, b)?; }
            FnBody::Expr(e) => { self.check_expr(&env, e)?; }
        }
        Ok(())
    }

    fn check_block(&self, env: &Env, b: &Block) -> Result<Ty, Diagnostic> {
        let mut env = env.clone();
        for s in &b.stmts {
            self.check_stmt(&mut env, s)?;
        }
        if let Some(e) = &b.trailing {
            self.check_expr(&env, e)
        } else {
            Ok(Ty::Unit)
        }
    }

    fn check_stmt(&self, env: &mut Env, s: &Stmt) -> Result<(), Diagnostic> {
        match s {
            Stmt::Let { pattern, ty: _ty, value, .. } => {
                let v = self.check_expr(env, value)?;
                bind_pattern(env, pattern, v);
                Ok(())
            }
            Stmt::Expr(e) => { self.check_expr(env, e)?; Ok(()) }
            Stmt::Return(opt, _) => { if let Some(e) = opt { self.check_expr(env, e)?; } Ok(()) }
            Stmt::Break(opt, _) => { if let Some(e) = opt { self.check_expr(env, e)?; } Ok(()) }
            Stmt::Continue(_) => Ok(()),
            Stmt::Assign { lhs, rhs, .. } => {
                self.check_expr(env, lhs)?;
                self.check_expr(env, rhs)?;
                Ok(())
            }
        }
    }

    fn check_expr(&self, env: &Env, e: &Expr) -> Result<Ty, Diagnostic> {
        match &*e.kind {
            ExprKind::Lit(l) => Ok(lit_ty(l)),
            ExprKind::Path(p) => {
                if p.len() == 1 {
                    Ok(env.lookup(&p[0]).cloned().unwrap_or(Ty::Unknown))
                } else {
                    Ok(Ty::Unknown)
                }
            }
            ExprKind::Block(b) => self.check_block(env, b),
            ExprKind::If { cond, then, else_ } => {
                match cond {
                    IfCond::Expr(c) => { self.check_expr(env, c)?; }
                    IfCond::Let { value, .. } => { self.check_expr(env, value)?; }
                }
                let t = self.check_block(env, then)?;
                if let Some(eb) = else_ {
                    match eb {
                        ElseBranch::If(e2) => { self.check_expr(env, e2)?; }
                        ElseBranch::Block(b) => { self.check_block(env, b)?; }
                    }
                }
                Ok(t)
            }
            ExprKind::Match { scrutinee, arms } => {
                self.check_expr(env, scrutinee)?;
                let mut t = Ty::Unknown;
                for a in arms {
                    let mut env2 = env.clone();
                    bind_pattern(&mut env2, &a.pattern, Ty::Unknown);
                    if let Some(g) = &a.guard { self.check_expr(&env2, g)?; }
                    t = self.check_expr(&env2, &a.body)?;
                }
                Ok(t)
            }
            ExprKind::For { iter, body, pattern } => {
                self.check_expr(env, iter)?;
                let mut env2 = env.clone();
                bind_pattern(&mut env2, pattern, Ty::Unknown);
                self.check_block(&env2, body)?;
                Ok(Ty::Unit)
            }
            ExprKind::While { cond, body } => {
                match cond {
                    WhileCond::Expr(c) => { self.check_expr(env, c)?; }
                    WhileCond::Let { value, .. } => { self.check_expr(env, value)?; }
                }
                self.check_block(env, body)?;
                Ok(Ty::Unit)
            }
            ExprKind::Loop { body, .. } => { self.check_block(env, body)?; Ok(Ty::Unknown) }
            ExprKind::Scope { body, .. } => { self.check_block(env, body) }
            ExprKind::Lambda { body, .. } => { self.check_expr(env, body)?; Ok(Ty::Unknown) }
            ExprKind::PipedLambda { body, .. } => { self.check_expr(env, body)?; Ok(Ty::Unknown) }
            ExprKind::AsyncBlock(b) => { self.check_block(env, b)?; Ok(Ty::Unknown) }
            ExprKind::Tuple(items) => { for i in items { self.check_expr(env, i)?; } Ok(Ty::Unknown) }
            ExprKind::Record { fields, spread, .. } => {
                for f in fields {
                    if let RecordFieldInit::Named { value, .. } = f { self.check_expr(env, value)?; }
                }
                if let Some(e) = spread { self.check_expr(env, e)?; }
                Ok(Ty::Unknown)
            }
            ExprKind::Array(items) => { for i in items { self.check_expr(env, i)?; } Ok(Ty::Unknown) }
            ExprKind::Range { lhs, rhs, .. } => {
                if let Some(e) = lhs { self.check_expr(env, e)?; }
                if let Some(e) = rhs { self.check_expr(env, e)?; }
                Ok(Ty::Unknown)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.check_expr(env, lhs)?;
                let r = self.check_expr(env, rhs)?;
                Ok(check_binop(*op, &l, &r, e.span)?)
            }
            ExprKind::Unary { expr, op } => {
                let t = self.check_expr(env, expr)?;
                Ok(check_unop(*op, &t))
            }
            ExprKind::Call { callee, args } => {
                // 함수 직접 호출인 경우 arity 체크
                if let ExprKind::Path(p) = &*callee.kind {
                    if p.len() == 1 {
                        if let Some(sig) = self.symbols.fns.get(&p[0]) {
                            if sig.arity != args.len() {
                                return Err(Diagnostic::new(DiagKind::TypeError,
                                    format!("function `{}` expects {} args, got {}",
                                        p[0], sig.arity, args.len()),
                                    e.span));
                            }
                        }
                    }
                }
                self.check_expr(env, callee)?;
                for a in args { self.check_expr(env, a)?; }
                Ok(Ty::Unknown)
            }
            ExprKind::Method { receiver, args, .. } => {
                self.check_expr(env, receiver)?;
                for a in args { self.check_expr(env, a)?; }
                Ok(Ty::Unknown)
            }
            ExprKind::Field { receiver, .. } => { self.check_expr(env, receiver)?; Ok(Ty::Unknown) }
            ExprKind::Index { receiver, idx } => { self.check_expr(env, receiver)?; self.check_expr(env, idx)?; Ok(Ty::Unknown) }
            ExprKind::Await(e) => { self.check_expr(env, e)?; Ok(Ty::Unknown) }
            ExprKind::Try(e) => { self.check_expr(env, e)?; Ok(Ty::Unknown) }
            ExprKind::Cast { expr, .. } => { self.check_expr(env, expr)?; Ok(Ty::Unknown) }
            ExprKind::Unsafe(b) => self.check_block(env, b),
            ExprKind::Return(opt) => { if let Some(e) = opt { self.check_expr(env, e)?; } Ok(Ty::Unknown) }
            ExprKind::BreakExpr(opt) => { if let Some(e) = opt { self.check_expr(env, e)?; } Ok(Ty::Unknown) }
            ExprKind::ContinueExpr => Ok(Ty::Unknown),
        }
    }
}

fn check_binop(op: BinOp, l: &Ty, r: &Ty, span: Span) -> Result<Ty, Diagnostic> {
    use BinOp::*;
    match op {
        Add | Sub | Mul | Div | Mod => match (l, r) {
            (Ty::Int, Ty::Int) => Ok(Ty::Int),
            (Ty::Float, Ty::Float) => Ok(Ty::Float),
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(Ty::Unknown),
            _ => Err(Diagnostic::new(DiagKind::TypeError,
                format!("cannot apply {op:?} to {l} and {r}"), span)),
        },
        Eq | Ne | Lt | Gt | Le | Ge => match (l, r) {
            (Ty::Int, Ty::Int) | (Ty::Float, Ty::Float) | (Ty::Bool, Ty::Bool) | (Ty::Str, Ty::Str) | (Ty::Char, Ty::Char) => Ok(Ty::Bool),
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(Ty::Bool),
            _ => Err(Diagnostic::new(DiagKind::TypeError,
                format!("cannot compare {l} and {r}"), span)),
        },
        And | Or => match (l, r) {
            (Ty::Bool, Ty::Bool) => Ok(Ty::Bool),
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(Ty::Bool),
            _ => Err(Diagnostic::new(DiagKind::TypeError,
                format!("logical {op:?} requires Bool, got {l} and {r}"), span)),
        },
        Concat => match (l, r) {
            (Ty::Str, Ty::Str) => Ok(Ty::Str),
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(Ty::Unknown),
            _ => Err(Diagnostic::new(DiagKind::TypeError,
                format!("`++` requires String, got {l} and {r}"), span)),
        },
        BitAnd | BitOr | BitXor => match (l, r) {
            (Ty::Int, Ty::Int) => Ok(Ty::Int),
            (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(Ty::Unknown),
            _ => Err(Diagnostic::new(DiagKind::TypeError,
                format!("bitwise {op:?} requires Int, got {l} and {r}"), span)),
        },
    }
}

fn check_unop(op: UnOp, t: &Ty) -> Ty {
    use UnOp::*;
    match op {
        Neg => if matches!(t, Ty::Int) { Ty::Int } else if matches!(t, Ty::Float) { Ty::Float } else { Ty::Unknown },
        Not => if matches!(t, Ty::Bool) { Ty::Bool } else { Ty::Unknown },
        _ => Ty::Unknown,
    }
}

fn lit_ty(l: &Lit) -> Ty {
    match l {
        Lit::Int(_) => Ty::Int,
        Lit::Float(_) => Ty::Float,
        Lit::Str(_) => Ty::Str,
        Lit::Char(_) => Ty::Char,
        Lit::Bool(_) => Ty::Bool,
        Lit::Unit => Ty::Unit,
    }
}

fn type_label(t: &Type) -> String {
    match &t.kind {
        TypeKind::Path { path, .. } => path.join("."),
        TypeKind::Tuple(ts) if ts.is_empty() => "()".into(),
        _ => "?".into(),
    }
}

#[derive(Debug, Clone, Default)]
struct Env {
    scopes: Vec<HashMap<String, Ty>>,
}

impl Env {
    fn new() -> Self { Env { scopes: vec![HashMap::new()] } }
    fn bind(&mut self, name: String, ty: Ty) {
        self.scopes.last_mut().unwrap().insert(name, ty);
    }
    fn lookup(&self, name: &str) -> Option<&Ty> {
        for s in self.scopes.iter().rev() { if let Some(t) = s.get(name) { return Some(t); } }
        None
    }
}

fn bind_pattern(env: &mut Env, p: &Pattern, t: Ty) {
    match &*p.kind {
        PatKind::Ident(n) => env.bind(n.clone(), t),
        PatKind::Tuple(items) => for it in items { bind_pattern(env, it, Ty::Unknown); },
        PatKind::Array(items) => for it in items { bind_pattern(env, it, Ty::Unknown); },
        PatKind::TupleCtor { args, .. } => for a in args { bind_pattern(env, a, Ty::Unknown); },
        PatKind::RecordCtor { fields, .. } => for f in fields {
            if let Some(p) = &f.pattern { bind_pattern(env, p, Ty::Unknown); }
            else { env.bind(f.name.clone(), Ty::Unknown); }
        },
        PatKind::Or(alts) => if let Some(a) = alts.first() { bind_pattern(env, a, t); },
        PatKind::Ref { inner, .. } => bind_pattern(env, inner, t),
        _ => {}
    }
}


// ─── tests ──────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn check_src(src: &str) -> Result<SymbolTable, Diagnostic> {
        let m = parse(src).expect("parse");
        check(&m)
    }

    #[test]
    fn collects_top_level_fns() {
        let st = check_src("fn add(a: Int, b: Int) -> Int = a + b\nfn main() {}").unwrap();
        assert_eq!(st.fns.len(), 2);
        assert_eq!(st.fns["add"].arity, 2);
        assert_eq!(st.fns["main"].arity, 0);
    }

    #[test]
    fn arity_mismatch_errors() {
        let e = check_src("fn add(a: Int, b: Int) -> Int = a + b\nfn main() { add(1) }")
            .expect_err("should fail");
        assert!(e.message.contains("expects 2 args"), "msg: {}", e.message);
    }

    #[test]
    fn arithmetic_ok() {
        check_src("fn x() -> Int = 1 + 2 * 3").unwrap();
    }

    #[test]
    fn string_concat_ok() {
        check_src(r#"fn x() -> String = "a" ++ "b""#).unwrap();
    }

    #[test]
    fn bool_compare_ok() {
        check_src("fn x() -> Bool = 1 < 2").unwrap();
    }

    #[test]
    fn cannot_add_string_and_int() {
        let e = check_src(r#"fn x() = "a" + 1"#).expect_err("should fail");
        assert!(e.message.contains("cannot apply Add"), "msg: {}", e.message);
    }

    #[test]
    fn unknown_passes_through() {
        // path expressions are Unknown, so binary with Unknown is allowed
        check_src("fn x() { let v = some_call() + 1 }").unwrap();
    }

    #[test]
    fn examples_03_to_08_dont_have_to_typecheck_strictly() {
        // 0.1 범위에서 examples 03~08은 파싱만 + 약식 타입검사 (대부분 Unknown).
        // 지금은 그냥 통과하면 OK (의미 검증은 0.3+).
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent().unwrap().join("examples");
        for entry in std::fs::read_dir(dir).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().map_or(false, |x| x == "aria") {
                let src = std::fs::read_to_string(&p).unwrap();
                let m = parse(&src).unwrap_or_else(|e| panic!("parse {p:?}: {e}"));
                // 이 단계에서 type error가 나면 너무 엄격한 것 — 로그만.
                if let Err(e) = check(&m) {
                    eprintln!("(0.1 expected) type-soft-error in {p:?}: {e}");
                }
            }
        }
    }

    // ─── new type-checker negative tests ───────────────────

    #[test]
    fn cannot_and_bool_and_int() {
        // Bool && Int must fail — logical And requires both operands to be Bool.
        let e = check_src("fn x() -> Bool = true && 1").expect_err("should fail");
        assert!(e.message.contains("Bool"), "msg: {}", e.message);
    }

    #[test]
    fn cannot_add_float_and_bool() {
        let e = check_src("fn x() = 1.0 + true").expect_err("should fail");
        assert!(e.message.contains("cannot apply Add"), "msg: {}", e.message);
    }

    #[test]
    fn cannot_subtract_string_from_int() {
        let e = check_src(r#"fn x() = 10 - "hello""#).expect_err("should fail");
        assert!(e.message.contains("cannot apply Sub"), "msg: {}", e.message);
    }

    #[test]
    fn cannot_concat_int_and_string() {
        // `++` requires String on both sides.
        let e = check_src(r#"fn x() = 1 ++ "hello""#).expect_err("should fail");
        assert!(e.message.contains("String"), "msg: {}", e.message);
    }

    #[test]
    fn cannot_or_bool_and_string() {
        let e = check_src(r#"fn x() = true || "nope""#).expect_err("should fail");
        assert!(e.message.contains("Bool"), "msg: {}", e.message);
    }

    #[test]
    fn cannot_compare_int_and_string() {
        let e = check_src(r#"fn x() = 1 < "hello""#).expect_err("should fail");
        assert!(e.message.contains("cannot compare"), "msg: {}", e.message);
    }

    #[test]
    fn wrong_arity_zero_args() {
        // Calling a 2-arg fn with zero args.
        let e = check_src("fn add(a: Int, b: Int) -> Int = a + b\nfn main() { add() }")
            .expect_err("should fail");
        assert!(e.message.contains("expects 2 args"), "msg: {}", e.message);
    }

    #[test]
    fn wrong_arity_too_many() {
        let e = check_src("fn id(x: Int) -> Int = x\nfn main() { id(1, 2, 3) }")
            .expect_err("should fail");
        assert!(e.message.contains("expects 1 args"), "msg: {}", e.message);
    }
}
