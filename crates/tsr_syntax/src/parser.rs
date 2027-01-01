//! 再帰下降＋Pratt法のパーサー（詳細設計書 3章）。
//! 改行の文終端規則（2.4）はトークン列の前処理で適用する。

use crate::ast::*;
use crate::lexer::{self, lex};
use crate::token::{Token, K};
use std::collections::HashMap;
use std::rc::Rc;
use tsr_diag::{Diagnostic, Diags, Span};

/// 改行規則（2.4）を適用し、意味を持つトークンだけを残す。
/// ドキュメントコメントは直後のトークン位置に紐づけて返す。
pub fn significant(tokens: &[Token], text: &str) -> (Vec<Token>, HashMap<usize, String>) {
    let mut out: Vec<Token> = Vec::new();
    let mut docs: HashMap<usize, String> = HashMap::new();
    let mut pending_doc = String::new();
    let mut stack: Vec<K> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        match t.kind {
            K::DocComment => {
                let s = &text[t.span.lo as usize..t.span.hi as usize];
                let s = s.trim_start_matches('/');
                let s = s.strip_prefix(' ').unwrap_or(s);
                pending_doc.push_str(s);
                pending_doc.push('\n');
                i += 1;
                continue;
            }
            k if k.is_trivia() => {
                i += 1;
                continue;
            }
            K::Newline => {
                // 連続する改行をまとめ、次の意味のあるトークンを探す
                let mut j = i;
                while j < tokens.len() && (tokens[j].kind == K::Newline || tokens[j].kind.is_trivia()) {
                    if tokens[j].kind == K::DocComment {
                        break;
                    }
                    j += 1;
                }
                let next = tokens.get(j).map(|t| t.kind).unwrap_or(K::Eof);
                let prev = out.last().map(|t| t.kind);
                let keep = match prev {
                    None => false,
                    Some(p) => {
                        let cont_prev = p.is_binop()
                            || p.is_assign_op()
                            || matches!(
                                p,
                                K::Comma
                                    | K::Dot
                                    | K::Arrow
                                    | K::FatArrow
                                    | K::LParen
                                    | K::LBracket
                                    | K::LBrace
                                    | K::Colon
                                    | K::Newline
                                    | K::Semi
                                    | K::At
                            );
                        let in_paren = matches!(stack.last(), Some(K::LParen) | Some(K::LBracket));
                        let cont_next = matches!(
                            next,
                            K::Dot | K::Question | K::KwElse | K::RParen | K::RBracket | K::Eof
                        );
                        !(cont_prev || in_paren || cont_next)
                    }
                };
                if keep {
                    out.push(Token { kind: K::Newline, span: t.span });
                }
                i = j;
                continue;
            }
            K::LParen | K::LBracket | K::LBrace => stack.push(t.kind),
            K::RParen | K::RBracket | K::RBrace => {
                stack.pop();
            }
            _ => {}
        }
        if !pending_doc.is_empty() {
            docs.insert(out.len(), std::mem::take(&mut pending_doc));
        }
        out.push(t);
        i += 1;
    }
    (out, docs)
}

pub fn parse_file(text: &str, file: u32, diags: &Diags) -> File {
    let toks = lex(text, file, diags);
    let (toks, docs) = significant(&toks, text);
    let mut p = Parser { toks, docs, text, pos: 0, errors: vec![], file, no_struct: false, in_cond: false, in_async: false, dyns: vec![] };
    let f = p.file();
    for e in p.errors {
        diags.emit(e);
    }
    f
}

/// 単独の式を解析する（テスト・REPL用）
pub fn parse_expr_str(text: &str, file: u32, diags: &Diags) -> Expr {
    let toks = lex(text, file, diags);
    let (toks, docs) = significant(&toks, text);
    let mut p = Parser { toks, docs, text, pos: 0, errors: vec![], file, no_struct: false, in_cond: false, in_async: false, dyns: vec![] };
    let e = p.expr().unwrap_or(Expr { kind: ExprKind::Error, span: Span::new(file, 0, 0) });
    for d in p.errors {
        diags.emit(d);
    }
    e
}

struct Parser<'a> {
    toks: Vec<Token>,
    docs: HashMap<usize, String>,
    text: &'a str,
    pos: usize,
    errors: Vec<Diagnostic>,
    file: u32,
    no_struct: bool,
    /// if・while の条件を読んでいる（`let p = e` を式として読む）
    in_cond: bool,
    /// `async fn` の本体・`async { … }` の中を読んでいる（`.await` を待つ呼出しに置き換える。§7.13）
    in_async: bool,
    /// ライフタイム以外の境界を2つ以上持つ `dyn`（File::dyns）
    dyns: Vec<Vec<Path>>,
}

type PResult<T> = Result<T, ()>;

