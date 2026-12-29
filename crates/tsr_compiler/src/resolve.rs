//! モジュール木の構築・定義表の収集・use の解決（詳細設計書 5.1）

use crate::ctx::*;
use crate::derive;
use crate::ty::DefId;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tsr_diag::{Diagnostic, Span};
use tsr_syntax::ast::{self, ItemKind};

pub struct SourcePackage {
    pub name: String,
    pub is_std: bool,
    pub is_user: bool,
    /// マニフェストの `package.std`（§12.2）
    pub layer: crate::ctx::StdLayer,
    /// (モジュールパス, ファイルID, 構文木)
    pub files: Vec<(Vec<String>, u32, ast::File)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ns {
    Type,
    Value,
}

impl Tcx {
    pub fn load_packages(&mut self, pkgs: Vec<SourcePackage>) {
        let npkgs = pkgs.len();
        for (pi, pkg) in pkgs.into_iter().enumerate() {
            let pi = pi as u32;
            let mut files = pkg.files;
            files.sort_by_key(|(p, _, _)| p.len());
            let root_file = files.iter().find(|(p, _, _)| p.is_empty()).map(|f| f.1).unwrap_or(u32::MAX);
            let root = self.new_module(None, pkg.name.clone(), vec![pkg.name.clone()], pi, root_file, Span::DUMMY);
            self.packages.push(Package { name: pkg.name.clone(), root, is_std: pkg.is_std, is_user: pkg.is_user, layer: pkg.layer });
            self.roots.insert(pkg.name.clone(), root);
            if pkg.is_std {
                self.roots.insert("core".into(), root);
                self.roots.insert("alloc".into(), root);
            }
            let is_root_pkg = pi as usize + 1 == npkgs;
            let cfg = crate::cfg::CfgEnv::from_opts(&self.opts);
            for (path, file, mut ast) in files {
                // @cfg：対象に合わない項目を名前解決の前に取り除く（§3.9）
                cfg.strip(&mut ast.items, &self.diags);
                // モジュール階層を作る（ファイルの配置がそのまま階層になる）
                let mut m = root;
                for (i, seg) in path.iter().enumerate() {
                    let existing = self.mods[&m].types.get(seg).map(|b| b.res);
                    m = match existing {
                        Some(Res::Def(d)) if self.def(d).kind == DefKind::Mod => d,
                        _ => {
                            let mut full = vec![pkg.name.clone()];
                            full.extend(path[..=i].iter().cloned());
                            let child = self.new_module(Some(m), seg.clone(), full, pi, file, Span::new(file, 0, 0));
                            self.mods.get_mut(&m).unwrap().types.insert(
                                seg.clone(),
                                Binding { res: Res::Def(child), is_pub: true, pkg_only: false, span: Span::new(file, 0, 0) },
                            );
                            child
                        }
                    };
                }
                if let Some(md) = self.mods.get_mut(&m) {
                    md.file = file;
                }
                // @property（テストのビルドの根のパッケージだけ）：元の関数を改名し、@test の呼出し口を生成する
                let props = if self.opts.test_mode && is_root_pkg {
                    let mut mp = vec![pkg.name.clone()];
                    mp.extend(path.iter().cloned());
                    crate::testgen::expand_properties(self, &mut ast.items, &mp.join("."))
                } else {
                    String::new()
                };
                self.collect_items(m, &ast.items, pi);
                for bs in std::mem::take(&mut ast.dyns) {
                    self.dyn_pending.push((m, bs));
                }
                if !props.is_empty() {
                    let fid = self.sm.add_as(format!("<property:{}>", self.sm.file(file).path), format!("<property:{}>", self.sm.file(file).loc_path), props.clone(), false);
                    let past = tsr_syntax::parse_file(&props, fid, &self.diags);
                    self.collect_items(m, &past.items, pi);
                }
                // @derive の展開（生成コードは通常の型検査・借用検査を通る）
                let generated = derive::expand_derives(self, &ast.items, file);
                if !generated.is_empty() {
                    let fid = self.sm.add_as(format!("<derive:{}>", self.sm.file(file).path), format!("<derive:{}>", self.sm.file(file).loc_path), generated.clone(), true);
                    let gast = tsr_syntax::parse_file(&generated, fid, &self.diags);
                    self.collect_items(m, &gast.items, pi);
                }
            }
            if pkg.is_std {
                if let Some(Binding { res: Res::Def(p), .. }) = self.mods[&root].types.get("prelude").cloned() {
                    self.prelude = Some(p);
                }
            }
        }
        self.resolve_uses();
        self.check_import_cycles();
    }

