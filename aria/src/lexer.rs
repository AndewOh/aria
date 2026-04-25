//! Lexer for Aria 0.1.
//!
//! Produces a stream of (Token, Span) pairs. Hand-rolled, zero deps.
//! Supports the full grammar.ebnf token set, including effect set syntax `!{ ... }`,
//! annotations `@ident` / `@ident(...)`, attributes `#[...]`, and string/numeric literals.

use crate::diag::{Diagnostic, DiagKind, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    // Literals
    Int(i64),
    Float(f64),
    Str(String),
    Char(char),
    True,
    False,
    Unit, // ()  — synthesized at parse time, lexer emits LParen RParen

    // Identifier / keyword family
    Ident(String),
    Annotation(String), // @ident (without args; args are parsed as a call)

    // Keywords
    Fn, Let, Mut, Const, Static, Type, Trait, Impl,
    If, Else, Match, For, In, While, Loop, Scope,
    Return, Break, Continue,
    SelfKw, // self
    Import, From, Module, Pub,
    Extern, Unsafe, Async, Await,
    Requires, Ensures, Invariant,
    As, Where,

    // Punctuation
    LBrace, RBrace,        // { }
    LBracket, RBracket,    // [ ]
    LParen, RParen,        // ( )
    Comma, Semi, Colon, ColonColon, Dot, DotDot, DotDotEq,
    Question, FatArrow, Arrow, Pipe, Amp, Star,
    Hash, HashLBracket,    // # , #[
    Bang,                  // ! (also begins effect set when followed by {)

    // Operators
    Eq, EqEq, NotEq, Lt, Gt, Le, Ge,
    Plus, Minus, Slash, Percent, PlusPlus,
    AndAnd, OrOr,
    PlusEq, MinusEq, StarEq, SlashEq, PercentEq,
    PipePipe,              // not used distinctly from OrOr; reserved
    PipeForward,           // |>

    // End of file
    Eof,
}

