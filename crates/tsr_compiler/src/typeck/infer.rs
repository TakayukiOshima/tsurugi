//! 単一化による型推論（詳細設計書 5.2：union-find と出現検査）

use crate::ty::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    General,
    Int,
    Float,
}

#[derive(Clone, Default)]
pub struct InferTables {
    pub vars: Vec<(Option<Ty>, VarKind)>,
    pub consts: Vec<Option<Const>>,
    /// まだ解けない長さの式の等式（`[?N + ?M]T` と `[5]T` など）。推論が進んでから解き直す。
    /// 3つ目は報告する位置（demand_eq が付ける）
    pub pending_consts: Vec<(Const, Const, Option<tsr_diag::Span>)>,
    /// 長さの推論変数の由来（comptime 引数の名前と、それを持つ関数・型の名前）。診断で名前を示すのに使う
    pub const_names: std::collections::HashMap<u32, (std::rc::Rc<str>, String)>,
    /// 推論変数を含む長さの等式が成り立たなかったとき、その等式（診断の注記に使う。いちばん外側の等式が残る）
    pub last_const_fail: Option<(Const, Const)>,
    /// 単相化後の選択（不透明な型の中身が見えてよい）。クロージャの引数・戻り値の型の不透明な型も中身にする（§8.13）
    pub reveal: bool,
}

#[derive(Debug)]
pub enum UnifyError {
    Mismatch,
    Occurs,
}

impl InferTables {
    pub fn new_var(&mut self) -> Ty {
        self.vars.push((None, VarKind::General));
        Ty::new(TyKind::Infer(InferTy::Var((self.vars.len() - 1) as u32)))
    }
    pub fn new_int_var(&mut self) -> Ty {
        self.vars.push((None, VarKind::Int));
        Ty::new(TyKind::Infer(InferTy::Int((self.vars.len() - 1) as u32)))
    }
    pub fn new_float_var(&mut self) -> Ty {
        self.vars.push((None, VarKind::Float));
        Ty::new(TyKind::Infer(InferTy::Float((self.vars.len() - 1) as u32)))
    }
    pub fn new_const_var(&mut self) -> Const {
        self.consts.push(None);
        Const::Infer((self.consts.len() - 1) as u32)
    }
    /// comptime 引数 name（owner のもの）の値を表す推論変数
    pub fn new_named_const_var(&mut self, name: &str, owner: String) -> Const {
        let c = self.new_const_var();
        if let Const::Infer(v) = c {
            self.const_names.insert(v, (name.into(), owner));
        }
        c
    }

    /// 診断用：解けていない推論変数を由来の comptime 引数の名前で表す（`_ * _` → `N * M`）
    pub fn name_const(&self, c: &Const) -> Const {
        self.deep_const(c).map_leaves(&mut |x| match x {
            Const::Infer(v) => match self.const_names.get(v) {
                Some((n, _)) => Const::Param(u32::MAX / 2 + *v, n.clone()),
                None => x.clone(),
            },
            x => x.clone(),
        })
    }