    fn new_module(&mut self, parent: Option<DefId>, name: String, path: Vec<String>, pkg: u32, file: u32, span: Span) -> DefId {
        let id = self.add_def(Def {
            kind: DefKind::Mod,
            name,
            span,
            parent,
            module: DefId(self.defs.len() as u32),
            is_pub: true,
            pkg_only: false,
            ast: DefAst::None,
            attrs: vec![],
            package: pkg,
            doc: String::new(),
        });
        self.mods.insert(id, ModData { parent, package: pkg, path, file, ..Default::default() });
        id
    }

    fn define(&mut self, m: DefId, ns: Ns, name: &str, res: Res, (is_pub, pkg_only): (bool, bool), span: Span) {
        let md = self.mods.get_mut(&m).unwrap();
        let table = match ns {
            Ns::Type => &mut md.types,
            Ns::Value => &mut md.values,
        };
        if let Some(prev) = table.get(name) {
            if prev.span != span {
                let prev_span = prev.span;
                self.emit(
                    Diagnostic::error("E1002", "resolve-duplicate")
                        .arg("name", name)
                        .span(span)
                        .label(prev_span, "resolve-duplicate.previous"),
                );
            }
            return;
        }
        table.insert(name.to_string(), Binding { res, is_pub, pkg_only, span });
    }

    fn mk_def(&mut self, kind: DefKind, name: &ast::Ident, parent: Option<DefId>, m: DefId, item: &ast::Item, ast: DefAst, pkg: u32) -> DefId {
        let d = self.add_def(Def {
            kind,
            name: name.name.clone(),
            span: name.span,
            parent,
            module: m,
            is_pub: item.is_pub,
            pkg_only: item.pkg_only,
            ast,
            attrs: item.attrs.clone(),
            package: pkg,
            doc: item.doc.clone(),
        });
        if let Some(a) = item.attr("lang") {
            if let Some(ast::AttrArg::Str(s, _)) = a.args.first() {
                self.lang.insert(s.clone(), d);
            }
        }
        // フリースタンディングでは利用者の @panic_handler がパニック処理を担う（LR-06：停止のみ）
        if item.attr("panic_handler").is_some() && self.opts.freestanding && !self.opts.test_mode {
            self.lang.insert("panic_impl".into(), d);
        }
        d
    }

