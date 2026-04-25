//! Recursive descent parser for Aria 0.1.
//!
//! 입력: lexer가 만든 Vec<Spanned>.
//! 출력: ast::Module 또는 Diagnostic.
//!
//! 디스앰비규에이션 규칙(0.1):
//!   - 타입 위치의 `[T]` = 제네릭 인자, 식 위치의 `[e]` = 인덱싱.
//!   - 식에서 제네릭 인자가 필요하면 turbofish `::[T]`.
//!   - if/while/for의 조건에서는 record literal 금지 (`{` 모호성 회피).
//!     필요시 괄호로 감쌀 것.

use crate::ast::*;
use crate::diag::{Diagnostic, DiagKind, Span};
use crate::lexer::{Spanned, Tok};

pub fn parse(src: &str) -> Result<Module, Diagnostic> {
    let toks = crate::lexer::lex(src)?;
    let mut p = Parser::new(toks);
    p.parse_module()
}

struct Parser {
    toks: Vec<Spanned>,
    pos: usize,
    /// `if`/`while`/`for`/`match` 조건 안인지 — record literal 금지 플래그
    no_struct_lit: bool,
}

impl Parser {
    fn new(toks: Vec<Spanned>) -> Self { Self { toks, pos: 0, no_struct_lit: false } }

    fn peek(&self) -> &Tok { &self.toks[self.pos].tok }
    fn peek_n(&self, n: usize) -> Option<&Tok> { self.toks.get(self.pos + n).map(|s| &s.tok) }
    fn span(&self) -> Span { self.toks[self.pos].span }
    fn prev_span(&self) -> Span {
        if self.pos == 0 { self.span() } else { self.toks[self.pos - 1].span }
    }

    fn bump(&mut self) -> Spanned { let t = self.toks[self.pos].clone(); self.pos += 1; t }
    fn eat(&mut self, t: &Tok) -> bool {
        if std::mem::discriminant(self.peek()) == std::mem::discriminant(t) { self.bump(); true } else { false }
    }
    fn expect(&mut self, t: &Tok) -> Result<Spanned, Diagnostic> {
        if std::mem::discriminant(self.peek()) == std::mem::discriminant(t) {
            Ok(self.bump())
        } else {
            Err(self.err(format!("expected {t}, found {}", self.peek())))
        }
    }
    fn expect_ident(&mut self) -> Result<(String, Span), Diagnostic> {
        match self.peek().clone() {
            Tok::Ident(s) => { let sp = self.span(); self.bump(); Ok((s, sp)) }
            other => Err(self.err(format!("expected identifier, found {other}"))),
        }
    }

    fn err(&self, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(DiagKind::ParseError, msg, self.span())
    }
    fn err_at(&self, msg: impl Into<String>, sp: Span) -> Diagnostic {
        Diagnostic::new(DiagKind::ParseError, msg, sp)
    }

    fn span_join(a: Span, b: Span) -> Span {
        Span::new(a.start.min(b.start), a.end.max(b.end), a.line, a.col)
    }

