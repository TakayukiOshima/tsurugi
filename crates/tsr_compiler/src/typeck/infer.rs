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
                match self.0.shallow_const(c) {
                    Const::Sub(b, k) => Const::sub(self.fold_const(&b), k),
                    c => c,
                }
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
            (Dyn(d1, s1, a1), Dyn(d2, s2, a2)) => {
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

    /// 推論変数を `c - k` の中まで解決する
    fn deep_const(&self, c: &Const) -> Const {
        match self.shallow_const(c) {
            Const::Sub(b, k) => Const::sub(self.deep_const(&b), k),
            c => c,
        }
    }

    pub fn unify_const(&mut self, a: &Const, b: &Const) -> Result<(), UnifyError> {
        let a = self.deep_const(a);
        let b = self.deep_const(b);
        match (&a, &b) {
            _ if a == b => Ok(()),
            (Const::Error, _) | (_, Const::Error) => Ok(()),
            (Const::Infer(v), _) => {
                self.consts[*v as usize] = Some(b.clone());
                Ok(())
            }
            (_, Const::Infer(v)) => {
                self.consts[*v as usize] = Some(a.clone());
                Ok(())
            }
            // `x - j` と `y - k`：引く量をそろえて中身どうしを単一化する
            (Const::Sub(x, j), Const::Sub(y, k)) => {
                if j >= k {
                    self.unify_const(&Const::sub((**x).clone(), j - k), y)
                } else {
                    self.unify_const(x, &Const::sub((**y).clone(), k - j))
                }
            }
            // `x - k` と値 n：x = n + k
            (Const::Sub(x, k), Const::Val(n)) | (Const::Val(n), Const::Sub(x, k)) if matches!(**x, Const::Infer(_)) => {
                self.unify_const(x, &Const::Val(n + k))
            }
            _ => Err(UnifyError::Mismatch),
        }
    }
}

pub fn has_const_infer(t: &Ty) -> bool {
    let mut f = false;
    t.walk(&mut |x| {
        fn ci(c: &Const) -> bool {
            match c {
                Const::Infer(_) => true,
                Const::Sub(b, _) => ci(b),
                _ => false,
            }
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