    pub fn collect_items(&mut self, m: DefId, items: &[ast::Item], pkg: u32) {
        for item in items {
            match &item.kind {
                ItemKind::Fn(f) => {
                    let d = self.mk_def(DefKind::Fn, &f.name, None, m, item, DefAst::Fn(f.clone()), pkg);
                    self.define(m, Ns::Value, &f.name.name, Res::Def(d), (item.is_pub, item.pkg_only), f.name.span);
                    if item.has_attr("test") || item.has_attr("bench") {
                        self.test_fns.push(d);
                    }
                    self.collect_body_items(m, f, pkg);
                }
                ItemKind::Struct(s) => {
                    let d = self.mk_def(DefKind::Struct, &s.name, None, m, item, DefAst::Struct(s.clone()), pkg);
                    self.define(m, Ns::Type, &s.name.name, Res::Def(d), (item.is_pub, item.pkg_only), s.name.span);
                    if !matches!(s.data, ast::VariantData::Named(_)) {
                        self.define(m, Ns::Value, &s.name.name, Res::Def(d), (item.is_pub, item.pkg_only), s.name.span);
                    }
                }
                ItemKind::Enum(e) => {
                    let d = self.mk_def(DefKind::Enum, &e.name, None, m, item, DefAst::Enum(e.clone()), pkg);
                    self.define(m, Ns::Type, &e.name.name, Res::Def(d), (item.is_pub, item.pkg_only), e.name.span);
                    let mut ns = HashMap::new();
                    for v in &e.variants {
                        let vd = self.add_def(Def {
                            kind: DefKind::Variant,
                            name: v.name.name.clone(),
                            span: v.name.span,
                            parent: Some(d),
                            module: m,
                            is_pub: true,
                            pkg_only: false,
                            ast: DefAst::None,
                            attrs: vec![],
                            package: pkg,
                            doc: String::new(),
                        });
                        if ns.insert(v.name.name.clone(), vd).is_some() {
                            self.emit(Diagnostic::error("E1002", "resolve-duplicate").arg("name", &v.name.name).span(v.name.span));
                        }
                    }
                    self.enum_ns.insert(d, ns);
                }
                ItemKind::Trait(t) => {
                    let d = self.mk_def(DefKind::Trait, &t.name, None, m, item, DefAst::Trait(t.clone()), pkg);
                    self.define(m, Ns::Type, &t.name.name, Res::Def(d), (item.is_pub, item.pkg_only), t.name.span);
                    let mut data = TraitData::default();
                    data.is_unsafe = t.is_unsafe;
                    for ti in &t.items {
                        match &ti.kind {
                            ItemKind::Fn(f) => {
                                let fd = self.mk_def(DefKind::AssocFn, &f.name, Some(d), m, ti, DefAst::Fn(f.clone()), pkg);
                                self.defs[fd.0 as usize].is_pub = true;
                                data.methods.push((f.name.name.clone(), fd));
                                self.collect_body_items(m, f, pkg);
                            }
                            ItemKind::TypeAlias(a) => {
                                let ad = self.mk_def(DefKind::AssocTy, &a.name, Some(d), m, ti, DefAst::TypeAlias(a.clone()), pkg);
                                data.assoc_tys.push((a.name.name.clone(), ad));
                            }
                            // 関連定数（§8.4.1）。値は既定値
                            ItemKind::Const(c) => {
                                let cd = self.mk_def(DefKind::Const, &c.name, Some(d), m, ti, DefAst::Const(c.clone()), pkg);
                                self.defs[cd.0 as usize].is_pub = true;
                                if data.consts.iter().any(|(n, _)| *n == c.name.name) {
                                    self.emit(Diagnostic::error("E1002", "resolve-duplicate").arg("name", &c.name.name).span(c.name.span));
                                }
                                data.consts.push((c.name.name.clone(), cd));
                            }
                            _ => self.emit(Diagnostic::error("E1003", "resolve-bad-trait-item").span(ti.span)),
                        }
                    }
                    self.traits.insert(d, data);
                }
                ItemKind::Impl(i) => {
                    let name = ast::Ident { name: "<impl>".into(), span: item.span };
                    let d = self.mk_def(DefKind::Impl, &name, None, m, item, DefAst::Impl(i.clone()), pkg);
                    let mut items = HashMap::new();
                    for ii in &i.items {
                        match &ii.kind {
                            ItemKind::Fn(f) => {
                                let fd = self.mk_def(DefKind::AssocFn, &f.name, Some(d), m, ii, DefAst::Fn(f.clone()), pkg);
                                if i.trait_.is_some() {
                                    self.defs[fd.0 as usize].is_pub = true;
                                }
                                if items.insert(f.name.name.clone(), fd).is_some() {
                                    self.emit(Diagnostic::error("E1002", "resolve-duplicate").arg("name", &f.name.name).span(f.name.span));
                                }
                                if ii.has_attr("test") {
                                    self.test_fns.push(fd);
                                }
                                self.collect_body_items(m, f, pkg);
                            }
                            ItemKind::TypeAlias(a) => {
                                let ad = self.mk_def(DefKind::AssocTy, &a.name, Some(d), m, ii, DefAst::TypeAlias(a.clone()), pkg);
                                items.insert(a.name.name.clone(), ad);
                            }
                            ItemKind::Const(c) => {
                                let cd = self.mk_def(DefKind::Const, &c.name, Some(d), m, ii, DefAst::Const(c.clone()), pkg);
                                if i.trait_.is_some() {
                                    self.defs[cd.0 as usize].is_pub = true;
                                }
                                if !c.has_value {
                                    self.emit(Diagnostic::error("E2084", "resolve-const-without-value").arg("name", &c.name.name).span(c.name.span));
                                }
                                if items.insert(c.name.name.clone(), cd).is_some() {
                                    self.emit(Diagnostic::error("E1002", "resolve-duplicate").arg("name", &c.name.name).span(c.name.span));
                                }
                            }
                            _ => self.emit(Diagnostic::error("E1003", "resolve-bad-impl-item").span(ii.span)),
                        }
                    }
                    // シグネチャ収集までの仮置き
                    self.impls.insert(
                        d,
                        ImplData {
                            trait_ref: None,
                            self_ty: crate::ty::Ty::error(),
                            items,
                            assoc_tys: HashMap::new(),
                            span: item.span,
                            is_unsafe: i.is_unsafe,
                        },
                    );
                }
                ItemKind::TypeAlias(a) => {
                    let d = self.mk_def(DefKind::TypeAlias, &a.name, None, m, item, DefAst::TypeAlias(a.clone()), pkg);
                    self.define(m, Ns::Type, &a.name.name, Res::Def(d), (item.is_pub, item.pkg_only), a.name.span);
                }
                ItemKind::Const(c) => {
                    let d = self.mk_def(DefKind::Const, &c.name, None, m, item, DefAst::Const(c.clone()), pkg);
                    if !c.has_value {
                        self.emit(Diagnostic::error("E2084", "resolve-const-without-value").arg("name", &c.name.name).span(c.name.span));
                    }
                    self.define(m, Ns::Value, &c.name.name, Res::Def(d), (item.is_pub, item.pkg_only), c.name.span);
                }
                ItemKind::Static(c) => {
                    let d = self.mk_def(DefKind::Static, &c.name, None, m, item, DefAst::Const(c.clone()), pkg);
                    self.define(m, Ns::Value, &c.name.name, Res::Def(d), (item.is_pub, item.pkg_only), c.name.span);
                }
                ItemKind::Use(u) => {
                    self.mods.get_mut(&m).unwrap().uses.push((u.clone(), item.is_pub, item.pkg_only));
                }
                ItemKind::Extern(b) => {
                    for ei in &b.items {
                        if let ItemKind::Fn(f) = &ei.kind {
                            let d = self.mk_def(DefKind::Fn, &f.name, None, m, ei, DefAst::Fn(f.clone()), pkg);
                            self.define(m, Ns::Value, &f.name.name, Res::Def(d), (ei.is_pub, ei.pkg_only), f.name.span);
                        }
                    }
                }
            }
        }
    }

