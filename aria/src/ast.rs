//! Aria AST.
//!
//! 소박한 untyped tree. 0.1 범위:
//!  - 모든 grammar.ebnf 노드를 표현 가능 (effect/spec/annotation 포함)
//!  - 의미 검증(memory mode 의미, effect 검증)은 0.3+에서.

use crate::diag::Span;

#[derive(Debug, Clone)]
pub struct Module {
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Item {
    Import(ImportDecl),
    Const(ConstDecl),
    Static(StaticDecl),
    Type(TypeDecl),
    Trait(TraitDecl),
    Impl(ImplDecl),
    Extern(ExternBlock),
    Module(ModuleDecl),
    Fn(FnDecl),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Import(x) => x.span,
            Item::Const(x) => x.span,
            Item::Static(x) => x.span,
            Item::Type(x) => x.span,
            Item::Trait(x) => x.span,
            Item::Impl(x) => x.span,
            Item::Extern(x) => x.span,
            Item::Module(x) => x.span,
            Item::Fn(x) => x.span,
        }
    }
}

// ─── import / module / extern ───────────────────────────────

#[derive(Debug, Clone)]
pub struct ImportDecl {
    /// e.g. ["std", "io"]
    pub path: Vec<String>,
    /// `import name from "url"` or `import path from "url"`
    pub from: Option<String>,
    /// `import std.{io, fs}`
    pub list: Vec<String>,
    /// rebind: `import http from "..."`
    pub alias: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ModuleDecl {
    pub annotations: Vec<Annotation>,
    pub path: Vec<String>,
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ExternBlock {
    pub abi: String,
    pub fns: Vec<ExternFn>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ExternFn {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: Option<Type>,
    pub effects: Option<EffectSet>,
    pub span: Span,
}

// ─── const / static ─────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ConstDecl {
    pub name: String,
    pub ty: Type,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StaticDecl {
    pub mutable: bool,
    pub name: String,
    pub ty: Type,
    pub value: Expr,
    pub span: Span,
}

// ─── type / trait / impl ────────────────────────────────────

#[derive(Debug, Clone)]
pub struct TypeDecl {
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub def: TypeDef,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypeDef {
    Alias(Type),
    Sum(Vec<Variant>),
}

#[derive(Debug, Clone)]
pub enum Variant {
    Unit(String),
    Tuple(String, Vec<Type>),
    Record(String, Vec<RecordField>),
}

#[derive(Debug, Clone)]
pub struct RecordField {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug, Clone)]
pub struct TraitDecl {
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub members: Vec<TraitMember>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TraitMember {
    Fn { name: String, params: Vec<Param>, ret: Option<Type>, effects: Option<EffectSet>, body: Option<Block> },
    AssocType(String),
}

#[derive(Debug, Clone)]
pub struct ImplDecl {
    pub generics: Vec<GenericParam>,
    pub trait_ty: Option<Type>,    // Some(T) for `impl T for U`
    pub for_ty: Type,
    pub fns: Vec<FnDecl>,
    pub span: Span,
}

// ─── fn ─────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub attrs: Vec<Attribute>,
    pub annotations: Vec<Annotation>,
    pub is_async: bool,
    pub is_pub: bool,
    pub name: String,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret: Option<Type>,
    pub effects: Option<EffectSet>,
    pub clauses: Vec<FnClause>,
    pub body: FnBody,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum FnBody {
    Block(Block),
    Expr(Expr),  // `fn add(...) -> Int = a + b`
}

#[derive(Debug, Clone)]
pub enum FnClause {
    Requires(Expr),
    Ensures { result_bind: Option<String>, cond: Expr },
    Invariant(Expr),
}

#[derive(Debug, Clone)]
pub struct Attribute {
    pub name: String,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Annotation {
    pub name: String,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct GenericParam {
    pub name: String,
    pub bounds: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum Param {
    Self_,
    SelfRef { mutable: bool },
    Named { name: String, ty: Type },
}

// ─── effects ────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct EffectSet {
    pub effects: Vec<String>,
    pub span: Span,
}

// ─── types ──────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Type {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypeKind {
    /// `&T` or `&mut T`
    Ref { mutable: bool, inner: Box<Type> },
    /// `*const T` or `*mut T`
    Ptr { mutable: bool, inner: Box<Type> },
    /// `[T]` or `[T; N]`
    Array { inner: Box<Type>, len: Option<Expr> },
    /// `()` or `(T,U,...)`
    Tuple(Vec<Type>),
    /// `{ name: T, ... }`
    Record(Vec<RecordField>),
    /// `Foo.Bar[T1, T2] where ...`
    Path { path: Vec<String>, generics: Vec<GenericArg>, where_clause: Option<Box<Expr>> },
}

/// 제네릭 인자: 타입 또는 const expression (예: `RingBuffer[U8, 128]`).
#[derive(Debug, Clone)]
pub enum GenericArg {
    Type(Type),
    Const(Expr),
}

// ─── statements / blocks ────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub trailing: Option<Expr>,   // expression in trailing position (no semi)
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let { mutable: bool, pattern: Pattern, ty: Option<Type>, value: Expr, span: Span },
    Expr(Expr),
    Return(Option<Expr>, Span),
    Break(Option<Expr>, Span),
    Continue(Span),
    Assign { lhs: Expr, op: AssignOp, rhs: Expr, span: Span },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AssignOp { Eq, AddEq, SubEq, MulEq, DivEq, ModEq }

// ─── expressions ────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: Box<ExprKind>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Lit(Lit),
    Path(Vec<String>),
    Block(Block),
    If { cond: IfCond, then: Block, else_: Option<ElseBranch> },
    Match { scrutinee: Expr, arms: Vec<MatchArm> },
    For { pattern: Pattern, iter: Expr, body: Block },
    While { cond: WhileCond, body: Block },
    Loop { clauses: Vec<FnClause>, body: Block },
    Scope { binder: String, body: Block },
    Lambda { params: Vec<LambdaParam>, ret: Option<Type>, body: Box<Expr> },
    PipedLambda { params: Vec<String>, body: Box<Expr> },  // |x, y| x + y
    AsyncBlock(Block),
    /// `return [expr]` — 표현식 위치에서도 사용 가능 (타입은 never).
    Return(Option<Expr>),
    /// `break [expr]` — 표현식 위치에서도 사용 가능.
    BreakExpr(Option<Expr>),
    /// `continue` — 표현식 위치에서도 사용 가능.
    ContinueExpr,
    Tuple(Vec<Expr>),
    Record { path: Vec<String>, fields: Vec<RecordFieldInit>, spread: Option<Expr> },
    Array(Vec<Expr>),
    Range { lhs: Option<Expr>, inclusive: bool, rhs: Option<Expr> },
    Binary { op: BinOp, lhs: Expr, rhs: Expr },
    Unary { op: UnOp, expr: Expr },
    Call { callee: Expr, args: Vec<Expr> },
    Method { receiver: Expr, name: String, args: Vec<Expr> },
    Field { receiver: Expr, name: String },
    Index { receiver: Expr, idx: Expr },
    Await(Expr),
    Try(Expr),
    Cast { expr: Expr, ty: Type },
    Unsafe(Block),
}

#[derive(Debug, Clone)]
pub enum ElseBranch {
    If(Box<Expr>),    // else if ...
    Block(Block),
}

#[derive(Debug, Clone)]
pub enum WhileCond {
    Expr(Box<Expr>),
    Let { pattern: Pattern, value: Box<Expr> },
}

#[derive(Debug, Clone)]
pub enum IfCond {
    Expr(Box<Expr>),
    Let { pattern: Pattern, value: Box<Expr> },
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct LambdaParam {
    pub name: String,
    pub ty: Option<Type>,
}

#[derive(Debug, Clone)]
pub enum RecordFieldInit {
    Named { name: String, value: Expr },
    Shorthand(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lit {
    Int(i64),
    Float(f64),
    Str(String),
    Char(char),
    Bool(bool),
    Unit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinOp {
    Add, Sub, Mul, Div, Mod,
    Eq, Ne, Lt, Gt, Le, Ge,
    And, Or,
    Concat,
    BitAnd, BitOr, BitXor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnOp {
    Neg, Not, RefShared, RefMut, Deref,
}

// ─── patterns ───────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct Pattern {
    pub kind: Box<PatKind>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PatKind {
    Wild,
    Lit(Lit),
    Ident(String),
    Or(Vec<Pattern>),
    Tuple(Vec<Pattern>),
    Array(Vec<Pattern>),
    Path { path: Vec<String> },                                         // Foo, Foo.Bar
    TupleCtor { path: Vec<String>, args: Vec<Pattern> },                // Some(x)
    RecordCtor { path: Vec<String>, fields: Vec<FieldPattern>, rest: bool },
    Ref { mutable: bool, inner: Box<Pattern> },
}

#[derive(Debug, Clone)]
pub struct FieldPattern {
    pub name: String,
    pub pattern: Option<Pattern>,    // None = shorthand `name`
}