impl<'a> Parser<'a> {
    // ------------- basics -------------
    fn peek(&self) -> K {
        self.toks.get(self.pos).map(|t| t.kind).unwrap_or(K::Eof)
    }
    fn peek_n(&self, n: usize) -> K {
        self.toks.get(self.pos + n).map(|t| t.kind).unwrap_or(K::Eof)
    }
    fn tok(&self) -> Token {
        self.toks.get(self.pos).copied().unwrap_or(Token { kind: K::Eof, span: self.eof_span() })
    }
    fn eof_span(&self) -> Span {
        let n = self.text.len() as u32;
        Span::new(self.file, n, n)
    }
    fn span(&self) -> Span {
        self.tok().span
    }
    fn prev_span(&self) -> Span {
        if self.pos == 0 {
            return self.span();
        }
        self.toks[self.pos - 1].span
    }
    fn text_of(&self, t: Token) -> &'a str {
        &self.text[t.span.lo as usize..t.span.hi as usize]
    }
    fn at(&self, k: K) -> bool {
        self.peek() == k
    }
    fn bump(&mut self) -> Token {
        let t = self.tok();
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, k: K) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn error_at(&mut self, span: Span, code: &str, msg: &str, args: &[(&str, String)]) {
        let mut d = Diagnostic::error(code, msg).span(span);
        for (k, v) in args {
            d = d.arg(k, v);
        }
        self.errors.push(d);
    }
    fn expected(&mut self, what: &str) {
        let t = self.tok();
        let found = if t.kind == K::Eof || t.kind == K::Newline {
            t.kind.describe().to_string()
        } else {
            format!("`{}`", self.text_of(t))
        };
        self.error_at(t.span, "E0010", "syntax-expected", &[("expected", what.to_string()), ("found", found)]);
    }
    fn expect(&mut self, k: K) -> PResult<Token> {
        if self.at(k) {
            Ok(self.bump())
        } else {
            self.expected(k.describe());
            Err(())
        }
    }
    fn skip_nl(&mut self) {
        while matches!(self.peek(), K::Newline) {
            self.bump();
        }
    }
    fn skip_seps(&mut self) {
        while matches!(self.peek(), K::Newline | K::Semi) {
            self.bump();
        }
    }
    fn ident(&mut self) -> PResult<Ident> {
        let t = self.tok();
        match t.kind {
            K::Ident => {
                self.bump();
                Ok(Ident { name: self.text_of(t).to_string(), span: t.span })
            }
            K::RawIdent => {
                self.bump();
                Ok(Ident { name: self.text_of(t)[2..].to_string(), span: t.span })
            }
            _ => {
                self.expected("identifier");
                Err(())
            }
        }
    }
    /// エラー回復：同期トークンまで読み飛ばす（3.4）
    fn recover(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                K::Eof => return,
                K::LBrace | K::LParen | K::LBracket => depth += 1,
                K::RBrace | K::RParen | K::RBracket => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                K::Newline | K::Semi if depth == 0 => return,
                K::KwFn | K::KwStruct | K::KwLet if depth == 0 => return,
                _ => {}
            }
            self.bump();
        }
    }

    // ------------- items -------------
    fn file(&mut self) -> File {
        let mut items = vec![];
        loop {
            self.skip_seps();
            if self.at(K::Eof) {
                break;
            }
            let start = self.pos;
            match self.item() {
                Ok(it) => items.push(it),
                Err(()) => {
                    self.recover();
                    if self.pos == start {
                        self.bump();
                    }
                }
            }
        }
        File { file: self.file, attrs: vec![], items, dyns: std::mem::take(&mut self.dyns) }
    }

    fn attr(&mut self) -> PResult<Attr> {
        let at = self.expect(K::At)?;
        let name = self.ident()?;
        let mut args = vec![];
        if self.eat(K::LParen) {
            args = self.attr_args(0)?;
        }
        Ok(Attr { name, args, span: at.span.to(self.prev_span()) })
    }

    /// 属性の引数の並び（開き括弧の直後から閉じ括弧まで）。`key = 値` と `名前(…)` の入れ子を許す
    fn attr_args(&mut self, depth: u32) -> PResult<Vec<AttrArg>> {
        let mut args = vec![];
        while !self.at(K::RParen) {
            self.skip_nl();
            if self.at(K::RParen) {
                break;
            }
            let t = self.tok();
            if t.kind == K::Ident && self.peek_n(1) == K::Eq {
                self.bump();
                self.bump();
                let key = Ident { name: self.text_of(t).to_string(), span: t.span };
                let v = self.attr_scalar()?;
                args.push(AttrArg::KeyValue(key, Box::new(v)));
            } else if t.kind == K::Ident && self.peek_n(1) == K::LParen && depth < 4 {
                self.bump();
                self.bump();
                let n = Ident { name: self.text_of(t).to_string(), span: t.span };
                let inner = self.attr_args(depth + 1)?;
                args.push(AttrArg::Nested(n, inner));
            } else {
                let v = self.attr_scalar()?;
                args.push(v);
            }
            self.skip_nl();
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.skip_nl();
        self.expect(K::RParen)?;
        Ok(args)
    }

    fn attr_scalar(&mut self) -> PResult<AttrArg> {
        let t = self.tok();
        match t.kind {
            K::Ident | K::KwExtern | K::KwUnsafe => {
                self.bump();
                Ok(AttrArg::Ident(Ident { name: self.text_of(t).to_string(), span: t.span }))
            }
            K::Str => {
                self.bump();
                let s = self.text_of(t);
                let v = lexer::unescape(&s[1..s.len() - 1]).unwrap_or_default();
                Ok(AttrArg::Str(String::from_utf8_lossy(&v).into_owned(), t.span))
            }
            K::Int => {
                self.bump();
                let v = lexer::parse_int(self.text_of(t)).map(|x| x.0).unwrap_or(0);
                Ok(AttrArg::Int(v, t.span))
            }
            _ => {
                self.expected("attribute argument");
                Err(())
            }
        }
    }

    fn item(&mut self) -> PResult<Item> {
        let start_pos = self.pos;
        let mut attrs = vec![];
        while self.at(K::At) {
            attrs.push(self.attr()?);
            self.skip_nl();
        }
        let doc = self.docs.get(&start_pos).cloned().unwrap_or_default();
        let lo = self.span();
        let (is_pub, pkg_only) = self.vis();
        // `default fn`（特殊化できるメソッド。§8.6.1）：文脈依存のキーワードで、属性 `default` として表す
        if self.at(K::Ident) && self.text_of(self.tok()) == "default" && matches!(self.peek_n(1), K::KwFn | K::KwUnsafe | K::KwAsync) {
            let t = self.bump();
            attrs.push(Attr { name: Ident { name: "default".into(), span: t.span }, args: vec![], span: t.span });
        }
        let kind = match self.peek() {
            K::KwFn => ItemKind::Fn(Rc::new(self.fn_decl(false, false, None)?)),
            K::KwUnsafe if self.peek_n(1) == K::KwFn => {
                self.bump();
                ItemKind::Fn(Rc::new(self.fn_decl(true, false, None)?))
            }
            // unsafe trait・unsafe impl（§11.1：実装する側が安全性の条件を保証するトレイト）
            K::KwUnsafe if self.peek_n(1) == K::KwTrait => {
                self.bump();
                let mut t = self.trait_def()?;
                t.is_unsafe = true;
                ItemKind::Trait(Rc::new(t))
            }
            K::KwUnsafe if self.peek_n(1) == K::KwImpl => {
                self.bump();
                let mut i = self.impl_def()?;
                i.is_unsafe = true;
                ItemKind::Impl(Rc::new(i))
            }
            K::KwAsync => {
                self.bump();
                ItemKind::Fn(Rc::new(self.fn_decl(false, true, None)?))
            }
            K::KwExtern => {
                self.bump();
                let abi = if self.at(K::Str) {
                    let t = self.bump();
                    let s = self.text_of(t);
                    s[1..s.len() - 1].to_string()
                } else {
                    "C".to_string()
                };
                if self.at(K::KwFn) {
                    ItemKind::Fn(Rc::new(self.fn_decl(false, false, Some(abi))?))
                } else {
                    self.expect(K::LBrace)?;
                    let mut items = vec![];
                    loop {
                        self.skip_seps();
                        if self.at(K::RBrace) || self.at(K::Eof) {
                            break;
                        }
                        let mut a = vec![];
                        while self.at(K::At) {
                            a.push(self.attr()?);
                            self.skip_nl();
                        }
                        let ilo = self.span();
                        let (p, pk) = self.vis();
                        let mut f = self.fn_decl(false, false, Some(abi.clone()))?;
                        f.is_unsafe = true;
                        items.push(Item {
                            attrs: a,
                            is_pub: p,
                            pkg_only: pk,
                            kind: ItemKind::Fn(Rc::new(f)),
                            span: ilo.to(self.prev_span()),
                            doc: String::new(),
                        });
                    }
                    self.expect(K::RBrace)?;
                    ItemKind::Extern(Rc::new(ExternBlock { abi, items }))
                }
            }
            K::KwStruct => ItemKind::Struct(Rc::new(self.struct_def()?)),
            K::Ident if self.text_of(self.tok()) == "union" && self.peek_n(1) == K::Ident => ItemKind::Struct(Rc::new(self.union_def()?)),
            K::KwEnum => ItemKind::Enum(Rc::new(self.enum_def()?)),
            K::KwTrait => ItemKind::Trait(Rc::new(self.trait_def()?)),
            K::KwImpl => ItemKind::Impl(Rc::new(self.impl_def()?)),
            K::KwType => ItemKind::TypeAlias(Rc::new(self.type_alias()?)),
            K::KwConst => {
                self.bump();
                let name = self.ident()?;
                let ty = if self.eat(K::Colon) { Some(self.ty()?) } else { None };
                // 型を書いて値を省いた宣言（トレイトの関連定数。§8.4.1）
                if ty.is_some() && !self.at(K::Eq) {
                    let value = Expr { kind: ExprKind::Tuple(vec![]), span: name.span };
                    ItemKind::Const(Rc::new(ConstDef { name, ty, value, static_mut: None, has_value: false }))
                } else {
                    self.expect(K::Eq)?;
                    let value = self.expr()?;
                    ItemKind::Const(Rc::new(ConstDef { name, ty, value, static_mut: None, has_value: true }))
                }
            }
            K::KwStatic => {
                self.bump();
                let mutable = self.eat(K::KwMut);
                let name = self.ident()?;
                self.expect(K::Colon)?;
                let ty = Some(self.ty()?);
                self.expect(K::Eq)?;
                let value = self.expr()?;
                ItemKind::Static(Rc::new(ConstDef { name, ty, value, static_mut: Some(mutable), has_value: true }))
            }
            K::KwUse => ItemKind::Use(Rc::new(self.use_decl()?)),
            _ => {
                self.expected("item (fn, struct, enum, trait, impl, type, const, static, use)");
                return Err(());
            }
        };
        Ok(Item { attrs, is_pub, pkg_only, kind, span: lo.to(self.prev_span()), doc })
    }

    fn generics(&mut self) -> PResult<Generics> {
        let lo = self.span();
        let mut params = vec![];
        if !self.at(K::LBracket) {
            return Ok(Generics { params, where_preds: vec![], lifetime_preds: vec![], span: lo.shrink_to_lo() });
        }
        self.bump();
        let mut lifetime_preds = vec![];
        while !self.at(K::RBracket) {
            if self.at(K::Lifetime) {
                let t = self.bump();
                let name = Ident { name: self.text_of(t)[1..].to_string(), span: t.span };
                // 'b: 'a + 'c
                if self.eat(K::Colon) {
                    let bounds = self.lifetime_bounds()?;
                    lifetime_preds.push(LifetimePred { lifetime: name.clone(), bounds, span: t.span.to(self.prev_span()) });
                }
                params.push(GenericParam { name, kind: GenericParamKind::Lifetime });
            } else if self.eat(K::KwComptime) {
                let name = self.ident()?;
                self.expect(K::Colon)?;
                let ty = self.ty()?;
                params.push(GenericParam { name, kind: GenericParamKind::Const { ty } });
            } else {
                let name = self.ident()?;
                let mut bounds = vec![];
                if self.eat(K::Colon) {
                    bounds = self.bounds()?;
                }
                let default = if self.eat(K::Eq) { Some(self.ty()?) } else { None };
                params.push(GenericParam { name, kind: GenericParamKind::Type { bounds, default } });
            }
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RBracket)?;
        Ok(Generics { params, where_preds: vec![], lifetime_preds, span: lo.to(self.prev_span()) })
    }

    /// 高階の束縛 `for['a, 'b]`（§8.12.1）。なければ空
    fn for_binder(&mut self) -> PResult<Vec<String>> {
        if !(self.at(K::KwFor) && self.peek_n(1) == K::LBracket) {
            return Ok(vec![]);
        }
        self.bump();
        self.bump();
        let mut v = vec![];
        while !self.at(K::RBracket) {
            let t = self.expect(K::Lifetime)?;
            v.push(self.text_of(t)[1..].to_string());
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RBracket)?;
        Ok(v)
    }

    /// `for['a]` で束縛したライフタイムを、束縛の中の位置を表す名前 `^0`・`^1`…（利用者には書けない）にする。
    /// 型の下げで高階のライフタイム（呼出しごとに選ばれる）になる
    fn unbind_lifetimes_ty(t: &mut Type, names: &[String]) {
        let hit = |l: &mut Ident| {
            if let Some(i) = names.iter().position(|n| *n == l.name.trim_start_matches('\'')) {
                l.name = format!("^{}", i);
            }
        };
        match &mut t.kind {
            TypeKind::Ref { lifetime, inner, .. } => {
                if let Some(l) = lifetime {
                    hit(l);
                }
                Self::unbind_lifetimes_ty(inner, names);
            }
            TypeKind::Ptr { inner, .. } | TypeKind::Slice(inner) => Self::unbind_lifetimes_ty(inner, names),
            TypeKind::Array { elem, .. } => Self::unbind_lifetimes_ty(elem, names),
            TypeKind::Tuple(ts) => ts.iter_mut().for_each(|t| Self::unbind_lifetimes_ty(t, names)),
            TypeKind::Fn { params, ret, .. } => {
                params.iter_mut().for_each(|t| Self::unbind_lifetimes_ty(t, names));
                if let Some(r) = ret {
                    Self::unbind_lifetimes_ty(r, names);
                }
            }
            TypeKind::Path(p) => Self::unbind_lifetimes_path(p, names),
            TypeKind::Dyn(bs) | TypeKind::Impl(bs) => bs.iter_mut().for_each(|p| Self::unbind_lifetimes_path(p, names)),
            TypeKind::Never | TypeKind::Infer => {}
        }
    }
    fn unbind_lifetimes_path(p: &mut Path, names: &[String]) {
        // ライフタイムの境界 `'a`（1区間の `'` で始まるパス）
        if p.segments.len() == 1 && p.segments[0].args.is_none() && p.segments[0].ident.name.starts_with('\'') {
            let n = &mut p.segments[0].ident.name;
            if let Some(i) = names.iter().position(|x| *x == n[1..]) {
                *n = format!("'^{}", i);
            }
            return;
        }
        for s in &mut p.segments {
            for g in s.args.iter_mut().flatten() {
                match g {
                    GenericArg::Type(t) | GenericArg::Binding(_, t) => Self::unbind_lifetimes_ty(t, names),
                    GenericArg::Lifetime(l) => {
                        if let Some(i) = names.iter().position(|n| *n == l.name.trim_start_matches('\'')) {
                            l.name = format!("^{}", i);
                        }
                    }
                    GenericArg::Const(_) => {}
                }
            }
        }
    }

    /// ライフタイムの境界の列 `'a + 'b`
    fn lifetime_bounds(&mut self) -> PResult<Vec<Ident>> {
        let mut v = vec![];
        loop {
            let t = self.expect(K::Lifetime)?;
            v.push(Ident { name: self.text_of(t)[1..].to_string(), span: t.span });
            if !self.eat(K::Plus) {
                break;
            }
        }
        Ok(v)
    }

    /// where 節（`where` は文脈依存の語）。直前の改行を越えて書いてもよい。
    /// 述語は `,` で区切り、`,` の後と節の後（`{` の前）の改行は無視する
    fn where_clause(&mut self, g: &mut Generics) -> PResult<()> {
        let mut i = 0;
        while self.peek_n(i) == K::Newline {
            i += 1;
        }
        let t = self.toks[self.pos + i];
        if !(t.kind == K::Ident && self.text_of(t) == "where") {
            return Ok(());
        }
        for _ in 0..=i {
            self.bump();
        }
        loop {
            while self.eat(K::Newline) {}
            let lo = self.span();
            if self.at(K::Lifetime) {
                // where 'b: 'a + 'c
                let t = self.bump();
                let lifetime = Ident { name: self.text_of(t)[1..].to_string(), span: t.span };
                self.expect(K::Colon)?;
                let bounds = self.lifetime_bounds()?;
                g.lifetime_preds.push(LifetimePred { lifetime, bounds, span: lo.to(self.prev_span()) });
            } else {
                // `where for['a] &'a T: Trait` は束縛を述語全体に及ぼす（§8.12.1）
                let binder = self.for_binder()?;
                let mut ty = self.ty()?;
                self.expect(K::Colon)?;
                let mut bounds = self.bounds()?;
                if !binder.is_empty() {
                    Self::unbind_lifetimes_ty(&mut ty, &binder);
                    bounds.iter_mut().for_each(|p| Self::unbind_lifetimes_path(p, &binder));
                }
                g.where_preds.push(WherePred { ty, bounds, span: lo.to(self.prev_span()) });
            }
            if !self.eat(K::Comma) {
                break;
            }
            // 末尾の , の後に { が来てもよい
            let mut j = 0;
            while self.peek_n(j) == K::Newline {
                j += 1;
            }
            if self.peek_n(j) == K::LBrace {
                break;
            }
        }
        // 節の後の改行を越えて { に続けてよい
        let mut j = 0;
        while self.peek_n(j) == K::Newline {
            j += 1;
        }
        if j > 0 && self.peek_n(j) == K::LBrace {
            for _ in 0..j {
                self.bump();
            }
        }
        Ok(())
    }

    /// 境界の列。ライフタイムの境界（`T: 'static`）は、`'` で始まる名前の1区間のパスで表す
    fn bounds(&mut self) -> PResult<Vec<Path>> {
        let mut v = vec![self.bound()?];
        while self.eat(K::Plus) {
            v.push(self.bound()?);
        }
        // `?Sized`（§8.2）は境界を加えないので取り除く（型引数はもともと大きさの決まらない型でも置き換えられる）
        v.retain(|p| !(p.segments.len() == 1 && p.segments[0].ident.name == "?Sized"));
        Ok(v)
    }

    fn bound(&mut self) -> PResult<Path> {
        // 緩める境界 `?Sized`。`?` の後に書けるのは Sized だけ（E0018）
        if self.at(K::Question) {
            let q = self.bump().span;
            let p = self.path_ty()?;
            let last = p.segments.last().map(|s| s.ident.name.clone()).unwrap_or_default();
            if last != "Sized" || p.segments.last().map_or(false, |s| s.args.is_some()) {
                self.errors.push(Diagnostic::error("E0018", "syntax-maybe-bound").arg("name", &last).span(q.to(p.span)));
            }
            let ident = Ident { name: "?Sized".to_string(), span: q.to(p.span) };
            return Ok(Path { segments: vec![PathSegment { ident, args: None }], span: q.to(p.span) });
        }
        // 高階トレイト境界 `for['a] Fn(&'a T) -> &'a U`（§8.12.1）
        let binder = self.for_binder()?;
        if !binder.is_empty() {
            let mut p = self.path_ty()?;
            Self::unbind_lifetimes_path(&mut p, &binder);
            return Ok(p);
        }
        if self.at(K::Lifetime) {
            let t = self.bump();
            let ident = Ident {
                name: self.text_of(t).to_string(),
                span: t.span,
            };
            return Ok(Path {
                segments: vec![PathSegment { ident, args: None }],
                span: t.span,
            });
        }
        self.path_ty()
    }

    /// 型が参照（ライフタイム付きのものを含む）を書いているか
    fn type_has_ref(t: &Type) -> bool {
        match &t.kind {
            TypeKind::Ref { .. } => true,
            TypeKind::Path(p) => p.segments.iter().any(|s| {
                s.args.as_ref().map_or(false, |a| {
                    a.iter().any(|g| match g {
                        GenericArg::Type(t) | GenericArg::Binding(_, t) => Self::type_has_ref(t),
                        GenericArg::Lifetime(l) => l.name != "static" && l.name != "'static",
                        GenericArg::Const(_) => false,
                    })
                })
            }),
            TypeKind::Array { elem, .. } => Self::type_has_ref(elem),
            TypeKind::Slice(e) => Self::type_has_ref(e),
            TypeKind::Tuple(ts) => ts.iter().any(Self::type_has_ref),
            _ => false,
        }
    }
    /// 型に書いた名前付きのライフタイムを集める（関数型・Fn 系の中は除く）
    fn named_lifetimes(t: &Type, out: &mut Vec<Ident>) {
        match &t.kind {
            TypeKind::Ref { lifetime, inner, .. } => {
                if let Some(l) = lifetime {
                    out.push(l.clone());
                }
                Self::named_lifetimes(inner, out);
            }
            TypeKind::Path(p) if !Self::is_fn_sugar(p) => {
                for s in &p.segments {
                    for g in s.args.iter().flatten() {
                        match g {
                            GenericArg::Type(t) | GenericArg::Binding(_, t) => Self::named_lifetimes(t, out),
                            GenericArg::Lifetime(l) => out.push(l.clone()),
                            GenericArg::Const(_) => {}
                        }
                    }
                }
            }
            TypeKind::Array { elem, .. } => Self::named_lifetimes(elem, out),
            TypeKind::Slice(e) => Self::named_lifetimes(e, out),
            TypeKind::Tuple(ts) => ts.iter().for_each(|t| Self::named_lifetimes(t, out)),
            _ => {}
        }
    }
    /// 型の中の省略した参照のライフタイムを lt にする（関数型・Fn 系の中は除く）
    fn fill_lifetimes(t: &mut Type, lt: &Ident) {
        match &mut t.kind {
            TypeKind::Ref { lifetime, inner, .. } => {
                if lifetime.is_none() {
                    *lifetime = Some(lt.clone());
                }
                Self::fill_lifetimes(inner, lt);
            }
            TypeKind::Path(p) if !Self::is_fn_sugar(p) => {
                for s in p.segments.iter_mut() {
                    for g in s.args.iter_mut().flatten() {
                        if let GenericArg::Type(t) | GenericArg::Binding(_, t) = g {
                            Self::fill_lifetimes(t, lt);
                        }
                    }
                }
            }
            TypeKind::Array { elem, .. } => Self::fill_lifetimes(elem, lt),
            TypeKind::Slice(e) => Self::fill_lifetimes(e, lt),
            TypeKind::Tuple(ts) => ts.iter_mut().for_each(|t| Self::fill_lifetimes(t, lt)),
            _ => {}
        }
    }
    fn is_fn_sugar(p: &Path) -> bool {
        p.segments.last().map_or(false, |s| matches!(s.ident.name.as_str(), "Fn" | "FnMut" | "FnOnce"))
    }
    /// `std.a.b` のような式（脱糖で使う）
    fn std_path_expr(names: &[&str], sp: Span) -> Expr {
        let mut e = Expr { kind: ExprKind::Name(Ident { name: names[0].to_string(), span: sp }), span: sp };
        for n in &names[1..] {
            e = Expr { kind: ExprKind::Field(Box::new(e), Ident { name: n.to_string(), span: sp }), span: sp };
        }
        e
    }
    fn call_std(names: &[&str], args: Vec<Expr>, sp: Span) -> Expr {
        Expr { kind: ExprKind::Call(Box::new(Self::std_path_expr(names, sp)), args), span: sp }
    }
    fn std_type(names: &[&str], args: Vec<GenericArg>, sp: Span) -> Type {
        let n = names.len();
        let segments = names
            .iter()
            .enumerate()
            .map(|(i, s)| PathSegment { ident: Ident { name: s.to_string(), span: sp }, args: if i + 1 == n { Some(args.clone()) } else { None } })
            .collect();
        Type { kind: TypeKind::Path(Path { segments, span: sp }), span: sp }
    }
    fn ident_pat(name: &str, mutable: bool, sp: Span) -> Pat {
        Pat { kind: PatKind::Ident { name: Ident { name: name.into(), span: sp }, mutable, by_ref: None }, span: sp }
    }
    fn name_expr(name: &str, sp: Span) -> Expr {
        Expr { kind: ExprKind::Name(Ident { name: name.into(), span: sp }), span: sp }
    }
    fn let_stmt(name: &str, init: Expr, sp: Span) -> Stmt {
        Stmt::Let { pat: Self::ident_pat(name, true, sp), ty: None, init: Some(init), els: None, span: sp }
    }
    fn mut_ref(e: Expr, sp: Span) -> Expr {
        Expr { kind: ExprKind::Ref { mutable: true, inner: Box::new(e) }, span: sp }
    }
    fn shared_ref(e: Expr, sp: Span) -> Expr {
        Expr { kind: ExprKind::Ref { mutable: false, inner: Box::new(e) }, span: sp }
    }
    /// `async` の本体（§7.13）：
    /// `std.task.Future.coroutine({ let __once = std.task.Once {}; move |__cx: *mut std.task.Context| -> R { std.task.Once.consume(__once); 本体 } })`。
    /// 本体は状態機械に変換される（`.await` で中断し、次の poll で続きから再開する。coroutine.rs）。
    /// `__once` を本体の中で消費して、クロージャを常に FnOnce（環境を値で受け取る）にする
    fn future_of(body: Expr, ret: Option<Type>, sp: Span) -> Expr {
        Self::future_with(body, ret, "coroutine", sp)
    }
    /// future_of と同じだが、Future を作る関数（`coroutine`・`coroutine_borrowed`）を選ぶ
    fn future_with(body: Expr, ret: Option<Type>, ctor: &str, sp: Span) -> Expr {
        let once_lit = Expr { kind: ExprKind::StructLit { path: Box::new(Self::std_path_expr(&["std", "task", "Once"], sp)), fields: vec![], base: None }, span: sp };
        let consume = Self::call_std(&["std", "task", "Once", "consume"], vec![Self::name_expr("__once", sp)], sp);
        let inner = Block { stmts: vec![Stmt::Expr { expr: consume, semi: true }], tail: Some(Box::new(body)), span: sp };
        let cx_ty = Type { kind: TypeKind::Ptr { mutable: true, inner: Box::new(Self::std_type(&["std", "task", "Context"], vec![], sp)) }, span: sp };
        let param = ClosureParam { pat: Self::ident_pat("__cx", false, sp), ty: Some(cx_ty) };
        let c = Expr { kind: ExprKind::Closure { params: vec![param], ret, body: Box::new(Expr { kind: ExprKind::Block(inner), span: sp }), is_move: true }, span: sp };
        let once_let = Stmt::Let { pat: Self::ident_pat("__once", false, sp), ty: None, init: Some(once_lit), els: None, span: sp };
        let blk = Expr { kind: ExprKind::Block(Block { stmts: vec![once_let], tail: Some(Box::new(c)), span: sp }), span: sp };
        Self::call_std(&["std", "task", "Future", ctor], vec![blk], sp)
    }
    /// async の中の `e.await`：
    /// `{ let mut __aw = std.task.awaiting(e); let mut __out = std.task.slot_for(&__aw);
    ///    while std.task.poll_into(&mut __aw, __cx, &mut __out) {
    ///        std.task.suspend(__cx); if std.task.cancelled(__cx) { return std.task.abandon() } }
    ///    std.task.take_slot(__out) }`。
    /// `std.task.suspend` の呼出しが中断点になる（coroutine.rs が状態機械に変換する）。中断中の Future を drop すると、
    /// 本体は取消しの印を付けて再開され、`return` で抜ける。そのとき生きている局所変数は普通の return と同じに drop される
    fn await_of(e: Expr, sp: Span) -> Expr {
        let s1 = Self::let_stmt("__aw", Self::call_std(&["std", "task", "awaiting"], vec![e], sp), sp);
        let s2 = Self::let_stmt("__out", Self::call_std(&["std", "task", "slot_for"], vec![Self::shared_ref(Self::name_expr("__aw", sp), sp)], sp), sp);
        let cond = Self::call_std(
            &["std", "task", "poll_into"],
            vec![Self::mut_ref(Self::name_expr("__aw", sp), sp), Self::name_expr("__cx", sp), Self::mut_ref(Self::name_expr("__out", sp), sp)],
            sp,
        );
        let susp = Self::call_std(&["std", "task", "suspend"], vec![Self::name_expr("__cx", sp)], sp);
        let quit = Expr { kind: ExprKind::Return(Some(Box::new(Self::call_std(&["std", "task", "abandon"], vec![], sp)))), span: sp };
        let check = Expr {
            kind: ExprKind::If {
                cond: Box::new(Self::call_std(&["std", "task", "cancelled"], vec![Self::name_expr("__cx", sp)], sp)),
                then: Block { stmts: vec![Stmt::Expr { expr: quit, semi: true }], tail: None, span: sp },
                els: None,
            },
            span: sp,
        };
        let body = Block { stmts: vec![Stmt::Expr { expr: susp, semi: true }, Stmt::Expr { expr: check, semi: true }], tail: None, span: sp };
        let wl = Expr { kind: ExprKind::While { cond: Box::new(cond), body }, span: sp };
        let tail = Self::call_std(&["std", "task", "take_slot"], vec![Self::name_expr("__out", sp)], sp);
        Expr { kind: ExprKind::Block(Block { stmts: vec![s1, s2, Stmt::Expr { expr: wl, semi: true }], tail: Some(Box::new(tail)), span: sp }), span: sp }
    }

    fn fn_decl(&mut self, is_unsafe: bool, is_async: bool, abi: Option<String>) -> PResult<FnDecl> {
        let lo = self.span();
        self.expect(K::KwFn)?;
        let name = self.ident()?;
        let mut generics = self.generics()?;
        self.expect(K::LParen)?;
        let mut self_param = None;
        let mut params = vec![];
        let mut variadic = false;
        // self 引数
        let sp = self.span();
        if self.at(K::KwSelfValue) {
            self.bump();
            self_param = Some(SelfParam { kind: SelfKind::Value { mutable: false }, lifetime: None, span: sp });
        } else if self.at(K::KwMut) && self.peek_n(1) == K::KwSelfValue {
            self.bump();
            self.bump();
            self_param =
                Some(SelfParam { kind: SelfKind::Value { mutable: true }, lifetime: None, span: sp.to(self.prev_span()) });
        } else if self.at(K::Amp) {
            let save = self.pos;
            self.bump();
            let lt = if self.at(K::Lifetime) {
                let t = self.bump();
                Some(Ident { name: self.text_of(t)[1..].to_string(), span: t.span })
            } else {
                None
            };
            let m = self.eat(K::KwMut);
            if self.eat(K::KwSelfValue) {
                self_param = Some(SelfParam {
                    kind: if m { SelfKind::RefMut } else { SelfKind::Ref },
                    lifetime: lt,
                    span: sp.to(self.prev_span()),
                });
            } else {
                self.pos = save;
            }
        }
        // 型を書いた self：`self: Self`・`self: &Self`・`self: &mut Self`・`self: Box[Self]`（§3.2.1）
        if let Some(p) = self_param.as_mut() {
            if matches!(p.kind, SelfKind::Value { .. }) && self.at(K::Colon) {
                self.bump();
                let mutable = matches!(p.kind, SelfKind::Value { mutable: true });
                let t = self.ty()?;
                let is_self = |t: &Type| matches!(&t.kind, TypeKind::Path(pa) if pa.segments.len() == 1 && pa.segments[0].ident.name == "Self" && pa.segments[0].args.is_none());
                let kind = match &t.kind {
                    _ if is_self(&t) => Some(SelfKind::Value { mutable }),
                    TypeKind::Ref { lifetime, mutable: m, inner } if is_self(inner) && !mutable => {
                        p.lifetime = lifetime.clone();
                        Some(if *m { SelfKind::RefMut } else { SelfKind::Ref })
                    }
                    TypeKind::Path(pa)
                        if pa.segments.last().is_some_and(|sg| {
                            sg.ident.name == "Box" && matches!(sg.args.as_deref(), Some([GenericArg::Type(a)]) if is_self(a))
                        }) =>
                    {
                        Some(SelfKind::Box { mutable })
                    }
                    _ => None,
                };
                match kind {
                    Some(k) => p.kind = k,
                    None => self.errors.push(Diagnostic::error("E0020", "syntax-bad-self-type").span(t.span)),
                }
                p.span = p.span.to(self.prev_span());
            }
        }
        if self_param.is_some() && !self.at(K::RParen) {
            self.expect(K::Comma)?;
        }
        while !self.at(K::RParen) {
            if self.at(K::DotDot) && self.peek_n(1) == K::Dot {
                self.bump();
                self.bump();
                variadic = true;
                break;
            }
            let pat = self.pat_no_or()?;
            self.expect(K::Colon)?;
            let ty = self.ty()?;
            params.push(Param { pat, ty });
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RParen)?;
        let ret = if self.eat(K::Arrow) { Some(self.ty()?) } else { None };
        self.where_clause(&mut generics)?;
        let saved_async = std::mem::replace(&mut self.in_async, is_async);
        let body = if self.at(K::LBrace) { Some(self.block()) } else { None };
        self.in_async = saved_async;
        let mut body = match body {
            Some(b) => Some(b?),
            None => None,
        };
        let mut ret = ret;
        let mut generics = generics;
        let mut self_param = self_param;
        let mut params = params;
        // 借用を引数に取る async fn：寿命 'lt を1つ決め、省略した参照をすべて 'lt にして、
        // `Borrowed['lt, R]` を返す（本体は引数の借用を捕捉する Future。借用した値より長く生きられない）
        let mut borrowed_lt: Option<Ident> = None;
        let mut bad = false;
        if is_async && name.name != "main" {
            let self_ref = self_param.as_ref().map_or(false, |p| matches!(p.kind, SelfKind::Ref | SelfKind::RefMut));
            if self_ref || params.iter().any(|p| Self::type_has_ref(&p.ty)) {
                let mut named: Vec<Ident> = vec![];
                if let Some(l) = self_param.as_ref().and_then(|p| p.lifetime.clone()) {
                    named.push(l);
                }
                for p in &params {
                    Self::named_lifetimes(&p.ty, &mut named);
                }
                if let Some(r) = &ret {
                    Self::named_lifetimes(r, &mut named);
                }
                named.retain(|l| l.name != "static");
                let mut distinct: Vec<Ident> = vec![];
                for l in named {
                    if !distinct.iter().any(|d| d.name == l.name) {
                        distinct.push(l);
                    }
                }
                if distinct.len() > 1 {
                    self.error_at(distinct[1].span, "E2019", "typeck-async-many-lifetimes", &[]);
                    bad = true;
                } else {
                    let lt = match distinct.pop() {
                        Some(l) => l,
                        None => {
                            let l = Ident { name: "__fut".into(), span: name.span };
                            generics.params.insert(0, GenericParam { name: l.clone(), kind: GenericParamKind::Lifetime });
                            l
                        }
                    };
                    if let Some(p) = self_param.as_mut() {
                        if matches!(p.kind, SelfKind::Ref | SelfKind::RefMut) && p.lifetime.is_none() {
                            p.lifetime = Some(lt.clone());
                        }
                    }
                    for p in params.iter_mut() {
                        Self::fill_lifetimes(&mut p.ty, &lt);
                    }
                    if let Some(r) = ret.as_mut() {
                        Self::fill_lifetimes(r, &lt);
                    }
                    borrowed_lt = Some(lt);
                }
            }
        }
        if is_async && !bad {
            // `async fn f(…) -> R { 本体 }` を `fn f(…) -> std.task.Future[R] { std.task.Future.coroutine(…本体…) }`（future_of）
            // に置き換える。`async fn main` は本体を待って実行する（戻り値の型は変えない）
            let sp = name.span;
            let r = ret.clone().unwrap_or(Type { kind: TypeKind::Tuple(vec![]), span: sp });
            let is_main = name.name == "main";
            if !is_main {
                ret = Some(match &borrowed_lt {
                    Some(lt) => Self::std_type(&["std", "task", "Borrowed"], vec![GenericArg::Lifetime(lt.clone()), GenericArg::Type(r.clone())], sp),
                    None => Self::std_type(&["std", "task", "Future"], vec![GenericArg::Type(r.clone())], sp),
                });
            }
            let ctor = if borrowed_lt.is_some() { "coroutine_borrowed" } else { "coroutine" };
            body = body.map(|b| {
                let bsp = b.span;
                let fut = Self::future_with(Expr { kind: ExprKind::Block(b), span: bsp }, Some(r), ctor, bsp);
                let tail = if is_main { Self::call_std(&["std", "task", "block_on"], vec![fut], bsp) } else { fut };
                Block { stmts: vec![], tail: Some(Box::new(tail)), span: bsp }
            });
        }
        Ok(FnDecl {
            name,
            generics,
            self_param,
            params,
            ret,
            body,
            is_unsafe,
            is_async,
            abi,
            variadic,
            span: lo.to(self.prev_span()),
        })
    }

    fn fields_named(&mut self) -> PResult<Vec<FieldDef>> {
        self.expect(K::LBrace)?;
        let mut fields = vec![];
        loop {
            while self.eat(K::Newline) || self.eat(K::Comma) {}
            if self.at(K::RBrace) {
                break;
            }
            let (is_pub, pkg_only) = self.vis();
            let name = self.ident()?;
            self.expect(K::Colon)?;
            let ty = self.ty()?;
            fields.push(FieldDef { is_pub, pkg_only, name, ty });
            if !(self.at(K::Comma) || self.at(K::Newline) || self.at(K::RBrace)) {
                self.expected("`,` or newline");
                return Err(());
            }
        }
        self.expect(K::RBrace)?;
        Ok(fields)
    }

    /// 可視性：なし・`pub`・`pub(package)`（§3.8）。(公開か, パッケージの中だけか) を返す
    fn vis(&mut self) -> (bool, bool) {
        if !self.eat(K::KwPub) {
            return (false, false);
        }
        if self.at(K::LParen) && self.peek_n(2) == K::RParen && self.pos + 1 < self.toks.len() {
            let t = self.toks[self.pos + 1];
            let w = self.text_of(t);
            if w == "package" && t.kind == K::Ident {
                self.bump();
                self.bump();
                self.bump();
                return (true, true);
            }
            // Rust の `pub(crate)`・`pub(super)`・`pub(self)` は書けない。`pub(package)` を案内する
            if matches!(w, "crate" | "super" | "self" | "in") {
                self.errors.push(
                    Diagnostic::error("E0010", "syntax-expected")
                        .arg("expected", "`package`")
                        .arg("found", format!("`{}`", w))
                        .span(t.span)
                        .note("syntax-vis-only-package"),
                );
                self.bump();
                self.bump();
                self.bump();
                return (true, true);
            }
        }
        (true, false)
    }

    fn fields_tuple(&mut self) -> PResult<Vec<FieldDef>> {
        self.expect(K::LParen)?;
        let mut fields = vec![];
        let mut i = 0;
        while !self.at(K::RParen) {
            let (is_pub, pkg_only) = self.vis();
            let ty = self.ty()?;
            fields.push(FieldDef { is_pub, pkg_only, name: Ident { name: i.to_string(), span: ty.span }, ty });
            i += 1;
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RParen)?;
        Ok(fields)
    }

    /// `union 名前[引数] { フィールド }`（`union` は文脈依存の語。§3.4a）
    fn union_def(&mut self) -> PResult<StructDef> {
        self.bump();
        let name = self.ident()?;
        let mut generics = self.generics()?;
        self.where_clause(&mut generics)?;
        if !self.at(K::LBrace) {
            self.expected("`{` (a union has named fields)");
            return Err(());
        }
        let data = VariantData::Named(self.fields_named()?);
        Ok(StructDef { name, generics, data, is_union: true })
    }

    fn struct_def(&mut self) -> PResult<StructDef> {
        self.expect(K::KwStruct)?;
        let name = self.ident()?;
        let mut generics = self.generics()?;
        self.where_clause(&mut generics)?;
        let data = if self.at(K::LBrace) {
            VariantData::Named(self.fields_named()?)
        } else if self.at(K::LParen) {
            VariantData::Tuple(self.fields_tuple()?)
        } else {
            VariantData::Unit
        };
        Ok(StructDef { name, generics, data, is_union: false })
    }

    fn enum_def(&mut self) -> PResult<EnumDef> {
        self.expect(K::KwEnum)?;
        let name = self.ident()?;
        let mut generics = self.generics()?;
        self.where_clause(&mut generics)?;
        self.expect(K::LBrace)?;
        let mut variants = vec![];
        loop {
            while self.eat(K::Newline) || self.eat(K::Comma) {}
            if self.at(K::RBrace) {
                break;
            }
            // バリアントの属性（`@default`。§8.8）
            let mut attrs = vec![];
            while self.at(K::At) {
                attrs.push(self.attr()?);
                while self.eat(K::Newline) {}
            }
            let vname = self.ident()?;
            let data = if self.at(K::LParen) {
                VariantData::Tuple(self.fields_tuple()?)
            } else if self.at(K::LBrace) {
                VariantData::Named(self.fields_named()?)
            } else {
                VariantData::Unit
            };
            // 判別値の明示 `A = 式`（§3.4.1）
            let discr = if self.eat(K::Eq) { Some(self.expr()?) } else { None };
            let span = vname.span.to(self.prev_span());
            variants.push(Variant { name: vname, data, span, discr, attrs });
        }
        self.expect(K::RBrace)?;
        Ok(EnumDef { name, generics, variants })
    }

    fn assoc_items(&mut self) -> PResult<Vec<Item>> {
        self.expect(K::LBrace)?;
        let mut items = vec![];
        loop {
            self.skip_seps();
            if self.at(K::RBrace) || self.at(K::Eof) {
                break;
            }
            let start = self.pos;
            match self.item() {
                Ok(i) => items.push(i),
                Err(()) => {
                    self.recover();
                    if self.pos == start {
                        self.bump();
                    }
                }
            }
        }
        self.expect(K::RBrace)?;
        Ok(items)
    }

    fn trait_def(&mut self) -> PResult<TraitDef> {
        self.expect(K::KwTrait)?;
        let name = self.ident()?;
        let mut generics = self.generics()?;
        let supertraits = if self.eat(K::Colon) { self.bounds()? } else { vec![] };
        self.where_clause(&mut generics)?;
        let items = self.assoc_items()?;
        Ok(TraitDef { name, generics, supertraits, items, is_unsafe: false })
    }

    fn impl_def(&mut self) -> PResult<ImplDef> {
        self.expect(K::KwImpl)?;
        let mut generics = self.generics()?;
        let first = self.ty()?;
        let (trait_, self_ty) = if self.eat(K::KwFor) {
            let p = match first.kind {
                TypeKind::Path(p) => p,
                _ => {
                    self.error_at(first.span, "E0012", "syntax-expected-trait", &[]);
                    return Err(());
                }
            };
            (Some(p), self.ty()?)
        } else {
            (None, first)
        };
        self.where_clause(&mut generics)?;
        let items = self.assoc_items()?;
        Ok(ImplDef { generics, trait_, self_ty, items, is_unsafe: false })
    }

    fn type_alias(&mut self) -> PResult<TypeAlias> {
        self.expect(K::KwType)?;
        let name = self.ident()?;
        let mut generics = self.generics()?;
        let bounds = if self.eat(K::Colon) { self.bounds()? } else { vec![] };
        // ジェネリックな関連型の where 節（`type Item['a] where Self: 'a`・`type Item['a] = &'a T where Self: 'a`。§8.4.2）
        self.where_clause(&mut generics)?;
        let ty = if self.eat(K::Eq) { Some(self.ty()?) } else { None };
        self.where_clause(&mut generics)?;
        Ok(TypeAlias { name, generics, bounds, ty })
    }

    fn use_decl(&mut self) -> PResult<UseDecl> {
        let lo = self.expect(K::KwUse)?.span;
        let mut prefix = vec![];
        loop {
            if self.at(K::LBrace) {
                self.bump();
                let mut names = vec![];
                loop {
                    while self.eat(K::Newline) {}
                    if self.at(K::RBrace) {
                        break;
                    }
                    let n = self.use_ident()?;
                    let r = if self.eat(K::KwAs) { Some(self.ident()?) } else { None };
                    names.push((n, r));
                    while self.eat(K::Newline) {}
                    if !self.eat(K::Comma) {
                        break;
                    }
                }
                while self.eat(K::Newline) {}
                self.expect(K::RBrace)?;
                return Ok(UseDecl { tree: UseTree::Group { prefix, names }, span: lo.to(self.prev_span()) });
            }
            if self.eat(K::Star) {
                return Ok(UseDecl { tree: UseTree::Glob { prefix }, span: lo.to(self.prev_span()) });
            }
            prefix.push(self.use_ident()?);
            if !self.eat(K::Dot) {
                break;
            }
        }
        let rename = if self.eat(K::KwAs) { Some(self.ident()?) } else { None };
        Ok(UseDecl { tree: UseTree::Simple { path: prefix, rename }, span: lo.to(self.prev_span()) })
    }

    fn use_ident(&mut self) -> PResult<Ident> {
        let t = self.tok();
        if matches!(t.kind, K::KwSelfValue | K::KwSelfType) {
            self.bump();
            return Ok(Ident { name: self.text_of(t).to_string(), span: t.span });
        }
        self.ident()
    }

    // ------------- types -------------
    fn ty(&mut self) -> PResult<Type> {
        let lo = self.span();
        let kind = match self.peek() {
            K::Amp | K::AndAnd => {
                let double = self.at(K::AndAnd);
                self.bump();
                let lifetime = if self.at(K::Lifetime) {
                    let t = self.bump();
                    Some(Ident { name: self.text_of(t)[1..].to_string(), span: t.span })
                } else {
                    None
                };
                let mutable = self.eat(K::KwMut);
                let inner = self.ty()?;
                let k = TypeKind::Ref { lifetime, mutable, inner: Box::new(inner) };
                if double {
                    let sp = lo.to(self.prev_span());
                    TypeKind::Ref { lifetime: None, mutable: false, inner: Box::new(Type { kind: k, span: sp }) }
                } else {
                    k
                }
            }
            K::Star => {
                self.bump();
                let mutable = if self.eat(K::KwMut) {
                    true
                } else {
                    self.expect(K::KwConst)?;
                    false
                };
                TypeKind::Ptr { mutable, inner: Box::new(self.ty()?) }
            }
            K::LBracket => {
                self.bump();
                if self.eat(K::RBracket) {
                    TypeKind::Slice(Box::new(self.ty()?))
                } else {
                    let save = self.no_struct;
                    self.no_struct = false;
                    let len = self.expr();
                    self.no_struct = save;
                    let len = len?;
                    self.expect(K::RBracket)?;
                    TypeKind::Array { len: Box::new(len), elem: Box::new(self.ty()?) }
                }
            }
            K::LParen => {
                self.bump();
                let mut elems = vec![];
                let mut trailing_comma = false;
                while !self.at(K::RParen) {
                    elems.push(self.ty()?);
                    trailing_comma = false;
                    if !self.eat(K::Comma) {
                        break;
                    }
                    trailing_comma = true;
                }
                self.expect(K::RParen)?;
                if elems.len() == 1 && !trailing_comma {
                    return Ok(elems.pop().unwrap());
                }
                TypeKind::Tuple(elems)
            }
            K::Bang => {
                self.bump();
                TypeKind::Never
            }
            K::Underscore => {
                self.bump();
                TypeKind::Infer
            }
            K::KwFor if self.peek_n(1) == K::LBracket => {
                // `for['a] fn(&'a T) -> &'a U`（§8.12.1）
                let binder = self.for_binder()?;
                if !(self.at(K::KwFn) || self.at(K::KwExtern)) {
                    self.expected("`fn` after `for[...]`");
                    return Err(());
                }
                let mut t = self.ty()?;
                Self::unbind_lifetimes_ty(&mut t, &binder);
                t.kind
            }
            K::KwExtern | K::KwFn => {
                // `extern "C" fn(…) -> R`（C の呼出し規約の関数ポインタ、§11.5.3）
                let abi_c = if self.at(K::KwExtern) {
                    self.bump();
                    if self.at(K::Str) {
                        self.bump();
                    }
                    true
                } else {
                    false
                };
                self.expect(K::KwFn)?;
                self.expect(K::LParen)?;
                let mut params = vec![];
                while !self.at(K::RParen) {
                    params.push(self.ty()?);
                    if !self.eat(K::Comma) {
                        break;
                    }
                }
                self.expect(K::RParen)?;
                let ret = if self.eat(K::Arrow) { Some(Box::new(self.ty()?)) } else { None };
                TypeKind::Fn { params, ret, abi_c }
            }
            K::KwDyn => {
                self.bump();
                let bs = self.bounds()?;
                if bs.iter().filter(|b| !(b.segments.len() == 1 && b.segments[0].ident.name.starts_with('\''))).count() >= 2 {
                    self.dyns.push(bs.clone());
                }
                TypeKind::Dyn(bs)
            }
            K::KwImpl => {
                self.bump();
                TypeKind::Impl(self.bounds()?)
            }
            K::Ident | K::KwSelfType | K::RawIdent => TypeKind::Path(self.path_ty()?),
            _ => {
                self.expected("type");
                return Err(());
            }
        };
        Ok(Type { kind, span: lo.to(self.prev_span()) })
    }

    fn path_ty(&mut self) -> PResult<Path> {
        let lo = self.span();
        let mut segments = vec![];
        loop {
            let ident = if self.at(K::KwSelfType) {
                let t = self.bump();
                Ident { name: "Self".into(), span: t.span }
            } else {
                self.ident()?
            };
            let args = if self.at(K::LBracket) {
                Some(self.generic_args()?)
            } else if self.at(K::LParen) && matches!(ident.name.as_str(), "Fn" | "FnMut" | "FnOnce") {
                // 糖衣構文 `Fn(A, B) -> R` は `Fn[(A, B), R]` を表す
                let plo = self.span();
                self.bump();
                let mut params = vec![];
                while !self.at(K::RParen) {
                    params.push(self.ty()?);
                    if !self.eat(K::Comma) {
                        break;
                    }
                }
                self.expect(K::RParen)?;
                let args_ty = Type { kind: TypeKind::Tuple(params), span: plo.to(self.prev_span()) };
                let ret = if self.eat(K::Arrow) {
                    self.ty()?
                } else {
                    Type { kind: TypeKind::Tuple(vec![]), span: self.prev_span() }
                };
                Some(vec![GenericArg::Type(args_ty), GenericArg::Type(ret)])
            } else {
                None
            };
            segments.push(PathSegment { ident, args });
            if self.at(K::Dot) && matches!(self.peek_n(1), K::Ident | K::RawIdent) {
                self.bump();
            } else {
                break;
            }
        }
        Ok(Path { segments, span: lo.to(self.prev_span()) })
    }

    fn generic_args(&mut self) -> PResult<Vec<GenericArg>> {
        self.expect(K::LBracket)?;
        let mut args = vec![];
        while !self.at(K::RBracket) {
            args.push(self.generic_arg()?);
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.expect(K::RBracket)?;
        Ok(args)
    }

    fn generic_arg(&mut self) -> PResult<GenericArg> {
        if self.at(K::Lifetime) {
            let t = self.bump();
            return Ok(GenericArg::Lifetime(Ident { name: self.text_of(t)[1..].to_string(), span: t.span }));
        }
        // 値引数：整数・`bool`・`char` のリテラル、`{ 式 }`（§8.1）
        if matches!(self.peek(), K::Int | K::LBrace | K::Minus | K::KwTrue | K::KwFalse | K::Char) {
            let e = self.unary()?;
            return Ok(GenericArg::Const(e));
        }
        // 関連型の束縛 `Item = T`
        if self.at(K::Ident) && self.peek_n(1) == K::Eq {
            let name = self.ident()?;
            self.bump();
            return Ok(GenericArg::Binding(name, self.ty()?));
        }
        Ok(GenericArg::Type(self.ty()?))
    }

    // ------------- patterns -------------
    fn pat(&mut self) -> PResult<Pat> {
        let lo = self.span();
        let mut first = self.pat_no_or()?;
        if self.at(K::Pipe) {
            let mut alts = vec![first];
            while self.eat(K::Pipe) {
                alts.push(self.pat_no_or()?);
            }
            first = Pat { kind: PatKind::Or(alts), span: lo.to(self.prev_span()) };
        }
        Ok(first)
    }

    /// n 個先のトークンが範囲のパターンの端（リテラルか負号）になりうるか
    fn range_pat_bound_follows(&self, n: usize) -> bool {
        matches!(self.peek_n(n), K::Int | K::Float | K::Char | K::Byte | K::Minus)
    }

    /// 範囲のパターンの端：リテラルのほか、定数・関連定数のパス（`LO`・`i32.MIN`・`m.LIMIT`。§6.2）
    fn range_pat_end_follows(&self, n: usize) -> bool {
        self.range_pat_bound_follows(n) || matches!(self.peek_n(n), K::Ident | K::RawIdent | K::KwSelfType)
    }

    fn lit_pat_expr(&mut self) -> PResult<Expr> {
        let lo = self.span();
        if self.eat(K::Minus) {
            let e = self.lit_pat_expr()?;
            return Ok(Expr { kind: ExprKind::Unary(UnOp::Neg, Box::new(e)), span: lo.to(self.prev_span()) });
        }
        if matches!(self.peek(), K::Ident | K::RawIdent | K::KwSelfType) {
            let path = self.path_ty()?;
            return Ok(Self::path_to_expr(&path));
        }
        self.primary()
    }

    /// パス `a.b.C` を名前とフィールドの式の連なりにする（名前解決で定数として解決する）
    fn path_to_expr(path: &Path) -> Expr {
        let mut e: Option<Expr> = None;
        for seg in &path.segments {
            e = Some(match e.take() {
                None if seg.ident.name == "Self" => Expr { kind: ExprKind::SelfType, span: seg.ident.span },
                None => Expr { kind: ExprKind::Name(seg.ident.clone()), span: seg.ident.span },
                Some(b) => {
                    let sp = b.span.to(seg.ident.span);
                    Expr { kind: ExprKind::Field(Box::new(b), seg.ident.clone()), span: sp }
                }
            });
        }
        e.unwrap()
    }

    /// 下端を読んだ後の `..`・`..=` と上端（`..=` では上端を省けない：E0019）
    fn range_pat_rest(&mut self, lo_e: Expr) -> PResult<PatKind> {
        let inclusive = self.bump().kind == K::DotDotEq;
        if inclusive && !self.range_pat_end_follows(0) {
            let sp = self.prev_span();
            self.errors.push(Diagnostic::error("E0019", "syntax-range-pattern-no-end").span(sp));
        }
        let hi = if !self.range_pat_end_follows(0) { None } else { Some(Box::new(self.lit_pat_expr()?)) };
        Ok(PatKind::Range { lo: Some(Box::new(lo_e)), hi, inclusive })
    }

    /// `ref` に名前か `mut 名前` が続くか（`ref` は束縛のパターンの先頭でだけキーワード）
    fn at_ref_binding(&self) -> bool {
        self.at(K::Ident)
            && self.text_of(self.tok()) == "ref"
            && (matches!(self.peek_n(1), K::Ident | K::RawIdent) || self.peek_n(1) == K::KwMut && matches!(self.peek_n(2), K::Ident | K::RawIdent))
    }

    /// `ref`（と `mut`）を読み、可変の参照なら true
    fn ref_prefix(&mut self) -> bool {
        self.bump();
        self.eat(K::KwMut)
    }

    fn pat_no_or(&mut self) -> PResult<Pat> {
        let lo = self.span();
        let kind = match self.peek() {
            K::Underscore => {
                self.bump();
                PatKind::Wild
            }
            // `..=9`・`..9`：下端を省いた範囲のパターン（`..` の後に値がなければ残りのパターン）
            K::DotDotEq => {
                self.bump();
                if !self.range_pat_end_follows(0) {
                    self.expected("pattern");
                    return Err(());
                }
                let hi = self.lit_pat_expr()?;
                PatKind::Range { lo: None, hi: Some(Box::new(hi)), inclusive: true }
            }
            K::DotDot if self.range_pat_bound_follows(1) => {
                self.bump();
                let hi = self.lit_pat_expr()?;
                PatKind::Range { lo: None, hi: Some(Box::new(hi)), inclusive: false }
            }
            K::DotDot => {
                self.bump();
                PatKind::Rest
            }
            K::KwMut => {
                self.bump();
                let name = self.ident()?;
                if self.eat(K::At) {
                    let sub = self.pat_no_or()?;
                    PatKind::Bind { name, mutable: true, by_ref: None, sub: Box::new(sub) }
                } else {
                    PatKind::Ident { name, mutable: true, by_ref: None }
                }
            }
            // `ref x`・`ref mut x`・`ref x @ p`（文脈依存のキーワード。§6.5）
            K::Ident if self.at_ref_binding() => {
                let by_ref = Some(self.ref_prefix());
                let name = self.ident()?;
                if self.eat(K::At) {
                    let sub = self.pat_no_or()?;
                    PatKind::Bind { name, mutable: false, by_ref, sub: Box::new(sub) }
                } else {
                    PatKind::Ident { name, mutable: false, by_ref }
                }
            }
            K::LBracket => {
                self.bump();
                let mut elems = vec![];
                loop {
                    while self.eat(K::Newline) {}
                    if self.at(K::RBracket) {
                        break;
                    }
                    elems.push(self.pat()?);
                    while self.eat(K::Newline) {}
                    if !self.eat(K::Comma) {
                        break;
                    }
                }
                while self.eat(K::Newline) {}
                self.expect(K::RBracket)?;
                PatKind::Slice(elems)
            }
            K::Amp | K::AndAnd => {
                let dbl = self.at(K::AndAnd);
                self.bump();
                let mutable = self.eat(K::KwMut);
                let inner = self.pat_no_or()?;
                let p = PatKind::Ref { mutable, inner: Box::new(inner) };
                if dbl {
                    let sp = lo.to(self.prev_span());
                    PatKind::Ref { mutable: false, inner: Box::new(Pat { kind: p, span: sp }) }
                } else {
                    p
                }
            }
            K::LParen => {
                self.bump();
                let mut elems = vec![];
                let mut trailing = false;
                while !self.at(K::RParen) {
                    elems.push(self.pat()?);
                    trailing = false;
                    if !self.eat(K::Comma) {
                        break;
                    }
                    trailing = true;
                }
                self.expect(K::RParen)?;
                if elems.len() == 1 && !trailing {
                    return Ok(elems.pop().unwrap());
                }
                PatKind::Tuple(elems)
            }
            K::Int | K::Float | K::Str | K::RawStr | K::Char | K::Byte | K::KwTrue | K::KwFalse | K::Minus => {
                let e = self.lit_pat_expr()?;
                if self.at(K::DotDot) || self.at(K::DotDotEq) {
                    // `1..`：上端を省いた範囲
                    self.range_pat_rest(e)?
                } else {
                    PatKind::Lit(Box::new(e))
                }
            }
            K::Ident | K::KwSelfType | K::RawIdent => {
                let path = self.path_ty()?;
                // 定数・関連定数を下端とする範囲（`LO..=HI`・`i32.MIN..=-1`。§6.2）
                if (self.at(K::DotDot) || self.at(K::DotDotEq)) && path.segments.iter().all(|s| s.args.is_none()) {
                    let e = Self::path_to_expr(&path);
                    let k = self.range_pat_rest(e)?;
                    return Ok(Pat { kind: k, span: lo.to(self.prev_span()) });
                }
                if self.at(K::LParen) {
                    self.bump();
                    let mut elems = vec![];
                    let mut rest = false;
                    while !self.at(K::RParen) {
                        if self.at(K::DotDot) && matches!(self.peek_n(1), K::RParen | K::Comma) {
                            self.bump();
                            rest = true;
                        } else {
                            elems.push(self.pat()?);
                        }
                        if !self.eat(K::Comma) {
                            break;
                        }
                    }
                    self.expect(K::RParen)?;
                    PatKind::TupleStruct { path, elems, rest }
                } else if self.at(K::LBrace) && !self.no_struct {
                    self.bump();
                    let mut fields = vec![];
                    let mut rest = false;
                    loop {
                        while self.eat(K::Newline) {}
                        if self.at(K::RBrace) {
                            break;
                        }
                        if self.eat(K::DotDot) {
                            rest = true;
                            while self.eat(K::Newline) {}
                            break;
                        }
                        let by_ref = if self.at_ref_binding() { Some(self.ref_prefix()) } else { None };
                        let mutable = by_ref.is_none() && self.eat(K::KwMut);
                        let name = self.ident()?;
                        let p = if !mutable && by_ref.is_none() && self.eat(K::Colon) {
                            self.pat()?
                        } else {
                            Pat { kind: PatKind::Ident { name: name.clone(), mutable, by_ref }, span: name.span }
                        };
                        fields.push((name, p));
                        while self.eat(K::Newline) {}
                        if !self.eat(K::Comma) {
                            break;
                        }
                    }
                    while self.eat(K::Newline) {}
                    self.expect(K::RBrace)?;
                    PatKind::Struct { path, fields, rest }
                } else if path.segments.len() == 1 && path.segments[0].args.is_none() && path.segments[0].ident.name != "Self" {
                    if self.eat(K::At) {
                        let sub = self.pat_no_or()?;
                        PatKind::Bind { name: path.segments[0].ident.clone(), mutable: false, by_ref: None, sub: Box::new(sub) }
                    } else {
                        PatKind::Ident { name: path.segments[0].ident.clone(), mutable: false, by_ref: None }
                    }
                } else {
                    PatKind::Path(path)
                }
            }
            _ => {
                self.expected("pattern");
                return Err(());
            }
        };
        Ok(Pat { kind, span: lo.to(self.prev_span()) })
    }

    // ------------- statements / blocks -------------
    fn block(&mut self) -> PResult<Block> {
        let lo = self.expect(K::LBrace)?.span;
        let save = self.no_struct;
        self.no_struct = false;
        let mut stmts: Vec<Stmt> = vec![];
        loop {
            self.skip_seps();
            if self.at(K::RBrace) || self.at(K::Eof) {
                break;
            }
            let start = self.pos;
            match self.stmt() {
                Ok(s) => stmts.push(s),
                Err(()) => {
                    self.recover();
                    if self.pos == start {
                        self.bump();
                    }
                }
            }
        }
        self.no_struct = save;
        self.expect(K::RBrace)?;
        let mut tail = None;
        if let Some(Stmt::Expr { semi: false, .. }) = stmts.last() {
            if let Some(Stmt::Expr { expr, .. }) = stmts.pop() {
                tail = Some(Box::new(expr));
            }
        }
        Ok(Block { stmts, tail, span: lo.to(self.prev_span()) })
    }

    fn end_stmt(&mut self) -> PResult<bool> {
        match self.peek() {
            K::Semi => {
                self.bump();
                Ok(true)
            }
            K::Newline => {
                self.bump();
                Ok(false)
            }
            K::RBrace | K::Eof => Ok(false),
            _ => {
                self.expected("newline or `;`");
                // `}` の後の同じ行に次の文を書いた（§2.5）：`;` か改行が要る
                if self.pos > 0 && self.toks[self.pos - 1].kind == K::RBrace {
                    let rb = self.prev_span();
                    if let Some(d) = self.errors.last_mut() {
                        let d2 = std::mem::replace(d, Diagnostic::error("E0010", "syntax-expected"));
                        *d = d2.note("syntax-stmt-after-brace").fix(rb, "};", "syntax-stmt-after-brace.fix");
                    }
                }
                Err(())
            }
        }
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let lo = self.span();
        match self.peek() {
            K::KwLet => {
                self.bump();
                let pat = self.pat()?;
                let ty = if self.eat(K::Colon) { Some(self.ty()?) } else { None };
                let init = if self.eat(K::Eq) { Some(self.expr()?) } else { None };
                // let p = e else { … }
                let els = if init.is_some() && self.at(K::KwElse) {
                    self.bump();
                    Some(self.block()?)
                } else {
                    None
                };
                let span = lo.to(self.prev_span());
                self.end_stmt()?;
                Ok(Stmt::Let { pat, ty, init, els, span })
            }
            K::KwFn | K::KwStruct | K::KwEnum | K::KwUse | K::KwTrait | K::KwImpl | K::KwType | K::At | K::KwConst | K::KwStatic => {
                Ok(Stmt::Item(self.item()?))
            }
            K::KwUnsafe if self.peek_n(1) == K::KwFn => Ok(Stmt::Item(self.item()?)),
            K::KwAsync if self.peek_n(1) == K::KwFn => Ok(Stmt::Item(self.item()?)),
            K::Ident if self.text_of(self.tok()) == "union" && self.peek_n(1) == K::Ident && matches!(self.peek_n(2), K::LBrace | K::LBracket) => {
                Ok(Stmt::Item(self.item()?))
            }
            _ => {
                let e = self.expr()?;
                let k = self.peek();
                if k.is_assign_op() {
                    self.bump();
                    let op = match k {
                        K::Eq => None,
                        K::PlusEq => Some(BinOp::Add),
                        K::MinusEq => Some(BinOp::Sub),
                        K::StarEq => Some(BinOp::Mul),
                        K::SlashEq => Some(BinOp::Div),
                        K::PercentEq => Some(BinOp::Rem),
                        K::CaretEq => Some(BinOp::BitXor),
                        K::AmpEq => Some(BinOp::BitAnd),
                        K::PipeEq => Some(BinOp::BitOr),
                        K::ShlEq => Some(BinOp::Shl),
                        _ => Some(BinOp::Shr),
                    };
                    let rhs = self.expr()?;
                    let span = lo.to(self.prev_span());
                    self.end_stmt()?;
                    return Ok(Stmt::Assign { lhs: e, op, rhs, span });
                }
                let semi = self.end_stmt()?;
                Ok(Stmt::Expr { expr: e, semi })
            }
        }
    }

    // ------------- expressions -------------
    fn expr(&mut self) -> PResult<Expr> {
        // 括弧・引数・ブロックなど入れ子の式の中では `let` を式として読まない
        let save = self.in_cond;
        self.in_cond = false;
        let r = self.range_expr();
        self.in_cond = save;
        r
    }

    fn assign_op(k: K) -> Option<Option<BinOp>> {
        Some(match k {
            K::Eq => None,
            K::PlusEq => Some(BinOp::Add),
            K::MinusEq => Some(BinOp::Sub),
            K::StarEq => Some(BinOp::Mul),
            K::SlashEq => Some(BinOp::Div),
            K::PercentEq => Some(BinOp::Rem),
            K::CaretEq => Some(BinOp::BitXor),
            K::AmpEq => Some(BinOp::BitAnd),
            K::PipeEq => Some(BinOp::BitOr),
            K::ShlEq => Some(BinOp::Shl),
            K::ShrEq => Some(BinOp::Shr),
            _ => return None,
        })
    }

    /// 式、または代入（match の腕・クロージャ本体で使う）
    fn expr_or_assign(&mut self) -> PResult<Expr> {
        let lo = self.span();
        let e = self.expr()?;
        if let Some(op) = Self::assign_op(self.peek()) {
            self.bump();
            let rhs = self.expr()?;
            return Ok(Expr { kind: ExprKind::Assign { lhs: Box::new(e), op, rhs: Box::new(rhs) }, span: lo.to(self.prev_span()) });
        }
        Ok(e)
    }

    fn expr_no_struct(&mut self) -> PResult<Expr> {
        let save = self.no_struct;
        self.no_struct = true;
        let r = self.expr();
        self.no_struct = save;
        r
    }

    fn can_start_expr(&self) -> bool {
        !matches!(
            self.peek(),
            K::RParen | K::RBracket | K::RBrace | K::Comma | K::Newline | K::Semi | K::Eof | K::FatArrow | K::Eq
        ) && !(self.no_struct && self.at(K::LBrace))
    }

    fn range_expr(&mut self) -> PResult<Expr> {
        let lo = self.span();
        if self.at(K::DotDot) || self.at(K::DotDotEq) {
            let inclusive = self.bump().kind == K::DotDotEq;
            let hi = if self.can_start_expr() { Some(Box::new(self.binary(1)?)) } else { None };
            return Ok(Expr { kind: ExprKind::Range { lo: None, hi, inclusive }, span: lo.to(self.prev_span()) });
        }
        let e = self.binary(1)?;
        if self.at(K::DotDot) || self.at(K::DotDotEq) {
            let inclusive = self.bump().kind == K::DotDotEq;
            let hi = if self.can_start_expr() { Some(Box::new(self.binary(1)?)) } else { None };
            let r = Expr { kind: ExprKind::Range { lo: Some(Box::new(e)), hi, inclusive }, span: lo.to(self.prev_span()) };
            if self.at(K::DotDot) || self.at(K::DotDotEq) {
                self.error_at(self.span(), "E0013", "syntax-chained-range", &[]);
                return Err(());
            }
            return Ok(r);
        }
        Ok(e)
    }

    fn binop_info(&self) -> Option<(BinOp, u8)> {
        Some(match self.peek() {
            K::OrOr => (BinOp::Or, 1),
            K::AndAnd => (BinOp::And, 2),
            K::EqEq => (BinOp::Eq, 3),
            K::Ne => (BinOp::Ne, 3),
            K::Lt => (BinOp::Lt, 3),
            K::Le => (BinOp::Le, 3),
            K::Gt => (BinOp::Gt, 3),
            K::Ge => (BinOp::Ge, 3),
            K::Pipe => (BinOp::BitOr, 4),
            K::Caret => (BinOp::BitXor, 5),
            K::Amp => (BinOp::BitAnd, 6),
            K::Shl => (BinOp::Shl, 7),
            K::Shr => (BinOp::Shr, 7),
            K::Plus => (BinOp::Add, 8),
            K::Minus => (BinOp::Sub, 8),
            K::Star => (BinOp::Mul, 9),
            K::Slash => (BinOp::Div, 9),
            K::Percent => (BinOp::Rem, 9),
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8) -> PResult<Expr> {
        let lo = self.span();
        let mut lhs = self.cast_expr()?;
        loop {
            let Some((op, prec)) = self.binop_info() else { break };
            if prec < min {
                break;
            }
            let op_span = self.bump().span;
            let rhs = self.binary(prec + 1)?;
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span: lo.to(self.prev_span()) };
            if op.is_comparison() {
                if let Some((op2, 3)) = self.binop_info() {
                    let sp = self.span();
                    self.errors.push(
                        Diagnostic::error("E0014", "syntax-chained-comparison")
                            .arg("a", op.symbol())
                            .arg("b", op2.symbol())
                            .span(sp)
                            .label(op_span, "syntax-chained-comparison.first")
                            .note("syntax-chained-comparison.help"),
                    );
                    return Err(());
                }
            }
        }
        Ok(lhs)
    }

    fn cast_expr(&mut self) -> PResult<Expr> {
        let lo = self.span();
        let mut e = self.unary()?;
        while self.at(K::KwAs) {
            self.bump();
            let t = self.ty()?;
            e = Expr { kind: ExprKind::Cast(Box::new(e), t), span: lo.to(self.prev_span()) };
        }
        Ok(e)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let lo = self.span();
        let kind = match self.peek() {
            K::Minus => {
                self.bump();
                ExprKind::Unary(UnOp::Neg, Box::new(self.unary()?))
            }
            K::Bang => {
                self.bump();
                ExprKind::Unary(UnOp::Not, Box::new(self.unary()?))
            }
            K::Star => {
                self.bump();
                ExprKind::Unary(UnOp::Deref, Box::new(self.unary()?))
            }
            K::Amp => {
                self.bump();
                let mutable = self.eat(K::KwMut);
                ExprKind::Ref { mutable, inner: Box::new(self.unary()?) }
            }
            K::AndAnd => {
                self.bump();
                let mutable = self.eat(K::KwMut);
                let inner = self.unary()?;
                let sp = lo.to(self.prev_span());
                ExprKind::Ref {
                    mutable: false,
                    inner: Box::new(Expr { kind: ExprKind::Ref { mutable, inner: Box::new(inner) }, span: sp }),
                }
            }
            _ => return self.postfix(),
        };
        Ok(Expr { kind, span: lo.to(self.prev_span()) })
    }

    /// `(式, パターン [if ガード] [,])`
    fn matches_args(&mut self) -> PResult<(Expr, Pat, Option<Expr>)> {
        self.expect(K::LParen)?;
        let save = self.no_struct;
        self.no_struct = false;
        let r = (|| {
            while self.eat(K::Newline) {}
            let scrut = self.expr()?;
            while self.eat(K::Newline) {}
            self.expect(K::Comma)?;
            while self.eat(K::Newline) {}
            let pat = self.pat()?;
            let guard = if self.eat(K::KwIf) {
                let save = std::mem::replace(&mut self.in_cond, true);
                let g = self.range_expr();
                self.in_cond = save;
                Some(g?)
            } else {
                None
            };
            while self.eat(K::Newline) {}
            self.eat(K::Comma);
            while self.eat(K::Newline) {}
            self.expect(K::RParen)?;
            Ok((scrut, pat, guard))
        })();
        self.no_struct = save;
        r
    }

    fn call_args(&mut self) -> PResult<Vec<Expr>> {
        self.expect(K::LParen)?;
        let save = self.no_struct;
        self.no_struct = false;
        let mut args = vec![];
        while !self.at(K::RParen) {
            // 名前付きの引数 `名前 = 式`（書式文字列の組込み関数だけが受け付ける。§13.3）
            if matches!(self.peek(), K::Ident | K::RawIdent) && self.peek_n(1) == K::Eq {
                let name = self.ident()?;
                self.expect(K::Eq)?;
                let rhs = self.expr()?;
                let span = name.span.to(rhs.span);
                let lhs = Expr { kind: ExprKind::Name(name.clone()), span: name.span };
                args.push(Expr { kind: ExprKind::Assign { lhs: Box::new(lhs), op: None, rhs: Box::new(rhs) }, span });
            } else {
                args.push(self.expr()?);
            }
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.no_struct = save;
        self.expect(K::RParen)?;
        Ok(args)
    }

    /// [ ... ] の中身を型・式の両方で試す（3.3）
    fn index_args(&mut self) -> PResult<Vec<IndexArg>> {
        self.expect(K::LBracket)?;
        let save_ns = self.no_struct;
        self.no_struct = false;
        let mut args = vec![];
        while !self.at(K::RBracket) {
            let start = self.pos;
            let nerr = self.errors.len();
            let lo = self.span();
            // 型として
            let as_type = match self.generic_arg() {
                Ok(t) if matches!(self.peek(), K::Comma | K::RBracket) => Some((t, self.pos)),
                _ => None,
            };
            self.errors.truncate(nerr);
            self.pos = start;
            let as_expr = match self.expr() {
                Ok(e) if matches!(self.peek(), K::Comma | K::RBracket) => Some((e, self.pos)),
                _ => None,
            };
            if as_type.is_none() && as_expr.is_none() {
                // 式としてのエラーを残す
                self.pos = start;
                self.errors.truncate(nerr);
                let _ = self.expr();
                if self.errors.len() == nerr {
                    self.expected("`,` or `]`");
                }
                self.no_struct = save_ns;
                return Err(());
            }
            self.errors.truncate(nerr);
            let end = match (&as_type, &as_expr) {
                (_, Some((_, p))) => *p,
                (Some((_, p)), None) => *p,
                _ => unreachable!(),
            };
            let (as_type, as_expr) = match (as_type, as_expr) {
                (Some((t, pt)), Some((e, pe))) if pt == pe => (Some(t), Some(e)),
                (Some((_, _)), Some((e, _))) => (None, Some(e)),
                (t, e) => (t.map(|x| x.0), e.map(|x| x.0)),
            };
            self.pos = end;
            args.push(IndexArg { as_type, as_expr, span: lo.to(self.prev_span()) });
            if !self.eat(K::Comma) {
                break;
            }
        }
        self.no_struct = save_ns;
        self.expect(K::RBracket)?;
        Ok(args)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let lo = self.span();
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                K::Dot => {
                    self.bump();
                    let t = self.tok();
                    match t.kind {
                        K::Ident | K::RawIdent => {
                            let name = self.ident()?;
                            if self.at(K::LParen) {
                                let args = self.call_args()?;
                                e = Expr {
                                    kind: ExprKind::MethodCall { recv: Box::new(e), name, generics: None, args },
                                    span: lo.to(self.prev_span()),
                                };
                            } else if self.at(K::LBracket) {
                                let save = self.pos;
                                let nerr = self.errors.len();
                                // メソッドのジェネリクス引数か、フィールドの添字か
                                if let Ok(ga) = self.generic_args() {
                                    if self.at(K::LParen) {
                                        let args = self.call_args()?;
                                        e = Expr {
                                            kind: ExprKind::MethodCall {
                                                recv: Box::new(e),
                                                name,
                                                generics: Some(ga),
                                                args,
                                            },
                                            span: lo.to(self.prev_span()),
                                        };
                                        continue;
                                    }
                                }
                                self.errors.truncate(nerr);
                                self.pos = save;
                                e = Expr { kind: ExprKind::Field(Box::new(e), name), span: lo.to(self.prev_span()) };
                            } else {
                                e = Expr { kind: ExprKind::Field(Box::new(e), name), span: lo.to(self.prev_span()) };
                            }
                        }
                        K::Int => {
                            self.bump();
                            let idx: u32 = self.text_of(t).parse().unwrap_or(0);
                            e = Expr { kind: ExprKind::TupleField(Box::new(e), idx, t.span), span: lo.to(t.span) };
                        }
                        K::Float => {
                            // t.0.1 は字句上 0.1 という浮動小数点になるため分解する
                            self.bump();
                            let s = self.text_of(t);
                            let mut parts = s.split('.');
                            let a: u32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                            let b: u32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                            let e1 = Expr { kind: ExprKind::TupleField(Box::new(e), a, t.span), span: lo.to(t.span) };
                            e = Expr { kind: ExprKind::TupleField(Box::new(e1), b, t.span), span: lo.to(t.span) };
                        }
                        K::KwAwait => {
                            self.bump();
                            let sp = lo.to(self.prev_span());
                            // async の中の `e.await` は中断点を含むループ（await_of）。外なら下流で E2019 とする
                            e = if self.in_async {
                                Self::await_of(e, sp)
                            } else {
                                Expr { kind: ExprKind::Await(Box::new(e)), span: sp }
                            };
                        }
                        _ => {
                            self.expected("field or method name");
                            return Err(());
                        }
                    }
                }
                K::LParen if matches!(&e.kind, ExprKind::Name(id) if id.name == "matches") => {
                    // `matches(式, パターン if ガード)`：パターンとして読めればその形にし、普通の引数としても読んでおく
                    let start = self.pos;
                    let nerr = self.errors.len();
                    let call = self.call_args().ok();
                    let after_call = self.pos;
                    self.errors.truncate(nerr);
                    self.pos = start;
                    match self.matches_args() {
                        Ok((scrut, pat, guard)) => {
                            self.errors.truncate(nerr);
                            e = Expr { kind: ExprKind::Matches { scrut: Box::new(scrut), pat, guard: guard.map(Box::new), call }, span: lo.to(self.prev_span()) };
                        }
                        Err(()) => {
                            self.errors.truncate(nerr);
                            self.pos = start;
                            match call {
                                Some(args) => {
                                    self.pos = after_call;
                                    e = Expr { kind: ExprKind::Call(Box::new(e), args), span: lo.to(self.prev_span()) };
                                }
                                None => {
                                    // パターンの形として誤りを報告する
                                    self.matches_args()?;
                                }
                            }
                        }
                    }
                }
                K::LParen => {
                    let args = self.call_args()?;
                    e = Expr { kind: ExprKind::Call(Box::new(e), args), span: lo.to(self.prev_span()) };
                }
                K::LBracket => {
                    let args = self.index_args()?;
                    e = Expr { kind: ExprKind::IndexOrGeneric(Box::new(e), args), span: lo.to(self.prev_span()) };
                }
                K::Question => {
                    self.bump();
                    e = Expr { kind: ExprKind::Try(Box::new(e)), span: lo.to(self.prev_span()) };
                }
                K::LBrace if !self.no_struct && is_path_like(&e) => {
                    e = self.struct_lit(e)?;
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn struct_lit(&mut self, path: Expr) -> PResult<Expr> {
        let lo = path.span;
        self.expect(K::LBrace)?;
        let mut fields = vec![];
        let mut base = None;
        loop {
            while self.eat(K::Newline) || self.eat(K::Comma) {}
            if self.at(K::RBrace) {
                break;
            }
            if self.at(K::DotDot) {
                let dd = self.bump().span;
                while self.eat(K::Newline) {}
                // 式を伴わない `S { x, .. }` は分割代入の左辺（§6.8）。残りのフィールドを無視する
                base = Some(Box::new(if self.at(K::RBrace) {
                    Expr { kind: ExprKind::Range { lo: None, hi: None, inclusive: false }, span: dd }
                } else {
                    self.expr()?
                }));
                while self.eat(K::Newline) {}
                break;
            }
            let name = if self.at(K::Int) {
                let t = self.bump();
                Ident { name: self.text_of(t).to_string(), span: t.span }
            } else {
                self.ident()?
            };
            let value = if self.eat(K::Colon) {
                self.expr()?
            } else {
                Expr { kind: ExprKind::Name(name.clone()), span: name.span }
            };
            fields.push((name, value));
            if !(self.at(K::Comma) || self.at(K::Newline) || self.at(K::RBrace)) {
                self.expected("`,` or `}`");
                return Err(());
            }
        }
        self.expect(K::RBrace)?;
        Ok(Expr { kind: ExprKind::StructLit { path: Box::new(path), fields, base }, span: lo.to(self.prev_span()) })
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.tok();
        let lo = t.span;
        // `move |x| …`：move は文脈依存の語（クロージャの前でだけ意味を持つ）
        if t.kind == K::Ident && self.text_of(t) == "move" && matches!(self.peek_n(1), K::Pipe | K::OrOr) {
            self.bump();
            let mut c = self.primary()?;
            if let ExprKind::Closure { is_move, .. } = &mut c.kind {
                *is_move = true;
            }
            return Ok(Expr { kind: c.kind, span: lo.to(self.prev_span()) });
        }
        let kind = match t.kind {
            // `_` は分割代入の左辺でだけ意味を持つ（それ以外の位置は名前解決でエラー。§6.8）
            K::Underscore => {
                self.bump();
                ExprKind::Name(Ident { name: "_".to_string(), span: t.span })
            }
            K::Int => {
                self.bump();
                match lexer::parse_int(self.text_of(t)) {
                    Some((v, s)) => ExprKind::Lit(Lit::Int(v, s)),
                    None => {
                        self.error_at(t.span, "E0004", "syntax-bad-number", &[]);
                        ExprKind::Error
                    }
                }
            }
            K::Float => {
                self.bump();
                match lexer::parse_float(self.text_of(t)) {
                    Some((v, s)) => ExprKind::Lit(Lit::Float(v, s)),
                    None => {
                        self.error_at(t.span, "E0004", "syntax-bad-number", &[]);
                        ExprKind::Error
                    }
                }
            }
            K::KwTrue => {
                self.bump();
                ExprKind::Lit(Lit::Bool(true))
            }
            K::KwFalse => {
                self.bump();
                ExprKind::Lit(Lit::Bool(false))
            }
            K::Str => {
                self.bump();
                let s = self.text_of(t);
                let r = if s.starts_with("\"\"\"") {
                    let body = &s[3..s.len() - 3];
                    lexer::unescape(&lexer::dedent_multiline(body))
                } else {
                    lexer::unescape(&s[1..s.len() - 1])
                };
                match r {
                    Ok(v) => ExprKind::Lit(Lit::Str(String::from_utf8_lossy(&v).into_owned())),
                    Err(esc) => {
                        self.error_at(t.span, "E0003", "syntax-bad-escape", &[("esc", esc)]);
                        ExprKind::Error
                    }
                }
            }
            K::RawStr => {
                self.bump();
                let s = self.text_of(t);
                ExprKind::Lit(Lit::Str(lexer::raw_str_body(s).to_string()))
            }
            K::ByteStr if self.text_of(t).starts_with("br") => {
                self.bump();
                let s = self.text_of(t);
                ExprKind::Lit(Lit::ByteStr(lexer::raw_str_body(s).as_bytes().to_vec()))
            }
            K::ByteStr => {
                self.bump();
                let s = self.text_of(t);
                match lexer::unescape(&s[2..s.len() - 1]) {
                    Ok(v) => ExprKind::Lit(Lit::ByteStr(v)),
                    Err(esc) => {
                        self.error_at(t.span, "E0003", "syntax-bad-escape", &[("esc", esc)]);
                        ExprKind::Error
                    }
                }
            }
            K::Char | K::Byte => {
                self.bump();
                let s = self.text_of(t);
                let body = if t.kind == K::Byte { &s[2..s.len() - 1] } else { &s[1..s.len() - 1] };
                match lexer::unescape(body) {
                    Ok(v) => {
                        let st = String::from_utf8_lossy(&v).into_owned();
                        let mut cs = st.chars();
                        match (cs.next(), cs.next()) {
                            (Some(c), None) if t.kind == K::Char => ExprKind::Lit(Lit::Char(c)),
                            (Some(c), None) if (c as u32) < 256 => ExprKind::Lit(Lit::Byte(c as u8)),
                            _ => {
                                self.error_at(t.span, "E0007", "syntax-bad-char", &[]);
                                ExprKind::Error
                            }
                        }
                    }
                    Err(esc) => {
                        self.error_at(t.span, "E0003", "syntax-bad-escape", &[("esc", esc)]);
                        ExprKind::Error
                    }
                }
            }
            K::Ident | K::RawIdent => ExprKind::Name(self.ident()?),
            K::KwSelfValue => {
                self.bump();
                ExprKind::SelfValue
            }
            K::KwSelfType => {
                self.bump();
                ExprKind::SelfType
            }
            K::LParen => {
                self.bump();
                let save = self.no_struct;
                self.no_struct = false;
                let mut elems = vec![];
                let mut trailing = false;
                while !self.at(K::RParen) {
                    elems.push(self.expr()?);
                    trailing = false;
                    if !self.eat(K::Comma) {
                        break;
                    }
                    trailing = true;
                }
                self.no_struct = save;
                self.expect(K::RParen)?;
                if elems.len() == 1 && !trailing {
                    let mut e = elems.pop().unwrap();
                    e.span = lo.to(self.prev_span());
                    return Ok(e);
                }
                ExprKind::Tuple(elems)
            }
            K::LBracket => {
                self.bump();
                let save = self.no_struct;
                self.no_struct = false;
                let mut elems = vec![];
                if !self.at(K::RBracket) {
                    let first = self.expr()?;
                    if self.eat(K::Semi) {
                        let n = self.expr()?;
                        self.no_struct = save;
                        self.expect(K::RBracket)?;
                        return Ok(Expr {
                            kind: ExprKind::ArrayRepeat(Box::new(first), Box::new(n)),
                            span: lo.to(self.prev_span()),
                        });
                    }
                    elems.push(first);
                    while self.eat(K::Comma) {
                        if self.at(K::RBracket) {
                            break;
                        }
                        elems.push(self.expr()?);
                    }
                }
                self.no_struct = save;
                self.expect(K::RBracket)?;
                ExprKind::Array(elems)
            }
            K::LBrace => ExprKind::Block(self.block()?),
            K::KwUnsafe => {
                self.bump();
                ExprKind::Unsafe(self.block()?)
            }
            K::KwAsync => {
                // `async { … }`・`async move { … }`：本体を実行する Future（常に値で捕捉する。§7.13）
                self.bump();
                if self.at(K::Ident) && self.text_of(self.tok()) == "move" {
                    self.bump();
                }
                let saved = std::mem::replace(&mut self.in_async, true);
                let b = self.block();
                self.in_async = saved;
                let b = b?;
                let bsp = b.span;
                let sp = lo.to(self.prev_span());
                return Ok(Self::future_of(Expr { kind: ExprKind::Block(b), span: bsp }, None, sp));
            }
            K::KwComptime => {
                self.bump();
                ExprKind::Comptime(self.block()?)
            }
            K::KwIf => return self.if_expr(),
            K::KwLet if self.in_cond => return self.let_cond(),
            K::KwMatch => {
                self.bump();
                let scrut = self.expr_no_struct()?;
                self.expect(K::LBrace)?;
                let save = self.no_struct;
                self.no_struct = false;
                let mut arms = vec![];
                loop {
                    while self.eat(K::Newline) || self.eat(K::Comma) {}
                    if self.at(K::RBrace) || self.at(K::Eof) {
                        break;
                    }
                    let alo = self.span();
                    let pat = self.pat()?;
                    // ガードは if の条件と同じく let チェーンを書ける（`Some(x) if let Ok(n) = x.parse() && n > 0`。§6.3）
                    let guard = if self.eat(K::KwIf) {
                        let save = std::mem::replace(&mut self.in_cond, true);
                        let g = self.range_expr();
                        self.in_cond = save;
                        Some(g?)
                    } else {
                        None
                    };
                    self.expect(K::FatArrow)?;
                    let body = self.expr_or_assign()?;
                    arms.push(MatchArm { pat, guard, body, span: alo.to(self.prev_span()) });
                    if !(self.at(K::Comma) || self.at(K::Newline) || self.at(K::RBrace)) {
                        self.expected("`,` or newline");
                        self.no_struct = save;
                        return Err(());
                    }
                }
                self.no_struct = save;
                self.expect(K::RBrace)?;
                ExprKind::Match { scrut: Box::new(scrut), arms }
            }
            K::KwLoop => {
                self.bump();
                ExprKind::Loop(self.block()?)
            }
            K::Lifetime if self.peek_n(1) == K::Colon => {
                // ラベル付きのループ・ブロック（§5.6.1）
                let label = Ident { name: self.text_of(t).to_string(), span: t.span };
                self.bump();
                self.bump();
                if !matches!(self.peek(), K::KwLoop | K::KwWhile | K::KwFor | K::LBrace) {
                    self.expected("`loop`, `while`, `for` or a block after a label");
                    return Err(());
                }
                let inner = if self.at(K::LBrace) {
                    let lo = self.span();
                    let b = self.block()?;
                    Expr { kind: ExprKind::Block(b), span: lo.to(self.prev_span()) }
                } else {
                    self.primary()?
                };
                ExprKind::Labeled(label, Box::new(inner))
            }
            K::KwWhile => {
                self.bump();
                let cond = self.cond_expr()?;
                let body = self.block()?;
                match cond.kind {
                    ExprKind::Let { pat, scrut } => ExprKind::WhileLet { pat, scrut, body },
                    kind => ExprKind::While { cond: Box::new(Expr { kind, span: cond.span }), body },
                }
            }
            K::KwFor => {
                self.bump();
                let pat = self.pat()?;
                self.expect(K::KwIn)?;
                let iter = self.expr_no_struct()?;
                let body = self.block()?;
                ExprKind::For { pat, iter: Box::new(iter), body }
            }
            K::KwReturn => {
                self.bump();
                let v = if self.can_start_expr() { Some(Box::new(self.expr()?)) } else { None };
                ExprKind::Return(v)
            }
            K::KwBreak => {
                self.bump();
                let label = self.opt_label();
                let v = if self.can_start_expr() { Some(Box::new(self.expr()?)) } else { None };
                ExprKind::Break(label, v)
            }
            K::KwContinue => {
                self.bump();
                ExprKind::Continue(self.opt_label())
            }
            K::Pipe | K::OrOr => {
                let mut params = vec![];
                if self.bump().kind == K::Pipe {
                    while !self.at(K::Pipe) {
                        let pat = self.pat_no_or()?;
                        let ty = if self.eat(K::Colon) { Some(self.ty()?) } else { None };
                        params.push(ClosureParam { pat, ty });
                        if !self.eat(K::Comma) {
                            break;
                        }
                    }
                    self.expect(K::Pipe)?;
                }
                let ret = if self.eat(K::Arrow) { Some(self.ty()?) } else { None };
                // クロージャの本体は async の外（`.await` は書けない）
                let saved_async = std::mem::replace(&mut self.in_async, false);
                let body = if ret.is_some() {
                    let b = self.block()?;
                    let sp = b.span;
                    Expr { kind: ExprKind::Block(b), span: sp }
                } else {
                    let blo = self.span();
                    let e = self.expr()?;
                    // 本体には代入を直接書ける（`|x| total += x`、値は ()）
                    match Self::assign_op(self.peek()) {
                        Some(op) => {
                            self.bump();
                            let rhs = self.expr()?;
                            let sp = blo.to(self.prev_span());
                            let st = Stmt::Assign { lhs: e, op, rhs, span: sp };
                            Expr { kind: ExprKind::Block(Block { stmts: vec![st], tail: None, span: sp }), span: sp }
                        }
                        None => e,
                    }
                };
                self.in_async = saved_async;
                ExprKind::Closure { params, ret, body: Box::new(body), is_move: false }
            }
            _ => {
                self.expected("expression");
                return Err(());
            }
        };
        Ok(Expr { kind, span: lo.to(self.prev_span()) })
    }

    /// break・continue の後のラベル
    fn opt_label(&mut self) -> Option<Ident> {
        if self.at(K::Lifetime) {
            let t = self.bump();
            Some(Ident { name: self.text_of(t).to_string(), span: t.span })
        } else {
            None
        }
    }

    fn if_expr(&mut self) -> PResult<Expr> {
        let lo = self.expect(K::KwIf)?.span;
        let cond = self.cond_expr()?;
        let then = self.block()?;
        let els = if self.eat(K::KwElse) {
            if self.at(K::KwIf) {
                Some(Box::new(self.if_expr()?))
            } else {
                let b = self.block()?;
                let sp = b.span;
                Some(Box::new(Expr { kind: ExprKind::Block(b), span: sp }))
            }
        } else {
            None
        };
        let kind = match cond.kind {
            ExprKind::Let { pat, scrut } => ExprKind::IfLet { pat, scrut, then, els },
            kind => ExprKind::If { cond: Box::new(Expr { kind, span: cond.span }), then, els },
        };
        Ok(Expr { kind, span: lo.to(self.prev_span()) })
    }

    /// if・while の条件。`let p = e` を `&&` でつないだ let チェーンも読む（置ける位置の検査は名前解決で行う）
    fn cond_expr(&mut self) -> PResult<Expr> {
        let save = (self.in_cond, self.no_struct);
        self.in_cond = true;
        self.no_struct = true;
        let r = self.range_expr();
        (self.in_cond, self.no_struct) = save;
        r
    }

    /// `let p = e`（条件の中だけ）。e は `&&`・`||` より強く結びつく式
    fn let_cond(&mut self) -> PResult<Expr> {
        let lo = self.expect(K::KwLet)?.span;
        // パターンの中では構造体パターン `S { … }` を読む
        let ns = std::mem::replace(&mut self.no_struct, false);
        let pat = self.pat();
        self.no_struct = ns;
        let pat = pat?;
        self.expect(K::Eq)?;
        let scrut = self.binary(3)?;
        Ok(Expr { kind: ExprKind::Let { pat, scrut: Box::new(scrut) }, span: lo.to(self.prev_span()) })
    }
}

fn is_path_like(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) | ExprKind::SelfType => true,
        ExprKind::Field(b, _) => is_path_like(b),
        ExprKind::IndexOrGeneric(b, args) => is_path_like(b) && args.iter().all(|a| a.as_type.is_some()),
        _ => false,
    }
}