    // ---------------- items in fn bodies (§3.1) ----------------

    /// 関数本体のブロックに書いた項目を、ブロックごとの無名のモジュールに置く。
    /// そのモジュールは囲むスコープ（関数のモジュールか外側のブロック）の子で、
    /// 見つからない名前は囲むスコープで探す。外側の関数の局所変数・ジェネリクス引数は見えない
    fn collect_body_items(&mut self, m: DefId, f: &ast::FnDecl, pkg: u32) {
        if let Some(b) = &f.body {
            self.walk_block_items(m, &f.name.name, b, pkg);
        }
    }

    fn walk_block_items(&mut self, cur: DefId, fname: &str, b: &ast::Block, pkg: u32) {
        let items: Vec<ast::Item> = b
            .stmts
            .iter()
            .filter_map(|s| match s {
                ast::Stmt::Item(it) => Some(it.clone()),
                _ => None,
            })
            .collect();
        let inner = if items.is_empty() {
            cur
        } else {
            let (mut path, file) = (self.mods[&cur].path.clone(), self.mods[&cur].file);
            if !self.mods[&cur].block {
                path.push(fname.to_string());
            }
            let bm = self.new_module(Some(cur), fname.to_string(), path, pkg, file, b.span);
            self.mods.get_mut(&bm).unwrap().block = true;
            self.block_mods.insert(b.span, bm);
            self.collect_items(bm, &items, pkg);
            let generated = derive::expand_derives(self, &items, file);
            if !generated.is_empty() {
                let fid = self.sm.add_as(format!("<derive:{}>", self.sm.file(file).path), format!("<derive:{}>", self.sm.file(file).loc_path), generated.clone(), true);
                let gast = tsr_syntax::parse_file(&generated, fid, &self.diags);
                self.collect_items(bm, &gast.items, pkg);
            }
            bm
        };
        for s in &b.stmts {
            match s {
                ast::Stmt::Let { init, els, .. } => {
                    if let Some(e) = init {
                        self.walk_expr_items(inner, fname, e, pkg);
                    }
                    if let Some(eb) = els {
                        self.walk_block_items(inner, fname, eb, pkg);
                    }
                }
                ast::Stmt::Expr { expr, .. } => self.walk_expr_items(inner, fname, expr, pkg),
                ast::Stmt::Assign { lhs, rhs, .. } => {
                    self.walk_expr_items(inner, fname, lhs, pkg);
                    self.walk_expr_items(inner, fname, rhs, pkg);
                }
                // 項目の本体は collect_items が（項目の関数として）たどる
                ast::Stmt::Item(_) => {}
            }
        }
        if let Some(t) = &b.tail {
            self.walk_expr_items(inner, fname, t, pkg);
        }
    }