impl std::fmt::Display for Tok {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Tok::*;
        match self {
            Int(n) => write!(f, "int({n})"),
            Float(x) => write!(f, "float({x})"),
            Str(s) => write!(f, "str({s:?})"),
            Char(c) => write!(f, "char({c:?})"),
            True => f.write_str("true"),
            False => f.write_str("false"),
            Unit => f.write_str("()"),
            Ident(s) => write!(f, "ident({s})"),
            Annotation(s) => write!(f, "@{s}"),
            Fn => f.write_str("fn"), Let => f.write_str("let"), Mut => f.write_str("mut"),
            Const => f.write_str("const"), Static => f.write_str("static"),
            Type => f.write_str("type"), Trait => f.write_str("trait"), Impl => f.write_str("impl"),
            If => f.write_str("if"), Else => f.write_str("else"), Match => f.write_str("match"),
            For => f.write_str("for"), In => f.write_str("in"), While => f.write_str("while"),
            Loop => f.write_str("loop"), Scope => f.write_str("scope"),
            Return => f.write_str("return"), Break => f.write_str("break"),
            Continue => f.write_str("continue"),
            SelfKw => f.write_str("self"),
            Import => f.write_str("import"), From => f.write_str("from"),
            Module => f.write_str("module"), Pub => f.write_str("pub"),
            Extern => f.write_str("extern"), Unsafe => f.write_str("unsafe"),
            Async => f.write_str("async"), Await => f.write_str("await"),
            Requires => f.write_str("requires"), Ensures => f.write_str("ensures"),
            Invariant => f.write_str("invariant"),
            As => f.write_str("as"), Where => f.write_str("where"),
            LBrace => f.write_str("{{"), RBrace => f.write_str("}}"),
            LBracket => f.write_str("["), RBracket => f.write_str("]"),
            LParen => f.write_str("("), RParen => f.write_str(")"),
            Comma => f.write_str(","), Semi => f.write_str(";"),
            Colon => f.write_str(":"), ColonColon => f.write_str("::"),
            Dot => f.write_str("."), DotDot => f.write_str(".."),
            DotDotEq => f.write_str("..="),
            Question => f.write_str("?"), FatArrow => f.write_str("=>"),
            Arrow => f.write_str("->"), Pipe => f.write_str("|"),
            Amp => f.write_str("&"), Star => f.write_str("*"),
            Hash => f.write_str("#"), HashLBracket => f.write_str("#["),
            Bang => f.write_str("!"),
            Eq => f.write_str("="), EqEq => f.write_str("=="), NotEq => f.write_str("!="),
            Lt => f.write_str("<"), Gt => f.write_str(">"),
            Le => f.write_str("<="), Ge => f.write_str(">="),
            Plus => f.write_str("+"), Minus => f.write_str("-"),
            Slash => f.write_str("/"), Percent => f.write_str("%"),
            PlusPlus => f.write_str("++"),
            AndAnd => f.write_str("&&"), OrOr => f.write_str("||"),
            PlusEq => f.write_str("+="), MinusEq => f.write_str("-="),
            StarEq => f.write_str("*="), SlashEq => f.write_str("/="),
            PercentEq => f.write_str("%="),
            PipePipe => f.write_str("||"),
            PipeForward => f.write_str("|>"),
            Eof => f.write_str("<eof>"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Spanned {
    pub tok: Tok,
    pub span: Span,
}

pub fn lex(src: &str) -> Result<Vec<Spanned>, Diagnostic> {
    let mut lx = Lexer::new(src);
    let mut out = Vec::new();
    loop {
        let t = lx.next_tok()?;
        let is_eof = matches!(t.tok, Tok::Eof);
        out.push(t);
        if is_eof { break; }
    }
    Ok(out)
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self { src: src.as_bytes(), pos: 0, line: 1, col: 1 }
    }

    fn peek(&self, off: usize) -> Option<u8> {
        self.src.get(self.pos + off).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.peek(0)?;
        self.pos += 1;
        if c == b'\n' { self.line += 1; self.col = 1; } else { self.col += 1; }
        Some(c)
    }

    fn span_from(&self, start: usize, sl: u32, sc: u32) -> Span {
        Span::new(start, self.pos, sl, sc)
    }

    fn err(&self, msg: impl Into<String>, span: Span) -> Diagnostic {
        Diagnostic::new(DiagKind::LexError, msg, span)
    }

    fn skip_trivia(&mut self) -> Result<(), Diagnostic> {
        loop {
            let Some(c) = self.peek(0) else { return Ok(()) };
            match c {
                b' ' | b'\t' | b'\r' | b'\n' => { self.bump(); }
                b'/' if self.peek(1) == Some(b'/') => {
                    while let Some(c) = self.peek(0) {
                        if c == b'\n' { break; }
                        self.bump();
                    }
                }
                b'/' if self.peek(1) == Some(b'*') => {
                    let s = self.pos; let sl = self.line; let sc = self.col;
                    self.bump(); self.bump(); // consume /*
                    let mut depth = 1usize;
                    while depth > 0 {
                        match (self.peek(0), self.peek(1)) {
                            (Some(b'/'), Some(b'*')) => { self.bump(); self.bump(); depth += 1; }
                            (Some(b'*'), Some(b'/')) => { self.bump(); self.bump(); depth -= 1; }
                            (Some(_), _) => { self.bump(); }
                            (None, _) => {
                                return Err(self.err("unterminated block comment",
                                    Span::new(s, self.pos, sl, sc)));
                            }
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn next_tok(&mut self) -> Result<Spanned, Diagnostic> {
        self.skip_trivia()?;
        let start = self.pos;
        let sl = self.line;
        let sc = self.col;
        let mk = |this: &Self, tok: Tok| Spanned { tok, span: this.span_from(start, sl, sc) };

        let Some(c) = self.peek(0) else {
            return Ok(Spanned { tok: Tok::Eof, span: Span::new(self.pos, self.pos, sl, sc) });
        };

        // Identifier / keyword
        if is_ident_start(c) {
            return Ok(self.lex_ident(start, sl, sc));
        }
        // Number
        if c.is_ascii_digit() {
            return self.lex_number(start, sl, sc);
        }
        // String / char
        if c == b'"' { return self.lex_string(start, sl, sc); }
        if c == b'\'' { return self.lex_char(start, sl, sc); }

        // Annotation @ident
        if c == b'@' {
            self.bump();
            let id_start = self.pos;
            while let Some(c) = self.peek(0) {
                if is_ident_continue(c) { self.bump(); } else { break; }
            }
            if id_start == self.pos {
                return Err(self.err("expected identifier after '@'",
                    self.span_from(start, sl, sc)));
            }
            let s = std::str::from_utf8(&self.src[id_start..self.pos])
                .unwrap_or("").to_string();
            return Ok(Spanned { tok: Tok::Annotation(s), span: self.span_from(start, sl, sc) });
        }

        // Punctuation / operators (multi-char first)
        macro_rules! adv { ($n:expr, $tok:expr) => {{
            for _ in 0..$n { self.bump(); }
            return Ok(mk(self, $tok));
        }};}

        match (c, self.peek(1), self.peek(2)) {
            (b':', Some(b':'), _) => adv!(2, Tok::ColonColon),
            (b'-', Some(b'>'), _) => adv!(2, Tok::Arrow),
            (b'=', Some(b'>'), _) => adv!(2, Tok::FatArrow),
            (b'=', Some(b'='), _) => adv!(2, Tok::EqEq),
            (b'!', Some(b'='), _) => adv!(2, Tok::NotEq),
            (b'<', Some(b'='), _) => adv!(2, Tok::Le),
            (b'>', Some(b'='), _) => adv!(2, Tok::Ge),
            (b'&', Some(b'&'), _) => adv!(2, Tok::AndAnd),
            (b'|', Some(b'|'), _) => adv!(2, Tok::OrOr),
            (b'|', Some(b'>'), _) => adv!(2, Tok::PipeForward),
            (b'+', Some(b'+'), _) => adv!(2, Tok::PlusPlus),
            (b'+', Some(b'='), _) => adv!(2, Tok::PlusEq),
            (b'-', Some(b'='), _) => adv!(2, Tok::MinusEq),
            (b'*', Some(b'='), _) => adv!(2, Tok::StarEq),
            (b'/', Some(b'='), _) => adv!(2, Tok::SlashEq),
            (b'%', Some(b'='), _) => adv!(2, Tok::PercentEq),
            (b'.', Some(b'.'), Some(b'=')) => adv!(3, Tok::DotDotEq),
            (b'.', Some(b'.'), _) => adv!(2, Tok::DotDot),
            (b'#', Some(b'['), _) => adv!(2, Tok::HashLBracket),
            _ => {}
        }

        // Single-char punctuation
        let tok = match c {
            b'{' => Tok::LBrace, b'}' => Tok::RBrace,
            b'[' => Tok::LBracket, b']' => Tok::RBracket,
            b'(' => Tok::LParen, b')' => Tok::RParen,
            b',' => Tok::Comma, b';' => Tok::Semi, b':' => Tok::Colon,
            b'.' => Tok::Dot, b'?' => Tok::Question,
            b'=' => Tok::Eq, b'<' => Tok::Lt, b'>' => Tok::Gt,
            b'+' => Tok::Plus, b'-' => Tok::Minus,
            b'*' => Tok::Star, b'/' => Tok::Slash, b'%' => Tok::Percent,
            b'&' => Tok::Amp, b'|' => Tok::Pipe,
            b'#' => Tok::Hash,
            b'!' => Tok::Bang,
            _ => {
                let span = self.span_from(start, sl, sc);
                self.bump();
                return Err(self.err(format!("unexpected character {:?}", c as char),
                    span));
            }
        };
        self.bump();
        Ok(mk(self, tok))
    }

    fn lex_ident(&mut self, start: usize, sl: u32, sc: u32) -> Spanned {
        while let Some(c) = self.peek(0) {
            if is_ident_continue(c) { self.bump(); } else { break; }
        }
        let s = std::str::from_utf8(&self.src[start..self.pos]).unwrap_or("");
        let tok = match s {
            "fn" => Tok::Fn, "let" => Tok::Let, "mut" => Tok::Mut,
            "const" => Tok::Const, "static" => Tok::Static,
            "type" => Tok::Type, "trait" => Tok::Trait, "impl" => Tok::Impl,
            "if" => Tok::If, "else" => Tok::Else, "match" => Tok::Match,
            "for" => Tok::For, "in" => Tok::In, "while" => Tok::While,
            "loop" => Tok::Loop, "scope" => Tok::Scope,
            "return" => Tok::Return, "break" => Tok::Break, "continue" => Tok::Continue,
            "true" => Tok::True, "false" => Tok::False, "self" => Tok::SelfKw,
            "import" => Tok::Import, "from" => Tok::From,
            "module" => Tok::Module, "pub" => Tok::Pub,
            "extern" => Tok::Extern, "unsafe" => Tok::Unsafe,
            "async" => Tok::Async, "await" => Tok::Await,
            "requires" => Tok::Requires, "ensures" => Tok::Ensures,
            "invariant" => Tok::Invariant,
            "as" => Tok::As, "where" => Tok::Where,
            other => Tok::Ident(other.to_string()),
        };
        Spanned { tok, span: self.span_from(start, sl, sc) }
    }

    fn lex_number(&mut self, start: usize, sl: u32, sc: u32) -> Result<Spanned, Diagnostic> {
        // Detect hex/oct/bin
        if self.peek(0) == Some(b'0') {
            match self.peek(1) {
                Some(b'x') | Some(b'X') => {
                    self.bump(); self.bump();
                    let ds = self.pos;
                    while let Some(c) = self.peek(0) {
                        if c.is_ascii_hexdigit() || c == b'_' { self.bump(); } else { break; }
                    }
                    return self.parse_int_radix(start, sl, sc, ds, 16, "hex");
                }
                Some(b'o') | Some(b'O') => {
                    self.bump(); self.bump();
                    let ds = self.pos;
                    while let Some(c) = self.peek(0) {
                        if (b'0'..=b'7').contains(&c) || c == b'_' { self.bump(); } else { break; }
                    }
                    return self.parse_int_radix(start, sl, sc, ds, 8, "oct");
                }
                Some(b'b') | Some(b'B') => {
                    self.bump(); self.bump();
                    let ds = self.pos;
                    while let Some(c) = self.peek(0) {
                        if c == b'0' || c == b'1' || c == b'_' { self.bump(); } else { break; }
                    }
                    return self.parse_int_radix(start, sl, sc, ds, 2, "bin");
                }
                _ => {}
            }
        }

        // Decimal
        while let Some(c) = self.peek(0) {
            if c.is_ascii_digit() || c == b'_' { self.bump(); } else { break; }
        }
        let mut is_float = false;
        // Float fraction — only if next is digit (avoid range op .. clash)
        if self.peek(0) == Some(b'.') && self.peek(1).map_or(false, |c| c.is_ascii_digit()) {
            is_float = true;
            self.bump(); // .
            while let Some(c) = self.peek(0) {
                if c.is_ascii_digit() || c == b'_' { self.bump(); } else { break; }
            }
        }
        // Float exponent
        if matches!(self.peek(0), Some(b'e') | Some(b'E')) {
            is_float = true;
            self.bump();
            if matches!(self.peek(0), Some(b'+') | Some(b'-')) { self.bump(); }
            while let Some(c) = self.peek(0) {
                if c.is_ascii_digit() || c == b'_' { self.bump(); } else { break; }
            }
        }

        let raw = std::str::from_utf8(&self.src[start..self.pos]).unwrap_or("");
        let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
        let span = self.span_from(start, sl, sc);
        if is_float {
            cleaned.parse::<f64>()
                .map(|n| Spanned { tok: Tok::Float(n), span })
                .map_err(|_| self.err("invalid float literal", span))
        } else {
            cleaned.parse::<i64>()
                .map(|n| Spanned { tok: Tok::Int(n), span })
                .map_err(|_| self.err("invalid int literal", span))
        }
    }

    fn parse_int_radix(&mut self, start: usize, sl: u32, sc: u32, ds: usize, radix: u32, name: &str)
        -> Result<Spanned, Diagnostic>
    {
        if ds == self.pos {
            let span = self.span_from(start, sl, sc);
            return Err(self.err(format!("empty {name} literal"), span));
        }
        let raw = std::str::from_utf8(&self.src[ds..self.pos]).unwrap_or("");
        let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
        let span = self.span_from(start, sl, sc);
        i64::from_str_radix(&cleaned, radix)
            .map(|n| Spanned { tok: Tok::Int(n), span })
            .map_err(|_| self.err(format!("invalid {name} literal"), span))
    }

    fn lex_string(&mut self, start: usize, sl: u32, sc: u32) -> Result<Spanned, Diagnostic> {
        self.bump(); // opening "
        let mut s = String::new();
        loop {
            let Some(c) = self.peek(0) else {
                return Err(self.err("unterminated string literal",
                    self.span_from(start, sl, sc)));
            };
            if c == b'"' { self.bump(); break; }
            if c == b'\\' {
                self.bump();
                let Some(e) = self.bump() else {
                    return Err(self.err("unterminated string literal after \\",
                        self.span_from(start, sl, sc)));
                };
                let ch = match e {
                    b'n' => '\n', b't' => '\t', b'r' => '\r',
                    b'\\' => '\\', b'"' => '"', b'\'' => '\'',
                    b'0' => '\0',
                    other => {
                        let span = self.span_from(start, sl, sc);
                        return Err(self.err(format!("unknown escape \\{}", other as char), span));
                    }
                };
                s.push(ch);
            } else if c < 0x80 {
                // ASCII fast path
                self.bump();
                s.push(c as char);
            } else {
                // Multi-byte UTF-8 — read full codepoint to avoid Latin-1 mangling.
                self.read_utf8_char_into(&mut s, start, sl, sc)?;
            }
        }
        Ok(Spanned { tok: Tok::Str(s), span: self.span_from(start, sl, sc) })
    }

    fn lex_char(&mut self, start: usize, sl: u32, sc: u32) -> Result<Spanned, Diagnostic> {
        self.bump(); // opening '
        let Some(c) = self.peek(0) else {
            return Err(self.err("unterminated char literal", self.span_from(start, sl, sc)));
        };
        let ch = if c == b'\\' {
            self.bump();
            let Some(e) = self.bump() else {
                return Err(self.err("unterminated char literal", self.span_from(start, sl, sc)));
            };
            match e {
                b'n' => '\n', b't' => '\t', b'r' => '\r',
                b'\\' => '\\', b'"' => '"', b'\'' => '\'',
                b'0' => '\0',
                other => {
                    let span = self.span_from(start, sl, sc);
                    return Err(self.err(format!("unknown escape \\{}", other as char), span));
                }
            }
        } else if c < 0x80 {
            self.bump();
            c as char
        } else {
            // Multi-byte UTF-8 codepoint
            let mut tmp = String::new();
            self.read_utf8_char_into(&mut tmp, start, sl, sc)?;
            let mut chars = tmp.chars();
            let ch = chars.next().ok_or_else(||
                self.err("invalid UTF-8 in char literal", self.span_from(start, sl, sc)))?;
            if chars.next().is_some() {
                return Err(self.err("char literal must contain exactly one codepoint",
                    self.span_from(start, sl, sc)));
            }
            ch
        };
        if self.peek(0) != Some(b'\'') {
            return Err(self.err("expected closing '", self.span_from(start, sl, sc)));
        }
        self.bump();
        Ok(Spanned { tok: Tok::Char(ch), span: self.span_from(start, sl, sc) })
    }

    /// 멀티바이트 UTF-8 codepoint 한 개를 읽어 `s`에 push.
    /// `start/sl/sc`는 진단의 시작 span 보존용.
    fn read_utf8_char_into(&mut self, s: &mut String, start: usize, sl: u32, sc: u32)
        -> Result<(), Diagnostic>
    {
        let lead = self.peek(0).ok_or_else(|| self.err(
            "unexpected end of input in literal", self.span_from(start, sl, sc)))?;
        let width: usize = if lead < 0x80 { 1 }
            else if lead < 0xC0 {
                return Err(self.err("invalid UTF-8 leading byte in literal",
                    self.span_from(start, sl, sc)));
            }
            else if lead < 0xE0 { 2 }
            else if lead < 0xF0 { 3 }
            else { 4 };
        let byte_start = self.pos;
        for _ in 0..width {
            if self.bump().is_none() {
                return Err(self.err("truncated UTF-8 in literal",
                    self.span_from(start, sl, sc)));
            }
        }
        let chunk = std::str::from_utf8(&self.src[byte_start..self.pos])
            .map_err(|_| self.err("invalid UTF-8 in literal",
                self.span_from(start, sl, sc)))?;
        s.push_str(chunk);
        Ok(())
    }
}

fn is_ident_start(c: u8) -> bool { c.is_ascii_alphabetic() || c == b'_' }
fn is_ident_continue(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' }


#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|s| s.tok).collect()
    }

    #[test]
    fn keywords() {
        let v = toks("fn let mut if else match for in while loop true false");
        use Tok::*;
        assert_eq!(v, vec![Fn, Let, Mut, If, Else, Match, For, In, While, Loop, True, False, Eof]);
    }

    #[test]
    fn ints_and_floats() {
        assert_eq!(toks("0 42 0xFF 0b1010 0o17 1_000 3.14 1e3 1.5e-2"), vec![
            Tok::Int(0), Tok::Int(42), Tok::Int(255), Tok::Int(10), Tok::Int(15),
            Tok::Int(1000),
            Tok::Float(3.14), Tok::Float(1000.0), Tok::Float(0.015),
            Tok::Eof,
        ]);
    }

    #[test]
    fn range_doesnt_eat_int() {
        // 0..upto should be Int(0), DotDot, Ident(upto)
        assert_eq!(toks("0..upto"),
            vec![Tok::Int(0), Tok::DotDot, Tok::Ident("upto".into()), Tok::Eof]);
    }

    #[test]
    fn strings_and_escapes() {
        assert_eq!(toks(r#" "hello\nworld" "#),
            vec![Tok::Str("hello\nworld".into()), Tok::Eof]);
    }

    #[test]
    fn annotation_with_args_split() {
        // @arena(req)  →  @arena, (, req, )
        let v = toks("@arena(req)");
        assert_eq!(v, vec![Tok::Annotation("arena".into()), Tok::LParen, Tok::Ident("req".into()), Tok::RParen, Tok::Eof]);
    }

    #[test]
    fn punctuation() {
        let v = toks("-> => :: .. ..= == != <= >= && || ++ |>");
        use Tok::*;
        assert_eq!(v, vec![Arrow, FatArrow, ColonColon, DotDot, DotDotEq,
            EqEq, NotEq, Le, Ge, AndAnd, OrOr, PlusPlus, PipeForward, Eof]);
    }

    #[test]
    fn line_comment_ignored() {
        let v = toks("1 // hello\n 2");
        assert_eq!(v, vec![Tok::Int(1), Tok::Int(2), Tok::Eof]);
    }

    #[test]
    fn nested_block_comment() {
        let v = toks("/* outer /* inner */ outer */ 7");
        assert_eq!(v, vec![Tok::Int(7), Tok::Eof]);
    }

    #[test]
    fn span_tracks_line_col() {
        let spans = lex("a\n  b").unwrap();
        assert_eq!(spans[0].span.line, 1);
        assert_eq!(spans[0].span.col, 1);
        assert_eq!(spans[1].span.line, 2);
        assert_eq!(spans[1].span.col, 3);
    }

    #[test]
    fn hash_lbracket_is_one_token() {
        let v = toks("#[interrupt(USART1)]");
        assert!(matches!(v[0], Tok::HashLBracket));
    }

    // ─── new edge-case tests ────────────────────────────────

    #[test]
    fn unterminated_block_comment_is_error() {
        // Bug fix regression: used to silently swallow the error and return Eof.
        let e = lex("/* unterminated").expect_err("should be a lex error");
        assert!(e.message.contains("unterminated block comment"), "msg: {}", e.message);
        assert_eq!(e.kind, crate::diag::DiagKind::LexError);
    }

    #[test]
    fn unterminated_block_comment_nested_is_error() {
        // Deeply nested open that never closes.
        let e = lex("/* a /* b */ c").expect_err("should be a lex error");
        assert!(e.message.contains("unterminated block comment"), "msg: {}", e.message);
    }

    #[test]
    fn deeply_nested_block_comment_valid() {
        // Three levels deep, all properly closed.
        let v = toks("/* 1 /* 2 /* 3 */ 2 */ 1 */ 42");
        assert_eq!(v, vec![Tok::Int(42), Tok::Eof]);
    }

    #[test]
    fn unterminated_string_is_error() {
        let e = lex(r#""hello world"#).expect_err("should be a lex error");
        assert!(e.message.contains("unterminated string"), "msg: {}", e.message);
        // Span must start at column 1 (opening quote position).
        assert_eq!(e.span.col, 1);
    }

    #[test]
    fn hex_overflow_is_error() {
        // 0xFFFF_FFFF_FFFF_FFFF is 2^64-1 — too large for i64.
        let e = lex("0xFFFFFFFFFFFFFFFF").expect_err("hex overflow should error");
        assert!(e.message.contains("hex"), "msg: {}", e.message);
    }

    #[test]
    fn bin_overflow_is_error() {
        // 65 binary digits — definitely overflows i64.
        let big = format!("0b{}", "1".repeat(65));
        let e = lex(&big).expect_err("bin overflow should error");
        assert!(e.message.contains("bin"), "msg: {}", e.message);
    }

    #[test]
    fn bom_is_lex_error() {
        // UTF-8 BOM (0xEF 0xBB 0xBF). The lexer is ASCII-only for identifiers;
        // BOM bytes are unexpected characters and must produce an error.
        let src = "\u{FEFF}fn main() {}";
        assert!(lex(src).is_err(), "BOM should be a lex error");
    }

    #[test]
    fn unicode_ident_is_lex_error() {
        // is_ident_start is ASCII-only, so non-ASCII chars must fail.
        let e = lex("let 한글 = 1").expect_err("unicode ident should fail");
        assert_eq!(e.kind, crate::diag::DiagKind::LexError);
    }

    #[test]
    fn crlf_line_endings_tokenize() {
        // \r is treated as whitespace in skip_trivia; \n resets line.
        let v = toks("a\r\nb");
        assert_eq!(v, vec![Tok::Ident("a".into()), Tok::Ident("b".into()), Tok::Eof]);
    }

    #[test]
    fn compound_assign_tokens() {
        let v = toks("+= -= *= /= %=");
        use Tok::*;
        assert_eq!(v, vec![PlusEq, MinusEq, StarEq, SlashEq, PercentEq, Eof]);
    }

    #[test]
    fn unknown_escape_in_string_is_error() {
        let e = lex(r#""\q""#).expect_err("unknown escape should fail");
        assert!(e.message.contains("unknown escape"), "msg: {}", e.message);
    }

    #[test]
    fn large_decimal_overflow_is_error() {
        // i64::MAX + 1
        let e = lex("9223372036854775808").expect_err("decimal overflow should fail");
        assert!(e.message.contains("invalid int literal"), "msg: {}", e.message);
    }

    // ─── Unicode regression (advisor-flagged bug fix) ────────────────────────
    // 이전엔 lex_string이 `s.push(byte as char)`로 비-ASCII 바이트를 Latin-1
    // codepoint로 push해 "안녕"을 6글자의 깨진 문자열로 만들었음. 아래 테스트가
    // 회귀 방지.

    #[test]
    fn unicode_string_korean() {
        let v = toks(r#""안녕, Aria!""#);
        match &v[0] {
            Tok::Str(s) => assert_eq!(s, "안녕, Aria!"),
            other => panic!("expected Str, got {other:?}"),
        }
    }

    #[test]
    fn unicode_string_mixed_with_escapes() {
        let v = toks(r#""한글\n中文\t한글""#);
        match &v[0] {
            Tok::Str(s) => assert_eq!(s, "한글\n中文\t한글"),
            other => panic!("expected Str, got {other:?}"),
        }
    }

    #[test]
    fn unicode_emoji_4byte_in_string() {
        // U+1F680 ROCKET — 4-byte UTF-8.
        let v = toks(r#""hello 🚀 world""#);
        match &v[0] {
            Tok::Str(s) => assert_eq!(s, "hello 🚀 world"),
            other => panic!("expected Str, got {other:?}"),
        }
    }

    #[test]
    fn unicode_char_literal_korean() {
        let v = toks("'한'");
        match &v[0] {
            Tok::Char(c) => assert_eq!(*c, '한'),
            other => panic!("expected Char, got {other:?}"),
        }
    }

    #[test]
    fn unicode_char_literal_emoji() {
        let v = toks("'🚀'");
        match &v[0] {
            Tok::Char(c) => assert_eq!(*c, '🚀'),
            other => panic!("expected Char, got {other:?}"),
        }
    }
}