    /// 診断用：型の中の解けていない長さを名前で表す
    pub fn name_consts_in(&self, t: &Ty) -> Ty {
        struct F<'b>(&'b InferTables);
        impl TyFolder for F<'_> {
            fn fold_const(&mut self, c: &Const) -> Const {
                self.0.name_const(c)
            }
        }
        F(self).fold_ty(&self.resolve(t))
    }

    /// 式の中の解けていない推論変数の由来（重複なし、現れた順）。名前のないものは None
    pub fn unknown_const_names(&self, c: &Const, out: &mut Vec<Option<(std::rc::Rc<str>, String)>>) {
        let c = self.deep_const(c);
        let mut vs = vec![];
        fn leaves(c: &Const, out: &mut Vec<u32>) {
            match c {
                Const::Op(_, a, b) => {
                    leaves(a, out);
                    leaves(b, out);
                }
                Const::Infer(v) => out.push(*v),
                _ => {}
            }
        }
        leaves(&c, &mut vs);
        for v in vs {
            let n = self.const_names.get(&v).cloned();
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }

    fn var_index(t: &Ty) -> Option<u32> {
        match t.kind() {
            TyKind::Infer(InferTy::Var(v) | InferTy::Int(v) | InferTy::Float(v)) => Some(*v),
            _ => None,
        }
    }

    /// 束縛を1段だけたどる
    pub fn shallow(&self, t: &Ty) -> Ty {
        let mut cur = t.clone();
        while let Some(v) = Self::var_index(&cur) {
            match &self.vars.get(v as usize).and_then(|x| x.0.clone()) {
                Some(b) => cur = b.clone(),
                None => break,
            }
        }
        cur
    }

    pub fn shallow_const(&self, c: &Const) -> Const {
        let mut cur = c.clone();
        while let Const::Infer(v) = cur {
            match self.consts.get(v as usize).and_then(|x| x.clone()) {
                Some(b) => cur = b,
                None => break,
            }
        }
        cur
    }

    /// 既知の束縛をすべて代入する（未確定の変数は残す）
    pub fn resolve(&self, t: &Ty) -> Ty {
        struct R<'a>(&'a InferTables);
        impl TyFolder for R<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                let s = self.0.shallow(t);
                if matches!(s.kind(), TyKind::Infer(_)) {
                    return s;
                }
                self.super_fold_ty(&s)
            }
            fn fold_const(&mut self, c: &Const) -> Const {
                let c = self.0.deep_const(c);
                // 関連定数 `T.N` の代入の中の推論変数
                if c.any_leaf(&|x| matches!(x, Const::Assoc(..))) {
                    return self.super_fold_const(&c);
                }
                c
            }
        }
        if !t.has_infer() && !has_const_infer(t) {
            return t.clone();
        }
        R(self).fold_ty(t)
    }

    pub fn var_kind(&self, t: &Ty) -> Option<VarKind> {
        Self::var_index(t).map(|v| self.vars[v as usize].1)
    }

    fn occurs(&self, v: u32, t: &Ty) -> bool {
        let t = self.resolve(t);
        let mut found = false;
        t.walk(&mut |x| {
            if Self::var_index(x) == Some(v) {
                found = true
            }
        });
        found
    }

    fn bind(&mut self, v: u32, t: Ty) -> Result<(), UnifyError> {
        if self.occurs(v, &t) {
            return Err(UnifyError::Occurs);
        }
        self.vars[v as usize].0 = Some(t);
        Ok(())
    }

    pub fn unify(&mut self, a: &Ty, b: &Ty) -> Result<(), UnifyError> {
        let a = self.shallow(a);
        let b = self.shallow(b);
        if a == b {
            return Ok(());
        }
        use TyKind::*;
        match (a.kind(), b.kind()) {
            (Error, _) | (_, Error) => Ok(()),
            (Infer(_), Infer(_)) => {
                let va = Self::var_index(&a).unwrap();
                let vb = Self::var_index(&b).unwrap();
                let ka = self.vars[va as usize].1;
                let kb = self.vars[vb as usize].1;
                match (ka, kb) {
                    (VarKind::General, _) => self.bind(va, b),
                    (_, VarKind::General) => self.bind(vb, a),
                    (x, y) if x == y => self.bind(va, b),
                    _ => Err(UnifyError::Mismatch),
                }
            }
            (Infer(InferTy::Int(v)), Int(_)) | (Infer(InferTy::Float(v)), Float(_)) => self.bind(*v, b.clone()),
            (Int(_), Infer(InferTy::Int(v))) | (Float(_), Infer(InferTy::Float(v))) => self.bind(*v, a.clone()),
            (Infer(InferTy::Var(v)), _) => self.bind(*v, b.clone()),
            (_, Infer(InferTy::Var(v))) => self.bind(*v, a.clone()),
            (Infer(_), _) | (_, Infer(_)) => Err(UnifyError::Mismatch),
            (Tuple(x), Tuple(y)) => {
                if x.len() != y.len() {
                    return Err(UnifyError::Mismatch);
                }
                for (p, q) in x.iter().zip(y.iter()) {
                    self.unify(p, q)?;
                }
                Ok(())
            }
            (Array(x, n), Array(y, m)) => {
                self.unify(x, y)?;
                self.unify_const(n, m)
            }
            (Slice(x), Slice(y)) => self.unify(x, y),
            (Ref(_, m1, x), Ref(_, m2, y)) | (Ptr(m1, x), Ptr(m2, y)) => {
                if m1 != m2 {
                    return Err(UnifyError::Mismatch);
                }
                self.unify(x, y)
            }
            (Dyn(d1, s1, a1, ..), Dyn(d2, s2, a2, ..)) => {
                if d1 != d2 || a1 != a2 {
                    return Err(UnifyError::Mismatch);
                }
                self.unify_substs(s1, s2)
            }
            (Adt(d1, s1), Adt(d2, s2)) | (FnDef(d1, s1), FnDef(d2, s2)) => {
                if d1 != d2 {
                    return Err(UnifyError::Mismatch);
                }
                self.unify_substs(s1, s2)
            }
            (Closure(d1, i1, s1), Closure(d2, i2, s2)) => {
                if d1 != d2 || i1 != i2 {
                    return Err(UnifyError::Mismatch);
                }
                self.unify_substs(s1, s2)
            }
            (Opaque(d1, i1, s1), Opaque(d2, i2, s2)) => {
                if d1 != d2 || i1 != i2 {
                    return Err(UnifyError::Mismatch);
                }
                self.unify_substs(s1, s2)
            }
            (Projection(t1, s1, a1), Projection(t2, s2, a2)) => {
                if t1 != t2 || a1 != a2 {
                    return Err(UnifyError::Mismatch);
                }
                self.unify_substs(s1, s2)
            }
            (FnPtr(f1), FnPtr(f2)) => {
                if f1.inputs.len() != f2.inputs.len() {
                    return Err(UnifyError::Mismatch);
                }
                for (p, q) in f1.inputs.iter().zip(f2.inputs.iter()) {
                    self.unify(p, q)?;
                }
                self.unify(&f1.output, &f2.output)
            }
            (Never, Never) => Ok(()),
            _ => {
                if a.kind() == b.kind() {
                    Ok(())
                } else {
                    Err(UnifyError::Mismatch)
                }
            }
        }
    }

    pub fn unify_substs(&mut self, a: &Substs, b: &Substs) -> Result<(), UnifyError> {
        if a.len() != b.len() {
            return Err(UnifyError::Mismatch);
        }
        for (x, y) in a.iter().zip(b.iter()) {
            match (x, y) {
                (GenericArg::Ty(p), GenericArg::Ty(q)) => self.unify(p, q)?,
                (GenericArg::Const(p), GenericArg::Const(q)) => self.unify_const(p, q)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// 推論変数を長さの式の中まで解決する
    pub fn deep_const(&self, c: &Const) -> Const {
        match self.shallow_const(c) {
            Const::Op(..) => self.shallow_const(c).map_leaves(&mut |x| match self.shallow_const(x) {
                x @ Const::Op(..) => self.deep_const(&x),
                x => x,
            }),
            c => c,
        }
    }

    pub fn unify_const(&mut self, a: &Const, b: &Const) -> Result<(), UnifyError> {
        let (da, db) = (self.deep_const(a), self.deep_const(b));
        let r = self.unify_const_inner(&da, &db);
        let inf = |c: &Const| c.any_leaf(&|x| matches!(x, Const::Infer(_)));
        if r.is_err() && (inf(&da) || inf(&db)) {
            self.last_const_fail = Some((da, db));
        }
        r
    }

    fn unify_const_inner(&mut self, a: &Const, b: &Const) -> Result<(), UnifyError> {
        use Const::*;
        let a = a.clone();
        let b = b.clone();
        let has_infer = |c: &Const| c.has_infer_deep();
        match (&a, &b) {
            _ if a == b => Ok(()),
            (Error, _) | (_, Error) => Ok(()),
            // 同じ関連定数どうし：代入を単一化する
            (Assoc(d1, s1, _), Assoc(d2, s2, _)) if d1 == d2 => {
                if a.has_infer_deep() || b.has_infer_deep() {
                    let (s1, s2) = (s1.clone(), s2.clone());
                    return self.unify_substs(&s1, &s2);
                }
                Err(UnifyError::Mismatch)
            }
            // 出現検査：?v = ?v + 1 のような等式は後回しにする
            (Infer(v), _) | (_, Infer(v)) if { let o = if matches!(a, Infer(_)) { &b } else { &a }; o.any_leaf(&|x| *x == Infer(*v)) } => {
                self.pending_consts.push((a.clone(), b.clone(), None));
                Ok(())
            }
            (Infer(v), _) => {
                self.consts[*v as usize] = Some(b.clone());
                Ok(())
            }
            (_, Infer(v)) => {
                self.consts[*v as usize] = Some(a.clone());
                Ok(())
            }
            // 式と値：推論変数が1つの線形な式なら解く（c × ?x + k = n）
            (e @ Op(..), Val(n)) | (Val(n), e @ Op(..)) if e.solve_for_infer(*n).is_some() => match e.solve_for_infer(*n).unwrap() {
                Ok((v, x)) => self.unify_const(&Infer(v), &Val(x)),
                Err(()) => Err(UnifyError::Mismatch),
            },
            // ?x - k = n（n > 0）
            (Op(op, x, k), Val(n)) | (Val(n), Op(op, x, k)) if matches!(**x, Infer(_)) && matches!(**k, Val(_)) => {
                let Val(k) = **k else { unreachable!() };
                let sol = match op {
                    ConstOp::Add => n.checked_sub(k).map(Some).ok_or(()),
                    ConstOp::Sub if *n > 0 => Ok(Some(n + k)),
                    ConstOp::Mul if k > 0 => if n % k == 0 { Ok(Some(n / k)) } else { Err(()) },
                    _ => Ok(None),
                };
                match sol {
                    Ok(Some(v)) => self.unify_const(x, &Val(v)),
                    Ok(None) => {
                        self.pending_consts.push((a.clone(), b.clone(), None));
                        Ok(())
                    }
                    Err(()) => Err(UnifyError::Mismatch),
                }
            }
            // 同じ演算で片方の項が同じなら、もう片方どうしを単一化する
            (Op(o1, x1, y1), Op(o2, x2, y2)) if o1 == o2 && (x1 == x2 || y1 == y2) => {
                if x1 == x2 { self.unify_const(y1, y2) } else { self.unify_const(x1, x2) }
            }
            // 線形な式どうし：推論変数が1つなら記号的に解く（`?n + 1 = K + 2` → `?n = K + 1`）
            _ if Const::solve_linear(&a, &b).is_some() => match Const::solve_linear(&a, &b).unwrap() {
                Ok((v, x)) => self.unify_const(&Infer(v), &x),
                Err(()) => Err(UnifyError::Mismatch),
            },
            // どんな値でも成り立たない（`2 × ?a = 2 × ?b + 1` など）
            _ if Const::never_equal(&a, &b) => Err(UnifyError::Mismatch),
            // 推論変数を含んで今は決まらない：後で解き直す
            _ if has_infer(&a) || has_infer(&b) => {
                self.pending_consts.push((a.clone(), b.clone(), None));
                Ok(())
            }
            _ => Err(UnifyError::Mismatch),
        }
    }

    /// 試し単一化（impl の候補選び）のあいだに後回しにした長さの等式（from 番目以降）を解き直す。
    /// Err：矛盾した。Ok(true)：推論変数が残ってまだ決まらない。Ok(false)：すべて解けた
    pub fn settle_consts_from(&mut self, from: usize) -> Result<bool, ()> {
        loop {
            if self.pending_consts.len() <= from {
                return Ok(false);
            }
            let list: Vec<_> = self.pending_consts.drain(from..).collect();
            let before = list.len();
            for (a, b, sp) in list {
                if self.unify_const(&a, &b).is_err() {
                    return Err(());
                }
                if let Some(e) = self.pending_consts.last_mut() {
                    if e.2.is_none() {
                        e.2 = sp;
                    }
                }
            }
            if self.pending_consts.len() - from >= before {
                return Ok(true);
            }
        }
    }

    /// 後回しにした長さの等式を解き直す。解けた・まだ決まらないものは除き、
    /// 矛盾したもの（と、final なら推論変数が残ったもの）を返す
    /// 4つ目は「矛盾した」（true）か「最後まで決まらなかった」（false）か
    pub fn recheck_consts(&mut self, final_pass: bool) -> Vec<(Const, Const, Option<tsr_diag::Span>, bool)> {
        let mut bad = vec![];
        loop {
            let list = std::mem::take(&mut self.pending_consts);
            if list.is_empty() {
                break;
            }
            let before = list.len();
            for (a, b, sp) in list {
                let n0 = self.pending_consts.len();
                if self.unify_const(&a, &b).is_err() {
                    bad.push((self.deep_const(&a), self.deep_const(&b), sp, true));
                }
                // 位置を引き継ぐ
                for e in self.pending_consts[n0..].iter_mut() {
                    if e.2.is_none() {
                        e.2 = sp;
                    }
                }
            }
            if self.pending_consts.len() >= before {
                break;
            }
        }
        if final_pass {
            for (a, b, sp) in std::mem::take(&mut self.pending_consts) {
                bad.push((self.deep_const(&a), self.deep_const(&b), sp, false));
            }
        }
        bad
    }
}

pub fn has_const_infer(t: &Ty) -> bool {
    let mut f = false;
    t.walk(&mut |x| {
        fn ci(c: &Const) -> bool {
            c.any_leaf(&|x| matches!(x, Const::Infer(_)))
        }
        if let TyKind::Array(_, c) = x.kind() {
            if ci(c) {
                f = true
            }
        }
        if let TyKind::Adt(_, s) = x.kind() {
            if s.iter().any(|a| matches!(a, GenericArg::Const(c) if ci(c))) {
                f = true
            }
        }
    });
    f
}