    fn walk_expr_items(&mut self, cur: DefId, fname: &str, e: &ast::Expr, pkg: u32) {
        use ast::ExprKind as A;
        let mut go = |s: &mut Self, x: &ast::Expr| s.walk_expr_items(cur, fname, x, pkg);
        match &e.kind {
            A::Lit(_) | A::Name(_) | A::SelfValue | A::SelfType | A::Continue(_) | A::TypeExpr(_) | A::Error => {}
            A::Field(x, _) | A::TupleField(x, _, _) | A::Unary(_, x) | A::Ref { inner: x, .. } | A::Cast(x, _) | A::Labeled(_, x) | A::Try(x) | A::Await(x) => go(self, x),
            A::IndexOrGeneric(x, args) => {
                go(self, x);
                for a in args {
                    if let Some(ae) = &a.as_expr {
                        go(self, ae);
                    }
                }
            }
            A::Call(c, args) => {
                go(self, c);
                for a in args {
                    go(self, a);
                }
            }
            A::MethodCall { recv, args, .. } => {
                go(self, recv);
                for a in args {
                    go(self, a);
                }
            }
            A::Binary(_, a, b) | A::ArrayRepeat(a, b) => {
                go(self, a);
                go(self, b);
            }
            A::Assign { lhs, rhs, .. } => {
                go(self, lhs);
                go(self, rhs);
            }
            A::If { cond, then, els } => {
                go(self, cond);
                self.walk_block_items(cur, fname, then, pkg);
                if let Some(x) = els {
                    self.walk_expr_items(cur, fname, x, pkg);
                }
            }
            A::IfLet { scrut, then, els, .. } => {
                go(self, scrut);
                self.walk_block_items(cur, fname, then, pkg);
                if let Some(x) = els {
                    self.walk_expr_items(cur, fname, x, pkg);
                }
            }
            A::WhileLet { scrut, body, .. } | A::For { iter: scrut, body, .. } | A::While { cond: scrut, body } => {
                go(self, scrut);
                self.walk_block_items(cur, fname, body, pkg);
            }
            A::Let { scrut, .. } => go(self, scrut),
            A::Matches { scrut, guard, .. } => {
                go(self, scrut);
                if let Some(g) = guard {
                    go(self, g);
                }
            }
            A::Match { scrut, arms } => {
                go(self, scrut);
                for a in arms {
                    if let Some(g) = &a.guard {
                        go(self, g);
                    }
                    go(self, &a.body);
                }
            }
            A::Loop(b) | A::Block(b) | A::Unsafe(b) | A::Comptime(b) => self.walk_block_items(cur, fname, b, pkg),
            A::Break(_, x) | A::Return(x) => {
                if let Some(x) = x {
                    go(self, x);
                }
            }
            A::StructLit { path, fields, base } => {
                go(self, path);
                for (_, f) in fields {
                    go(self, f);
                }
                if let Some(b) = base {
                    go(self, b);
                }
            }
            A::Tuple(xs) | A::Array(xs) => {
                for x in xs {
                    go(self, x);
                }
            }
            A::Range { lo, hi, .. } => {
                for x in [lo, hi].into_iter().flatten() {
                    go(self, x);
                }
            }
            A::Closure { body, .. } => go(self, body),
        }
    }

    // ---------------- lookup ----------------

    /// 名前がモジュール m から見えるか（非公開は定義モジュールとその子孫から見える）
    pub fn is_accessible(&self, owner_mod: DefId, (is_pub, pkg_only): (bool, bool), from: DefId) -> bool {
        self.vis_allows(is_pub, pkg_only, owner_mod, from)
    }

    fn lookup_direct(&self, m: DefId, name: &str, ns: Ns) -> Option<Binding> {
        let md = self.mods.get(&m)?;
        let t = match ns {
            Ns::Type => &md.types,
            Ns::Value => &md.values,
        };
        t.get(name).cloned()
    }