    fn with_no_struct<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let prev = std::mem::replace(&mut self.no_struct_lit, true);
        let r = f(self);
        self.no_struct_lit = prev;
        r
    }
    fn allow_struct<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let prev = std::mem::replace(&mut self.no_struct_lit, false);
        let r = f(self);
        self.no_struct_lit = prev;
        r
    }

    // ─── module / items ────────────────────────────────────

    fn parse_module(&mut self) -> Result<Module, Diagnostic> {
        let start = self.span();
        let mut items = Vec::new();
        while !matches!(self.peek(), Tok::Eof) {
            items.push(self.parse_item()?);
        }
        let end = self.prev_span();
        Ok(Module { items, span: Self::span_join(start, end) })
    }

    fn parse_item(&mut self) -> Result<Item, Diagnostic> {
        // attributes
        let mut attrs = Vec::new();
        while matches!(self.peek(), Tok::HashLBracket) { attrs.push(self.parse_attribute()?); }
        // annotations
        let mut annotations = Vec::new();
        while let Tok::Annotation(_) = self.peek() { annotations.push(self.parse_annotation()?); }

        match self.peek() {
            Tok::Import => self.parse_import().map(Item::Import),
            Tok::Const => self.parse_const().map(Item::Const),
            Tok::Static => self.parse_static().map(Item::Static),
            Tok::Type => self.parse_type_decl().map(Item::Type),
            Tok::Trait => self.parse_trait().map(Item::Trait),
            Tok::Impl => self.parse_impl().map(Item::Impl),
            Tok::Extern => self.parse_extern().map(Item::Extern),
            Tok::Module => self.parse_module_decl(annotations).map(Item::Module),
            Tok::Async | Tok::Pub | Tok::Fn => self.parse_fn(attrs, annotations).map(Item::Fn),
            other => Err(self.err(format!("expected item, found {other}"))),
        }
    }

    fn parse_attribute(&mut self) -> Result<Attribute, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::HashLBracket)?;
        let (name, _) = self.expect_ident()?;
        let mut args = Vec::new();
        if self.eat(&Tok::LParen) {
            if !matches!(self.peek(), Tok::RParen) {
                args.push(self.parse_expr()?);
                while self.eat(&Tok::Comma) { args.push(self.parse_expr()?); }
            }
            self.expect(&Tok::RParen)?;
        }
        self.expect(&Tok::RBracket)?;
        Ok(Attribute { name, args, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_annotation(&mut self) -> Result<Annotation, Diagnostic> {
        let start = self.span();
        let name = match self.bump().tok {
            Tok::Annotation(s) => s,
            _ => unreachable!(),
        };
        let mut args = Vec::new();
        if matches!(self.peek(), Tok::LParen) {
            self.bump();
            if !matches!(self.peek(), Tok::RParen) {
                args.push(self.parse_expr()?);
                while self.eat(&Tok::Comma) { args.push(self.parse_expr()?); }
            }
            self.expect(&Tok::RParen)?;
        }
        Ok(Annotation { name, args, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_import(&mut self) -> Result<ImportDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Import)?;
        // Two forms:
        //   import path
        //   import path from "url"
        //   import path "{" list "}"            (after .)
        //   import name from "url"
        // Read path.
        let (first, _) = self.expect_ident()?;
        let mut path = vec![first];
        while matches!(self.peek(), Tok::Dot) {
            // peek next: if `{`, it's a list import after `.`
            if matches!(self.peek_n(1), Some(Tok::LBrace)) {
                self.bump(); // .
                self.bump(); // {
                let mut list = Vec::new();
                let (id, _) = self.expect_ident()?;
                list.push(id);
                while self.eat(&Tok::Comma) {
                    if matches!(self.peek(), Tok::RBrace) { break; }
                    let (id, _) = self.expect_ident()?;
                    list.push(id);
                }
                self.expect(&Tok::RBrace)?;
                return Ok(ImportDecl { path, from: None, list, alias: None, span: Self::span_join(start, self.prev_span()) });
            }
            self.bump(); // .
            let (id, _) = self.expect_ident()?;
            path.push(id);
        }
        // Optional `from "url"` and possible alias semantics
        let mut from = None;
        if self.eat(&Tok::From) {
            match self.peek().clone() {
                Tok::Str(s) => { self.bump(); from = Some(s); }
                _ => return Err(self.err("expected string literal after 'from'")),
            }
        }
        // alias: when path.len() == 1 and `from` present, it's `import name from "url"`
        let alias = if from.is_some() && path.len() == 1 {
            Some(path[0].clone())
        } else { None };
        Ok(ImportDecl { path, from, list: Vec::new(), alias, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_const(&mut self) -> Result<ConstDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Const)?;
        let (name, _) = self.expect_ident()?;
        self.expect(&Tok::Colon)?;
        let ty = self.parse_type()?;
        self.expect(&Tok::Eq)?;
        let value = self.parse_expr()?;
        Ok(ConstDecl { name, ty, value, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_static(&mut self) -> Result<StaticDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Static)?;
        let mutable = self.eat(&Tok::Mut);
        let (name, _) = self.expect_ident()?;
        self.expect(&Tok::Colon)?;
        let ty = self.parse_type()?;
        self.expect(&Tok::Eq)?;
        let value = self.parse_expr()?;
        Ok(StaticDecl { mutable, name, ty, value, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_type_decl(&mut self) -> Result<TypeDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Type)?;
        let (name, _) = self.expect_ident()?;
        let generics = self.parse_generic_params()?;
        self.expect(&Tok::Eq)?;
        let def = self.parse_type_def()?;
        Ok(TypeDecl { name, generics, def, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_type_def(&mut self) -> Result<TypeDef, Diagnostic> {
        // Try sum type: leading optional `|`, then variant, then `|` variant ...
        let saved = self.pos;
        // `|` cases:
        if matches!(self.peek(), Tok::Pipe) || self.looks_like_variant() {
            return self.parse_sum_type();
        }
        // Otherwise parse as a single type alias
        let _ = saved;
        Ok(TypeDef::Alias(self.parse_type()?))
    }

    fn looks_like_variant(&self) -> bool {
        // capitalized identifier followed by `(`, `{`, `|`, or end of block-line.
        if let Tok::Ident(s) = self.peek() {
            if s.chars().next().map_or(false, |c| c.is_ascii_uppercase()) {
                return matches!(self.peek_n(1), Some(Tok::Pipe) | Some(Tok::LParen) | Some(Tok::LBrace) | Some(Tok::Eof) | Some(Tok::Fn) | Some(Tok::Type) | Some(Tok::Trait) | Some(Tok::Impl) | Some(Tok::Pub) | Some(Tok::Const) | Some(Tok::Static) | Some(Tok::Import) | Some(Tok::Module));
            }
        }
        false
    }

    fn parse_sum_type(&mut self) -> Result<TypeDef, Diagnostic> {
        self.eat(&Tok::Pipe);
        let mut variants = Vec::new();
        variants.push(self.parse_variant()?);
        while self.eat(&Tok::Pipe) { variants.push(self.parse_variant()?); }
        Ok(TypeDef::Sum(variants))
    }

    fn parse_variant(&mut self) -> Result<Variant, Diagnostic> {
        let (name, _) = self.expect_ident()?;
        if self.eat(&Tok::LParen) {
            let mut tys = Vec::new();
            if !matches!(self.peek(), Tok::RParen) {
                tys.push(self.parse_type()?);
                while self.eat(&Tok::Comma) { tys.push(self.parse_type()?); }
            }
            self.expect(&Tok::RParen)?;
            Ok(Variant::Tuple(name, tys))
        } else if self.eat(&Tok::LBrace) {
            let fields = self.parse_record_field_list()?;
            self.expect(&Tok::RBrace)?;
            Ok(Variant::Record(name, fields))
        } else {
            Ok(Variant::Unit(name))
        }
    }

    fn parse_record_field_list(&mut self) -> Result<Vec<RecordField>, Diagnostic> {
        let mut out = Vec::new();
        if matches!(self.peek(), Tok::RBrace) { return Ok(out); }
        loop {
            let (name, _) = self.expect_ident()?;
            self.expect(&Tok::Colon)?;
            let ty = self.parse_type()?;
            out.push(RecordField { name, ty });
            if !self.eat(&Tok::Comma) { break; }
            if matches!(self.peek(), Tok::RBrace) { break; }
        }
        Ok(out)
    }

    fn parse_trait(&mut self) -> Result<TraitDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Trait)?;
        let (name, _) = self.expect_ident()?;
        let generics = self.parse_generic_params()?;
        self.expect(&Tok::LBrace)?;
        let mut members = Vec::new();
        while !matches!(self.peek(), Tok::RBrace) { members.push(self.parse_trait_member()?); }
        self.expect(&Tok::RBrace)?;
        Ok(TraitDecl { name, generics, members, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_trait_member(&mut self) -> Result<TraitMember, Diagnostic> {
        if self.eat(&Tok::Type) {
            let (name, _) = self.expect_ident()?;
            self.eat(&Tok::Semi);
            return Ok(TraitMember::AssocType(name));
        }
        self.expect(&Tok::Fn)?;
        let (name, _) = self.expect_ident()?;
        self.expect(&Tok::LParen)?;
        let params = self.parse_param_list()?;
        self.expect(&Tok::RParen)?;
        let ret = if self.eat(&Tok::Arrow) { Some(self.parse_type()?) } else { None };
        let effects = self.parse_effect_set_opt()?;
        let body = if matches!(self.peek(), Tok::LBrace) { Some(self.parse_block()?) } else { None };
        Ok(TraitMember::Fn { name, params, ret, effects, body })
    }

    fn parse_impl(&mut self) -> Result<ImplDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Impl)?;
        let generics = self.parse_generic_params()?;
        let first_ty = self.parse_type()?;
        let (trait_ty, for_ty) = if self.eat(&Tok::For) {
            (Some(first_ty), self.parse_type()?)
        } else { (None, first_ty) };
        self.expect(&Tok::LBrace)?;
        let mut fns = Vec::new();
        while !matches!(self.peek(), Tok::RBrace) {
            // collect attrs/annotations
            let mut attrs = Vec::new();
            while matches!(self.peek(), Tok::HashLBracket) { attrs.push(self.parse_attribute()?); }
            let mut anns = Vec::new();
            while let Tok::Annotation(_) = self.peek() { anns.push(self.parse_annotation()?); }
            fns.push(self.parse_fn(attrs, anns)?);
        }
        self.expect(&Tok::RBrace)?;
        Ok(ImplDecl { generics, trait_ty, for_ty, fns, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_extern(&mut self) -> Result<ExternBlock, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Extern)?;
        let abi = match self.peek().clone() {
            Tok::Str(s) => { self.bump(); s }
            _ => return Err(self.err("expected ABI string after 'extern'")),
        };
        self.expect(&Tok::LBrace)?;
        let mut fns = Vec::new();
        while !matches!(self.peek(), Tok::RBrace) {
            let fstart = self.span();
            self.expect(&Tok::Fn)?;
            let (name, _) = self.expect_ident()?;
            self.expect(&Tok::LParen)?;
            let params = self.parse_param_list()?;
            self.expect(&Tok::RParen)?;
            let ret = if self.eat(&Tok::Arrow) { Some(self.parse_type()?) } else { None };
            let effects = self.parse_effect_set_opt()?;
            // optional ;
            self.eat(&Tok::Semi);
            fns.push(ExternFn { name, params, ret, effects, span: Self::span_join(fstart, self.prev_span()) });
        }
        self.expect(&Tok::RBrace)?;
        Ok(ExternBlock { abi, fns, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_module_decl(&mut self, annotations: Vec<Annotation>) -> Result<ModuleDecl, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Module)?;
        let path = self.parse_dotted_path()?;
        self.expect(&Tok::LBrace)?;
        let mut items = Vec::new();
        while !matches!(self.peek(), Tok::RBrace) { items.push(self.parse_item()?); }
        self.expect(&Tok::RBrace)?;
        Ok(ModuleDecl { annotations, path, items, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_dotted_path(&mut self) -> Result<Vec<String>, Diagnostic> {
        let (first, _) = self.expect_ident()?;
        let mut out = vec![first];
        while matches!(self.peek(), Tok::Dot) && matches!(self.peek_n(1), Some(Tok::Ident(_))) {
            self.bump();
            let (id, _) = self.expect_ident()?;
            out.push(id);
        }
        Ok(out)
    }

    fn parse_fn(&mut self, attrs: Vec<Attribute>, annotations: Vec<Annotation>) -> Result<FnDecl, Diagnostic> {
        let start = self.span();
        let is_async = self.eat(&Tok::Async);
        let is_pub = self.eat(&Tok::Pub);
        // pub may precede async; allow either order by retrying once
        let is_async = is_async || self.eat(&Tok::Async);
        self.expect(&Tok::Fn)?;
        let (name, _) = self.expect_ident()?;
        let generics = self.parse_generic_params()?;
        self.expect(&Tok::LParen)?;
        let params = self.parse_param_list()?;
        self.expect(&Tok::RParen)?;
        let ret = if self.eat(&Tok::Arrow) { Some(self.parse_type()?) } else { None };
        let effects = self.parse_effect_set_opt()?;
        let mut clauses = Vec::new();
        loop {
            match self.peek() {
                Tok::Requires => { self.bump(); clauses.push(FnClause::Requires(self.with_no_struct(|p| p.parse_expr())?)); }
                Tok::Ensures => {
                    self.bump();
                    let bind = if matches!(self.peek(), Tok::Ident(_)) && matches!(self.peek_n(1), Some(Tok::FatArrow)) {
                        let (n, _) = self.expect_ident()?;
                        self.bump(); // =>
                        Some(n)
                    } else { None };
                    clauses.push(FnClause::Ensures { result_bind: bind, cond: self.with_no_struct(|p| p.parse_expr())? });
                }
                Tok::Invariant => { self.bump(); clauses.push(FnClause::Invariant(self.with_no_struct(|p| p.parse_expr())?)); }
                _ => break,
            }
        }
        let body = if self.eat(&Tok::Eq) {
            FnBody::Expr(self.parse_expr()?)
        } else {
            FnBody::Block(self.parse_block()?)
        };
        Ok(FnDecl {
            attrs, annotations, is_async, is_pub, name, generics, params, ret, effects, clauses, body,
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_generic_params(&mut self) -> Result<Vec<GenericParam>, Diagnostic> {
        if !matches!(self.peek(), Tok::LBracket) { return Ok(Vec::new()); }
        // peek: looks like generics if next is Ident and one of `,`/`:`/`]` follows.
        let next = self.peek_n(1);
        let after = self.peek_n(2);
        let looks_generic = matches!(next, Some(Tok::Ident(_)))
            && matches!(after, Some(Tok::Comma) | Some(Tok::Colon) | Some(Tok::RBracket));
        if !looks_generic { return Ok(Vec::new()); }
        self.bump(); // [
        let mut out = Vec::new();
        loop {
            let (name, _) = self.expect_ident()?;
            let mut bounds = Vec::new();
            if self.eat(&Tok::Colon) {
                let (b, _) = self.expect_ident()?;
                bounds.push(b);
                while self.eat(&Tok::Plus) {
                    let (b, _) = self.expect_ident()?;
                    bounds.push(b);
                }
            }
            out.push(GenericParam { name, bounds });
            if !self.eat(&Tok::Comma) { break; }
            if matches!(self.peek(), Tok::RBracket) { break; }
        }
        self.expect(&Tok::RBracket)?;
        Ok(out)
    }

    fn parse_param_list(&mut self) -> Result<Vec<Param>, Diagnostic> {
        let mut out = Vec::new();
        if matches!(self.peek(), Tok::RParen) { return Ok(out); }
        loop {
            out.push(self.parse_param()?);
            if !self.eat(&Tok::Comma) { break; }
            if matches!(self.peek(), Tok::RParen) { break; }
        }
        Ok(out)
    }

    fn parse_param(&mut self) -> Result<Param, Diagnostic> {
        match self.peek() {
            Tok::SelfKw => { self.bump(); Ok(Param::Self_) }
            Tok::Amp => {
                self.bump();
                let mutable = self.eat(&Tok::Mut);
                if matches!(self.peek(), Tok::SelfKw) {
                    self.bump();
                    Ok(Param::SelfRef { mutable })
                } else {
                    Err(self.err("expected 'self' after '&' in parameter list"))
                }
            }
            _ => {
                let (name, _) = self.expect_ident()?;
                self.expect(&Tok::Colon)?;
                let ty = self.parse_type()?;
                Ok(Param::Named { name, ty })
            }
        }
    }

    fn parse_effect_set_opt(&mut self) -> Result<Option<EffectSet>, Diagnostic> {
        if !matches!(self.peek(), Tok::Bang) { return Ok(None); }
        if !matches!(self.peek_n(1), Some(Tok::LBrace)) { return Ok(None); }
        let start = self.span();
        self.bump(); // !
        self.bump(); // {
        let mut effects = Vec::new();
        if !matches!(self.peek(), Tok::RBrace) {
            effects.push(self.parse_effect_name()?);
            while self.eat(&Tok::Comma) {
                if matches!(self.peek(), Tok::RBrace) { break; }
                effects.push(self.parse_effect_name()?);
            }
        }
        self.expect(&Tok::RBrace)?;
        Ok(Some(EffectSet { effects, span: Self::span_join(start, self.prev_span()) }))
    }

    /// Generic argument: 타입 또는 const expression (예: `RingBuffer[U8, 128]`의 `128`).
    fn parse_generic_arg(&mut self) -> Result<GenericArg, Diagnostic> {
        // 휴리스틱: 다음 토큰이 int/float/string/char/true/false/('('-수반 expr) 면 const,
        //          아니면 타입.
        match self.peek() {
            Tok::Int(_) | Tok::Float(_) | Tok::Str(_) | Tok::Char(_) | Tok::True | Tok::False => {
                Ok(GenericArg::Const(self.parse_expr()?))
            }
            _ => Ok(GenericArg::Type(self.parse_type()?)),
        }
    }

    /// Effect 이름은 식별자 또는 일부 키워드(unsafe/async/mut)를 허용.
    fn parse_effect_name(&mut self) -> Result<String, Diagnostic> {
        let s = match self.peek() {
            Tok::Ident(s) => s.clone(),
            Tok::Unsafe => "unsafe".to_string(),
            Tok::Async => "async".to_string(),
            Tok::Mut => "mut".to_string(),
            other => return Err(self.err(format!("expected effect name, found {other}"))),
        };
        self.bump();
        Ok(s)
    }

    // ─── types ────────────────────────────────────────────

    fn parse_type(&mut self) -> Result<Type, Diagnostic> {
        let start = self.span();
        match self.peek() {
            Tok::Amp => {
                self.bump();
                let mutable = self.eat(&Tok::Mut);
                let inner = Box::new(self.parse_type()?);
                Ok(Type { kind: TypeKind::Ref { mutable, inner }, span: Self::span_join(start, self.prev_span()) })
            }
            Tok::Star => {
                self.bump();
                let mutable = if self.eat(&Tok::Mut) { true }
                    else if matches!(self.peek(), Tok::Const) { self.bump(); false }
                    else { return Err(self.err("expected 'const' or 'mut' after '*'")); };
                let inner = Box::new(self.parse_type()?);
                Ok(Type { kind: TypeKind::Ptr { mutable, inner }, span: Self::span_join(start, self.prev_span()) })
            }
            Tok::LBracket => {
                self.bump();
                let inner = Box::new(self.parse_type()?);
                let len = if self.eat(&Tok::Semi) { Some(self.parse_expr()?) } else { None };
                self.expect(&Tok::RBracket)?;
                Ok(Type { kind: TypeKind::Array { inner, len }, span: Self::span_join(start, self.prev_span()) })
            }
            Tok::LParen => {
                self.bump();
                if self.eat(&Tok::RParen) {
                    return Ok(Type { kind: TypeKind::Tuple(Vec::new()), span: Self::span_join(start, self.prev_span()) });
                }
                let mut tys = vec![self.parse_type()?];
                while self.eat(&Tok::Comma) {
                    if matches!(self.peek(), Tok::RParen) { break; }
                    tys.push(self.parse_type()?);
                }
                self.expect(&Tok::RParen)?;
                if tys.len() == 1 {
                    // parens just for grouping
                    let mut t = tys.pop().unwrap();
                    t.span = Self::span_join(start, self.prev_span());
                    Ok(t)
                } else {
                    Ok(Type { kind: TypeKind::Tuple(tys), span: Self::span_join(start, self.prev_span()) })
                }
            }
            Tok::LBrace => {
                self.bump();
                let fields = self.parse_record_field_list()?;
                self.expect(&Tok::RBrace)?;
                Ok(Type { kind: TypeKind::Record(fields), span: Self::span_join(start, self.prev_span()) })
            }
            _ => {
                // Path type: ident { . ident } [ generics ] [ where ... ]
                let path = self.parse_dotted_path()?;
                let mut generics = Vec::new();
                if matches!(self.peek(), Tok::LBracket) {
                    self.bump();
                    if !matches!(self.peek(), Tok::RBracket) {
                        generics.push(self.parse_generic_arg()?);
                        while self.eat(&Tok::Comma) {
                            if matches!(self.peek(), Tok::RBracket) { break; }
                            generics.push(self.parse_generic_arg()?);
                        }
                    }
                    self.expect(&Tok::RBracket)?;
                }
                let where_clause = if self.eat(&Tok::Where) {
                    Some(Box::new(self.with_no_struct(|p| p.parse_expr())?))
                } else { None };
                Ok(Type {
                    kind: TypeKind::Path { path, generics, where_clause },
                    span: Self::span_join(start, self.prev_span()),
                })
            }
        }
    }

    // ─── statements / blocks ─────────────────────────────

    fn parse_block(&mut self) -> Result<Block, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::LBrace)?;
        let mut stmts = Vec::new();
        let mut trailing: Option<Expr> = None;
        while !matches!(self.peek(), Tok::RBrace) {
            // Attempt: parse a statement. Some constructs (let/return/break/continue/assign) are statements.
            // Otherwise, parse expression — if followed by `;`, statement; if at `}`, trailing.
            match self.peek() {
                Tok::Let => stmts.push(self.parse_let_stmt()?),
                Tok::Return => {
                    let s = self.span();
                    self.bump();
                    let e = if matches!(self.peek(), Tok::Semi | Tok::RBrace) { None } else { Some(self.parse_expr()?) };
                    self.eat(&Tok::Semi);
                    stmts.push(Stmt::Return(e, Self::span_join(s, self.prev_span())));
                }
                Tok::Break => {
                    let s = self.span();
                    self.bump();
                    let e = if matches!(self.peek(), Tok::Semi | Tok::RBrace) { None } else { Some(self.parse_expr()?) };
                    self.eat(&Tok::Semi);
                    stmts.push(Stmt::Break(e, Self::span_join(s, self.prev_span())));
                }
                Tok::Continue => {
                    let s = self.span();
                    self.bump();
                    self.eat(&Tok::Semi);
                    stmts.push(Stmt::Continue(s));
                }
                _ => {
                    // Statement-position: block-like 식(`if`, `match`, `loop`, `while`, `for`,
                    // `scope`, `unsafe`, `{`)으로 시작하면 binary 확장 없이 primary만 파싱.
                    // (Rust 모델: `if cond { 1 } - 2` 같은 모호함 회피.)
                    let starts_block = matches!(self.peek(),
                        Tok::If | Tok::Match | Tok::Loop | Tok::While | Tok::For
                        | Tok::Scope | Tok::Unsafe | Tok::LBrace);
                    let expr = if starts_block {
                        self.allow_struct(|p| p.parse_primary())?
                    } else {
                        self.allow_struct(|p| p.parse_expr())?
                    };
                    // assignment?
                    let op = match self.peek() {
                        Tok::Eq => Some(AssignOp::Eq),
                        Tok::PlusEq => Some(AssignOp::AddEq),
                        Tok::MinusEq => Some(AssignOp::SubEq),
                        Tok::StarEq => Some(AssignOp::MulEq),
                        Tok::SlashEq => Some(AssignOp::DivEq),
                        Tok::PercentEq => Some(AssignOp::ModEq),
                        _ => None,
                    };
                    if let Some(op) = op {
                        let asp = self.span();
                        self.bump();
                        let rhs = self.parse_expr()?;
                        self.eat(&Tok::Semi);
                        stmts.push(Stmt::Assign { lhs: expr, op, rhs, span: asp });
                    } else if self.eat(&Tok::Semi) {
                        stmts.push(Stmt::Expr(expr));
                    } else if matches!(self.peek(), Tok::RBrace) {
                        trailing = Some(expr);
                        break;
                    } else if is_block_like(&expr) {
                        // expressions that don't need ; in statement position
                        stmts.push(Stmt::Expr(expr));
                    } else {
                        return Err(self.err(format!("expected ';' or '}}' after expression, found {}", self.peek())));
                    }
                }
            }
        }
        self.expect(&Tok::RBrace)?;
        Ok(Block { stmts, trailing, span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_let_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Let)?;
        let mutable = self.eat(&Tok::Mut);
        let pattern = self.parse_pattern()?;
        let ty = if self.eat(&Tok::Colon) { Some(self.parse_type()?) } else { None };
        self.expect(&Tok::Eq)?;
        let value = self.allow_struct(|p| p.parse_expr())?;
        self.eat(&Tok::Semi);
        Ok(Stmt::Let { mutable, pattern, ty, value, span: Self::span_join(start, self.prev_span()) })
    }

    // ─── expressions ─────────────────────────────────────

    fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_pipe()
    }

    fn parse_pipe(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_range()?;
        while matches!(self.peek(), Tok::PipeForward) {
            let op_sp = self.span(); self.bump();
            let rhs = self.parse_range()?;
            // a |> b   ⟶  represented as a Method call when rhs is a path/call form.
            // To keep AST simple, model as a Call where `b` becomes callee and `a` is first arg.
            // This is best-effort sugar handling; semantics finalized in 0.3+.
            let span = Self::span_join(lhs.span, rhs.span);
            let _ = op_sp;
            lhs = Expr {
                kind: Box::new(ExprKind::Call { callee: rhs, args: vec![lhs] }),
                span,
            };
        }
        Ok(lhs)
    }

    fn parse_range(&mut self) -> Result<Expr, Diagnostic> {
        // open-start range:  ..n  or ..=n
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            let sp = self.span();
            let inclusive = matches!(self.peek(), Tok::DotDotEq);
            self.bump();
            let rhs = self.parse_or()?;
            let end = rhs.span;
            return Ok(Expr {
                kind: Box::new(ExprKind::Range { lhs: None, inclusive, rhs: Some(rhs) }),
                span: Self::span_join(sp, end),
            });
        }
        let lhs = self.parse_or()?;
        if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
            let inclusive = matches!(self.peek(), Tok::DotDotEq);
            self.bump();
            // open-end? next token suggests no rhs (e.g. `]`, `)`, `,`, `;`, `{`)
            let has_rhs = !matches!(self.peek(), Tok::RBrace | Tok::RBracket | Tok::RParen | Tok::Comma | Tok::Semi | Tok::LBrace);
            let rhs = if has_rhs { Some(self.parse_or()?) } else { None };
            let end_sp = rhs.as_ref().map(|e| e.span).unwrap_or(self.prev_span());
            return Ok(Expr {
                kind: Box::new(ExprKind::Range { lhs: Some(lhs.clone()), inclusive, rhs }),
                span: Self::span_join(lhs.span, end_sp),
            });
        }
        Ok(lhs)
    }

    fn parse_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek(), Tok::OrOr) {
            self.bump();
            let rhs = self.parse_and()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op: BinOp::Or, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_cmp()?;
        while matches!(self.peek(), Tok::AndAnd) {
            self.bump();
            let rhs = self.parse_cmp()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op: BinOp::And, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, Diagnostic> {
        // Left-assoc chain: `a < b < c`  ⟶  `(a < b) < c` 형태.
        // 0.1에서 의미는 추후 — 일단 파싱은 허용 (Python-style chain 의도지만, 의미 분해는 0.3+).
        let mut lhs = self.parse_bitor()?;
        loop {
            let op = match self.peek() {
                Tok::EqEq => BinOp::Eq, Tok::NotEq => BinOp::Ne,
                Tok::Lt => BinOp::Lt, Tok::Gt => BinOp::Gt,
                Tok::Le => BinOp::Le, Tok::Ge => BinOp::Ge,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_bitor()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    /// Bit OR `|`. Note `|` 토큰은 lambda 시작과 충돌 — 식 시작 위치에서만 lambda.
    fn parse_bitor(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_bitxor()?;
        // |는 패턴/람다와 충돌 위험. 안전하게: lhs 다음 명확한 binary 위치에서만 처리.
        // 단, OrOr (||) 는 별도 처리 — 위 layer에서 잡힘.
        // 0.1: 미지원. 추가 단계에서.
        let _ = &mut lhs;
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> Result<Expr, Diagnostic> {
        // `^` 토큰 없음 — 0.1 미지원.
        self.parse_bitand()
    }

    fn parse_bitand(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_concat()?;
        // 우리는 `&`를 binary 위치에서만 BitAnd로 받음 (unary는 parse_unary가 먼저 처리).
        while matches!(self.peek(), Tok::Amp) {
            // peek next: `&` 다음이 식의 시작 토큰이어야 함 (ident, literal, ( 등). 그렇지 않으면 break.
            // 단순화: 항상 binary로 간주 (parse_concat이 lhs를 모두 소비한 후라면 다음 &는 binary).
            self.bump();
            let rhs = self.parse_concat()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op: BinOp::BitAnd, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    fn parse_concat(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_add()?;
        while matches!(self.peek(), Tok::PlusPlus) {
            self.bump();
            let rhs = self.parse_add()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op: BinOp::Concat, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add, Tok::Minus => BinOp::Sub, _ => break,
            };
            self.bump();
            let rhs = self.parse_mul()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul, Tok::Slash => BinOp::Div, Tok::Percent => BinOp::Mod, _ => break,
            };
            self.bump();
            let rhs = self.parse_unary()?;
            let span = Self::span_join(lhs.span, rhs.span);
            lhs = Expr { kind: Box::new(ExprKind::Binary { op, lhs, rhs }), span };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        let op = match self.peek() {
            Tok::Bang => Some(UnOp::Not),
            Tok::Minus => Some(UnOp::Neg),
            Tok::Star => Some(UnOp::Deref),
            Tok::Amp => Some(UnOp::RefShared),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let op = if matches!(op, UnOp::RefShared) && self.eat(&Tok::Mut) { UnOp::RefMut } else { op };
            let expr = self.parse_unary()?;
            let span = Self::span_join(start, expr.span);
            return Ok(Expr { kind: Box::new(ExprKind::Unary { op, expr }), span });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Tok::LParen => {
                    self.bump();
                    let args = self.parse_call_args()?;
                    self.expect(&Tok::RParen)?;
                    let span = Self::span_join(expr.span, self.prev_span());
                    // Determine if this should be a method call (receiver.method)
                    if let ExprKind::Field { receiver, name } = *expr.kind {
                        expr = Expr {
                            kind: Box::new(ExprKind::Method { receiver, name, args }),
                            span,
                        };
                    } else {
                        expr = Expr { kind: Box::new(ExprKind::Call { callee: expr, args }), span };
                    }
                }
                Tok::Dot => {
                    self.bump();
                    if matches!(self.peek(), Tok::Await) {
                        self.bump();
                        let span = Self::span_join(expr.span, self.prev_span());
                        expr = Expr { kind: Box::new(ExprKind::Await(expr)), span };
                    } else {
                        let (name, _) = self.expect_ident()?;
                        let span = Self::span_join(expr.span, self.prev_span());
                        expr = Expr { kind: Box::new(ExprKind::Field { receiver: expr, name }), span };
                    }
                }
                Tok::LBracket => {
                    self.bump();
                    let idx = self.parse_expr()?;
                    self.expect(&Tok::RBracket)?;
                    let span = Self::span_join(expr.span, self.prev_span());
                    expr = Expr { kind: Box::new(ExprKind::Index { receiver: expr, idx }), span };
                }
                Tok::Question => {
                    self.bump();
                    let span = Self::span_join(expr.span, self.prev_span());
                    expr = Expr { kind: Box::new(ExprKind::Try(expr)), span };
                }
                Tok::As => {
                    self.bump();
                    let ty = self.parse_type()?;
                    let span = Self::span_join(expr.span, self.prev_span());
                    expr = Expr { kind: Box::new(ExprKind::Cast { expr, ty }), span };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, Diagnostic> {
        let mut out = Vec::new();
        if matches!(self.peek(), Tok::RParen) { return Ok(out); }
        loop {
            // named arg form `name = expr` is treated as a sugar; we parse as Assign-like
            // To keep AST simple, accept it as just an expression: lower it to Binary-like? No —
            // we'll represent named args as ordinary expressions for 0.1 (like `name`, `expr`).
            // For now, swallow `ident =` prefix and ignore the name.
            if matches!(self.peek(), Tok::Ident(_)) && matches!(self.peek_n(1), Some(Tok::Eq)) {
                let _ = self.expect_ident()?;
                self.expect(&Tok::Eq)?;
            }
            out.push(self.parse_expr()?);
            if !self.eat(&Tok::Comma) { break; }
            if matches!(self.peek(), Tok::RParen) { break; }
        }
        Ok(out)
    }

    fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Int(n) => { self.bump(); Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Int(n))), span: start }) }
            Tok::Float(x) => { self.bump(); Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Float(x))), span: start }) }
            Tok::Str(s) => { self.bump(); Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Str(s))), span: start }) }
            Tok::Char(c) => { self.bump(); Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Char(c))), span: start }) }
            Tok::True => { self.bump(); Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Bool(true))), span: start }) }
            Tok::False => { self.bump(); Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Bool(false))), span: start }) }
            Tok::SelfKw => {
                self.bump();
                Ok(Expr { kind: Box::new(ExprKind::Path(vec!["self".into()])), span: start })
            }
            Tok::LParen => {
                self.bump();
                if self.eat(&Tok::RParen) {
                    return Ok(Expr { kind: Box::new(ExprKind::Lit(Lit::Unit)), span: Self::span_join(start, self.prev_span()) });
                }
                let first = self.allow_struct(|p| p.parse_expr())?;
                if self.eat(&Tok::Comma) {
                    let mut items = vec![first];
                    if !matches!(self.peek(), Tok::RParen) {
                        items.push(self.parse_expr()?);
                        while self.eat(&Tok::Comma) {
                            if matches!(self.peek(), Tok::RParen) { break; }
                            items.push(self.parse_expr()?);
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    return Ok(Expr { kind: Box::new(ExprKind::Tuple(items)), span: Self::span_join(start, self.prev_span()) });
                }
                self.expect(&Tok::RParen)?;
                Ok(Expr { span: Self::span_join(start, self.prev_span()), ..first })
            }
            Tok::LBracket => {
                self.bump();
                let mut items = Vec::new();
                if !matches!(self.peek(), Tok::RBracket) {
                    items.push(self.parse_expr()?);
                    while self.eat(&Tok::Comma) {
                        if matches!(self.peek(), Tok::RBracket) { break; }
                        items.push(self.parse_expr()?);
                    }
                }
                self.expect(&Tok::RBracket)?;
                Ok(Expr { kind: Box::new(ExprKind::Array(items)), span: Self::span_join(start, self.prev_span()) })
            }
            Tok::LBrace => {
                let block = self.parse_block()?;
                let span = block.span;
                Ok(Expr { kind: Box::new(ExprKind::Block(block)), span })
            }
            Tok::If => self.parse_if(),
            Tok::Match => self.parse_match(),
            Tok::For => self.parse_for(),
            Tok::While => self.parse_while(),
            Tok::Loop => self.parse_loop(),
            Tok::Scope => self.parse_scope(),
            Tok::Unsafe => {
                self.bump();
                let block = self.parse_block()?;
                let span = Self::span_join(start, block.span);
                Ok(Expr { kind: Box::new(ExprKind::Unsafe(block)), span })
            }
            Tok::Fn => self.parse_fn_lambda(),
            Tok::Pipe => self.parse_piped_lambda(),
            Tok::OrOr => self.parse_empty_piped_lambda(),  // || expr
            Tok::Async => {
                // async block: `async { ... }` 또는 `async <expr>` (move 없음)
                let start = self.span();
                self.bump();
                if matches!(self.peek(), Tok::LBrace) {
                    let block = self.parse_block()?;
                    let span = Self::span_join(start, block.span);
                    Ok(Expr { kind: Box::new(ExprKind::AsyncBlock(block)), span })
                } else {
                    Err(self.err("expected '{' after 'async' in expression"))
                }
            }
            Tok::Return => {
                let start = self.span();
                self.bump();
                let val = if matches!(self.peek(),
                    Tok::Semi | Tok::RBrace | Tok::RParen | Tok::RBracket | Tok::Comma | Tok::Eof)
                {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                let span = Self::span_join(start, self.prev_span());
                Ok(Expr { kind: Box::new(ExprKind::Return(val)), span })
            }
            Tok::Break => {
                let start = self.span();
                self.bump();
                let val = if matches!(self.peek(),
                    Tok::Semi | Tok::RBrace | Tok::RParen | Tok::RBracket | Tok::Comma | Tok::Eof)
                {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                let span = Self::span_join(start, self.prev_span());
                Ok(Expr { kind: Box::new(ExprKind::BreakExpr(val)), span })
            }
            Tok::Continue => {
                let start = self.span();
                self.bump();
                Ok(Expr { kind: Box::new(ExprKind::ContinueExpr), span: start })
            }
            Tok::Ident(_) => self.parse_path_or_record(),
            other => Err(self.err(format!("unexpected token in expression: {other}"))),
        }
    }

    fn parse_path_or_record(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        let path = self.parse_dotted_path()?;
        // Optional turbofish-style generic args ::[T,T]
        if matches!(self.peek(), Tok::ColonColon) && matches!(self.peek_n(1), Some(Tok::LBracket)) {
            self.bump(); self.bump();
            // parse type list, discard for 0.1
            if !matches!(self.peek(), Tok::RBracket) {
                let _ = self.parse_type()?;
                while self.eat(&Tok::Comma) {
                    if matches!(self.peek(), Tok::RBracket) { break; }
                    let _ = self.parse_type()?;
                }
            }
            self.expect(&Tok::RBracket)?;
        }
        // Record literal `Foo { ... }` if not in `no_struct_lit` and looks like one
        if !self.no_struct_lit && self.looks_like_record_init() {
            self.bump(); // {
            let mut fields = Vec::new();
            let mut spread = None;
            loop {
                if matches!(self.peek(), Tok::RBrace) { break; }
                if self.eat(&Tok::DotDot) { spread = Some(self.parse_expr()?); break; }
                let (name, _) = self.expect_ident()?;
                if self.eat(&Tok::Colon) {
                    let value = self.parse_expr()?;
                    fields.push(RecordFieldInit::Named { name, value });
                } else {
                    fields.push(RecordFieldInit::Shorthand(name));
                }
                if !self.eat(&Tok::Comma) { break; }
            }
            self.expect(&Tok::RBrace)?;
            return Ok(Expr {
                kind: Box::new(ExprKind::Record { path, fields, spread }),
                span: Self::span_join(start, self.prev_span()),
            });
        }
        Ok(Expr { kind: Box::new(ExprKind::Path(path)), span: Self::span_join(start, self.prev_span()) })
    }

    fn looks_like_record_init(&self) -> bool {
        if !matches!(self.peek(), Tok::LBrace) { return false; }
        // Heuristic: look ahead for `ident :` or `..` or `ident ,` or `}` after `{`
        let n1 = self.peek_n(1);
        let n2 = self.peek_n(2);
        match (n1, n2) {
            (Some(Tok::RBrace), _) => true,
            (Some(Tok::DotDot), _) => true,
            (Some(Tok::Ident(_)), Some(Tok::Colon)) => true,
            (Some(Tok::Ident(_)), Some(Tok::Comma)) => true,
            (Some(Tok::Ident(_)), Some(Tok::RBrace)) => true,
            _ => false,
        }
    }

    fn parse_if(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::If)?;
        let cond = if self.eat(&Tok::Let) {
            let pattern = self.parse_pattern()?;
            self.expect(&Tok::Eq)?;
            let value = Box::new(self.with_no_struct(|p| p.parse_expr())?);
            IfCond::Let { pattern, value }
        } else {
            IfCond::Expr(Box::new(self.with_no_struct(|p| p.parse_expr())?))
        };
        let then = self.parse_block()?;
        let else_ = if self.eat(&Tok::Else) {
            if matches!(self.peek(), Tok::If) {
                Some(ElseBranch::If(Box::new(self.parse_if()?)))
            } else {
                Some(ElseBranch::Block(self.parse_block()?))
            }
        } else { None };
        Ok(Expr {
            kind: Box::new(ExprKind::If { cond, then, else_ }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_match(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Match)?;
        let scrutinee = self.with_no_struct(|p| p.parse_expr())?;
        self.expect(&Tok::LBrace)?;
        let mut arms = Vec::new();
        while !matches!(self.peek(), Tok::RBrace) {
            let astart = self.span();
            let pattern = self.parse_pattern()?;
            let guard = if self.eat(&Tok::If) { Some(self.with_no_struct(|p| p.parse_expr())?) } else { None };
            self.expect(&Tok::FatArrow)?;
            let body = if matches!(self.peek(), Tok::LBrace) {
                let b = self.parse_block()?; let span = b.span;
                Expr { kind: Box::new(ExprKind::Block(b)), span }
            } else {
                let e = self.parse_expr()?;
                self.eat(&Tok::Comma);
                e
            };
            arms.push(MatchArm { pattern, guard, body, span: Self::span_join(astart, self.prev_span()) });
        }
        self.expect(&Tok::RBrace)?;
        Ok(Expr {
            kind: Box::new(ExprKind::Match { scrutinee, arms }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_for(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::For)?;
        let pattern = self.parse_pattern()?;
        self.expect(&Tok::In)?;
        let iter = self.with_no_struct(|p| p.parse_expr())?;
        let body = self.parse_block()?;
        Ok(Expr {
            kind: Box::new(ExprKind::For { pattern, iter, body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_while(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::While)?;
        let cond = if self.eat(&Tok::Let) {
            let pattern = self.parse_pattern()?;
            self.expect(&Tok::Eq)?;
            let value = Box::new(self.with_no_struct(|p| p.parse_expr())?);
            WhileCond::Let { pattern, value }
        } else {
            WhileCond::Expr(Box::new(self.with_no_struct(|p| p.parse_expr())?))
        };
        let body = self.parse_block()?;
        Ok(Expr {
            kind: Box::new(ExprKind::While { cond, body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_loop(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Loop)?;
        let mut clauses = Vec::new();
        loop {
            match self.peek() {
                Tok::Requires => { self.bump(); clauses.push(FnClause::Requires(self.with_no_struct(|p| p.parse_expr())?)); }
                Tok::Ensures => { self.bump(); clauses.push(FnClause::Ensures { result_bind: None, cond: self.with_no_struct(|p| p.parse_expr())? }); }
                Tok::Invariant => { self.bump(); clauses.push(FnClause::Invariant(self.with_no_struct(|p| p.parse_expr())?)); }
                _ => break,
            }
        }
        let body = self.parse_block()?;
        Ok(Expr {
            kind: Box::new(ExprKind::Loop { clauses, body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_scope(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Scope)?;
        self.expect(&Tok::LBrace)?;
        let (binder, _) = self.expect_ident()?;
        self.expect(&Tok::FatArrow)?;
        // body is an inline block of statements until }
        let body_start = self.span();
        let mut stmts = Vec::new();
        let mut trailing = None;
        while !matches!(self.peek(), Tok::RBrace) {
            // Reuse block-style parsing by manually walking until `}`
            let expr = self.allow_struct(|p| p.parse_expr())?;
            if self.eat(&Tok::Semi) {
                stmts.push(Stmt::Expr(expr));
            } else if matches!(self.peek(), Tok::RBrace) {
                trailing = Some(expr);
                break;
            } else if is_block_like(&expr) {
                stmts.push(Stmt::Expr(expr));
            } else {
                return Err(self.err(format!("expected ';' or '}}' in scope body, found {}", self.peek())));
            }
        }
        let body_end = self.span();
        self.expect(&Tok::RBrace)?;
        let body = Block { stmts, trailing, span: Self::span_join(body_start, body_end) };
        Ok(Expr {
            kind: Box::new(ExprKind::Scope { binder, body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_fn_lambda(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Fn)?;
        self.expect(&Tok::LParen)?;
        let mut params = Vec::new();
        if !matches!(self.peek(), Tok::RParen) {
            loop {
                let (name, _) = self.expect_ident()?;
                let ty = if self.eat(&Tok::Colon) { Some(self.parse_type()?) } else { None };
                params.push(LambdaParam { name, ty });
                if !self.eat(&Tok::Comma) { break; }
                if matches!(self.peek(), Tok::RParen) { break; }
            }
        }
        self.expect(&Tok::RParen)?;
        let ret = if self.eat(&Tok::Arrow) { Some(self.parse_type()?) } else { None };
        self.expect(&Tok::Eq)?;
        let body = Box::new(self.parse_expr()?);
        Ok(Expr {
            kind: Box::new(ExprKind::Lambda { params, ret, body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_piped_lambda(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.span();
        self.expect(&Tok::Pipe)?;
        let mut params = Vec::new();
        if !matches!(self.peek(), Tok::Pipe) {
            let (n, _) = self.expect_ident()?;
            params.push(n);
            while self.eat(&Tok::Comma) {
                if matches!(self.peek(), Tok::Pipe) { break; }
                let (n, _) = self.expect_ident()?;
                params.push(n);
            }
        }
        self.expect(&Tok::Pipe)?;
        let body = Box::new(self.parse_expr()?);
        Ok(Expr {
            kind: Box::new(ExprKind::PipedLambda { params, body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    fn parse_empty_piped_lambda(&mut self) -> Result<Expr, Diagnostic> {
        // `||` at primary position = lambda with no params
        let start = self.span();
        self.expect(&Tok::OrOr)?;
        let body = Box::new(self.parse_expr()?);
        Ok(Expr {
            kind: Box::new(ExprKind::PipedLambda { params: Vec::new(), body }),
            span: Self::span_join(start, self.prev_span()),
        })
    }

    // ─── patterns ────────────────────────────────────────

    fn parse_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        let first = self.parse_unit_pattern()?;
        if !matches!(self.peek(), Tok::Pipe) { return Ok(first); }
        let start = first.span;
        let mut alts = vec![first];
        while self.eat(&Tok::Pipe) { alts.push(self.parse_unit_pattern()?); }
        Ok(Pattern { kind: Box::new(PatKind::Or(alts)), span: Self::span_join(start, self.prev_span()) })
    }

    fn parse_unit_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Ident(s) if s == "_" => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Wild), span: start }) }
            Tok::Int(n) => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Lit(Lit::Int(n))), span: start }) }
            Tok::Float(x) => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Lit(Lit::Float(x))), span: start }) }
            Tok::Str(s) => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Lit(Lit::Str(s))), span: start }) }
            Tok::Char(c) => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Lit(Lit::Char(c))), span: start }) }
            Tok::True => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Lit(Lit::Bool(true))), span: start }) }
            Tok::False => { self.bump(); Ok(Pattern { kind: Box::new(PatKind::Lit(Lit::Bool(false))), span: start }) }
            Tok::Amp => {
                self.bump();
                let mutable = self.eat(&Tok::Mut);
                let inner = Box::new(self.parse_unit_pattern()?);
                Ok(Pattern { kind: Box::new(PatKind::Ref { mutable, inner }), span: Self::span_join(start, self.prev_span()) })
            }
            Tok::LParen => {
                self.bump();
                if self.eat(&Tok::RParen) {
                    return Ok(Pattern { kind: Box::new(PatKind::Tuple(Vec::new())), span: Self::span_join(start, self.prev_span()) });
                }
                let mut items = vec![self.parse_pattern()?];
                while self.eat(&Tok::Comma) {
                    if matches!(self.peek(), Tok::RParen) { break; }
                    items.push(self.parse_pattern()?);
                }
                self.expect(&Tok::RParen)?;
                if items.len() == 1 {
                    let mut p = items.pop().unwrap();
                    p.span = Self::span_join(start, self.prev_span());
                    Ok(p)
                } else {
                    Ok(Pattern { kind: Box::new(PatKind::Tuple(items)), span: Self::span_join(start, self.prev_span()) })
                }
            }
            Tok::LBracket => {
                self.bump();
                let mut items = Vec::new();
                if !matches!(self.peek(), Tok::RBracket) {
                    items.push(self.parse_pattern()?);
                    while self.eat(&Tok::Comma) {
                        if matches!(self.peek(), Tok::RBracket) { break; }
                        items.push(self.parse_pattern()?);
                    }
                }
                self.expect(&Tok::RBracket)?;
                Ok(Pattern { kind: Box::new(PatKind::Array(items)), span: Self::span_join(start, self.prev_span()) })
            }
            Tok::Ident(_) => {
                let path = self.parse_dotted_path()?;
                // followed by `(...)` — tuple ctor
                if self.eat(&Tok::LParen) {
                    let mut items = Vec::new();
                    if !matches!(self.peek(), Tok::RParen) {
                        items.push(self.parse_pattern()?);
                        while self.eat(&Tok::Comma) {
                            if matches!(self.peek(), Tok::RParen) { break; }
                            items.push(self.parse_pattern()?);
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    return Ok(Pattern {
                        kind: Box::new(PatKind::TupleCtor { path, args: items }),
                        span: Self::span_join(start, self.prev_span()),
                    });
                }
                // followed by `{...}` — record ctor
                if self.eat(&Tok::LBrace) {
                    let mut fields = Vec::new();
                    let mut rest = false;
                    loop {
                        if matches!(self.peek(), Tok::RBrace) { break; }
                        if self.eat(&Tok::DotDot) { rest = true; break; }
                        let (name, _) = self.expect_ident()?;
                        let pattern = if self.eat(&Tok::Colon) { Some(self.parse_pattern()?) } else { None };
                        fields.push(FieldPattern { name, pattern });
                        if !self.eat(&Tok::Comma) { break; }
                    }
                    self.expect(&Tok::RBrace)?;
                    return Ok(Pattern {
                        kind: Box::new(PatKind::RecordCtor { path, fields, rest }),
                        span: Self::span_join(start, self.prev_span()),
                    });
                }
                // Plain ident (binding) or path with multiple segments (constructor)
                if path.len() == 1 {
                    Ok(Pattern { kind: Box::new(PatKind::Ident(path.into_iter().next().unwrap())), span: Self::span_join(start, self.prev_span()) })
                } else {
                    Ok(Pattern { kind: Box::new(PatKind::Path { path }), span: Self::span_join(start, self.prev_span()) })
                }
            }
            other => Err(self.err_at(format!("unexpected token in pattern: {other}"), start)),
        }
    }
}

fn is_block_like(e: &Expr) -> bool {
    matches!(*e.kind,
        ExprKind::Block(_)
        | ExprKind::If { .. }
        | ExprKind::Match { .. }
        | ExprKind::For { .. }
        | ExprKind::While { .. }
        | ExprKind::Loop { .. }
        | ExprKind::Scope { .. }
        | ExprKind::Unsafe(_)
    )
}


// ─── tests ──────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(src: &str) -> Module {
        match parse(src) {
            Ok(m) => m,
            Err(e) => panic!("parse failed: {e}\nsrc:\n{src}"),
        }
    }

    fn parse_err(src: &str) -> Diagnostic {
        match parse(src) {
            Ok(_) => panic!("expected parse error, got success\nsrc:\n{src}"),
            Err(e) => e,
        }
    }

    #[test]
    fn empty_file() {
        let m = parse_ok("");
        assert!(m.items.is_empty());
    }

    #[test]
    fn hello_world() {
        let src = r#"
        import std.io
        fn main() !{io} {
            io.println("Hello, Aria")
        }
        "#;
        let m = parse_ok(src);
        assert_eq!(m.items.len(), 2);
    }

    #[test]
    fn fn_with_eq_body() {
        let src = "fn add(a: Int, b: Int) -> Int = a + b";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        assert_eq!(f.name, "add");
        assert_eq!(f.params.len(), 2);
        assert!(matches!(f.body, FnBody::Expr(_)));
    }

    #[test]
    fn fn_with_clauses() {
        let src = r#"
        fn fib(n: Int) -> Int
          requires n >= 0
          ensures r => r >= 0
        {
          if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
        }
        "#;
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        assert_eq!(f.clauses.len(), 2);
        assert!(matches!(&f.clauses[0], FnClause::Requires(_)));
        match &f.clauses[1] {
            FnClause::Ensures { result_bind, .. } => assert_eq!(result_bind.as_deref(), Some("r")),
            _ => panic!(),
        }
    }

    #[test]
    fn for_with_range() {
        let src = r#"
        fn print_fibs(upto: Int) !{io}
          requires upto >= 0
        {
          for i in 0..upto {
            io.println(fib(i).show())
          }
        }
        "#;
        parse_ok(src);
    }

    #[test]
    fn type_decl_sum() {
        let src = r#"
        type Shape =
          | Circle { r: Float }
          | Rect { w: Float, h: Float }
          | Tri (Float, Float, Float)
        "#;
        let m = parse_ok(src);
        let Item::Type(t) = &m.items[0] else { panic!() };
        let TypeDef::Sum(vs) = &t.def else { panic!() };
        assert_eq!(vs.len(), 3);
    }

    #[test]
    fn match_basic() {
        let src = r#"
        fn area(s: Shape) -> Float =
          match s {
            Circle { r } => r * r,
            Rect { w, h } => w * h,
            _ => 0.0
          }
        "#;
        parse_ok(src);
    }

    #[test]
    fn annotations_on_fn() {
        let src = r#"
        @gc
        async fn fetch_all(urls: [Url]) -> Result[Body, IoErr] !{io, async, alloc} {
            urls
        }
        "#;
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        assert!(f.is_async);
        assert_eq!(f.annotations.len(), 1);
        assert_eq!(f.annotations[0].name, "gc");
        assert!(f.effects.is_some());
    }

    #[test]
    fn arena_annotation_with_args() {
        let src = "@arena(req) fn x() {}";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        assert_eq!(f.annotations[0].name, "arena");
        assert_eq!(f.annotations[0].args.len(), 1);
    }

    #[test]
    fn extern_block() {
        let src = r#"
        extern "C" {
            fn malloc(size: USize) -> *mut U8 !{unsafe, alloc}
            fn free(ptr: *mut U8) !{unsafe}
        }
        "#;
        let m = parse_ok(src);
        let Item::Extern(e) = &m.items[0] else { panic!() };
        assert_eq!(e.abi, "C");
        assert_eq!(e.fns.len(), 2);
    }

    #[test]
    fn unsafe_block_in_fn() {
        let src = r#"
        fn isr() !{unsafe} {
            unsafe {
                let byte = read_volatile(UART_DATA)
                RX_BUFFER.push(byte)
            }
        }
        "#;
        parse_ok(src);
    }

    #[test]
    fn lambda_piped() {
        let src = "fn main() { xs.map(|x| x * 2).filter(|x| x > 0) }";
        parse_ok(src);
    }

    #[test]
    fn record_literal_in_value_pos() {
        let src = "fn x() -> Foo { Foo { a: 1, b: 2 } }";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let FnBody::Block(b) = &f.body else { panic!() };
        let trailing = b.trailing.as_ref().unwrap();
        assert!(matches!(*trailing.kind, ExprKind::Record { .. }));
    }

    #[test]
    fn no_struct_lit_in_if_cond() {
        // `if Foo { ... }` should treat `{...}` as the then-block, not record literal of Foo.
        let src = "fn x() { if Foo { 1 } else { 2 } }";
        parse_ok(src);
    }

    #[test]
    fn while_let_pattern() {
        let src = r#"
        fn x() {
            while let Some(v) = next() {
                v
            }
        }
        "#;
        parse_ok(src);
    }

    #[test]
    fn scope_expr() {
        let src = r#"
        fn x() {
            scope { s =>
                s.spawn(go());
                s.spawn(go())
            }
        }
        "#;
        parse_ok(src);
    }

    #[test]
    fn loop_with_invariant() {
        let src = r#"
        fn x() {
          loop
            invariant lo <= hi
          {
            break
          }
        }
        "#;
        parse_ok(src);
    }

    #[test]
    fn import_list_form() {
        let src = "import std.{io, fs, net}";
        let m = parse_ok(src);
        let Item::Import(i) = &m.items[0] else { panic!() };
        assert_eq!(i.path, vec!["std"]);
        assert_eq!(i.list, vec!["io", "fs", "net"]);
    }

    #[test]
    fn parse_error_has_span() {
        let e = parse_err("fn ()");
        assert_eq!(e.kind, DiagKind::ParseError);
    }

    #[test]
    fn ptr_types() {
        let src = "static X: *mut U8 = unsafe_init() as *mut U8";
        // Not actually valid semantically (cast in const init), but should parse
        parse_ok(src);
    }

    #[test]
    fn turbofish_generic_call() {
        let src = "fn x() { let v = Vec::[Int].new() }";
        parse_ok(src);
    }

    #[test]
    fn try_operator() {
        let src = "fn x() -> Result[Int, E] { let v = some_call()?; Ok(v) }";
        parse_ok(src);
    }

    // ─── new edge-case tests ────────────────────────────────

    #[test]
    fn operator_precedence_mixed() {
        // 1 + 2 * 3 - 4 / 2 should parse as ((1 + (2*3)) - (4/2)) = 6
        // We verify structure: Sub at top, lhs is Add, rhs is Div.
        let src = "fn x() -> Int = 1 + 2 * 3 - 4 / 2";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let FnBody::Expr(e) = &f.body else { panic!() };
        // Top-level op must be Sub.
        match &*e.kind {
            ExprKind::Binary { op: BinOp::Sub, lhs, rhs } => {
                // lhs must be Add
                assert!(matches!(*lhs.kind, ExprKind::Binary { op: BinOp::Add, .. }),
                    "expected Add on lhs of Sub");
                // rhs must be Div
                assert!(matches!(*rhs.kind, ExprKind::Binary { op: BinOp::Div, .. }),
                    "expected Div on rhs of Sub");
            }
            other => panic!("expected Sub at top, got {:?}", other),
        }
    }

    #[test]
    fn subtraction_is_left_associative() {
        // 5 - 3 - 1 must parse as (5-3)-1 (left-assoc), not 5-(3-1).
        // We verify: top is Sub, lhs is also Sub, rhs is Int(1).
        let src = "fn x() -> Int = 5 - 3 - 1";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let FnBody::Expr(e) = &f.body else { panic!() };
        match &*e.kind {
            ExprKind::Binary { op: BinOp::Sub, lhs, rhs } => {
                assert!(matches!(*lhs.kind, ExprKind::Binary { op: BinOp::Sub, .. }),
                    "lhs of outer Sub must itself be Sub (left-assoc)");
                assert!(matches!(*rhs.kind, ExprKind::Lit(Lit::Int(1))),
                    "rhs of outer Sub must be Int(1)");
            }
            other => panic!("expected Sub at top, got {:?}", other),
        }
    }

    #[test]
    fn if_else_if_else_chain() {
        let src = r#"
        fn classify(n: Int) -> Int {
            if n < 0 { -1 }
            else if n == 0 { 0 }
            else if n < 10 { 1 }
            else { 2 }
        }
        "#;
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let FnBody::Block(b) = &f.body else { panic!() };
        let trailing = b.trailing.as_ref().expect("trailing expr");
        // Top-level is an If with an else-if chain.
        match &*trailing.kind {
            ExprKind::If { else_: Some(ElseBranch::If(_)), .. } => {}
            other => panic!("expected else-if chain, got {:?}", other),
        }
    }

    #[test]
    fn deeply_nested_parens() {
        // ((((((42)))))) should parse to Int(42).
        let src = "fn x() -> Int = ((((((42))))))";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let FnBody::Expr(e) = &f.body else { panic!() };
        assert!(matches!(*e.kind, ExprKind::Lit(Lit::Int(42))));
    }

    #[test]
    fn trailing_comma_in_fn_params() {
        // Trailing comma in the param list is accepted.
        let src = "fn add(a: Int, b: Int,) -> Int = a + b";
        parse_ok(src);
    }

    #[test]
    fn trailing_comma_in_call_args() {
        let src = "fn x() { foo(1, 2, 3,) }";
        parse_ok(src);
    }

    #[test]
    fn trailing_comma_in_tuple() {
        let src = "fn x() { let t = (1, 2, 3,) }";
        parse_ok(src);
    }

    #[test]
    fn comment_inside_expression() {
        // A block comment in the middle of an expression should be valid trivia.
        let src = "fn x() -> Int = 1 /* mid */ + /* other */ 2";
        let m = parse_ok(src);
        let Item::Fn(f) = &m.items[0] else { panic!() };
        let FnBody::Expr(e) = &f.body else { panic!() };
        assert!(matches!(*e.kind, ExprKind::Binary { op: BinOp::Add, .. }));
    }

    #[test]
    fn eof_mid_fn_decl_is_error() {
        // Cutting off after the opening paren should give a parse error.
        let e = parse_err("fn add(");
        assert_eq!(e.kind, DiagKind::ParseError);
        // Span must not be zero-zero (i.e., diagnostic carries position info).
        assert!(e.span.line > 0 || e.span.col > 0, "span should not be empty");
    }

    #[test]
    fn eof_mid_block_is_error() {
        let e = parse_err("fn x() { let v = 1 + ");
        assert_eq!(e.kind, DiagKind::ParseError);
    }

    #[test]
    fn missing_closing_brace_is_error() {
        let e = parse_err("fn x() { let v = 1");
        assert_eq!(e.kind, DiagKind::ParseError);
    }
}