    /// モジュール内部（グロブを含む）の名前。from は参照元のモジュール。
    pub fn lookup_in_module(&self, m: DefId, name: &str, ns: Ns, from: DefId) -> Option<Res> {
        if let Some(b) = self.lookup_direct(m, name, ns) {
            if self.is_accessible(m, (b.is_pub, b.pkg_only), from) {
                return Some(b.res);
            }
        }
        let globs = self.mods.get(&m)?.globs.clone();
        for (g, is_pub, pkg_only) in globs {
            if !self.is_accessible(m, (is_pub, pkg_only), from) {
                continue;
            }
            if let Some(b) = self.lookup_direct(g, name, ns) {
                if b.is_pub && (!b.pkg_only || self.def(g).package == self.def(from).package) {
                    return Some(b.res);
                }
            }
        }
        None
    }

    /// 本体・シグネチャ内での先頭名の探索（5.1 手順4）
    pub fn lookup_scope(&self, m: DefId, name: &str, ns: Ns) -> Option<Res> {
        if let Some(r) = self.lookup_in_module(m, name, ns, m) {
            return Some(r);
        }
        // ブロックの項目のモジュール：囲むスコープで探す
        if let Some(md) = self.mods.get(&m) {
            if md.block {
                if let Some(p) = md.parent {
                    return self.lookup_scope(p, name, ns);
                }
            }
        }
        if let Some(p) = self.prelude {
            if let Some(b) = self.lookup_direct(p, name, ns) {
                return Some(b.res);
            }
        }
        if ns == Ns::Type {
            // 組込みの型名はパッケージのルート名より先に探す（§3.10）。`f32.tsr` のように型名と同じ名前の
            // パッケージがあっても、標準ライブラリやほかのモジュールの `f32` は組込みの型のまま
            if let Some(p) = PrimTy::from_name(name) {
                return Some(Res::Prim(p));
            }
            if let Some(r) = self.roots.get(name) {
                return Some(Res::Def(*r));
            }
        }
        None
    }

    /// 定義の中の名前（モジュール・列挙型）をたどる
    pub fn lookup_member(&self, base: Res, name: &str, ns: Ns, from: DefId) -> Option<Res> {
        let Res::Def(d) = base else { return None };
        match self.def(d).kind {
            DefKind::Mod => self.lookup_in_module(d, name, ns, from),
            DefKind::Enum => self.enum_ns.get(&d)?.get(name).map(|v| Res::Def(*v)),
            _ => None,
        }
    }

    fn resolve_use_path(&self, m: DefId, path: &[ast::Ident], ns: Ns) -> Result<Res, usize> {
        let first = &path[0];
        let mut cur = if first.name == "self" {
            Res::Def(m)
        } else {
            let r = if path.len() == 1 { self.lookup_scope(m, &first.name, ns) } else { None };
            match r.or_else(|| self.lookup_scope(m, &first.name, Ns::Type)) {
                Some(r) => r,
                None => return Err(0),
            }
        };
        for (i, seg) in path.iter().enumerate().skip(1) {
            let last = i == path.len() - 1;
            let want = if last { ns } else { Ns::Type };
            cur = match self.lookup_member(cur, &seg.name, want, m) {
                Some(r) => r,
                None => return Err(i),
            };
        }
        Ok(cur)
    }

    fn resolve_uses(&mut self) {
        // 不動点反復で解決する
        let mods: Vec<DefId> = self.mods.keys().copied().collect();
        let mut pending: Vec<(DefId, Vec<ast::Ident>, ast::Ident, (bool, bool), Span, bool)> = vec![];
        let mut globs: Vec<(DefId, Vec<ast::Ident>, (bool, bool), Span)> = vec![];
        for m in &mods {
            for (u, is_pub, pkg_only) in self.mods[m].uses.clone() {
                let is_pub = (is_pub, pkg_only);
                match &u.tree {
                    ast::UseTree::Simple { path, rename } => {
                        let name = rename.clone().unwrap_or_else(|| path.last().unwrap().clone());
                        pending.push((*m, path.clone(), name, is_pub, u.span, false));
                    }
                    ast::UseTree::Group { prefix, names } => {
                        for (n, r) in names {
                            let mut p = prefix.clone();
                            if n.name != "self" {
                                p.push(n.clone());
                            }
                            let name = r.clone().unwrap_or_else(|| p.last().unwrap().clone());
                            pending.push((*m, p, name, is_pub, n.span, false));
                        }
                    }
                    ast::UseTree::Glob { prefix } => globs.push((*m, prefix.clone(), is_pub, u.span)),
                }
            }
        }
        let mut done_globs = vec![false; globs.len()];
        loop {
            let mut progress = false;
            for (gi, (m, prefix, is_pub, _span)) in globs.iter().enumerate() {
                if done_globs[gi] {
                    continue;
                }
                if let Ok(Res::Def(d)) = self.resolve_use_path(*m, prefix, Ns::Type) {
                    if matches!(self.def(d).kind, DefKind::Mod) {
                        self.mods.get_mut(m).unwrap().globs.push((d, is_pub.0, is_pub.1));
                        self.mods.get_mut(m).unwrap().use_deps.push((d, *_span));
                    } else if self.def(d).kind == DefKind::Enum {
                        let vs: Vec<(String, DefId)> =
                            self.enum_ns[&d].iter().map(|(k, v)| (k.clone(), *v)).collect();
                        for (k, v) in vs {
                            let md = self.mods.get_mut(m).unwrap();
                            md.values.entry(k.clone()).or_insert(Binding { res: Res::Def(v), is_pub: is_pub.0, pkg_only: is_pub.1, span: *_span });
                            md.types.entry(k).or_insert(Binding { res: Res::Def(v), is_pub: is_pub.0, pkg_only: is_pub.1, span: *_span });
                        }
                    }
                    done_globs[gi] = true;
                    progress = true;
                }
            }
            for item in pending.iter_mut() {
                if item.5 {
                    continue;
                }
                let (m, path, name, is_pub, span, _) = item.clone();
                let mut found = false;
                for ns in [Ns::Type, Ns::Value] {
                    if let Ok(res) = self.resolve_use_path(m, &path, ns) {
                        if !self.res_fits_ns(res, ns) {
                            continue;
                        }
                        // 自分自身への解決（use a.b がまだ未解決の自分を指す）は除く
                        let already = match ns {
                            Ns::Type => self.mods[&m].types.get(&name.name).map(|b| b.span == span).unwrap_or(false),
                            Ns::Value => self.mods[&m].values.get(&name.name).map(|b| b.span == span).unwrap_or(false),
                        };
                        if !already {
                            let md = self.mods.get_mut(&m).unwrap();
                            let t = match ns {
                                Ns::Type => &mut md.types,
                                Ns::Value => &mut md.values,
                            };
                            t.entry(name.name.clone()).or_insert(Binding { res, is_pub: is_pub.0, pkg_only: is_pub.1, span });
                        }
                        found = true;
                    }
                }
                if found {
                    item.5 = true;
                    progress = true;
                    if let Ok(Res::Def(d)) =
                        self.resolve_use_path(m, &path, Ns::Type).or_else(|_| self.resolve_use_path(m, &path, Ns::Value))
                    {
                        let target_mod =
                            if self.def(d).kind == DefKind::Mod { d } else { self.def(d).module };
                        self.mods.get_mut(&m).unwrap().use_deps.push((target_mod, span));
                    }
                }
            }
            if !progress {
                break;
            }
        }
        for (m, path, _name, _, _span, done) in &pending {
            if *done {
                continue;
            }
            let at = match self.resolve_use_path(*m, path, Ns::Type) {
                Err(i) => i,
                Ok(_) => continue,
            };
            let seg = &path[at];
            let hint = self.suggest_name(*m, &seg.name);
            let mut d = Diagnostic::error("E1001", "resolve-unresolved-import")
                .arg("name", &seg.name)
                .arg("path", path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join("."))
                .span(seg.span)
                .primary_label("resolve-unresolved-import.label");
            if let Some(h) = hint {
                d = d.arg("suggestion", &h).fix(seg.span, &h, "resolve-did-you-mean");
            }
            self.emit(d);
        }
        for (gi, (_m, prefix, _, span)) in globs.iter().enumerate() {
            if !done_globs[gi] {
                self.emit(
                    Diagnostic::error("E1001", "resolve-unresolved-import")
                        .arg("name", prefix.last().map(|i| i.name.clone()).unwrap_or_default())
                        .arg("path", prefix.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join("."))
                        .span(*span),
                );
            }
        }
    }

    /// 利用者パッケージ内の循環インポートを検出する（L-S-03）
    fn check_import_cycles(&mut self) {
        let user_mods: Vec<DefId> = self
            .mods
            .iter()
            .filter(|(_, md)| self.packages.get(md.package as usize).map(|p| p.is_user).unwrap_or(false))
            .map(|(d, _)| *d)
            .collect();
        let set: HashSet<DefId> = user_mods.iter().copied().collect();
        let mut state: HashMap<DefId, u8> = HashMap::new();
        let mut reported = false;
        fn dfs(
            tcx: &Tcx,
            m: DefId,
            set: &HashSet<DefId>,
            state: &mut HashMap<DefId, u8>,
            stack: &mut Vec<(DefId, Span)>,
            out: &mut Option<Vec<(DefId, Span)>>,
        ) {
            state.insert(m, 1);
            for (dep, span) in tcx.mods[&m].use_deps.clone() {
                if dep == m || !set.contains(&dep) || out.is_some() {
                    continue;
                }
                stack.push((dep, span));
                match state.get(&dep).copied().unwrap_or(0) {
                    0 => dfs(tcx, dep, set, state, stack, out),
                    1 => {
                        let start = stack.iter().position(|(d, _)| *d == dep).unwrap_or(0);
                        *out = Some(stack[start..].to_vec());
                    }
                    _ => {}
                }
                stack.pop();
            }
            state.insert(m, 2);
        }
        let mut sorted = user_mods.clone();
        sorted.sort();
        for m in sorted {
            if state.get(&m).copied().unwrap_or(0) != 0 || reported {
                continue;
            }
            let mut stack = vec![(m, Span::DUMMY)];
            let mut out = None;
            dfs(self, m, &set, &mut state, &mut stack, &mut out);
            if let Some(cycle) = out {
                let names: Vec<String> = cycle.iter().map(|(d, _)| self.mods[d].path.join(".")).collect();
                let span = cycle.last().map(|c| c.1).unwrap_or(Span::DUMMY);
                self.emit(
                    Diagnostic::error("E1005", "resolve-import-cycle")
                        .arg("cycle", format!("{} -> {}", names.join(" -> "), names[0]))
                        .span(span)
                        .note("resolve-import-cycle.note"),
                );
                reported = true;
            }
        }
    }

    /// 定義がその名前空間に属するか（型名前空間：モジュール・型・トレイト、値名前空間：関数・定数・コンストラクタ）
    fn res_fits_ns(&self, res: Res, ns: Ns) -> bool {
        let Res::Def(d) = res else { return ns == Ns::Type };
        let k = self.def(d).kind;
        match ns {
            Ns::Type => matches!(k, DefKind::Mod | DefKind::Struct | DefKind::Enum | DefKind::Trait | DefKind::TypeAlias | DefKind::Variant),
            Ns::Value => match k {
                DefKind::Fn | DefKind::Const | DefKind::Static | DefKind::Variant => true,
                DefKind::Struct => self.mods[&self.def(d).module].values.get(&self.def(d).name).map(|b| b.res == res).unwrap_or(false),
                _ => false,
            },
        }
    }

    /// 似た名前の候補（編集距離2以内）
    pub fn suggest_name(&self, m: DefId, name: &str) -> Option<String> {
        let mut cands: Vec<String> = vec![];
        if let Some(md) = self.mods.get(&m) {
            cands.extend(md.types.keys().cloned());
            cands.extend(md.values.keys().cloned());
        }
        if let Some(p) = self.prelude {
            cands.extend(self.mods[&p].types.keys().cloned());
            cands.extend(self.mods[&p].values.keys().cloned());
        }
        cands.extend(self.roots.keys().cloned());
        best_match(name, cands.iter().map(|s| s.as_str()))
    }
}

pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let c = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + c);
        }
        prev = cur;
    }
    prev[b.len()]
}

pub fn best_match<'a>(name: &str, cands: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    let limit = (name.len() / 3).clamp(1, 2);
    for c in cands {
        if c == name || c.starts_with('<') {
            continue;
        }
        let d = edit_distance(&name.to_lowercase(), &c.to_lowercase());
        if d <= limit && best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
            best = Some((d, c.to_string()));
        }
    }
    best.map(|b| b.1)
}

pub type RcItem = Rc<ast::Item>;
