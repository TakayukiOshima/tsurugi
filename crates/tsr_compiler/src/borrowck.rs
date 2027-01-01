//! 借用検査（詳細設計書 7章）。ライフタイムを MIR 上の点の集合として表す非字句的方式（NLL）。
//!
//! 1. 初期化・ムーブ検査（ムーブパスの前方データフロー）
//! 2. 生存解析（後方データフロー）
//! 3. 領域の制約生成と不動点による解決
//! 4. 有効な借用（ローン）の計算と衝突検査
//! 5. 普遍領域（引数のライフタイム）の検査と、非公開関数のシグネチャ推論（7.5）
//! 6. drop の展開（6.3）

use crate::ctx::*;
use crate::mir::*;
use crate::typeck::traits::ParamEnv;
use crate::ty::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tsr_diag::{Diagnostic, Span};

// ================= bitset =================

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BitSet {
    words: Vec<u64>,
}

impl BitSet {
    pub fn new(n: usize) -> BitSet {
        BitSet { words: vec![0; n.div_ceil(64)] }
    }
    pub fn full(n: usize) -> BitSet {
        let mut b = BitSet::new(n);
        for i in 0..n {
            b.insert(i);
        }
        b
    }
    pub fn insert(&mut self, i: usize) -> bool {
        let (w, b) = (i / 64, 1u64 << (i % 64));
        let old = self.words[w] & b != 0;
        self.words[w] |= b;
        !old
    }
    pub fn remove(&mut self, i: usize) {
        self.words[i / 64] &= !(1u64 << (i % 64));
    }
    pub fn contains(&self, i: usize) -> bool {
        self.words.get(i / 64).map(|w| w & (1u64 << (i % 64)) != 0).unwrap_or(false)
    }
    pub fn union(&mut self, o: &BitSet) -> bool {
        let mut changed = false;
        for (a, b) in self.words.iter_mut().zip(o.words.iter()) {
            let n = *a | *b;
            if n != *a {
                *a = n;
                changed = true;
            }
        }
        changed
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.words.iter().enumerate().flat_map(|(wi, w)| (0..64).filter(move |b| w & (1u64 << b) != 0).map(move |b| wi * 64 + b))
    }
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|w| *w == 0)
    }
}

// ================= move paths =================

#[derive(Clone, Debug)]
struct MovePath {
    local: Local,
    fields: Vec<u32>,
    parent: Option<usize>,
    children: Vec<usize>,
}

struct MoveData {
    paths: Vec<MovePath>,
    index: HashMap<(Local, Vec<u32>), usize>,
    local_root: Vec<usize>,
}

impl MoveData {
    fn new(body: &Body) -> MoveData {
        let mut md = MoveData { paths: vec![], index: HashMap::new(), local_root: vec![] };
        for l in 0..body.locals.len() {
            let id = md.paths.len();
            md.paths.push(MovePath { local: l as Local, fields: vec![], parent: None, children: vec![] });
            md.index.insert((l as Local, vec![]), id);
            md.local_root.push(id);
        }
        // 現れるすべてのフィールドパスを登録する
        let mut places: Vec<Place> = vec![];
        for b in &body.blocks {
            for s in &b.stmts {
                if let StmtKind::Assign(p, rv) = &s.kind {
                    places.push(p.clone());
                    visit_rvalue_places(rv, &mut |p| places.push(p.clone()));
                }
            }
            if let Some(t) = &b.term {
                visit_term_places(t, &mut |p| places.push(p.clone()));
            }
        }
        for p in places {
            md.path_of(&p, true);
        }
        md
    }

    /// 場所に対応するムーブパス。参照外し・添字の先は追跡しない（None）。
    /// 列挙型のバリアント（Downcast）は、それ自体を1段のパス（番号 0x8000_0000 + バリアント）として扱う。
    /// これにより同じバリアントの別々のフィールドを1つずつムーブできる
    fn path_of(&mut self, p: &Place, create: bool) -> Option<usize> {
        let mut cur = self.local_root[p.local as usize];
        let mut fields: Vec<u32> = vec![];
        for pr in p.proj.iter() {
            let step = match pr {
                Proj::Field(i, _) => *i,
                Proj::Downcast(v) => 0x8000_0000u32 | *v,
                // 配列の要素（配列・スライスのパターンが作る、長さが決まった配列の定数の添字）は1段のパス。
                // 参照外しの先（スライス）にはここまで来ない
                Proj::ConstIndex(i) => 0x4000_0000u32 | (*i as u32 & 0x3fff_ffff),
                Proj::Deref | Proj::Index(_) | Proj::ConstIndexEnd(..) | Proj::Subslice(..) => return None,
            };
            fields.push(step);
            let key = (p.local, fields.clone());
            cur = match self.index.get(&key) {
                Some(x) => *x,
                None => {
                    if !create {
                        return Some(cur);
                    }
                    let id = self.paths.len();
                    self.paths.push(MovePath { local: p.local, fields: fields.clone(), parent: Some(cur), children: vec![] });
                    self.paths[cur].children.push(id);
                    self.index.insert(key, id);
                    id
                }
            };
        }
        Some(cur)
    }

    fn descendants(&self, p: usize, out: &mut Vec<usize>) {
        out.push(p);
        for c in &self.paths[p].children {
            self.descendants(*c, out);
        }
    }
    fn ancestors(&self, p: usize) -> Vec<usize> {
        let mut v = vec![];
        let mut cur = Some(p);
        while let Some(c) = cur {
            v.push(c);
            cur = self.paths[c].parent;
        }
        v
    }
}

fn visit_operand_places(o: &Operand, f: &mut dyn FnMut(&Place)) {
    if let Operand::Copy(p) | Operand::Move(p) = o {
        f(p)
    }
}
fn visit_rvalue_places(rv: &Rvalue, f: &mut dyn FnMut(&Place)) {
    match rv {
        Rvalue::Use(o) | Rvalue::UnOp(_, o) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) | Rvalue::VtableLoad(o, _) => visit_operand_places(o, f),
        Rvalue::BinOp(_, a, b) | Rvalue::CheckedBinOp(_, a, b) => {
            visit_operand_places(a, f);
            visit_operand_places(b, f)
        }
        Rvalue::Aggregate(_, ops) | Rvalue::InlineAsm(_, _, ops) => ops.iter().for_each(|o| visit_operand_places(o, f)),
        Rvalue::Ref(_, p) | Rvalue::AddrOf(_, p) | Rvalue::Len(p) | Rvalue::Discriminant(p) => f(p),
    }
}
fn visit_term_places(t: &Terminator, f: &mut dyn FnMut(&Place)) {
    match &t.kind {
        TermKind::SwitchInt { discr, .. } => visit_operand_places(discr, f),
        TermKind::Call { func, args, dest, .. } => {
            visit_operand_places(func, f);
            args.iter().for_each(|a| visit_operand_places(a, f));
            f(dest)
        }
        TermKind::Drop { place, .. } => f(place),
        TermKind::Assert { cond, msg, .. } => {
            visit_operand_places(cond, f);
            if let AssertMsg::Bounds { len, index } = msg {
                visit_operand_places(len, f);
                visit_operand_places(index, f);
            }
        }
        _ => {}
    }
}

// ================= init dataflow =================

#[derive(Clone)]
struct InitState {
    maybe_init: BitSet,
    maybe_uninit: BitSet,
    /// ムーブによって未初期化になった可能性（診断の区別用）
    maybe_moved: BitSet,
    /// そのパス全体が（子孫の一部ではなく）未初期化になった可能性。
    /// 子の再初期化で親を初期化済みに戻してよいかの判定に使う
    whole_uninit: BitSet,
}

impl InitState {
    fn join(&mut self, o: &InitState) -> bool {
        let a = self.maybe_init.union(&o.maybe_init);
        let b = self.maybe_uninit.union(&o.maybe_uninit);
        let c = self.maybe_moved.union(&o.maybe_moved);
        let d = self.whole_uninit.union(&o.whole_uninit);
        a || b || c || d
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Loc {
    pub bb: BB,
    pub idx: usize,
}

struct InitAnalysis<'a> {
    md: &'a mut MoveData,
}

impl InitAnalysis<'_> {
    fn set_init(&mut self, s: &mut InitState, p: usize) {
        let mut d = vec![];
        self.md.descendants(p, &mut d);
        for x in d {
            s.maybe_init.insert(x);
            s.maybe_uninit.remove(x);
            s.maybe_moved.remove(x);
            s.whole_uninit.remove(x);
        }
        // 祖先が子孫の一部のムーブ・drop だけで未初期化になっていたなら、
        // 子孫がすべて初期化済みに戻った時点で祖先も初期化済みとする（`l.f = v` の後の `l`）
        for a in self.md.ancestors(p).into_iter().skip(1) {
            if s.whole_uninit.contains(a) {
                break;
            }
            let mut da = vec![];
            self.md.descendants(a, &mut da);
            if da.iter().skip(1).any(|x| s.maybe_uninit.contains(*x)) {
                break;
            }
            s.maybe_uninit.remove(a);
            s.maybe_moved.remove(a);
            s.maybe_init.insert(a);
        }
    }
    fn set_uninit(&mut self, s: &mut InitState, p: usize, moved: bool) {
        let mut d = vec![];
        self.md.descendants(p, &mut d);
        for x in d {
            s.maybe_init.remove(x);
            s.maybe_uninit.insert(x);
            s.whole_uninit.insert(x);
            if moved {
                s.maybe_moved.insert(x);
            }
        }
        // 祖先は部分的に未初期化
        for a in self.md.ancestors(p).into_iter().skip(1) {
            s.maybe_uninit.insert(a);
            if moved {
                s.maybe_moved.insert(a);
            }
        }
    }
    fn operand(&mut self, s: &mut InitState, o: &Operand) {
        if let Operand::Move(p) = o {
            if let Some(mp) = self.md.path_of(p, false) {
                self.set_uninit(s, mp, true);
            }
        }
    }
    fn stmt(&mut self, s: &mut InitState, st: &Statement) {
        match &st.kind {
            StmtKind::Assign(p, rv) => {
                visit_rvalue_ops(rv, &mut |o| self.operand(s, o));
                if let Some(mp) = self.md.path_of(p, false) {
                    self.set_init(s, mp);
                }
            }
            StmtKind::StorageLive(l) | StmtKind::StorageDead(l) => {
                let r = self.md.local_root[*l as usize];
                self.set_uninit(s, r, false);
            }
            StmtKind::Nop => {}
        }
    }
    fn term(&mut self, s: &mut InitState, t: &Terminator) {
        match &t.kind {
            TermKind::Call { func, args, dest, .. } => {
                self.operand(s, func);
                for a in args {
                    self.operand(s, a);
                }
                if let Some(mp) = self.md.path_of(dest, false) {
                    self.set_init(s, mp);
                }
            }
            TermKind::Drop { place, .. } => {
                if let Some(mp) = self.md.path_of(place, false) {
                    self.set_uninit(s, mp, false);
                }
            }
            TermKind::SwitchInt { discr, .. } => self.operand(s, discr),
            TermKind::Assert { cond, .. } => self.operand(s, cond),
            _ => {}
        }
    }
}

fn visit_rvalue_ops(rv: &Rvalue, f: &mut dyn FnMut(&Operand)) {
    match rv {
        Rvalue::Use(o) | Rvalue::UnOp(_, o) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) => f(o),
        Rvalue::BinOp(_, a, b) | Rvalue::CheckedBinOp(_, a, b) => {
            f(a);
            f(b)
        }
        Rvalue::Aggregate(_, ops) | Rvalue::InlineAsm(_, _, ops) => ops.iter().for_each(|o| f(o)),
        _ => {}
    }
}

/// 各ブロック入口での初期化状態
fn init_dataflow(body: &Body, md: &mut MoveData) -> Vec<InitState> {
    let n = md.paths.len();
    let empty = InitState { maybe_init: BitSet::new(n), maybe_uninit: BitSet::new(n), maybe_moved: BitSet::new(n), whole_uninit: BitSet::new(n) };
    let mut entry = vec![empty.clone(); body.blocks.len()];
    let mut start = empty.clone();
    for p in 0..n {
        let l = md.paths[p].local as usize;
        if l >= 1 && l <= body.arg_count {
            start.maybe_init.insert(p);
        } else {
            start.maybe_uninit.insert(p);
            start.whole_uninit.insert(p);
        }
    }
    entry[0] = start;
    let mut reached = vec![false; body.blocks.len()];
    reached[0] = true;
    let mut work: Vec<BB> = body.reverse_postorder();
    work.reverse();
    let mut in_work = vec![true; body.blocks.len()];
    while let Some(b) = work.pop() {
        in_work[b as usize] = false;
        if !reached[b as usize] {
            continue;
        }
        let mut s = entry[b as usize].clone();
        let mut ia = InitAnalysis { md };
        for st in &body.blocks[b as usize].stmts {
            ia.stmt(&mut s, st);
        }
        let t = body.blocks[b as usize].term();
        ia.term(&mut s, t);
        for succ in t.successors() {
            let si = succ as usize;
            let changed = if !reached[si] {
                reached[si] = true;
                entry[si] = s.clone();
                true
            } else {
                entry[si].join(&s)
            };
            if changed && !in_work[si] {
                in_work[si] = true;
                work.push(succ);
            }
        }
    }
    entry
}

// ================= liveness =================

fn place_uses(p: &Place, out: &mut Vec<Local>) {
    out.push(p.local);
    for pr in p.proj.iter() {
        if let Proj::Index(l) = pr {
            out.push(*l);
        }
    }
}

/// 局所変数の生存（各ブロック入口・出口）
fn liveness(body: &Body, tcx: &Tcx) -> (Vec<BitSet>, Vec<BitSet>) {
    let n = body.locals.len();
    let nb = body.blocks.len();
    let mut live_in = vec![BitSet::new(n); nb];
    let mut live_out = vec![BitSet::new(n); nb];
    let mut changed = true;
    let order = body.reverse_postorder();
    while changed {
        changed = false;
        for &b in order.iter().rev() {
            let blk = &body.blocks[b as usize];
            let mut out = BitSet::new(n);
            for s in blk.term().successors() {
                out.union(&live_in[s as usize]);
            }
            let mut cur = out.clone();
            transfer_term_live(blk.term(), &mut cur, body, tcx);
            for st in blk.stmts.iter().rev() {
                transfer_stmt_live(st, &mut cur);
            }
            if cur != live_in[b as usize] {
                live_in[b as usize] = cur;
                changed = true;
            }
            live_out[b as usize] = out;
        }
    }
    (live_in, live_out)
}

fn transfer_stmt_live(st: &Statement, cur: &mut BitSet) {
    match &st.kind {
        StmtKind::Assign(p, rv) => {
            if p.is_local() {
                cur.remove(p.local as usize);
            } else {
                let mut v = vec![];
                place_uses(p, &mut v);
                v.iter().for_each(|l| {
                    cur.insert(*l as usize);
                });
            }
            let mut v = vec![];
            visit_rvalue_places(rv, &mut |p| place_uses(p, &mut v));
            v.iter().for_each(|l| {
                cur.insert(*l as usize);
            });
        }
        StmtKind::StorageDead(l) | StmtKind::StorageLive(l) => cur.remove(*l as usize),
        StmtKind::Nop => {}
    }
}

fn transfer_term_live(t: &Terminator, cur: &mut BitSet, body: &Body, tcx: &Tcx) {
    if let TermKind::Call { dest, .. } = &t.kind {
        if dest.is_local() {
            cur.remove(dest.local as usize);
        }
    }
    let mut v = vec![];
    match &t.kind {
        TermKind::Drop { place, .. } => {
            // 解放処理が参照の先を読む可能性がある型のみ生存とみなす
            if tcx.drop_observes_refs(&place_ty(body, tcx, place)) {
                place_uses(place, &mut v);
            }
        }
        TermKind::Call { dest, .. } if dest.is_local() => {
            visit_term_places(t, &mut |p| {
                if p != dest {
                    place_uses(p, &mut v)
                }
            });
        }
        TermKind::Return => v.push(RETURN_PLACE),
        _ => visit_term_places(t, &mut |p| place_uses(p, &mut v)),
    }
    v.iter().for_each(|l| {
        cur.insert(*l as usize);
    });
}

// ================= regions =================

#[derive(Clone, Debug)]
struct Loan {
    place: Place,
    region: u32,
    kind: BorrowKind,
    loc: Loc,
    span: Span,
    /// 2段階借用の一時変数（呼出しで使われる位置まで共有扱い）
    temp: Option<Local>,
}

pub struct RegionCx {
    /// (sup, sub)：sup ⊇ sub
    constraints: Vec<(u32, u32)>,
    nvars: u32,
    /// 普遍領域の数（0 は 'static）
    n_universal: u32,
    liveness_pts: Vec<Vec<usize>>,
}

pub struct Checker<'a> {
    tcx: &'a Tcx,
    body: &'a Body,
    env: ParamEnv,
    owner: DefId,
    rcx: RegionCx,
    local_tys: Vec<Ty>,
    loans: Vec<Loan>,
    loan_at: HashMap<Loc, usize>,
    point_index: Vec<usize>,
    npoints: usize,
    errors: Vec<Diagnostic>,
    /// 普遍領域の番号 → ジェネリクス引数の位置
    universal_params: Vec<Option<u32>>,
    universal_names: Vec<String>,
    infer_ret: Option<u32>,
    reported: HashSet<(Span, &'static str)>,
    /// いま調べている drop が、代入の前の古い値の drop か
    replace_drop: bool,
    in_progress: HashSet<DefId>,
    /// 呼出し先の `T: 'static` 制約で 'static より長く生きることを求めた領域変数
    static_bound: HashSet<u32>,
    /// そのうち、Box[dyn …]・生ポインタの dyn への変換による 'static の要求（§8.10.5）
    dyn_static: HashSet<u32>,
    /// std.thread.scope に直接渡したクロージャの本体か
    scope_closure: bool,
    /// 戻り値の位置の `impl Trait` を持つ関数：中身の型の領域が含むべき普遍領域（関数のどのライフタイム引数にも含まれる。§8.13）
    opaque_region: Option<u32>,
    /// この本体で作った、引数と捕捉した値の間に関係を求めるクロージャ（§8.12.2）
    closure_made: Vec<((DefId, u32), Span)>,
    /// そのうち、呼ばれる場所の引数の型が分かり、関係を課したもの
    closure_discharged: HashSet<(DefId, u32)>,
}

thread_local! {
    static IN_PROGRESS: std::cell::RefCell<HashSet<DefId>> = std::cell::RefCell::new(HashSet::new());
    /// クロージャ（本体の所有者, 式）の、捕捉した値の型に現れるトレイトオブジェクトのライフタイムのうち、
    /// 本体が 'static を要求するもの：(捕捉の番号, その型の中で何番目の dyn か)（§8.10.5）
    static CLOSURE_DYN_STATIC: std::cell::RefCell<HashMap<(DefId, u32), Vec<(usize, usize)>>> = std::cell::RefCell::new(HashMap::new());
}

/// クロージャの本体が求める領域の位置：引数 p の型の k 番目の領域、捕捉した値 j の型の m 番目の領域
#[derive(Clone, Copy, Debug, PartialEq)]
enum RLoc {
    Param(usize, usize),
    Up(usize, usize),
}

/// クロージャの本体が、引数の参照と捕捉した値の中の参照の間に求める関係（a ⊇ b。§8.12.2）と、各引数の型の領域の数
#[derive(Clone, Debug, Default)]
struct ClosureReqs {
    reqs: Vec<(RLoc, RLoc)>,
    param_counts: Vec<usize>,
}

thread_local! {
    static CLOSURE_REQ: std::cell::RefCell<HashMap<(DefId, u32), ClosureReqs>> = std::cell::RefCell::new(HashMap::new());
}

/// クロージャの本体が求める、引数と捕捉した値の間の領域の関係（まだ検査していなければ診断を出さずに検査する）
fn closure_reqs(tcx: &Tcx, key: (DefId, u32)) -> ClosureReqs {
    if let Some(v) = CLOSURE_REQ.with(|m| m.borrow().get(&key).cloned()) {
        return v;
    }
    if let Some(b) = tcx.mir_sub.get(&key).cloned() {
        CLOSURE_REQ.with(|m| m.borrow_mut().insert(key, ClosureReqs::default()));
        run_checker(tcx, &b, true);
    }
    CLOSURE_REQ.with(|m| m.borrow().get(&key).cloned()).unwrap_or_default()
}

thread_local! {
    /// クロージャ（本体の所有者, 式）の各引数について、本体が戻り値をその引数から作りうるか（§8.10）
    static CLOSURE_FLOW: std::cell::RefCell<HashMap<(DefId, u32), Vec<bool>>> = std::cell::RefCell::new(HashMap::new());
}

/// クロージャの本体が、各引数から戻り値を作りうるか（まだ検査していなければ診断を出さずに検査する）
fn closure_flow(tcx: &Tcx, key: (DefId, u32)) -> Option<Vec<bool>> {
    if let Some(v) = CLOSURE_FLOW.with(|m| m.borrow().get(&key).cloned()) {
        return Some(v);
    }
    let b = tcx.mir_sub.get(&key).cloned()?;
    run_checker(tcx, &b, true);
    CLOSURE_FLOW.with(|m| m.borrow().get(&key).cloned())
}

/// 高階のシグネチャ（引数, 戻り値）で、戻り値に流れてよい引数の位置（§8.12.1）。
/// 引数が流れてよいのは、束縛の外のライフタイム・中身の分からない型（型引数など）を含むか、戻り値の型に現れる
/// 束縛したライフタイムを含むとき。戻り値の型引数（`F: FnOnce(&T) -> R` の R）は呼出し側が束縛の外で決めるので、
/// 束縛したライフタイムを含みえない。戻り値に束縛の外のライフタイムがあれば決めない（None：どの引数も流れてよい）
pub fn late_mask(ins: &[Ty], out: &Ty) -> Option<Vec<bool>> {
    let has_late = |t: &Ty| {
        let mut v = vec![];
        crate::collect::collect_regions(t, &mut v);
        v.iter().any(|r| matches!(r, Region::Late(_)))
    };
    if !has_late(out) && !ins.iter().any(has_late) {
        return None;
    }
    let mut rs = vec![];
    crate::collect::collect_regions(out, &mut rs);
    let mut late = vec![];
    for r in rs {
        match r {
            Region::Late(i) => late.push(i),
            Region::Static => {}
            _ => return None,
        }
    }
    Some(
        ins.iter()
            .map(|t| {
                let mut v = vec![];
                crate::collect::collect_regions(t, &mut v);
                let mut opaque = false;
                t.walk(&mut |x| opaque |= matches!(x.kind(), TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Infer(_) | TyKind::Error));
                opaque || v.iter().any(|r| match r {
                    Region::Late(i) => late.contains(i),
                    Region::Static => false,
                    _ => true,
                })
            })
            .collect(),
    )
}

/// 高階のシグネチャで決まらない呼び出せる値が、各引数から戻り値を作りうるか：戻り値に参照も中身の分からない型も
/// なければどの引数からも作らない。あればどの引数からも作りうるとみなす
fn conservative_flow(ins: &[Ty], out: &Ty) -> Vec<bool> {
    let mut rs = vec![];
    crate::collect::collect_regions(out, &mut rs);
    let mut opaque = false;
    out.walk(&mut |x| opaque |= matches!(x.kind(), TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Infer(_) | TyKind::Dyn(..) | TyKind::Error));
    let any = opaque || rs.iter().any(|r| *r != Region::Static);
    vec![any; ins.len()]
}

/// 関数 d が各引数から戻り値を作りうるか：戻り値に現れるライフタイム引数（`'a: 'b` で長いものも含める）か、
/// 戻り値に現れる型引数（またはそれより長く生きる型引数）を含む引数は流れうる（§8.10）
fn fn_def_flow(tcx: &Tcx, d: DefId) -> Vec<bool> {
    let sig = tcx.fn_sig(d).clone();
    let all = vec![true; sig.inputs.len()];
    if tcx.all_generic_params(d).iter().any(|p| p.infer_from_body) {
        return all;
    }
    let mut rs = vec![];
    crate::collect::collect_regions(&sig.output, &mut rs);
    let mut out_r: Vec<Region> = rs.into_iter().filter(|r| *r != Region::Static).collect();
    if out_r.iter().any(|r| !matches!(r, Region::Early(_))) {
        return all;
    }
    let mut out_p: Vec<u32> = vec![];
    sig.output.walk(&mut |x| {
        if let TyKind::Param(i, _) = x.kind() {
            out_p.push(*i);
        }
    });
    let preds = tcx.all_predicates(d);
    loop {
        let n = (out_r.len(), out_p.len());
        for p in &preds {
            match p {
                Predicate::Outlives(a, b) if out_r.contains(b) && !out_r.contains(a) => out_r.push(*a),
                Predicate::TypeOutlives(t, r) if out_r.contains(r) => t.walk(&mut |x| {
                    if let TyKind::Param(i, _) = x.kind() {
                        if !out_p.contains(i) {
                            out_p.push(*i);
                        }
                    }
                }),
                _ => {}
            }
        }
        if (out_r.len(), out_p.len()) == n {
            break;
        }
    }
    sig.inputs
        .iter()
        .map(|t| {
            let mut v = vec![];
            crate::collect::collect_regions(t, &mut v);
            let mut hit = v.iter().any(|r| out_r.contains(r));
            t.walk(&mut |x| {
                if let TyKind::Param(i, _) = x.kind() {
                    hit |= out_p.contains(i);
                }
            });
            hit
        })
        .collect()
}

/// 参照を含みえない型（領域・型引数・射影・不透明な型・トレイトオブジェクト・関数を含まない）
fn plain_ty(t: &Ty) -> bool {
    let mut rs = vec![];
    crate::collect::collect_regions(t, &mut rs);
    let mut ok = rs.is_empty();
    t.walk(&mut |x| {
        if matches!(x.kind(), TyKind::Param(..) | TyKind::Projection(..) | TyKind::Opaque(..) | TyKind::Dyn(..) | TyKind::Closure(..) | TyKind::FnPtr(_) | TyKind::Infer(_)) {
            ok = false;
        }
    });
    ok
}

/// 参照・Box を外した中身
fn peel_callable(t: &Ty, tcx: &Tcx) -> Ty {
    let mut t = t.clone();
    for _ in 0..8 {
        let next = match t.kind() {
            TyKind::Ref(_, _, i) => i.clone(),
            TyKind::Adt(d, s) if Some(*d) == tcx.lang("Box") || tcx.is_shared_ptr_adt(*d) => match s.first() {
                Some(GenericArg::Ty(i)) => i.clone(),
                _ => break,
            },
            _ => break,
        };
        t = next;
    }
    t
}

/// 型に現れるトレイトオブジェクトのライフタイム境界（先行順）
fn dyn_regions(t: &Ty) -> Vec<Region> {
    let mut v = vec![];
    t.walk(&mut |x| {
        if let TyKind::Dyn(.., r) = x.kind() {
            v.push(*r);
        }
    });
    v
}

/// クロージャの本体が、捕捉した値の型の中のトレイトオブジェクトに要求する 'static（親で課す）
fn closure_dyn_static(tcx: &Tcx, key: (DefId, u32)) -> Vec<(usize, usize)> {
    if let Some(v) = CLOSURE_DYN_STATIC.with(|m| m.borrow().get(&key).cloned()) {
        return v;
    }
    // まだ検査していなければ、診断を出さずに検査して求める
    if let Some(b) = tcx.mir_sub.get(&key).cloned() {
        CLOSURE_DYN_STATIC.with(|m| m.borrow_mut().insert(key, vec![]));
        run_checker(tcx, &b, true);
    }
    CLOSURE_DYN_STATIC.with(|m| m.borrow().get(&key).cloned()).unwrap_or_default()
}

impl<'a> Checker<'a> {
    fn new_var(&mut self) -> u32 {
        self.rcx.nvars += 1;
        self.rcx.nvars - 1
    }
    fn outlives(&mut self, sup: Region, sub: Region) {
        // 高階のライフタイムは呼出しごとに選ばれるので、ここでは制約を作らない
        if matches!(sup, Region::Late(_)) || matches!(sub, Region::Late(_)) {
            return;
        }
        let (a, b) = (self.rvar(sup), self.rvar(sub));
        if a != b {
            self.rcx.constraints.push((a, b));
        }
    }
    fn rvar(&self, r: Region) -> u32 {
        match r {
            Region::Var(v) => v,
            Region::Static => 0,
            Region::Early(i) => {
                // 普遍領域に対応付ける
                self.universal_params.iter().position(|x| *x == Some(i)).map(|x| x as u32).unwrap_or(0)
            }
            Region::Erased | Region::Late(_) => 0,
        }
    }

    fn renumber(&mut self, t: &Ty) -> Ty {
        // 関数ポインタ型・dyn の中の高階のライフタイム（束縛の中）はそのまま残す（戻り値に流れる引数を決めるのに使う。§8.12.1）
        struct R<'b, 'c>(&'b mut Checker<'c>, u32);
        impl TyFolder for R<'_, '_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                let binder = matches!(t.kind(), TyKind::FnPtr(_) | TyKind::Dyn(..));
                self.1 += binder as u32;
                let r = self.super_fold_ty(t);
                self.1 -= binder as u32;
                r
            }
            fn fold_region(&mut self, r: Region) -> Region {
                match r {
                    Region::Late(_) if self.1 > 0 => r,
                    Region::Erased | Region::Late(_) => Region::Var(self.0.new_var()),
                    Region::Early(i) => Region::Var(self.0.rvar(Region::Early(i))),
                    x => x,
                }
            }
        }
        R(self, 0).fold_ty(t)
    }

    /// a の値を b の場所に置く：a の領域は b の領域より長く生存する（共変）
    fn relate(&mut self, a: &Ty, b: &Ty, invariant: bool, depth: u32) {
        if depth > 32 {
            return;
        }
        match (a.kind(), b.kind()) {
            (TyKind::Ref(ra, m, ta), TyKind::Ref(rb, _, tb)) => {
                self.outlives(*ra, *rb);
                if invariant {
                    self.outlives(*rb, *ra);
                }
                // `&'r mut (dyn Tr + 'a)` から `&'r mut (dyn Tr + 'b)`（'a: 'b）へは縮められる：
                // 大きさの決まらない dyn の値は &mut を通して置き換えられない（§8.10.5）
                if let (false, Mutbl::Mut, TyKind::Dyn(_, sa, _, da), TyKind::Dyn(_, sb, _, db)) = (invariant, m, ta.kind(), tb.kind()) {
                    if *da != Region::Erased && *db != Region::Erased {
                        self.outlives(*da, *db);
                    }
                    self.relate_substs(sa, sb, true, depth + 1);
                    return;
                }
                self.relate(ta, tb, invariant || *m == Mutbl::Mut, depth + 1);
            }
            (TyKind::Adt(da, sa), TyKind::Adt(db, sb)) if da == db => {
                // 引数ごとの変性（UnsafeCell・&mut の中に現れる引数は不変）
                let inv = self.tcx.adt_invariant_params(*da);
                for (i, (x, y)) in sa.iter().zip(sb.iter()).enumerate() {
                    let iv = invariant || inv.get(i).copied().unwrap_or(false);
                    match (x, y) {
                        (GenericArg::Region(ra), GenericArg::Region(rb)) => {
                            self.outlives(*ra, *rb);
                            if iv {
                                self.outlives(*rb, *ra);
                            }
                        }
                        (GenericArg::Ty(ta), GenericArg::Ty(tb)) => self.relate(ta, tb, iv, depth + 1),
                        _ => {}
                    }
                }
            }
            (TyKind::FnDef(_, sa), TyKind::FnDef(_, sb)) => self.relate_substs(sa, sb, true, depth),
            (TyKind::Closure(_, _, sa), TyKind::Closure(_, _, sb)) => self.relate_substs(sa, sb, invariant, depth),
            (TyKind::Dyn(_, sa, _, ra), TyKind::Dyn(_, sb, _, rb)) => {
                // `dyn Tr + 'a` は 'a について共変（&mut の中では不変）。impl ヘッダの `dyn Tr`（Erased）はどの生存期間とも合う
                if *ra != Region::Erased && *rb != Region::Erased {
                    // `Box[dyn Tr]`（'static）の場所に置いた：生存期間不足（E3003）を報告し、E3004 は重ねない
                    if let (Region::Var(x), Region::Static) = (ra, rb) {
                        self.static_bound.insert(*x);
                        self.dyn_static.insert(*x);
                    }
                    self.outlives(*ra, *rb);
                    if invariant {
                        self.outlives(*rb, *ra);
                    }
                }
                self.relate_substs(sa, sb, invariant, depth)
            }
            (TyKind::Projection(_, sa, _), TyKind::Projection(_, sb, _)) => self.relate_substs(sa, sb, true, depth),
            (TyKind::Opaque(_, _, sa), TyKind::Opaque(_, _, sb)) => self.relate_substs(sa, sb, true, depth),
            // この関数の不透明な型の場所に中身の値を置く（§8.13）
            (_, TyKind::Opaque(d, k, _)) if *d == self.owner => self.hidden_flows(a, *k),
            (TyKind::Tuple(x), TyKind::Tuple(y)) => {
                for (p, q) in x.iter().zip(y.iter()) {
                    self.relate(p, q, invariant, depth + 1);
                }
            }
            (TyKind::Array(x, _), TyKind::Array(y, _))
            | (TyKind::Slice(x), TyKind::Slice(y))
            | (TyKind::Array(x, _), TyKind::Slice(y)) => self.relate(x, y, invariant, depth + 1),
            (TyKind::Ptr(_, x), TyKind::Ptr(_, y)) => self.relate(x, y, true, depth + 1),
            _ => {}
        }
    }
    /// 不透明な型の中身の値の型 a の領域は、普遍領域 opaque_region と、境界に書いた領域（`Item = &'a T` の 'a など）
    /// より長く生きる（§8.13）
    fn hidden_flows(&mut self, a: &Ty, k: u32) {
        let Some(o) = self.opaque_region else { return };
        let mut rs = vec![];
        crate::collect::collect_regions(a, &mut rs);
        let mut bound: Vec<Region> = vec![];
        if let Some(od) = self.tcx.opaques.get(&(self.owner, k)) {
            for p in &od.preds {
                let (tr, extra) = match p {
                    Predicate::Trait(tr) => (tr, None),
                    Predicate::Projection(tr, _, t) => (tr, Some(t)),
                    _ => continue,
                };
                for g in tr.substs.iter().skip(1) {
                    match g {
                        GenericArg::Ty(t) => crate::collect::collect_regions(t, &mut bound),
                        GenericArg::Region(r) => bound.push(*r),
                        _ => {}
                    }
                }
                if let Some(t) = extra {
                    crate::collect::collect_regions(t, &mut bound);
                }
            }
        }
        bound.retain(|r| !matches!(r, Region::Erased));
        for r in rs {
            self.outlives(r, Region::Var(o));
            for b in &bound {
                self.outlives(r, *b);
            }
        }
    }

    /// 型の中のこの関数の不透明な型を、中身の型（新しい領域変数を付けたもの）に置き換える
    fn open_own_opaque(&mut self, t: &Ty) -> Option<Ty> {
        let owner = self.owner;
        let mut has = false;
        t.walk(&mut |x| has |= matches!(x.kind(), TyKind::Opaque(d, ..) if *d == owner));
        if !has {
            return None;
        }
        let hidden: Vec<Ty> = self.tcx.typeck.get(&owner).map(|r| r.opaque_hidden.clone()).unwrap_or_default();
        struct O<'h>(DefId, &'h [Ty]);
        impl TyFolder for O<'_> {
            fn fold_ty(&mut self, t: &Ty) -> Ty {
                if let TyKind::Opaque(d, k, _) = t.kind() {
                    if *d == self.0 {
                        if let Some(h) = self.1.get(*k as usize) {
                            return erase_regions(h);
                        }
                    }
                }
                self.super_fold_ty(t)
            }
        }
        let opened = O(owner, &hidden).fold_ty(t);
        Some(self.renumber(&opened))
    }

    fn relate_substs(&mut self, a: &Substs, b: &Substs, invariant: bool, depth: u32) {
        for (x, y) in a.iter().zip(b.iter()) {
            match (x, y) {
                (GenericArg::Region(ra), GenericArg::Region(rb)) => {
                    self.outlives(*ra, *rb);
                    if invariant {
                        self.outlives(*rb, *ra);
                    }
                }
                (GenericArg::Ty(ta), GenericArg::Ty(tb)) => self.relate(ta, tb, invariant, depth + 1),
                _ => {}
            }
        }
    }

    /// トレイト参照 `tr`（型は領域変数を含む）を満たす実装が `T: 'static` を課していれば、
    /// 実装の型引数 T に当たる実際の型の領域をすべて 'static より長くする（§7.12）
    fn impl_type_outlives(&mut self, tr: &TraitRef, span: Span) {
        let erased = TraitRef { def: tr.def, substs: erase_regions_substs(&tr.substs) };
        if erased.substs.iter().any(|a| matches!(a, GenericArg::Ty(t) if t.has_infer() || t.is_error())) {
            return;
        }
        let mut inf = crate::typeck::infer::InferTables::default();
        let imp = match self.tcx.select(&mut inf, &self.env, &erased) {
            crate::typeck::traits::SelectResult::Ok(crate::typeck::traits::Selection::Impl(imp, _)) => imp,
            _ => return,
        };
        let preds: Vec<Predicate> = self.tcx.all_predicates(imp).into_iter().filter(|p| matches!(p, Predicate::TypeOutlives(_, Region::Static))).collect();
        if preds.is_empty() {
            return;
        }
        let Some(itr) = self.tcx.impls[&imp].trait_ref.clone() else { return };
        let mut map: HashMap<u32, Ty> = HashMap::new();
        for (p, a) in itr.substs.iter().zip(tr.substs.iter()) {
            if let (GenericArg::Ty(p), GenericArg::Ty(a)) = (p, a) {
                match_params(p, a, &mut map);
            }
        }
        for p in preds {
            let Predicate::TypeOutlives(pt, _) = p else { continue };
            let TyKind::Param(i, _) = pt.kind() else { continue };
            let Some(t) = map.get(i).cloned() else { continue };
            let mut rs = vec![];
            Self::regions_of(&t, &mut rs);
            for x in rs {
                self.outlives(Region::Var(x), Region::Static);
                self.static_bound.insert(x);
            }
            self.check_param_static(&t, span);
        }
    }

    /// トレイトのメソッドを呼ぶとき、選ばれる実装の見出しが結び付けるライフタイムを、呼出し側の領域にも課す。
    /// `impl['a] From[&'a []T] for Cow['a, []T]` なら、`Cow.from(x)` の結果の 'a と x の 'a は同じ領域である
    /// （トレイトのシグネチャ `fn from(T) -> Self` だけでは、引数と結果の領域が結び付かない）
    fn impl_region_relations(&mut self, tr: &TraitRef, depth: u32) {
        if depth > 8 {
            return;
        }
        let erased = TraitRef { def: tr.def, substs: erase_regions_substs(&tr.substs) };
        if erased.substs.iter().any(|a| matches!(a, GenericArg::Ty(t) if t.has_infer() || t.is_error())) {
            return;
        }
        let mut inf = crate::typeck::infer::InferTables::default();
        let imp = match self.tcx.select(&mut inf, &self.env, &erased) {
            crate::typeck::traits::SelectResult::Ok(crate::typeck::traits::Selection::Impl(imp, _)) => imp,
            _ => return,
        };
        let Some(itr) = self.tcx.impls[&imp].trait_ref.clone() else { return };
        let mut groups: HashMap<u32, Vec<Region>> = HashMap::new();
        let mut statics: Vec<Region> = vec![];
        for (p, a) in itr.substs.iter().zip(tr.substs.iter()) {
            match (p, a) {
                (GenericArg::Ty(p), GenericArg::Ty(a)) => match_regions(p, a, &mut groups, &mut statics),
                (GenericArg::Region(p), GenericArg::Region(a)) => region_pair(*p, *a, &mut groups, &mut statics),
                _ => {}
            }
        }
        for rs in groups.values() {
            for w in rs.windows(2) {
                self.outlives(w[0], w[1]);
                self.outlives(w[1], w[0]);
            }
        }
        // 実装の同じ型引数に当たった型どうしは同じ型：中の領域を等しくする（`FromIterator[T] for Vec[T]`）
        let mut all: HashMap<u32, Vec<Ty>> = HashMap::new();
        for (p, a) in itr.substs.iter().zip(tr.substs.iter()) {
            if let (GenericArg::Ty(p), GenericArg::Ty(a)) = (p, a) {
                match_params_all(p, a, &mut all);
            }
        }
        for ts in all.values() {
            for w in ts.windows(2) {
                let mut pairs = vec![];
                pair_regions(&w[0], &w[1], &mut pairs);
                for (x, y) in pairs {
                    if x != y && x != Region::Erased && y != Region::Erased && !matches!(x, Region::Late(_)) && !matches!(y, Region::Late(_)) {
                        self.outlives(x, y);
                        self.outlives(y, x);
                    }
                }
            }
        }
        for r in statics {
            self.outlives(r, Region::Static);
            if let Region::Var(x) = r {
                self.static_bound.insert(x);
            }
        }
        // 実装の境界（`impl[T, U: From[T]] Into[U] for T` の `U: From[T]`）を満たす実装の結び付きもたどる
        let mut tys: HashMap<u32, Ty> = HashMap::new();
        for (p, a) in itr.substs.iter().zip(tr.substs.iter()) {
            if let (GenericArg::Ty(p), GenericArg::Ty(a)) = (p, a) {
                match_params(p, a, &mut tys);
            }
        }
        let params = self.tcx.all_generic_params(imp);
        let isubsts: Substs = params
            .iter()
            .map(|gp| match tys.get(&gp.index) {
                Some(t) => GenericArg::Ty(t.clone()),
                None => match groups.get(&gp.index).and_then(|v| v.first()) {
                    Some(r) => GenericArg::Region(*r),
                    None => GenericArg::Region(Region::Erased),
                },
            })
            .collect::<Vec<_>>()
            .into();
        if params.iter().enumerate().any(|(i, gp)| gp.index as usize != i) {
            return;
        }
        for p in self.tcx.all_predicates(imp) {
            if let Predicate::Trait(ptr) = p {
                let tr2 = TraitRef { def: ptr.def, substs: subst_substs(&ptr.substs, &isubsts) };
                if tr2.substs.iter().any(|a| matches!(a, GenericArg::Ty(t) if t.has_params())) {
                    continue;
                }
                self.impl_region_relations(&tr2, depth + 1);
            }
        }
    }

    /// 呼出し先の境界がもたらす領域の関係（呼出しの型引数 s を代入して）：
    /// - `I: IntoIterator[Item = T]`：関連型を正規化した型と T の領域を等しくする
    /// - `F: FnMut(A) -> B`：F の値が引数から戻り値を作りうるなら、A の領域は B の領域より長く生きる
    ///   （`v.iter().map(Some).collect()` の結果は v を借用する）
    fn bound_region_flows(&mut self, d: DefId, s: &Substs, args: &[Operand], formals: &[Ty]) {
        for p in self.tcx.all_predicates(d) {
            match p {
                Predicate::Projection(tr, a, t) => {
                    let lhs = Ty::new(TyKind::Projection(tr.def, subst_substs(&tr.substs, s), a));
                    let lhs = self.tcx.normalize_concrete_env(&lhs, &self.env);
                    if matches!(lhs.kind(), TyKind::Projection(..)) {
                        continue;
                    }
                    let rhs = self.tcx.normalize_concrete_env(&subst(&t, s), &self.env);
                    let mut pairs = vec![];
                    pair_regions(&lhs, &rhs, &mut pairs);
                    for (x, y) in pairs {
                        if let (Region::Var(_), Region::Var(_)) = (x, y) {
                            if x != y {
                                self.outlives(x, y);
                                self.outlives(y, x);
                            }
                        }
                    }
                }
                Predicate::Trait(tr) if self.tcx.fn_trait_kind(tr.def).is_some() => {
                    let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(r))) = (tr.substs.get(1), tr.substs.get(2)) else { continue };
                    let TyKind::Tuple(ins) = a.kind() else { continue };
                    let ins: Vec<Ty> = ins.iter().map(|t| self.tcx.normalize_concrete_env(&subst(t, s), &self.env)).collect();
                    let out = self.tcx.normalize_concrete_env(&subst(r, s), &self.env);
                    let mut outs = vec![];
                    Self::regions_of(&out, &mut outs);
                    if outs.is_empty() {
                        continue;
                    }
                    let self_ty = subst(&tr.self_ty(), s);
                    let op = args.iter().zip(formals.iter()).find(|(_, f)| **f == tr.self_ty()).map(|(a, _)| a.clone());
                    let mask = self.actual_flow(op.as_ref(), &self_ty).filter(|m| m.len() == ins.len()).unwrap_or_else(|| vec![true; ins.len()]);
                    for (k, t) in ins.iter().enumerate() {
                        if !mask[k] {
                            continue;
                        }
                        let mut rs = vec![];
                        Self::regions_of(t, &mut rs);
                        self.flow_into_outputs(&rs, &outs);
                    }
                }
                _ => {}
            }
        }
    }

    /// 型に含まれる呼出し元の型引数 T が `T: 'static` で制約されているか検査する
    fn check_param_static(&mut self, t: &Ty, span: Span) {
        let preds = self.tcx.all_predicates(self.owner);
        let mut bad: Vec<String> = vec![];
        t.walk(&mut |x| {
            if let TyKind::Param(i, name) = x.kind() {
                let ok = preds.iter().any(|p| matches!(p, Predicate::TypeOutlives(pt, Region::Static) if matches!(pt.kind(), TyKind::Param(j, _) if j == i)));
                if !ok && &**name != "Self" && !bad.iter().any(|b| b == &**name) {
                    bad.push(name.to_string());
                }
            }
        });
        for name in bad {
            let d = Diagnostic::error("E3022", "borrowck-param-not-static")
                .arg("name", &name)
                .span(span)
                .note("borrowck-param-not-static.note");
            self.err(d, "E3022");
        }
    }

    /// 領域 r が（outlives 制約をたどって）`T: 'static` で制約された領域に流れ込むか
    fn flows_to_static_bound(&self, r: u32) -> bool {
        self.flows_to(r, &self.static_bound)
    }

    /// 領域 r が `Box[dyn …]` の 'static の要求に流れ込むか
    fn flows_to_dyn_static(&self, r: u32) -> bool {
        self.flows_to(r, &self.dyn_static)
    }

    fn flows_to(&self, r: u32, set: &HashSet<u32>) -> bool {
        if set.is_empty() {
            return false;
        }
        let mut seen = HashSet::new();
        let mut stack = vec![r];
        while let Some(x) = stack.pop() {
            if set.contains(&x) {
                return true;
            }
            if !seen.insert(x) {
                continue;
            }
            for &(a, b) in &self.rcx.constraints {
                if a == x && b != 0 {
                    stack.push(b);
                }
            }
        }
        false
    }

    /// 高階のライフタイムを持つ呼出し先（`F: for['a] Fn(&'a T) -> &'a U`・`for['a] fn(…)`・`dyn for['a] Fn(…)`）について、
    /// 戻り値に流れうる引数の位置を求める（§8.12.1）。決められなければ None（すべての引数が流れるとみなす）。
    /// 渡す側で、渡す値がこの関係を守ることを検査している（check_callable_flow）
    fn late_flow(&self, func: &Operand, nargs: usize) -> Option<Vec<bool>> {
        let t = match func {
            Operand::Copy(p) | Operand::Move(p) => self.place_ty_r(p),
            Operand::Const(_) => return None,
        };
        let m = self.required_mask(&t)?;
        (m.len() == nargs).then_some(m)
    }

    /// 呼び出せる値の型が求める関係：戻り値に流れてよい引数の位置。何も求めなければ None
    fn required_mask(&self, t: &Ty) -> Option<Vec<bool>> {
        let t = peel_callable(t, self.tcx);
        match t.kind() {
            TyKind::FnPtr(sig) => late_mask(&sig.inputs, &sig.output),
            TyKind::Dyn(d, ds, ..) => {
                self.tcx.fn_trait_kind(*d)?;
                let (i, o) = self.tcx.dyn_fn_sig(ds);
                late_mask(&i, &o)
            }
            TyKind::Param(..) => {
                let pr = self.env.preds.iter().find(|p| self.tcx.fn_trait_kind(p.def).is_some() && p.self_ty() == t)?;
                let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(r))) = (pr.substs.get(1), pr.substs.get(2)) else { return None };
                let TyKind::Tuple(ins) = a.kind() else { return None };
                late_mask(ins, r)
            }
            _ => None,
        }
    }

    /// 呼び出せる値が実際にどの引数から戻り値を作りうるか（分からない種類の値なら None）
    fn actual_flow(&self, op: Option<&Operand>, t: &Ty) -> Option<Vec<bool>> {
        if let Some(Operand::Const(c)) = op {
            if let ConstKind::Closure(d, e, _) = &c.kind {
                return closure_flow(self.tcx, (*d, *e));
            }
        }
        let t = peel_callable(t, self.tcx);
        match t.kind() {
            TyKind::Closure(d, e, _) => closure_flow(self.tcx, (*d, *e)),
            TyKind::FnDef(g, _) if matches!(self.tcx.def(*g).kind, DefKind::Fn | DefKind::AssocFn) => Some(fn_def_flow(self.tcx, *g)),
            TyKind::FnPtr(sig) => Some(late_mask(&sig.inputs, &sig.output).unwrap_or_else(|| conservative_flow(&sig.inputs, &sig.output))),
            TyKind::Dyn(..) | TyKind::Param(..) => {
                let (ins, out) = match t.kind() {
                    TyKind::Dyn(d, ds, ..) => {
                        self.tcx.fn_trait_kind(*d)?;
                        self.tcx.dyn_fn_sig(ds)
                    }
                    _ => {
                        let pr = self.env.preds.iter().find(|p| self.tcx.fn_trait_kind(p.def).is_some() && p.self_ty() == t)?;
                        let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(r))) = (pr.substs.get(1), pr.substs.get(2)) else { return None };
                        let TyKind::Tuple(v) = a.kind() else { return None };
                        (v.clone(), r.clone())
                    }
                };
                Some(late_mask(&ins, &out).unwrap_or_else(|| conservative_flow(&ins, &out)))
            }
            _ => None,
        }
    }

    /// 型 src の値（op）を、高階のシグネチャ（mask）を求める場所に置く：戻り値を作ってよくない引数から作りうるならエラー（E3024。§8.12.1）
    fn check_flow_into(&mut self, op: Option<&Operand>, src: &Ty, mask: &[bool], span: Span) {
        let Some(actual) = self.actual_flow(op, src) else { return };
        if actual.len() != mask.len() {
            return;
        }
        if let Some(k) = (0..mask.len()).find(|&k| actual[k] && !mask[k]) {
            let d = Diagnostic::error("E3024", "borrowck-hrtb-flow").arg("arg", (k + 1).to_string()).span(span).note("borrowck-hrtb-flow.note");
            self.err(d, "E3024");
        }
    }

    /// 型 src の中のクロージャが、引数の型 ins（None なら分からない：高階とみなす）で呼ばれる。クロージャの本体が
    /// 引数の参照と捕捉した値の中の参照の間に求める関係を、呼ぶ側の領域に課す。引数の領域が高階
    /// （呼出しごとに選ばれる）なのに、捕捉した値より長く生きることを求めていればエラー（§8.12.2）
    fn discharge_closure_reqs(&mut self, src: &Ty, ins: Option<&[Ty]>, span: Span) {
        let mut cls = vec![];
        src.walk(&mut |x| {
            if let (TyKind::Closure(d, e, _), Some(ups)) = (x.kind(), x.closure_upvars()) {
                cls.push(((*d, *e), ups));
            }
        });
        for (key, ups) in cls {
            let cr = closure_reqs(self.tcx, key);
            if cr.reqs.is_empty() {
                continue;
            }
            self.closure_discharged.insert(key);
            let regs = |t: &Ty| {
                let mut v = vec![];
                crate::collect::collect_regions(t, &mut v);
                v
            };
            let up_rs: Vec<Vec<Region>> = ups.iter().map(regs).collect();
            let in_rs: Option<Vec<Vec<Region>>> = ins.map(|ins| ins.iter().map(regs).collect());
            // 位置 → 呼ぶ側の領域（引数の型の形が本体と違えば、その引数のすべての領域）
            let at = |l: RLoc| -> Vec<Region> {
                match l {
                    RLoc::Up(j, m) => up_rs.get(j).and_then(|v| v.get(m)).copied().into_iter().collect(),
                    RLoc::Param(p, k) => match in_rs.as_ref().and_then(|v| v.get(p)) {
                        Some(v) if Some(&v.len()) == cr.param_counts.get(p) => vec![v[k]],
                        Some(v) => v.clone(),
                        None => vec![Region::Late(0)],
                    },
                }
            };
            let mut bad = false;
            for (a, b) in &cr.reqs {
                for rb in at(*b) {
                    // 高階の引数の領域は呼出しの間だけ有効：捕捉した値の中の参照はそれより長く生きる
                    if matches!(rb, Region::Late(_) | Region::Erased) {
                        continue;
                    }
                    for ra in at(*a) {
                        match ra {
                            Region::Late(_) => bad = true,
                            Region::Erased => {}
                            _ => self.outlives(ra, rb),
                        }
                    }
                }
            }
            if bad {
                let d = Diagnostic::error("E3020", "borrowck-closure-param-escapes").span(span).note("borrowck-closure-param-escapes.note");
                self.err(d, "E3020");
            }
        }
    }

    /// 値を型 dst の場所に置くときの検査（関数ポインタ・dyn Fn の高階のシグネチャ）
    fn check_callable_flow(&mut self, op: Option<&Operand>, src: &Ty, dst: &Ty, span: Span) {
        // dyn Fn に変換したクロージャは、dyn のシグネチャの引数の型で呼ばれる（§8.12.2）
        if let TyKind::Dyn(d, ..) = peel_callable(dst, self.tcx).kind() {
            if self.tcx.fn_trait_kind(*d).is_some() {
                // dyn Fn の引数のライフタイムは高階とみなす（ここでの型は領域を付け直してあり、束縛が分からない）
                self.discharge_closure_reqs(src, None, span);
            }
        }
        if let Some(m) = self.required_mask(dst) {
            if !matches!(peel_callable(dst, self.tcx).kind(), TyKind::Param(..)) {
                self.check_flow_into(op, src, &m, span);
            }
        }
    }

    /// 戻り値の型に現れる領域を変数として集める（`'static`・名前付きライフタイムも普遍領域として含める）
    fn out_regions(&self, t: &Ty) -> Vec<u32> {
        let mut v = vec![];
        crate::collect::collect_regions(t, &mut v);
        v.into_iter().filter(|r| !matches!(r, Region::Erased | Region::Late(_))).map(|r| self.rvar(r)).collect()
    }

    /// 結果の領域 o が入力の領域 i で作られうる：i は o より長く生きる
    fn flow_into_outputs(&mut self, ins: &[u32], outs: &[u32]) {
        for &o in outs {
            for &i in ins {
                if i != o {
                    self.rcx.constraints.push((i, o));
                    if o == 0 {
                        self.static_bound.insert(i);
                    }
                }
            }
        }
    }

    fn regions_of(t: &Ty, out: &mut Vec<u32>) {
        let mut v = vec![];
        crate::collect::collect_regions(t, &mut v);
        for r in v {
            if let Region::Var(x) = r {
                out.push(x);
            }
        }
    }

    /// 領域付きの場所の型
    fn place_ty_r(&self, p: &Place) -> Ty {
        let mut t = self.local_tys[p.local as usize].clone();
        let mut variant: Option<u32> = None;
        for pr in p.proj.iter() {
            t = match pr {
                Proj::Field(i, erased) => {
                    let r = match t.kind() {
                        TyKind::Adt(d, s) => {
                            let a = self.tcx.adt(*d);
                            let vi = variant.unwrap_or(0) as usize;
                            match a.variants.get(vi).and_then(|v| v.fields.get(*i as usize)) {
                                Some(f) => self.tcx.normalize_concrete_env(&subst(&f.ty, s), &self.env),
                                None => erased.clone(),
                            }
                        }
                        TyKind::Tuple(v) => v.get(*i as usize).cloned().unwrap_or_else(|| erased.clone()),
                        TyKind::Closure(..) => t.closure_upvars().and_then(|v| v.get(*i as usize).cloned()).unwrap_or_else(|| erased.clone()),
                        _ => erased.clone(),
                    };
                    variant = None;
                    r
                }
                Proj::Deref => t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error),
                Proj::Index(_) | Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) => match t.kind() {
                    TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                    _ => Ty::error(),
                },
                Proj::Subslice(a, b, e) => crate::mir::subslice_ty(&t, *a, *b, *e),
                Proj::Downcast(v) => {
                    variant = Some(*v);
                    t
                }
            };
        }
        t
    }

    fn operand_ty_r(&mut self, o: &Operand) -> Ty {
        match o {
            Operand::Copy(p) | Operand::Move(p) => self.place_ty_r(p),
            Operand::Const(c) => {
                // 定数の中の参照は 'static
                struct S;
                impl TyFolder for S {
                    fn fold_region(&mut self, _r: Region) -> Region {
                        Region::Static
                    }
                }
                S.fold_ty(&c.ty)
            }
        }
    }

    fn pt(&self, loc: Loc) -> usize {
        self.point_index[loc.bb as usize] + loc.idx
    }

    // ---------------- constraint generation ----------------

    fn gen_constraints(&mut self, live_in: &[BitSet], live_out: &[BitSet]) {
        let body = self.body;
        for (bi, blk) in body.blocks.iter().enumerate() {
            let bb = bi as BB;
            // 生存制約：各点で生きている変数の型の領域はその点を含む
            let mut cur = live_out[bi].clone();
            let n = blk.stmts.len();
            let mut live_at: Vec<BitSet> = vec![BitSet::new(0); n + 1];
            let mut c2 = cur.clone();
            transfer_term_live(blk.term(), &mut c2, body, self.tcx);
            // 終端の位置では、終端が使う変数と出口で生きている変数が生きている
            let mut at_term = cur.clone();
            at_term.union(&c2);
            live_at[n] = at_term;
            cur = c2;
            for (i, st) in blk.stmts.iter().enumerate().rev() {
                let mut before = cur.clone();
                transfer_stmt_live(st, &mut before);
                let mut here = cur.clone();
                here.union(&before);
                live_at[i] = here;
                cur = before;
            }
            let _ = &live_in[bi];
            for (i, live) in live_at.iter().enumerate() {
                let p = self.pt(Loc { bb, idx: i });
                for l in live.iter() {
                    let mut rs = vec![];
                    Self::regions_of(&self.local_tys[l].clone(), &mut rs);
                    for r in rs {
                        self.rcx.liveness_pts[r as usize].push(p);
                    }
                }
            }
            for (i, st) in blk.stmts.iter().enumerate() {
                let loc = Loc { bb, idx: i };
                if let StmtKind::Assign(p, rv) = &st.kind {
                    let dest_ty = self.place_ty_r(p);
                    self.rvalue_constraints(rv, &dest_ty, loc, st.span);
                }
            }
            if let TermKind::Call { func, args, dest, .. } = &blk.term().kind {
                let loc = Loc { bb, idx: n };
                self.call_constraints(func, args, dest, loc, blk.term().span);
            }
        }
    }

    fn rvalue_constraints(&mut self, rv: &Rvalue, dest_ty: &Ty, loc: Loc, span: Span) {
        // この関数の不透明な型の場所に値を作る：中身の型の場所に作ってから置く（§8.13）
        if let Some(h) = self.open_own_opaque(dest_ty) {
            self.rvalue_constraints(rv, &h, loc, span);
            self.relate(&h, dest_ty, false, 0);
            return;
        }
        if let Rvalue::Use(o) | Rvalue::Cast(_, o, _) = rv {
            let t = self.operand_ty_r(o);
            self.check_callable_flow(Some(o), &t, dest_ty, span);
        }
        match rv {
            Rvalue::Use(o) | Rvalue::Cast(CastKind::Unsize, o, _) => {
                let t = self.operand_ty_r(o);
                self.relate(&t, dest_ty, false, 0);
                // トレイトオブジェクトは具体型を忘れるため、具体型の中の参照の生存期間を固定する（§8.10.5）：
                // `dyn Tr + 'a` の 'a より長く（省略時は &'a dyn Tr なら 'a、Box[dyn Tr]・生ポインタでは 'static）
                if let Some((src, dst)) = self.tcx.dyn_unsize_pointees(&t, dest_ty) {
                    let bound = match dst.kind() {
                        TyKind::Dyn(.., r) => *r,
                        _ => Region::Static,
                    };
                    // 主トレイトを満たす実装の `T: 'static`（`impl[T: 'static] Any for T` など、§13.10a）
                    if let TyKind::Dyn(tr, ds, ..) = dst.kind() {
                        let trf = self.tcx.dyn_trait_ref(&src, *tr, ds);
                        self.impl_type_outlives(&trf, span);
                    }
                    let mut rs = vec![];
                    crate::collect::collect_regions(&src, &mut rs);
                    for r in rs {
                        self.outlives(r, bound);
                        // 'static の要求で生存期間不足（E3003）になれば、E3004 は重ねない
                        if let (Region::Var(x), Region::Static) = (r, bound) {
                            self.static_bound.insert(x);
                            self.dyn_static.insert(x);
                        }
                    }
                }
            }
            Rvalue::Repeat(o, _) => {
                let t = self.operand_ty_r(o);
                if let TyKind::Array(e, _) = dest_ty.kind() {
                    let e = e.clone();
                    self.relate(&t, &e, false, 0);
                }
            }
            Rvalue::Ref(bk, place) => {
                let r = self.new_var();
                self.rcx.liveness_pts.push(vec![]);
                let pty = self.place_ty_r(place);
                let m = if *bk == BorrowKind::Shared { Mutbl::Not } else { Mutbl::Mut };
                // `&'r T` が有効であるために、T の中のライフタイムはすべて 'r より長く生きる（関数側の implied bounds の根拠）
                let mut inner = vec![];
                crate::collect::collect_regions(&pty, &mut inner);
                for x in inner {
                    self.outlives(x, Region::Var(r));
                }
                let rt = Ty::mk_ref(Region::Var(r), m, pty);
                self.relate(&rt, dest_ty, false, 0);
                // 参照外しを経由した再借用：外側の参照より長く生存できない
                self.reborrow_constraints(place, r);
                let idx = self.loans.len();
                self.loans.push(Loan {
                    place: place.clone(),
                    region: r,
                    kind: *bk,
                    loc,
                    span,
                    temp: None,
                });
                self.loan_at.insert(loc, idx);
            }
            Rvalue::Aggregate(AggKind::Adt(d, vi, _), ops) => {
                if let TyKind::Adt(_, s) = dest_ty.kind() {
                    let a = self.tcx.adt(*d);
                    let s = s.clone();
                    if a.is_union {
                        // 共用体のリテラル（§3.4a）：値の型と同じ型のフィールドに置いたものとして関係づける
                        if let (Some(o), Some(v)) = (ops.first(), a.variants.first()) {
                            let ot = self.operand_ty_r(o);
                            let f = v.fields.iter().map(|f| self.tcx.normalize_concrete_env(&subst(&f.ty, &s), &self.env)).find(|ft| erase_regions(ft) == erase_regions(&ot));
                            if let Some(ft) = f {
                                self.relate(&ot, &ft, false, 0);
                            }
                        }
                    } else if let Some(v) = a.variants.get(*vi as usize) {
                        for (f, o) in v.fields.iter().zip(ops.iter()) {
                            let ft = self.tcx.normalize_concrete_env(&subst(&f.ty, &s), &self.env);
                            let ot = self.operand_ty_r(o);
                            self.relate(&ot, &ft, false, 0);
                        }
                    }
                }
            }
            Rvalue::Aggregate(AggKind::Tuple, ops) => {
                // クロージャの本体が、捕捉した値の中のトレイトオブジェクトに 'static を要求する（§8.10.5）
                if let TyKind::Closure(d, e, _) = dest_ty.kind() {
                    if !closure_reqs(self.tcx, (*d, *e)).reqs.is_empty() {
                        self.closure_made.push(((*d, *e), span));
                    }
                }
                if let (TyKind::Closure(d, e, _), Some(ups)) = (dest_ty.kind(), dest_ty.closure_upvars()) {
                    if ups.iter().any(|u| !dyn_regions(u).is_empty()) {
                        for (i, k) in closure_dyn_static(self.tcx, (*d, *e)) {
                            if let Some(Region::Var(x)) = ups.get(i).and_then(|u| dyn_regions(u).get(k).copied()) {
                                self.static_bound.insert(x);
                                self.dyn_static.insert(x);
                                self.outlives(Region::Var(x), Region::Static);
                            }
                        }
                    }
                }
                // クロージャの環境はタプルと同じに扱う
                let dest_ty = &dest_ty.closure_env_tuple().unwrap_or_else(|| dest_ty.clone());
                if let TyKind::Tuple(ts) = dest_ty.kind() {
                    let ts = ts.clone();
                    for (t, o) in ts.iter().zip(ops.iter()) {
                        let ot = self.operand_ty_r(o);
                        self.relate(&ot, t, false, 0);
                    }
                }
            }
            Rvalue::Aggregate(AggKind::Array(_), ops) => {
                if let TyKind::Array(e, _) = dest_ty.kind() {
                    let e = e.clone();
                    for o in ops {
                        let ot = self.operand_ty_r(o);
                        self.relate(&ot, &e, false, 0);
                    }
                }
            }
            _ => {}
        }
    }

    fn reborrow_constraints(&mut self, place: &Place, r: u32) {
        let mut tys = vec![self.local_tys[place.local as usize].clone()];
        for i in 0..place.proj.len() {
            let sub = Place { local: place.local, proj: place.proj[..=i].to_vec().into() };
            tys.push(self.place_ty_r(&sub));
        }
        // 後ろから見て、参照外しごとに外側の参照の領域 ⊇ r。共有参照で止める
        let mut through_ref = false;
        for i in (0..place.proj.len()).rev() {
            if place.proj[i] == Proj::Deref {
                // scope のクロージャで、参照で捕捉した変数の先を借用する（`*(*env).x`）：一度だけ呼ばれるので、
                // 環境への参照の領域は制約しない（捕捉した参照の領域だけで足りる）
                if i == 0 && through_ref && self.scope_closure && place.local == 1 {
                    break;
                }
                through_ref = true;
                if let TyKind::Ref(rr, m, _) = tys[i].kind() {
                    let rv = self.rvar(*rr);
                    if rv != r {
                        self.rcx.constraints.push((rv, r));
                    }
                    if *m == Mutbl::Not {
                        break;
                    }
                } else {
                    // 生ポインタの先：領域を追跡しない
                    break;
                }
            }
        }
    }

    fn call_constraints(
        &mut self,
        func: &Operand,
        args: &[Operand],
        dest: &Place,
        _loc: Loc,
        span: Span,
    ) {
        let dest_ty = self.place_ty_r(dest);
        let ft = match func {
            Operand::Const(c) => c.ty.clone(),
            Operand::Copy(p) | Operand::Move(p) => self.place_ty_r(p),
        };
        match ft.kind() {
            TyKind::FnDef(d, substs) => {
                let d = *d;
                let def_kind = self.tcx.def(d).kind;
                if !matches!(def_kind, DefKind::Fn | DefKind::AssocFn) {
                    return;
                }
                // 呼出し先の領域引数を新しい変数で実体化する
                let params = self.tcx.all_generic_params(d);
                let mut s: Vec<GenericArg> = vec![];
                let mut region_vars: HashMap<u32, u32> = HashMap::new();
                let substs = self.tcx.complete_substs(d, substs);
                for (i, a) in substs.iter().enumerate() {
                    s.push(match a {
                        GenericArg::Region(_) => {
                            let v = self.new_var();
                            self.rcx.liveness_pts.push(vec![]);
                            region_vars.insert(i as u32, v);
                            GenericArg::Region(Region::Var(v))
                        }
                        GenericArg::Ty(t) => {
                            let t = self.renumber(t);
                            let n = self.rcx.nvars as usize;
                            while self.rcx.liveness_pts.len() < n {
                                self.rcx.liveness_pts.push(vec![]);
                            }
                            GenericArg::Ty(t)
                        }
                        x => x.clone(),
                    });
                }
                let s: Substs = s.into();
                let sig = self.tcx.fn_sig(d).clone();
                for (a, formal) in args.iter().zip(sig.inputs.iter()) {
                    let f = self.tcx.normalize_concrete_env(&subst(formal, &s), &self.env);
                    let at = self.operand_ty_r(a);
                    self.check_callable_flow(Some(a), &at, &f, span);
                    self.relate(&at, &f, false, 0);
                }
                // 型引数に課した高階の Fn 境界（`F: for['a, 'b] Fn(&'a T, &'b U) -> &'a V`）を、渡した型が守るか（§8.12.1）
                for p in self.tcx.all_predicates(d) {
                    let Predicate::Trait(tr) = p else { continue };
                    if self.tcx.fn_trait_kind(tr.def).is_none() {
                        continue;
                    }
                    let (Some(GenericArg::Ty(a)), Some(GenericArg::Ty(r))) = (tr.substs.get(1), tr.substs.get(2)) else { continue };
                    let TyKind::Tuple(ins) = a.kind() else { continue };
                    // 引数の型は呼出しの型引数を代入して調べる（`F: FnOnce(&T) -> R` の T が分かれば、引数の中身が分かる）。
                    // 戻り値の型引数 R は束縛の外で決まり、束縛したライフタイムを含みえないので代入しない
                    let ins: Vec<Ty> = ins.iter().map(|t| self.tcx.normalize_concrete_env(&subst(t, &s), &self.env)).collect();
                    let Some(m) = late_mask(&ins, r) else { continue };
                    let self_ty = subst(&tr.self_ty(), &s);
                    // 引数として渡した値（クロージャの定数など）を探す
                    let op = args.iter().zip(sig.inputs.iter()).find(|(_, f)| **f == tr.self_ty()).map(|(a, _)| a.clone());
                    self.check_flow_into(op.as_ref(), &self_ty, &m, span);
                }
                // 型引数に課した Fn 境界の引数の型で、渡したクロージャが呼ばれる（§8.12.2）
                for p in self.tcx.all_predicates(d) {
                    let Predicate::Trait(tr) = p else { continue };
                    if self.tcx.fn_trait_kind(tr.def).is_none() {
                        continue;
                    }
                    let Some(GenericArg::Ty(a)) = tr.substs.get(1) else { continue };
                    let TyKind::Tuple(ins) = a.kind() else { continue };
                    let self_ty = subst(&tr.self_ty(), &s);
                    let ins: Vec<Ty> = ins.iter().map(|t| self.tcx.normalize_concrete_env(&subst(t, &s), &self.env)).collect();
                    self.discharge_closure_reqs(&self_ty, Some(&ins), span);
                }
                let out = self.tcx.normalize_concrete_env(&subst(&sig.output, &s), &self.env);
                self.relate(&out, &dest_ty, false, 0);
                // 呼出し先の `'b: 'a` 制約：渡したライフタイムの間に同じ関係が成り立たなければならない（§7.8）
                for p in self.tcx.all_predicates(d) {
                    let Predicate::Outlives(a, b) = p else {
                        continue;
                    };
                    let inst = |r: Region| match r {
                        Region::Early(i) => match s.get(i as usize) {
                            Some(GenericArg::Region(x)) => *x,
                            _ => Region::Static,
                        },
                        x => x,
                    };
                    let (a, b) = (inst(a), inst(b));
                    if a != b && b != Region::Erased && a != Region::Erased {
                        self.outlives(a, b);
                        if let (Region::Var(x), Region::Static) = (a, b) {
                            self.static_bound.insert(x);
                        }
                    }
                }
                // 呼出し先の `T: 'a` 制約：型引数に含まれるすべての領域が 'a より長く生きる（§7.12）
                for p in self.tcx.all_predicates(d) {
                    let Predicate::TypeOutlives(t, r) = p else {
                        continue;
                    };
                    let t = subst(&t, &s);
                    let r = match r {
                        Region::Early(i) => match s.get(i as usize) {
                            Some(GenericArg::Region(x)) => *x,
                            _ => Region::Static,
                        },
                        x => x,
                    };
                    let mut rs = vec![];
                    Self::regions_of(&t, &mut rs);
                    for x in rs {
                        self.outlives(Region::Var(x), r);
                        if r == Region::Static {
                            self.static_bound.insert(x);
                        }
                    }
                    if r == Region::Static {
                        self.check_param_static(&t, span);
                    }
                }
                // 呼出し先の型引数のトレイト境界（とトレイトのメソッドなら Self の境界）を満たす実装の `T: 'static`（§7.12）
                for p in self.tcx.all_predicates(d) {
                    if let Predicate::Trait(tr) = p {
                        let tr = TraitRef { def: tr.def, substs: subst_substs(&tr.substs, &s) };
                        self.impl_type_outlives(&tr, span);
                        // 境界を満たす実装が型引数どうしの領域を結び付ける（`B: FromIterator[Self.Item]` を
                        // `impl FromIterator[T] for Vec[T]` が満たすなら、結果の Vec[&'b i32] は反復子の要素 &'a i32 の領域を持つ）
                        if self.tcx.fn_trait_kind(tr.def).is_none() {
                            let tr = TraitRef {
                                def: tr.def,
                                substs: tr
                                    .substs
                                    .iter()
                                    .map(|a| match a {
                                        GenericArg::Ty(t) => GenericArg::Ty(self.tcx.normalize_concrete_env(t, &self.env)),
                                        x => x.clone(),
                                    })
                                    .collect::<Vec<_>>()
                                    .into(),
                            };
                            self.impl_region_relations(&tr, 0);
                        }
                    }
                }
                self.bound_region_flows(d, &s, args, &sig.inputs);
                if let Some(trd) = self.tcx.trait_of_method(d) {
                    let n = self.tcx.generics_of(trd).count().min(s.len());
                    let tr = TraitRef { def: trd, substs: s[..n].to_vec().into() };
                    self.impl_type_outlives(&tr, span);
                    self.impl_region_relations(&tr, 0);
                }
                // 型引数にクロージャがあれば、戻り値はクロージャが捕捉した参照から作られうる
                // （`apply(|| &v[0])` の結果は v を借用している）
                // 戻り値が参照を含みえないクロージャ（`|w| seen.insert(*w)` は bool を返す）は、呼んでも捕捉した参照を返さない
                let tcx = self.tcx;
                let mut cap_rs = vec![];
                for a in s.iter() {
                    if let GenericArg::Ty(t) = a {
                        t.walk(&mut |x| {
                            if let TyKind::Closure(cd, ce, _) = x.kind() {
                                if tcx.mir_sub.get(&(*cd, *ce)).is_some_and(|b| plain_ty(&b.locals[0].ty)) {
                                    return;
                                }
                            }
                            if let Some(ups) = x.closure_upvars() {
                                for u in ups {
                                    Self::regions_of(&u, &mut cap_rs);
                                }
                            }
                        });
                    }
                }
                if !cap_rs.is_empty() {
                    let outs = self.out_regions(&dest_ty);
                    self.flow_into_outputs(&cap_rs, &outs);
                }
                // 型引数に、引数から参照を返しうる呼び出せる値（参照を含む型を返すクロージャ・関数・構築子・関数ポインタ）が
                // あれば、戻り値は型引数のほかの参照（反復子が指す先など）から作られうる
                // （`v.iter().map(Some).collect()`・`v.iter().map(|x| x).collect()` の結果は v を借用している。§8.12.3）
                let mut producer = false;
                for a in s.iter() {
                    if let GenericArg::Ty(t) = a {
                        t.walk(&mut |x| match x.kind() {
                            TyKind::Closure(cd, ce, _) => {
                                // 本体を調べて、戻り値が引数から作られうるときだけ（`|_| "x"` は引数を返さない。
                                // 捕捉した参照を返すものは上の cap_rs で扱う。§8.12.3 条項 4）
                                let ret = tcx.mir_sub.get(&(*cd, *ce)).map(|b| b.locals[0].ty.clone());
                                let plain = ret.as_ref().is_some_and(plain_ty);
                                // 戻り値にクロージャ・dyn・不透明な型などを含むなら、本体の調べでは参照の流れを追い切れない
                                // （`|x| move || *x` は引数の参照を捕捉したクロージャを返す）
                                let mut opaque = ret.is_none();
                                if let Some(r) = &ret {
                                    r.walk(&mut |x| {
                                        opaque |= matches!(
                                            x.kind(),
                                            TyKind::Closure(..) | TyKind::Dyn(..) | TyKind::Opaque(..) | TyKind::FnPtr(_) | TyKind::Param(..) | TyKind::Projection(..) | TyKind::Infer(_)
                                        )
                                    });
                                }
                                if !plain && (opaque || closure_flow(tcx, (*cd, *ce)).is_none_or(|m| m.iter().any(|&f| f))) {
                                    producer = true;
                                }
                            }
                            TyKind::FnDef(g, gs) => {
                                let out = match tcx.def(*g).kind {
                                    DefKind::Fn | DefKind::AssocFn => Some(subst(&tcx.fn_sig(*g).output, gs)),
                                    _ => tcx.ctor_fn_sig(*g, gs).map(|(_, o)| o),
                                };
                                if out.is_some_and(|o| !plain_ty(&o)) {
                                    producer = true;
                                }
                            }
                            TyKind::FnPtr(sig) if !plain_ty(&sig.output) => producer = true,
                            _ => {}
                        });
                    }
                }
                if producer {
                    // 呼び出せる値の型の中の領域（関数項目の型引数など）は除く：値としての参照を持たない
                    let mut outs = vec![];
                    data_regions(&dest_ty, &mut outs);
                    let outs: Vec<u32> = outs.into_iter().filter_map(|r| if let Region::Var(v) = r { Some(v) } else { None }).collect();
                    if !outs.is_empty() {
                        let mut rs = vec![];
                        for a in s.iter() {
                            if let GenericArg::Ty(t) = a {
                                data_regions(t, &mut rs);
                            }
                        }
                        let rs: Vec<u32> = rs.into_iter().filter_map(|r| if let Region::Var(v) = r { Some(v) } else { None }).collect();
                        self.flow_into_outputs(&rs, &outs);
                    }
                }
                // 推論されたシグネチャの関係（7.5）
                if let Some(p) = params.iter().find(|p| p.infer_from_body) {
                    let rels = self.tcx.inferred_outlives_of(d);
                    if let Some(ret_v) = region_vars.get(&p.index).copied() {
                        for (from, _) in rels {
                            if let Some(fv) = region_vars.get(&from).copied() {
                                self.rcx.constraints.push((fv, ret_v));
                            }
                        }
                    }
                }
            }
            TyKind::FnPtr(_) | TyKind::Ref(..) | TyKind::Closure(..) | TyKind::Param(..) | TyKind::Projection(..) => {
                // 関数ポインタ・クロージャ・Fn 境界を持つ値：戻り値の参照はすべての引数の参照と、
                // 呼び出す値（クロージャが捕捉した参照）に紐づくとみなす
                let mut ins = vec![];
                // `Fn.call(&self, …)` の `&self` の借用は戻り値（`Self.Output` はその領域を名指せない）に流れないので、
                // 呼び出す値への参照なら外側の領域を除き、指す先（クロージャが捕捉した参照など）だけを使う（§8.10）
                let callee = match ft.kind() {
                    TyKind::Ref(_, _, inner) => inner.clone(),
                    _ => ft.clone(),
                };
                if !matches!(callee.kind(), TyKind::FnPtr(_)) {
                    Self::regions_of(&callee, &mut ins);
                }
                // クロージャを直接呼ぶ：渡した引数の型で関係を課す（§8.12.2）
                if matches!(peel_callable(&callee, self.tcx).kind(), TyKind::Closure(..)) {
                    let ats: Vec<Ty> = args.iter().map(|a| self.operand_ty_r(a)).collect();
                    self.discharge_closure_reqs(&peel_callable(&callee, self.tcx), Some(&ats), span);
                }
                let flow = self.late_flow(func, args.len());
                for (k, a) in args.iter().enumerate() {
                    if flow.as_ref().is_some_and(|m| !m[k]) {
                        continue;
                    }
                    let t = self.operand_ty_r(a);
                    Self::regions_of(&t, &mut ins);
                }
                let outs = self.out_regions(&dest_ty);
                self.flow_into_outputs(&ins, &outs);
            }
            _ => {}
        }
    }

    // ---------------- solving ----------------

    /// 各領域の値：点の集合と、普遍領域の終端マーカー
    fn solve(&mut self) -> (Vec<BitSet>, Vec<BitSet>) {
        let nv = self.rcx.nvars as usize;
        let nu = self.rcx.n_universal as usize;
        let mut pts = vec![BitSet::new(self.npoints); nv];
        let mut ends = vec![BitSet::new(nu); nv];
        for (v, ps) in self.rcx.liveness_pts.iter().enumerate().take(nv) {
            for p in ps {
                pts[v].insert(*p);
            }
        }
        for u in 0..nu {
            pts[u] = BitSet::full(self.npoints);
            ends[u].insert(u);
        }
        // 'static はすべての普遍領域より長い
        ends[0] = BitSet::full(nu);
        let cons = self.rcx.constraints.clone();
        let mut changed = true;
        let mut iter = 0;
        while changed && iter < 10000 {
            changed = false;
            iter += 1;
            for (sup, sub) in &cons {
                let (sup, sub) = (*sup as usize, *sub as usize);
                if sup == sub || sup >= nv || sub >= nv {
                    continue;
                }
                let sp = pts[sub].clone();
                let se = ends[sub].clone();
                if pts[sup].union(&sp) {
                    changed = true;
                }
                if ends[sup].union(&se) {
                    changed = true;
                }
            }
        }
        (pts, ends)
    }
}

impl Tcx {
    pub fn normalize_concrete_env(&self, t: &Ty, env: &ParamEnv) -> Ty {
        let mut inf = crate::typeck::infer::InferTables::default();
        self.normalize(&mut inf, env, t)
    }

    /// 非公開関数の推論されたライフタイム関係：(引数側の領域, 戻り値の領域)
    pub fn inferred_outlives_of(&self, d: DefId) -> Vec<(u32, u32)> {
        if let Some(v) = self.inferred_outlives.borrow().get(&d) {
            return v.clone();
        }
        let recursive = IN_PROGRESS.with(|s| s.borrow().contains(&d));
        let conservative = || -> Vec<(u32, u32)> {
            // 再帰中：すべての参照引数に紐づくとみなす（保守的）
            let params = self.all_generic_params(d);
            let ret = params.iter().find(|p| p.infer_from_body).map(|p| p.index).unwrap_or(0);
            params.iter().filter(|p| p.kind == GenericParamKind::Lifetime && !p.infer_from_body).map(|p| (p.index, ret)).collect()
        };
        if recursive {
            return conservative();
        }
        let Some(body) = self.mir.get(&d).cloned() else { return conservative() };
        let r = check_body_regions(self, &body, true);
        let v = r.unwrap_or_else(conservative);
        self.inferred_outlives.borrow_mut().insert(d, v.clone());
        v
    }
}

impl Tcx {
    /// 構造体・列挙型の各ジェネリクス引数が不変（invariant）かどうか。
    /// `UnsafeCell`（内部可変性の土台）の引数と、`&mut` の先に現れる引数は不変で、それ以外は共変として扱う。
    /// 生ポインタの先は共変とみなす（`Vec`・`Box`・`Rc` を共変に保つため。不変にしたい型は UnsafeCell を使う）
    pub fn adt_invariant_params(&self, d: DefId) -> Rc<Vec<bool>> {
        thread_local! {
            static CACHE: std::cell::RefCell<HashMap<DefId, Rc<Vec<bool>>>> = std::cell::RefCell::new(HashMap::new());
        }
        if let Some(v) = CACHE.with(|c| c.borrow().get(&d).cloned()) {
            return v;
        }
        let n = self.generics_of(d).params.len();
        // 再帰中は共変とみなす
        CACHE.with(|c| c.borrow_mut().insert(d, Rc::new(vec![false; n])));
        let mut inv = vec![false; n];
        // std.thread.Scope['env] も 'env について不変（短いライフタイムの Scope に変えて、局所変数を借用するスレッドを作れないように）
        if self.is_lang(d, "UnsafeCell") || self.is_lang(d, "ThreadScope") {
            inv = vec![true; n];
        } else {
            let adt = self.adt(d);
            for v in &adt.variants {
                for f in &v.fields {
                    self.mark_invariant(&f.ty, false, &mut inv);
                }
            }
        }
        let r = Rc::new(inv);
        CACHE.with(|c| c.borrow_mut().insert(d, r.clone()));
        r
    }

    fn mark_invariant(&self, t: &Ty, inv: bool, out: &mut Vec<bool>) {
        let mark_r = |r: &Region, out: &mut Vec<bool>| {
            if let Region::Early(i) = r {
                if let Some(x) = out.get_mut(*i as usize) {
                    *x = true;
                }
            }
        };
        match t.kind() {
            TyKind::Param(i, _) => {
                if inv {
                    if let Some(x) = out.get_mut(*i as usize) {
                        *x = true;
                    }
                }
            }
            TyKind::Ref(r, m, inner) => {
                if inv {
                    mark_r(r, out);
                }
                self.mark_invariant(inner, inv || *m == Mutbl::Mut, out);
            }
            TyKind::Adt(d2, s) => {
                let v2 = self.adt_invariant_params(*d2);
                for (k, a) in s.iter().enumerate() {
                    let iv = inv || v2.get(k).copied().unwrap_or(false);
                    match a {
                        GenericArg::Ty(t) => self.mark_invariant(t, iv, out),
                        GenericArg::Region(r) if iv => mark_r(r, out),
                        _ => {}
                    }
                }
            }
            TyKind::Ptr(_, x) | TyKind::Array(x, _) | TyKind::Slice(x) => self.mark_invariant(x, inv, out),
            TyKind::Tuple(v) => v.iter().for_each(|x| self.mark_invariant(x, inv, out)),
            TyKind::Dyn(_, s, _, r) => {
                if inv {
                    mark_r(r, out);
                }
                for a in s.iter() {
                    match a {
                        GenericArg::Ty(t) => self.mark_invariant(t, inv, out),
                        GenericArg::Region(r) if inv => mark_r(r, out),
                        _ => {}
                    }
                }
            }
            TyKind::Projection(..) => {
                let mut rs = vec![];
                crate::collect::collect_regions(t, &mut rs);
                rs.iter().for_each(|r| mark_r(r, out));
                t.walk(&mut |x| {
                    if let TyKind::Param(i, _) = x.kind() {
                        if let Some(y) = out.get_mut(*i as usize) {
                            *y = true;
                        }
                    }
                });
            }
            _ => {}
        }
    }
}

/// 型 t が有効であるために必要な、普遍領域どうしの関係（a: b）を集める
fn implied_outlives(t: &Ty, nu: u32, out: &mut HashSet<(u32, u32)>) {
    t.walk(&mut |x| {
        if let TyKind::Ref(Region::Var(r), _, inner) = x.kind() {
            if *r < nu {
                let mut rs = vec![];
                crate::collect::collect_regions(inner, &mut rs);
                for i in rs {
                    if let Region::Var(i) = i {
                        if i < nu && i != *r {
                            out.insert((i, *r));
                        }
                    }
                }
            }
        }
    });
}

// ================= main entry =================

/// 借用検査を行い、エラーを報告する。返り値は推論されたシグネチャ（7.5）
fn check_body_regions(tcx: &Tcx, body: &Body, quiet: bool) -> Option<Vec<(u32, u32)>> {
    IN_PROGRESS.with(|s| s.borrow_mut().insert(body.owner));
    let r = run_checker(tcx, body, quiet);
    IN_PROGRESS.with(|s| s.borrow_mut().remove(&body.owner));
    r
}

fn run_checker(tcx: &Tcx, body: &Body, quiet: bool) -> Option<Vec<(u32, u32)>> {
    let owner = body.owner;
    let env = tcx.param_env(owner);
    // 点の番号
    let mut point_index = vec![];
    let mut np = 0;
    for b in &body.blocks {
        point_index.push(np);
        np += b.stmts.len() + 1;
    }
    let mut ck = Checker {
        tcx,
        body,
        env,
        owner,
        rcx: RegionCx { constraints: vec![], nvars: 0, n_universal: 0, liveness_pts: vec![] },
        local_tys: vec![],
        loans: vec![],
        loan_at: HashMap::new(),
        point_index,
        npoints: np,
        errors: vec![],
        universal_params: vec![None],
        universal_names: vec!["'static".into()],
        infer_ret: None,
        reported: HashSet::new(),
        replace_drop: false,
        in_progress: HashSet::new(),
        static_bound: HashSet::new(),
        dyn_static: HashSet::new(),
        scope_closure: false,
        opaque_region: None,
        closure_made: vec![],
        closure_discharged: HashSet::new(),
    };
    ck.rcx.nvars = 1;
    // 普遍領域：関数の（親を含む）ライフタイム引数
    let is_fn = body.kind == BodyKind::Fn && matches!(tcx.def(owner).kind, DefKind::Fn | DefKind::AssocFn);
    if is_fn {
        for p in tcx.all_generic_params(owner) {
            if p.kind == GenericParamKind::Lifetime {
                ck.universal_params.push(Some(p.index));
                ck.universal_names.push(if p.synthetic { "'_".into() } else { format!("'{}", p.name) });
                if p.infer_from_body {
                    ck.infer_ret = Some(ck.rcx.nvars);
                }
                ck.rcx.nvars += 1;
            }
        }
        // 戻り値の位置の `impl Trait`（§8.13）：呼び出す側は、返した値をすべてのライフタイム引数が有効な間だけ使う。
        // そこで、それらすべてに含まれる普遍領域を1つ設け、中身の型の領域はそれより長く生きることを求める
        if tcx.opaques.contains_key(&(owner, 0)) {
            ck.opaque_region = Some(ck.rcx.nvars);
            ck.universal_params.push(None);
            ck.universal_names.push("'_".into());
            ck.rcx.nvars += 1;
        }
    }
    // クロージャ：引数・戻り値の参照ごとに普遍領域を作り、引数 ⊇ 戻り値とする
    let mut closure_rels: Vec<(u32, u32)> = vec![];
    // クロージャの各引数の領域（普遍領域）と戻り値の領域：本体が実際にどの引数から戻り値を作るかを求める（§8.10）
    let mut param_rs: Vec<Vec<u32>> = vec![];
    let mut ret_rs: Vec<u32> = vec![];
    let mut env_region: Option<u32> = None;
    let mut scope_envs: HashSet<u32> = HashSet::new();
    let mut env_dyn: HashMap<u32, (usize, usize)> = HashMap::new();
    // クロージャの引数・捕捉した値の型の中の普遍領域の位置（§8.12.2）
    let mut rloc: HashMap<u32, RLoc> = HashMap::new();
    let mut param_counts: Vec<usize> = vec![];
    let closure_sig_tys: Option<(Vec<Ty>, Ty)> = if let BodyKind::Closure(_) = body.kind {
        let mut fold_u = |t: &Ty, ck: &mut Checker| -> (Ty, Vec<u32>) {
            struct U<'b, 'c>(&'b mut Checker<'c>, Vec<u32>, u32);
            impl TyFolder for U<'_, '_> {
                fn fold_ty(&mut self, t: &Ty) -> Ty {
                    let binder = matches!(t.kind(), TyKind::FnPtr(_) | TyKind::Dyn(..));
                    self.2 += binder as u32;
                    let r = self.super_fold_ty(t);
                    self.2 -= binder as u32;
                    r
                }
                fn fold_region(&mut self, r: Region) -> Region {
                    // 'static はそのまま（`Box[dyn Tr]` の既定の 'static など）。束縛の中の高階のライフタイムも残す
                    if r == Region::Static || (matches!(r, Region::Late(_)) && self.2 > 0) {
                        return r;
                    }
                    let v = self.0.rcx.nvars;
                    self.0.rcx.nvars += 1;
                    self.0.universal_params.push(None);
                    self.0.universal_names.push("'_".into());
                    self.1.push(v);
                    Region::Var(v)
                }
            }
            let mut u = U(ck, vec![], 0);
            let r = u.fold_ty(t);
            let vs = u.1;
            (r, vs)
        };
        let has_env = match body.kind {
            BodyKind::Closure(e) => tcx.typeck.get(&owner).and_then(|r| r.closures.get(&e)).map(|c| !c.captures.is_empty()).unwrap_or(false),
            _ => false,
        };
        let mut ins = vec![];
        let mut in_rs = vec![];
        for a in body.args() {
            let (t, mut rs) = fold_u(&body.locals[a as usize].ty, &mut ck);
            if !(has_env && a == 1) {
                param_rs.push(rs.clone());
                let mut v = vec![];
                crate::collect::collect_regions(&t, &mut v);
                for (k, r) in v.iter().enumerate() {
                    if let Region::Var(x) = r {
                        rloc.insert(*x, RLoc::Param(param_counts.len(), k));
                    }
                }
                param_counts.push(v.len());
            }
            // 環境への参照（&self に当たる）の領域は戻り値に紐づけない：戻り値は捕捉した参照の先は指せるが、
            // 値で捕捉した変数（環境そのもの）は指せない。環境は呼出しの後に解放されうる
            if has_env && a == 1 {
                if let TyKind::Ref(Region::Var(v), _, _) = t.kind() {
                    rs.retain(|x| x != v);
                    env_region = Some(*v);
                }
            }
            ins.push(t);
            in_rs.extend(rs);
        }
        // スコープ付きスレッド（§7.12.9）。値で捕捉した変数（環境そのもの、env_region）は呼出しの後に
        // 解放されうるので、どの場合も 'env より長いとはしない。
        // 引数・捕捉した値の型に現れる Scope['env] の 'env（診断で使う）
        if let Some(scope_d) = tcx.lang("ThreadScope") {
            for t in &ins {
                t.walk(&mut |x| {
                    if let TyKind::Adt(d, ss) = x.kind() {
                        if *d == scope_d {
                            if let Some(GenericArg::Region(Region::Var(b))) = ss.first() {
                                scope_envs.insert(*b);
                            }
                        }
                    }
                });
            }
        }
        // std.thread.scope に直接渡したクロージャと、Scope.spawn に直接渡したクロージャは一度だけ呼ばれる
        let (is_scope_closure, spawn_recv) = match body.kind {
            BodyKind::Closure(e) => match tcx.typeck.get(&owner) {
                Some(r) => (r.scope_closures.contains(&e), r.spawn_closures.get(&e).copied()),
                None => (false, None),
            },
            _ => (false, None),
        };
        if let (Some(scope_d), true) = (tcx.lang("ThreadScope"), is_scope_closure || spawn_recv.is_some()) {
            ck.scope_closure = true;
            // 環境の型（クロージャ型）と、捕捉した値の型
            let env_ty = if has_env {
                ins.first().map(|t| match t.kind() {
                    TyKind::Ref(_, _, inner) => inner.clone(),
                    _ => t.clone(),
                })
            } else {
                None
            };
            let ups: Vec<Ty> = env_ty.as_ref().and_then(|t| t.closure_upvars()).unwrap_or_default();
            let mut up_rs = vec![];
            for u in &ups {
                Checker::regions_of(u, &mut up_rs);
            }
            // `&'a Scope['env]` を含む型について、'a と捕捉した参照は 'env より長く生きるとする
            let mut declare = |t: &Ty, rels: &mut Vec<(u32, u32)>| {
                t.walk(&mut |x| {
                    if let TyKind::Ref(Region::Var(a), _, inner) = x.kind() {
                        if let TyKind::Adt(d, ss) = inner.kind() {
                            if *d == scope_d {
                                if let Some(GenericArg::Region(Region::Var(b))) = ss.first() {
                                    rels.push((*a, *b));
                                    for u in &up_rs {
                                        if u != b {
                                            rels.push((*u, *b));
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            };
            if is_scope_closure {
                // scope のクロージャ（§7.12.9）：引数 `&'a Scope['env]`。scope はこのクロージャを、捕捉した参照が有効な間に
                // 一度だけ呼び、戻る前にすべてのスレッドを待つ
                for t in &ins {
                    declare(t, &mut closure_rels);
                }
            }
            if let Some(recv) = spawn_recv {
                // 入れ子のスコープ付きスレッド（§7.12.9）：`s.spawn(f)` の f が捕捉した s（`&'a Scope['env]`）。
                // spawn は f: 'env を要求するので、f が捕捉したすべての参照と 'a は 'env より長く生きる。
                // 別の Scope（外側の scope の s1 など）の 'env には何も仮定しない
                let caps: Vec<crate::hir::LocalId> = match body.kind {
                    BodyKind::Closure(e) => tcx
                        .typeck
                        .get(&owner)
                        .and_then(|r| r.closures.get(&e))
                        .map(|c| c.captures.iter().map(|c| c.local).collect())
                        .unwrap_or_default(),
                    _ => vec![],
                };
                if let Some(i) = caps.iter().position(|l| *l == recv) {
                    if let Some(t) = ups.get(i) {
                        declare(t, &mut closure_rels);
                    }
                }
            }
        }
        // 捕捉した値の型の中のトレイトオブジェクトのライフタイム（普遍領域）→ (捕捉の番号, 何番目の dyn か)
        if has_env {
            if let Some(ups) = ins.first().and_then(|t| match t.kind() {
                TyKind::Ref(_, _, inner) => inner.closure_upvars(),
                _ => t.closure_upvars(),
            }) {
                for (i, u) in ups.iter().enumerate() {
                    let mut v = vec![];
                    crate::collect::collect_regions(u, &mut v);
                    for (m, r) in v.iter().enumerate() {
                        if let Region::Var(x) = r {
                            rloc.entry(*x).or_insert(RLoc::Up(i, m));
                        }
                    }
                    for (k, r) in dyn_regions(u).into_iter().enumerate() {
                        if let Region::Var(x) = r {
                            env_dyn.insert(x, (i, k));
                        }
                    }
                }
            }
        }
        let (out, out_rs) = fold_u(&body.locals[0].ty, &mut ck);
        ret_rs = out_rs.clone();
        for o in &out_rs {
            for i in &in_rs {
                closure_rels.push((*i, *o));
            }
        }
        Some((ins, out))
    } else {
        None
    };
    ck.rcx.n_universal = ck.rcx.nvars;
    // 局所変数の型に領域変数を付ける
    let sig = if is_fn { Some(tcx.fn_sig(owner).clone()) } else { None };
    for (i, l) in body.locals.iter().enumerate() {
        let t = match (&sig, &closure_sig_tys) {
            (Some(s), _) if i == 0 => ck.renumber(&tcx.normalize_concrete_env(&s.output, &ck.env)),
            (Some(s), _) if i >= 1 && i <= s.inputs.len() => ck.renumber(&tcx.normalize_concrete_env(&s.inputs[i - 1], &ck.env)),
            (None, Some((ins, out))) if i == 0 => out.clone(),
            (None, Some((ins, _))) if i >= 1 && i <= body.arg_count => ins[i - 1].clone(),
            _ => ck.renumber(&l.ty),
        };
        ck.local_tys.push(t);
    }
    ck.rcx.liveness_pts = vec![vec![]; ck.rcx.nvars as usize];
    let mut md = MoveData::new(body);
    let init_entry = init_dataflow(body, &mut md);
    let (live_in, live_out) = liveness(body, tcx);
    ck.gen_constraints(&live_in, &live_out);
    while ck.rcx.liveness_pts.len() < ck.rcx.nvars as usize {
        ck.rcx.liveness_pts.push(vec![]);
    }
    let (pts, ends) = ck.solve();
    if let BodyKind::Closure(e) = body.kind {
        let flow: Vec<bool> = param_rs.iter().map(|rs| rs.iter().any(|i| ret_rs.iter().any(|o| ends[*i as usize].contains(*o as usize)))).collect();
        CLOSURE_FLOW.with(|m| m.borrow_mut().insert((owner, e), flow));
    }
    if std::env::var("TSR_DEBUG_BCK").ok().as_deref() == Some(tcx.def(owner).name.as_str()) && !quiet {
        eprintln!("=== borrowck {} ===\n{}", tcx.def_path(owner), body.dump());
        for (i, t) in ck.local_tys.iter().enumerate() {
            eprintln!("  _{}: {:?}", i, t);
        }
        eprintln!("  constraints: {:?}", ck.rcx.constraints);
        for (i, l) in ck.loans.iter().enumerate() {
            eprintln!("  loan {} {:?} of {} region {} ends {:?}", i, l.kind, l.place, l.region, ends[l.region as usize].iter().collect::<Vec<_>>());
        }
    }

    if !quiet {
        ck.check_moves_and_mutability(&mut md, &init_entry);
        ck.check_loans(&pts, &ends);
    }
    // 普遍領域の検査
    let nu = ck.rcx.n_universal as usize;
    let mut declared: HashSet<(u32, u32)> = closure_rels.iter().copied().collect();
    if is_fn {
        // 宣言された境界 'a: 'b
        for p in tcx.all_predicates(owner) {
            if let Predicate::Outlives(a, b) = p {
                declared.insert((ck.rvar(a), ck.rvar(b)));
            }
        }
        // 引数の型から導かれる関係（implied bounds）：`&'r X` が有効なら、X の中のライフタイムはすべて 'r より長い。
        // 例：`&'s Ref['a, T]` を受け取る関数では 'a: 's
        for a in body.args() {
            implied_outlives(&ck.local_tys[a as usize], nu as u32, &mut declared);
        }
        // ライフタイム引数はどれも、不透明な型の普遍領域を含む
        if let Some(o) = ck.opaque_region {
            for u in 1..nu {
                if ck.universal_params[u].is_some() {
                    declared.insert((u as u32, o));
                }
            }
        }
        // 推移閉包
        loop {
            let cur: Vec<(u32, u32)> = declared.iter().copied().collect();
            let mut changed = false;
            for (a, b) in &cur {
                for (c, d) in &cur {
                    if b == c && a != d && declared.insert((*a, *d)) {
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
    let mut inferred = vec![];
    let mut dyn_req: Vec<(usize, usize)> = vec![];
    let mut closure_req_list: Vec<(RLoc, RLoc)> = vec![];
    for u in 1..nu {
        for v in ends[u].iter() {
            if v == u {
                continue;
            }
            if Some(v as u32) == ck.infer_ret {
                if let Some(pi) = ck.universal_params[u] {
                    let ret_param = ck.universal_params[v].unwrap();
                    inferred.push((pi, ret_param));
                }
                continue;
            }
            if declared.contains(&(u as u32, v as u32)) {
                continue;
            }
            // 捕捉した値の中のトレイトオブジェクトへの 'static の要求は、クロージャを作る側で課す（§8.10.5）
            if v == 0 {
                if let Some(p) = env_dyn.get(&(u as u32)) {
                    if !dyn_req.contains(p) {
                        dyn_req.push(*p);
                    }
                    continue;
                }
            }
            // 一度だけ呼ばれるクロージャで環境そのものの領域が問題になるのは、値で捕捉した変数を借用したとき（E3021 で報告する）
            if !quiet && scope_envs.contains(&(v as u32)) && !(ck.scope_closure && env_region == Some(u as u32)) {
                // スコープ付きスレッドへ、'env の間有効と分からない参照を渡した（§7.12.9）
                if let BodyKind::Closure(e) = body.kind {
                    let span = tcx.hir[&owner].expr(e).span;
                    let d = Diagnostic::error("E3020", "borrowck-scope-env").span(span).note("borrowck-scope-env.note");
                    ck.err(d, "E3020");
                    continue;
                }
            }
            if !quiet && env_region == Some(u as u32) {
                if let BodyKind::Closure(e) = body.kind {
                    let span = tcx.hir[&owner].expr(e).span;
                    let d = Diagnostic::error("E3021", "borrowck-closure-returns-env").span(span).note("borrowck-closure-returns-env.note");
                    ck.err(d, "E3021");
                    continue;
                }
            }
            // 引数の参照と捕捉した値の中の参照の間の関係は、クロージャを呼ぶ側で課す（§8.12.2）
            if let (Some(a), Some(b)) = (rloc.get(&(u as u32)), rloc.get(&(v as u32))) {
                if matches!((a, b), (RLoc::Param(..), RLoc::Up(..)) | (RLoc::Up(..), RLoc::Param(..))) {
                    if !closure_req_list.contains(&(*a, *b)) {
                        closure_req_list.push((*a, *b));
                    }
                    continue;
                }
            }
            if !quiet && v == 0 {
                // 引数の参照が 'static を要求する位置へ流れた（`T: 'static` の型引数、トレイトオブジェクト、Any など。§7.12.3）
                let span = tcx.def(owner).span;
                let d = Diagnostic::error("E3020", "borrowck-param-needs-static")
                    .arg("a", &ck.universal_names[u])
                    .span(span)
                    .note("borrowck-param-needs-static.note");
                ck.err(d, "E3020");
                continue;
            }
            if !quiet {
                let span = tcx.def(owner).span;
                let (a, b) = (ck.universal_names[u].clone(), ck.universal_names[v].clone());
                let d = Diagnostic::error("E3020", "borrowck-lifetime-mismatch")
                    .arg("a", &a)
                    .arg("b", &b)
                    .span(span)
                    .note("borrowck-lifetime-mismatch.note");
                ck.err(d, "E3020");
            }
        }
    }
    if let BodyKind::Closure(e) = body.kind {
        CLOSURE_DYN_STATIC.with(|m| m.borrow_mut().insert((owner, e), dyn_req));
        CLOSURE_REQ.with(|m| m.borrow_mut().insert((owner, e), ClosureReqs { reqs: closure_req_list, param_counts }));
    }
    // 作ったクロージャのうち、どこで呼ばれるか（引数の型）が分からないもの：関係を確かめられない（§8.12.2）
    if !quiet {
        for (key, span) in std::mem::take(&mut ck.closure_made) {
            if !ck.closure_discharged.contains(&key) {
                let d = Diagnostic::error("E3020", "borrowck-closure-param-escapes").span(span).note("borrowck-closure-param-escapes.note");
                ck.err(d, "E3020");
            }
        }
    }
    if !quiet {
        for e in ck.errors.drain(..) {
            tcx.emit(e);
        }
    }
    Some(inferred)
}

impl<'a> Checker<'a> {
    fn err(&mut self, d: Diagnostic, key: &'static str) {
        let sp = d.primary.unwrap_or(Span::DUMMY);
        if self.reported.insert((sp, key)) {
            self.errors.push(d);
        }
    }

    fn local_name(&self, l: Local) -> Option<String> {
        self.body.locals[l as usize].name.clone()
    }

    /// クロージャ本体で、環境のフィールド（捕捉した変数）を指す場所の先頭：(捕捉した変数の名前, 読み飛ばす射影の数)。
    /// `*env.i` は値で捕捉した変数、`**env.i` は参照で捕捉した変数そのもの
    fn capture_prefix(&self, p: &Place) -> Option<(String, usize)> {
        let BodyKind::Closure(e) = self.body.kind else { return None };
        if p.local != 1 || p.proj.first() != Some(&Proj::Deref) {
            return None;
        }
        let Some(Proj::Field(i, _)) = p.proj.get(1) else { return None };
        let ci = self.tcx.typeck.get(&self.owner)?.closures.get(&e)?;
        let c = ci.captures.get(*i as usize)?;
        let name = self.tcx.hir.get(&self.owner)?.locals.get(c.local as usize)?.name.to_string();
        let by_ref = c.mode != crate::typeck::CaptureMode::ByValue;
        let skip = if by_ref && p.proj.get(2) == Some(&Proj::Deref) {
            3
        } else if by_ref {
            return None;
        } else {
            2
        };
        Some((name, skip))
    }

    /// match のガードの中の変数（束縛への共有参照）を通した場所か
    fn is_guard_place(&self, p: &Place) -> bool {
        self.local_name(p.local).is_some_and(|n| n.starts_with("guard:")) && p.proj.first() == Some(&Proj::Deref)
    }

    fn place_name(&self, p: &Place) -> String {
        let base = self.local_name(p.local).unwrap_or_else(|| "<temporary>".into());
        let mut s = base;
        let mut t = self.body.locals[p.local as usize].ty.clone();
        let cap = self.capture_prefix(p);
        // match のガードの中の変数（束縛への共有参照 `guard:x` の参照外し）は x と表示する
        let mut skip_first = false;
        if let Some(n) = s.strip_prefix("guard:") {
            if p.proj.first() == Some(&Proj::Deref) {
                s = n.to_string();
                t = t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                skip_first = true;
            }
        }
        for (k, pr) in p.proj.iter().enumerate() {
            if skip_first && k == 0 {
                continue;
            }
            if let Some((name, skip)) = &cap {
                if k + 1 == *skip {
                    s = name.clone();
                    t = self.place_ty_r(&Place { local: p.local, proj: p.proj[..=k].to_vec().into() });
                    continue;
                }
                if k + 1 < *skip {
                    continue;
                }
            }
            match pr {
                Proj::Deref => {
                    s = format!("*{}", s);
                    t = t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                }
                Proj::Field(i, ft) => {
                    let name = match t.kind() {
                        TyKind::Adt(d, _) => {
                            let a = self.tcx.adt(*d);
                            a.variants.first().and_then(|v| v.fields.get(*i as usize)).map(|f| f.name.clone()).unwrap_or(i.to_string())
                        }
                        _ => i.to_string(),
                    };
                    s = format!("{}.{}", s, name);
                    t = ft.clone();
                }
                Proj::Index(_) | Proj::ConstIndexEnd(..) => {
                    s = format!("{}[..]", s);
                    t = match t.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                }
                Proj::ConstIndex(i) => {
                    s = format!("{}[{}]", s, i);
                    t = match t.kind() {
                        TyKind::Array(e, _) | TyKind::Slice(e) => e.clone(),
                        _ => Ty::error(),
                    };
                }
                Proj::Subslice(a, b, e) => {
                    s = format!("{}[{}..]", s, a);
                    t = crate::mir::subslice_ty(&t, *a, *b, *e);
                }
                Proj::Downcast(_) => {}
            }
        }
        s
    }

    fn user_place(&self, p: &Place) -> bool {
        self.body.locals[p.local as usize].is_user
    }

    // ---------------- moves / init / mutability ----------------

    fn check_moves_and_mutability(&mut self, md: &mut MoveData, entry: &[InitState]) {
        let body = self.body;
        // ムーブした位置（診断用）
        let mut move_sites: HashMap<usize, Span> = HashMap::new();
        for b in &body.blocks {
            for st in &b.stmts {
                if let StmtKind::Assign(_, rv) = &st.kind {
                    visit_rvalue_ops(rv, &mut |o| {
                        if let Operand::Move(p) = o {
                            if let Some(mp) = md.path_of(p, false) {
                                move_sites.entry(mp).or_insert(st.span);
                            }
                        }
                    });
                }
            }
            if let TermKind::Call { args, .. } = &b.term().kind {
                for a in args {
                    if let Operand::Move(p) = a {
                        if let Some(mp) = md.path_of(p, false) {
                            move_sites.entry(mp).or_insert(b.term().span);
                        }
                    }
                }
            }
        }
        for (bi, blk) in body.blocks.iter().enumerate() {
            let mut s = entry[bi].clone();
            if s.maybe_init.is_empty() && s.maybe_uninit.is_empty() && bi != 0 {
                // 到達不能
                continue;
            }
            for st in &blk.stmts {
                match &st.kind {
                    StmtKind::Assign(p, rv) => {
                        self.check_rvalue_uses(rv, &s, md, &move_sites, st.span);
                        self.check_assign_target(p, &s, md, st.span);
                    }
                    _ => {}
                }
                let mut ia = InitAnalysis { md };
                ia.stmt(&mut s, st);
            }
            let t = blk.term();
            match &t.kind {
                TermKind::Call { func, args, dest, .. } => {
                    let ops: Vec<Operand> = std::iter::once(func).chain(args.iter()).cloned().collect();
                    self.check_operands_seq(&ops, &s, md, &move_sites, t.span);
                    self.check_assign_target(dest, &s, md, t.span);
                }
                TermKind::SwitchInt { discr, .. } => self.check_operand_use(discr, &s, md, &move_sites, t.span),
                TermKind::Assert { cond, .. } => self.check_operand_use(cond, &s, md, &move_sites, t.span),
                TermKind::Return => {
                    self.check_place_init(&Place::local(RETURN_PLACE), &s, md, &move_sites, t.span, false);
                }
                _ => {}
            }
        }
    }

    fn check_rvalue_uses(&mut self, rv: &Rvalue, s: &InitState, md: &mut MoveData, ms: &HashMap<usize, Span>, span: Span) {
        match rv {
            Rvalue::Ref(bk, p) => {
                self.check_place_init(p, s, md, ms, span, false);
                if *bk != BorrowKind::Shared {
                    self.check_mutable_place(p, span, true);
                }
            }
            Rvalue::AddrOf(m, p) => {
                self.check_place_init(p, s, md, ms, span, false);
                if *m == Mutbl::Mut {
                    self.check_mutable_place(p, span, true);
                }
            }
            Rvalue::Len(p) | Rvalue::Discriminant(p) => self.check_place_init(p, s, md, ms, span, false),
            _ => {
                let mut ops = vec![];
                visit_rvalue_ops(rv, &mut |o| ops.push(o.clone()));
                self.check_operands_seq(&ops, s, md, ms, span);
            }
        }
    }

    /// 1つの式（集成値・呼出し）の被演算子を左から順に調べる。前の被演算子でムーブした場所を
    /// 後ろで再び使えば誤り（`(s, s)`・`f(s, s)`）
    fn check_operands_seq(&mut self, ops: &[Operand], s: &InitState, md: &mut MoveData, ms: &HashMap<usize, Span>, span: Span) {
        if ops.iter().filter(|o| matches!(o, Operand::Move(_))).count() == 0 || ops.len() < 2 {
            for o in ops {
                self.check_operand_use(o, s, md, ms, span);
            }
            return;
        }
        let mut cur = s.clone();
        for o in ops {
            self.check_operand_use(o, &cur, md, ms, span);
            InitAnalysis { md: &mut *md }.operand(&mut cur, o);
        }
    }

    fn check_operand_use(&mut self, o: &Operand, s: &InitState, md: &mut MoveData, ms: &HashMap<usize, Span>, span: Span) {
        match o {
            Operand::Copy(p) => self.check_place_init(p, s, md, ms, span, false),
            Operand::Move(p) => {
                self.check_place_init(p, s, md, ms, span, true);
                self.check_move_out(p, span);
            }
            Operand::Const(_) => {}
        }
    }

    fn check_move_out(&mut self, p: &Place, span: Span) {
        // 参照外し・添字の先からはムーブできない
        let mut t = self.body.locals[p.local as usize].ty.clone();
        // 直前の段が ManuallyDrop の中身か（長さが型引数の配列のパターンが作る一時変数。§6.2）
        let mut in_manual = false;
        for pr in p.proj.iter() {
            let was_manual = std::mem::replace(&mut in_manual, false);
            match pr {
                // ManuallyDrop の中の長さが型引数の配列：パターンの各部分を1回ずつ移すだけで、配列は drop されない
                Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) | Proj::Subslice(..) if was_manual && matches!(t.kind(), TyKind::Array(..)) => {
                    return;
                }
                Proj::Deref => {
                    if matches!(t.kind(), TyKind::Ref(..)) {
                        let name = self.place_name(p);
                        let d = Diagnostic::error("E3013", "borrowck-move-out-of-ref")
                            .arg("name", &name)
                            .arg("ty", self.tcx.ty_str(&place_ty(self.body, self.tcx, p)))
                            .span(span)
                            .primary_label("borrowck-move-out-of-ref.label")
                            .note(if self.is_guard_place(p) { "borrowck-guard-binding" } else { "borrowck-move-out-of-ref.note" });
                        self.err(d, "E3013");
                        return;
                    }
                    t = t.builtin_deref().map(|x| x.1).unwrap_or_else(Ty::error);
                }
                // 長さが決まった配列の定数の添字（配列のパターン）からはムーブできる。残りの要素は個別に解放する
                Proj::ConstIndex(_) if matches!(t.kind(), TyKind::Array(_, Const::Val(_))) => {
                    t = match t.kind() {
                        TyKind::Array(e, _) => e.clone(),
                        _ => Ty::error(),
                    };
                }
                Proj::Index(_) | Proj::ConstIndex(_) | Proj::ConstIndexEnd(..) | Proj::Subslice(..) => {
                    let name = self.place_name(p);
                    let d = Diagnostic::error("E3014", "borrowck-move-out-of-index")
                        .arg("name", &name)
                        .span(span)
                        .note("borrowck-move-out-of-index.note");
                    self.err(d, "E3014");
                    return;
                }
                Proj::Field(_, ft) => {
                    if let TyKind::Adt(d, _) = t.kind() {
                        in_manual = self.tcx.is_lang(*d, "ManuallyDrop");
                        if self.tcx.drop_impl_of(*d).is_some() {
                            let dg = Diagnostic::error("E3015", "borrowck-move-out-of-drop")
                                .arg("ty", self.tcx.def_name(*d))
                                .span(span);
                            self.err(dg, "E3015");
                            return;
                        }
                    }
                    t = ft.clone();
                }
                Proj::Downcast(_) => {}
            }
        }
    }

    fn check_place_init(&mut self, p: &Place, s: &InitState, md: &mut MoveData, ms: &HashMap<usize, Span>, span: Span, _is_move: bool) {
        let Some(mp) = md.path_of(p, false) else {
            // 参照外し・添字の先：その手前の場所（参照・配列）全体が初期化済みでなければならない
            // （`v[i]` は v 全体を、`(*r).x` は r を使う）
            let k = p.proj.iter().position(|x| matches!(x, Proj::Deref | Proj::Index(_) | Proj::ConstIndexEnd(..) | Proj::Subslice(..))).unwrap_or(0);
            let base = Place { local: p.local, proj: p.proj[..k].to_vec().into() };
            if md.path_of(&base, false).is_some() {
                self.check_place_init(&base, s, md, ms, span, false);
            }
            return;
        };
        // 祖先は「全体が」未初期化になった可能性があるときだけ誤り（別のフィールドのムーブは構わない）。
        // 自身と子孫は一部でも未初期化なら誤り
        for a in md.ancestors(mp).into_iter().skip(1) {
            if s.whole_uninit.contains(a) {
                self.report_uninit(p, a, s, ms, span);
                return;
            }
        }
        let mut desc = vec![];
        md.descendants(mp, &mut desc);
        for c in desc {
            if s.maybe_uninit.contains(c) {
                self.report_uninit(p, c, s, ms, span);
                return;
            }
        }
    }

    fn report_uninit(&mut self, p: &Place, path: usize, s: &InitState, ms: &HashMap<usize, Span>, span: Span) {
        let name = self.place_name(p);
        if !self.user_place(p) && self.local_name(p.local).is_none() {
            // 一時変数：コンパイラ内部の問題は報告しない
            return;
        }
        if s.maybe_moved.contains(path) {
            let mut d = Diagnostic::error("E3001", "borrowck-use-after-move")
                .arg("name", &name)
                .arg("ty", self.tcx.ty_str(&self.body.locals[p.local as usize].ty))
                .span(span)
                .primary_label("borrowck-use-after-move.label");
            if let Some(ms) = ms.get(&path).copied().or_else(|| ms.iter().find(|(k, _)| **k == path).map(|x| *x.1)) {
                d = d.label(ms, "borrowck-use-after-move.moved-here");
            }
            d = d.note("borrowck-use-after-move.note");
            let decl = self.body.locals[p.local as usize].span;
            if !decl.is_dummy() {
                let _ = decl;
            }
            self.err(d, "E3001");
        } else {
            let d = Diagnostic::error("E3005", "borrowck-uninit")
                .arg("name", &name)
                .span(span)
                .primary_label("borrowck-uninit.label");
            self.err(d, "E3005");
        }
    }

    fn check_assign_target(&mut self, p: &Place, s: &InitState, md: &mut MoveData, span: Span) {
        if p.has_deref() {
            self.check_mutable_place(p, span, false);
            return;
        }
        // 不変の変数への再代入
        let decl = &self.body.locals[p.local as usize];
        if !decl.mutable && decl.is_user {
            if let Some(mp) = md.path_of(&Place::local(p.local), false) {
                if s.maybe_init.contains(mp) || !p.is_local() {
                    let name = self.place_name(p);
                    let lname = decl.name.clone().unwrap_or_default();
                    let d = Diagnostic::error("E3010", "borrowck-assign-immutable")
                        .arg("name", &name)
                        .span(span)
                        .label(decl.span, "borrowck-assign-immutable.decl")
                        .fix(decl.span, format!("mut {}", lname), "borrowck-assign-immutable.fix");
                    self.err(d, "E3010");
                }
            }
        }
    }

    /// 可変借用・参照外し経由の書込みが許されるか。最も内側の参照外しで判定する
    fn check_mutable_place(&mut self, p: &Place, span: Span, borrow: bool) {
        let mut cur = p.clone();
        // `&mut` の参照外しを経由したか。経由したなら、その参照を持つ変数は mut でなくてよい
        // （`*s.p = 5`・`*r[0] = 7`：書き換えるのは参照の先で、参照そのものではない）
        let mut through_mut_ref = false;
        loop {
            let last_deref = cur.proj.iter().rposition(|x| *x == Proj::Deref);
            let Some(i) = last_deref else {
                if through_mut_ref {
                    return;
                }
                if borrow || cur.local != p.local || cur.proj.len() != p.proj.len() || true {
                    let decl = &self.body.locals[cur.local as usize];
                    // 参照外しを経由しない可変借用：変数自体が mut である必要がある
                    if (borrow || cur.proj.len() != p.proj.len()) && !decl.mutable && decl.is_user {
                        let name = self.place_name(p);
                        let lname = decl.name.clone().unwrap_or_default();
                        let d = Diagnostic::error("E3011", "borrowck-borrow-immutable-mut")
                            .arg("name", &name)
                            .span(span)
                            .label(decl.span, "borrowck-assign-immutable.decl")
                            .fix(decl.span, format!("mut {}", lname), "borrowck-assign-immutable.fix");
                        self.err(d, "E3011");
                    }
                }
                return;
            };
            let prefix = Place { local: cur.local, proj: cur.proj[..i].to_vec().into() };
            let base_ty = place_ty(self.body, self.tcx, &prefix);
            match base_ty.kind() {
                TyKind::Ref(_, Mutbl::Not, _) => {
                    let name = self.place_name(p);
                    let d = Diagnostic::error("E3012", if borrow { "borrowck-borrow-through-shared" } else { "borrowck-assign-through-shared" })
                        .arg("name", &name)
                        .span(span)
                        .note(if self.is_guard_place(p) { "borrowck-guard-binding" } else { "borrowck-assign-through-shared.note" });
                    self.err(d, "E3012");
                    return;
                }
                TyKind::Ptr(Mutbl::Not, _) => {
                    let d = Diagnostic::error("E3012", "borrowck-assign-through-const-ptr").span(span);
                    self.err(d, "E3012");
                    return;
                }
                TyKind::Ptr(Mutbl::Mut, _) => return,
                _ => {
                    // &mut：その参照自体に一意にアクセスできる必要がある
                    if prefix.proj.is_empty() {
                        return;
                    }
                    through_mut_ref = true;
                    cur = prefix;
                }
            }
        }
    }

    // ---------------- loans ----------------

    fn check_loans(&mut self, pts: &[BitSet], ends: &[BitSet]) {
        let body = self.body;
        let nl = self.loans.len();
        if nl == 0 {
            return;
        }
        // 2段階借用の一時変数
        for (i, b) in body.blocks.iter().enumerate() {
            for (j, st) in b.stmts.iter().enumerate() {
                if let StmtKind::Assign(dest, Rvalue::Ref(BorrowKind::TwoPhase, _)) = &st.kind {
                    if let Some(li) = self.loan_at.get(&Loc { bb: i as BB, idx: j }).copied() {
                        if dest.is_local() {
                            self.loans[li].temp = Some(dest.local);
                        }
                    }
                }
            }
        }
        // 有効なローンの前方データフロー：領域が点を含まなくなったら消える
        let mut entry: Vec<Option<BitSet>> = vec![None; body.blocks.len()];
        entry[0] = Some(BitSet::new(nl));
        let order = body.reverse_postorder();
        let mut changed = true;
        let mut rounds = 0;
        while changed && rounds < 100 {
            changed = false;
            rounds += 1;
            for &b in &order {
                let Some(mut s) = entry[b as usize].clone() else { continue };
                let blk = &body.blocks[b as usize];
                for j in 0..=blk.stmts.len() {
                    let loc = Loc { bb: b, idx: j };
                    self.kill_dead_loans(&mut s, loc, pts);
                    if j < blk.stmts.len() {
                        self.loan_effect(&mut s, &blk.stmts[j], loc);
                    }
                }
                for succ in blk.term().successors() {
                    let e = &mut entry[succ as usize];
                    match e {
                        None => {
                            *e = Some(s.clone());
                            changed = true;
                        }
                        Some(x) => {
                            if x.union(&s) {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        // 衝突検査
        for &b in &order {
            let Some(mut s) = entry[b as usize].clone() else { continue };
            let blk = &body.blocks[b as usize];
            for j in 0..=blk.stmts.len() {
                let loc = Loc { bb: b, idx: j };
                self.kill_dead_loans(&mut s, loc, pts);
                if j < blk.stmts.len() {
                    let st = &blk.stmts[j];
                    self.check_stmt_access(&s, st, loc);
                    self.loan_effect(&mut s, st, loc);
                } else {
                    self.check_term_access(&s, blk.term(), loc);
                }
            }
        }
        // 関数の外へ漏れるローン（局所変数への参照を返す）
        for li in 0..nl {
            let l = self.loans[li].clone();
            let r = l.region as usize;
            if r >= ends.len() || ends[r].is_empty() {
                continue;
            }
            // `T: 'static` の制約で生存期間不足（E3003）を報告済みなら重ねない
            if self.borrows_local_storage(&l.place)
                && !(self.reported.contains(&(l.span, "E3003"))
                    && (self.scope_closure || self.flows_to_static_bound(l.region)))
            {
                let name = self.place_name(&l.place);
                let d = Diagnostic::error("E3004", "borrowck-escaping-local")
                    .arg("name", &name)
                    .span(l.span)
                    .primary_label("borrowck-escaping-local.label")
                    .note("borrowck-escaping-local.note");
                self.err(d, "E3004");
            }
        }
    }

    /// 借用の先が関数の局所変数の領域か（参照外しを経由しない）
    fn borrows_local_storage(&self, p: &Place) -> bool {
        !p.has_deref()
    }

    fn kill_dead_loans(&self, s: &mut BitSet, loc: Loc, pts: &[BitSet]) {
        let p = self.pt(loc);
        let ids: Vec<usize> = s.iter().collect();
        for li in ids {
            let r = self.loans[li].region as usize;
            if !pts[r].contains(p) {
                s.remove(li);
            }
        }
    }

    fn loan_effect(&self, s: &mut BitSet, st: &Statement, loc: Loc) {
        if let StmtKind::Assign(dest, _) = &st.kind {
            // 局所変数全体への再代入は、その変数の参照外しを経由したローンを消す
            if dest.is_local() {
                let ids: Vec<usize> = s.iter().collect();
                for li in ids {
                    let lp = &self.loans[li].place;
                    if lp.local == dest.local && lp.has_deref() {
                        s.remove(li);
                    }
                }
            }
        }
        if let Some(li) = self.loan_at.get(&loc) {
            s.insert(*li);
        }
        if let StmtKind::StorageDead(_) = st.kind {}
    }

    fn places_overlap(&self, a: &Place, b: &Place) -> bool {
        if a.local != b.local {
            return false;
        }
        // 共用体（§3.4a）のフィールドどうしは同じ場所なので、番号が違っても重なる
        let mut t = self.body.local_ty(a.local).clone();
        for (x, y) in a.proj.iter().zip(b.proj.iter()) {
            let in_union = matches!(t.kind(), TyKind::Adt(d, _) if self.tcx.adt(*d).is_union);
            t = crate::mir::proj_ty(self.tcx, &t, x);
            match (x, y) {
                (Proj::Field(i, _), Proj::Field(j, _)) if i != j && !in_union => return false,
                (Proj::ConstIndex(i), Proj::ConstIndex(j)) if i != j => return false,
                // 配列・スライスのパターンの要素どうし・残りとの重なり（照合で長さの下限を確かめてある）
                (Proj::ConstIndexEnd(i, _), Proj::ConstIndexEnd(j, _)) if i != j => return false,
                (Proj::ConstIndex(i), Proj::ConstIndexEnd(k, m)) | (Proj::ConstIndexEnd(k, m), Proj::ConstIndex(i)) if i + k < *m => return false,
                (Proj::ConstIndex(i), Proj::Subslice(f, e, from_end)) | (Proj::Subslice(f, e, from_end), Proj::ConstIndex(i))
                    if i < f || (!*from_end && i >= e) =>
                {
                    return false
                }
                (Proj::ConstIndexEnd(k, _), Proj::Subslice(_, e, true)) | (Proj::Subslice(_, e, true), Proj::ConstIndexEnd(k, _)) if k <= e => return false,
                (Proj::Downcast(i), Proj::Downcast(j)) if i != j => return false,
                _ => {}
            }
        }
        true
    }

    /// 2段階借用が既に有効化されたか（一時変数が使われた後か）
    /// 2段階借用が at の時点で有効化済み（一時変数が使われた）でありうるか。
    /// 作成位置から at までの経路のうち、一時変数の使用を通るものが1つでもあれば有効化済みとみなす
    fn is_activated(&self, li: usize, at: Loc) -> bool {
        let l = &self.loans[li];
        let Some(t) = l.temp else { return true };
        let uses_temp_stmt = |st: &Statement| -> bool {
            let mut used = false;
            if let StmtKind::Assign(_, rv) = &st.kind {
                visit_rvalue_places(rv, &mut |p| {
                    if p.local == t {
                        used = true
                    }
                });
            }
            used
        };
        let uses_temp_term = |tm: &Terminator| -> bool {
            let mut used = false;
            visit_term_places(tm, &mut |p| {
                if p.local == t {
                    used = true
                }
            });
            used
        };
        let nb = self.body.blocks.len();
        let mut visited = vec![[false; 2]; nb];
        let mut work: Vec<(BB, usize, bool)> = vec![(l.loc.bb, l.loc.idx + 1, false)];
        let mut steps = 0usize;
        while let Some((bb, start, used0)) = work.pop() {
            steps += 1;
            if steps > 4 * nb + 16 {
                return true;
            }
            let blk = &self.body.blocks[bb as usize];
            let mut used = used0;
            let mut stopped = false;
            for j in start..blk.stmts.len() {
                if bb == at.bb && j == at.idx {
                    if used {
                        return true;
                    }
                    stopped = true;
                    break;
                }
                if uses_temp_stmt(&blk.stmts[j]) {
                    used = true;
                }
            }
            if stopped {
                continue;
            }
            if bb == at.bb && at.idx >= blk.stmts.len() && start <= blk.stmts.len() {
                if used {
                    return true;
                }
                continue;
            }
            if let Some(tm) = &blk.term {
                if uses_temp_term(tm) {
                    used = true;
                }
                for succ in tm.successors() {
                    let k = if used { 1 } else { 0 };
                    if !visited[succ as usize][k] {
                        visited[succ as usize][k] = true;
                        work.push((succ, 0, used));
                    }
                }
            }
        }
        false
    }

    fn access(&mut self, s: &BitSet, place: &Place, kind: Access, loc: Loc, span: Span) {
        let ids: Vec<usize> = s.iter().collect();
        for li in ids {
            let l = self.loans[li].clone();
            if !self.places_overlap(&l.place, place) {
                continue;
            }
            if self.loan_at.get(&loc) == Some(&li) {
                continue;
            }
            // 共有参照の先への読み出しは常に可
            let loan_mut = match l.kind {
                BorrowKind::Shared => false,
                BorrowKind::Mut => true,
                BorrowKind::TwoPhase => self.is_activated(li, loc),
            };
            // 2段階借用の一時変数そのものの使用（有効化）は衝突しない
            if l.temp == Some(place.local) {
                continue;
            }
            // 参照の先を借用したローンは、参照そのものの解放では無効にならない
            if kind == Access::Dead && l.place.has_deref() {
                continue;
            }
            // 参照そのものへの書込みは、その参照の先へのローンと衝突しない（s = ... のとき *s の借用は有効のまま）
            if kind == Access::Write {
                let n = place.proj.len();
                if l.place.proj.len() > n && l.place.proj[..n] == place.proj[..] && l.place.proj[n] == Proj::Deref {
                    continue;
                }
            }
            // 借用した参照を通した読み書き（*r）は衝突ではない：再借用の連鎖
            if place.has_deref() && !l.place.has_deref() && place.local != l.place.local {
                continue;
            }
            let conflict = match kind {
                Access::Read => loan_mut,
                Access::Write | Access::Move | Access::BorrowMut | Access::Dead => true,
                Access::BorrowShared => loan_mut,
            };
            if !conflict {
                continue;
            }
            // 共有参照の先にある値が、それ自身の参照（借用元とは別）を経由して読まれる場合
            let name = self.place_name(place);
            let lname = self.place_name(&l.place);
            let d = match kind {
                Access::BorrowMut if !loan_mut => Diagnostic::error("E3002", "borrowck-mut-while-shared")
                    .arg("name", &lname)
                    .span(span)
                    .primary_label("borrowck-mut-while-shared.mut-here")
                    .label(l.span, "borrowck-mut-while-shared.borrowed-here")
                    .note("borrowck-mut-while-shared.note"),
                Access::BorrowMut => Diagnostic::error("E3017", "borrowck-mut-twice")
                    .arg("name", &lname)
                    .span(span)
                    .primary_label("borrowck-mut-twice.second")
                    .label(l.span, "borrowck-mut-twice.first"),
                Access::BorrowShared | Access::Read => Diagnostic::error("E3016", "borrowck-shared-while-mut")
                    .arg("name", &lname)
                    .span(span)
                    .primary_label("borrowck-shared-while-mut.use")
                    .label(l.span, "borrowck-shared-while-mut.borrowed-here"),
                Access::Write => Diagnostic::error("E3018", "borrowck-assign-while-borrowed")
                    .arg("name", &name)
                    .span(span)
                    .primary_label("borrowck-assign-while-borrowed.label")
                    .label(l.span, "borrowck-mut-while-shared.borrowed-here"),
                Access::Move => Diagnostic::error("E3006", "borrowck-move-while-borrowed")
                    .arg("name", &name)
                    .span(span)
                    .primary_label("borrowck-move-while-borrowed.label")
                    .label(l.span, "borrowck-mut-while-shared.borrowed-here"),
                // 一時値（名前のない値）が借用されたまま解放される
                Access::Dead if self.replace_drop => Diagnostic::error("E3018", "borrowck-assign-while-borrowed")
                    .arg("name", &name)
                    .span(span)
                    .primary_label("borrowck-assign-while-borrowed.label")
                    .label(l.span, "borrowck-mut-while-shared.borrowed-here"),
                Access::Dead if self.local_name(l.place.local).is_none() => Diagnostic::error("E3003", "borrowck-temporary-dropped")
                    .span(l.span)
                    .primary_label("borrowck-temporary-dropped.label")
                    .label(span, "borrowck-temporary-dropped.dropped")
                    .note("borrowck-temporary-dropped.note"),
                Access::Dead => {
                    let d = Diagnostic::error("E3003", "borrowck-does-not-live-long-enough")
                        .arg("name", &lname)
                        .span(l.span)
                        .primary_label("borrowck-does-not-live-long-enough.label")
                        .label(span, "borrowck-does-not-live-long-enough.dropped");
                    if self.flows_to_dyn_static(l.region) {
                        d.note("borrowck-dyn-static")
                    } else {
                        d
                    }
                }
            };
            let key = match kind {
                Access::Dead if self.replace_drop => "E3018",
                Access::Dead => "E3003",
                Access::Move => "E3006",
                Access::Write => "E3018",
                Access::BorrowMut if !loan_mut => "E3002",
                Access::BorrowMut => "E3017",
                _ => "E3016",
            };
            // 一時変数どうしの衝突は内部的なもののため、利用者の変数が関わる場合のみ報告
            // ただし一時値が借用されたまま解放されるのは、利用者の書いた借用の誤り
            if self.local_name(place.local).is_none() && self.local_name(l.place.local).is_none() && kind != Access::Dead {
                continue;
            }
            self.err(d, key);
            return;
        }
    }

    /// drop の直後の文が同じ場所への代入なら、代入で置き換える前の古い値の drop
    fn is_replace_drop(&self, place: &Place, target: BB) -> bool {
        let blk = &self.body.blocks[target as usize];
        for st in &blk.stmts {
            match &st.kind {
                StmtKind::Assign(dest, _) => return dest == place,
                StmtKind::StorageLive(_) | StmtKind::StorageDead(_) | StmtKind::Nop => continue,
                _ => return false,
            }
        }
        false
    }

    fn check_stmt_access(&mut self, s: &BitSet, st: &Statement, loc: Loc) {
        match &st.kind {
            StmtKind::Assign(dest, rv) => {
                self.check_rvalue_access(s, rv, loc, st.span);
                self.access(s, dest, Access::Write, loc, st.span);
            }
            StmtKind::StorageDead(l) => {
                self.access(s, &Place::local(*l), Access::Dead, loc, st.span);
            }
            _ => {}
        }
    }

    fn check_rvalue_access(&mut self, s: &BitSet, rv: &Rvalue, loc: Loc, span: Span) {
        match rv {
            Rvalue::Ref(BorrowKind::Shared, p) => self.access(s, p, Access::BorrowShared, loc, span),
            Rvalue::Ref(BorrowKind::Mut, p) => self.access(s, p, Access::BorrowMut, loc, span),
            Rvalue::Ref(BorrowKind::TwoPhase, p) => self.access(s, p, Access::BorrowShared, loc, span),
            Rvalue::AddrOf(_, p) | Rvalue::Len(p) | Rvalue::Discriminant(p) => self.access(s, p, Access::Read, loc, span),
            _ => visit_rvalue_ops(rv, &mut |o| match o {
                Operand::Copy(p) => self.access(s, p, Access::Read, loc, span),
                Operand::Move(p) => self.access(s, p, Access::Move, loc, span),
                _ => {}
            }),
        }
    }

    fn check_term_access(&mut self, s: &BitSet, t: &Terminator, loc: Loc) {
        let span = t.span;
        let op = |ck: &mut Self, o: &Operand| match o {
            Operand::Copy(p) => ck.access(s, p, Access::Read, loc, span),
            Operand::Move(p) => ck.access(s, p, Access::Move, loc, span),
            _ => {}
        };
        match &t.kind {
            TermKind::Call { func, args, dest, .. } => {
                op(self, func);
                // 2段階借用はここで有効化される：可変借用として他のローンと照合
                for a in args {
                    if let Operand::Move(p) | Operand::Copy(p) = a {
                        if p.is_local() {
                            let tp: Vec<usize> = s.iter().filter(|li| self.loans[*li].temp == Some(p.local)).collect();
                            for li in tp {
                                let lp = self.loans[li].place.clone();
                                let mut others = s.clone();
                                others.remove(li);
                                // 自分より後に作られた共有借用（引数の評価中のもの）は既に死んでいる
                                self.access(&others, &lp, Access::BorrowMut, loc, span);
                            }
                        }
                    }
                    op(self, a);
                }
                self.access(s, dest, Access::Write, loc, span);
            }
            TermKind::Drop { place, target } => {
                if self.tcx.may_need_drop(&place_ty(self.body, self.tcx, place)) {
                    // 代入の前の古い値の drop（`s = 新しい値`）：借用との衝突は、代入の誤り（E3018）として1つだけ報告する
                    self.replace_drop = self.is_replace_drop(place, *target);
                    self.access(s, place, Access::Dead, loc, span);
                    self.replace_drop = false;
                }
            }
            TermKind::SwitchInt { discr, .. } => op(self, discr),
            TermKind::Assert { cond, .. } => op(self, cond),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Access {
    Read,
    Write,
    Move,
    BorrowShared,
    BorrowMut,
    Dead,
}

// ================= drop elaboration =================

/// 初期化状態に応じて Drop を削除・条件付き化する（詳細設計書 6.3）
/// 一部のフィールドだけがムーブされた値の Drop を、フィールドごとの Drop に開く。
/// 構造体・タプルは各フィールドを順に、列挙型は判別値で分岐して該当バリアントのフィールドを解放する。
/// 開いた Drop は次の周回で再び解析され、ムーブ済みのものは取り除かれる。変更があれば true
fn open_partial_drops(tcx: &Tcx, body: &mut Body) -> bool {
    let mut md = MoveData::new(body);
    // 開く候補（部分を持つ場所の Drop）がなければ、データフロー解析をせずに終わる
    let candidate = body.blocks.iter().any(|blk| match &blk.term {
        Some(Terminator { kind: TermKind::Drop { place, .. }, .. }) => md.path_of(place, false).map_or(false, |mp| !md.paths[mp].children.is_empty()),
        _ => false,
    });
    if !candidate {
        return false;
    }
    let entry = init_dataflow(body, &mut md);
    let env = tcx.param_env(body.owner);
    let mut opened: Vec<(BB, Place, BB, Span)> = vec![];
    for (bi, blk) in body.blocks.iter().enumerate() {
        let Some(Terminator { kind: TermKind::Drop { place, target }, span }) = &blk.term else { continue };
        let Some(mp) = md.path_of(place, false) else { continue };
        if md.paths[mp].children.is_empty() {
            continue;
        }
        let mut s = entry[bi].clone();
        let mut ia = InitAnalysis { md: &mut md };
        for st in &blk.stmts {
            ia.stmt(&mut s, st);
        }
        let mut d = vec![];
        md.descendants(mp, &mut d);
        let any_init = d.iter().any(|x| s.maybe_init.contains(*x));
        let all_init = d.iter().all(|x| !s.maybe_uninit.contains(*x));
        // 全体がムーブされた可能性がある場合は従来どおりフラグで扱う
        if !any_init || all_init || s.whole_uninit.contains(mp) {
            continue;
        }
        let t = place_ty(body, tcx, place);
        let ok = match t.kind() {
            TyKind::Adt(def, _) => tcx.drop_impl_of(*def).is_none(),
            TyKind::Tuple(_) | TyKind::Closure(..) | TyKind::Array(_, Const::Val(_)) => true,
            _ => false,
        };
        if ok {
            opened.push((bi as BB, place.clone(), *target, *span));
        }
    }
    if opened.is_empty() {
        return false;
    }
    for (bi, place, target, span) in opened {
        let t = place_ty(body, tcx, &place);
        // フィールドの Drop を後ろから連ねる
        let chain = |body: &mut Body, base: &Place, fields: Vec<(u32, Ty)>, target: BB| -> BB {
            let mut next = target;
            for (i, ft) in fields.into_iter().rev() {
                if !tcx.may_need_drop(&ft) {
                    continue;
                }
                let b = body.blocks.len() as BB;
                body.blocks.push(BlockData { stmts: vec![], term: Some(Terminator { kind: TermKind::Drop { place: base.field(i, ft), target: next }, span }), is_unsafe: false });
                next = b;
            }
            next
        };
        // クロージャの環境は捕捉した値のタプルとして開く
        let t = t.closure_env_tuple().unwrap_or(t);
        match t.kind() {
            TyKind::Tuple(v) => {
                let fs: Vec<(u32, Ty)> = v.iter().enumerate().map(|(i, x)| (i as u32, x.clone())).collect();
                let first = chain(body, &place, fs, target);
                body.blocks[bi as usize].term = Some(Terminator { kind: TermKind::Goto(first), span });
            }
            // 一部の要素がムーブされた配列は、要素ごとの Drop に開く
            TyKind::Array(et, Const::Val(n)) => {
                let mut next = target;
                if tcx.may_need_drop(et) {
                    for i in (0..*n).rev() {
                        let b = body.blocks.len() as BB;
                        body.blocks.push(BlockData {
                            stmts: vec![],
                            term: Some(Terminator { kind: TermKind::Drop { place: place.project(Proj::ConstIndex(i)), target: next }, span }),
                            is_unsafe: false,
                        });
                        next = b;
                    }
                }
                body.blocks[bi as usize].term = Some(Terminator { kind: TermKind::Goto(next), span });
            }
            TyKind::Adt(def, substs) => {
                let a = tcx.adt(*def);
                let field_tys = |vi: usize| -> Vec<(u32, Ty)> {
                    a.variants[vi].fields.iter().enumerate().map(|(i, f)| (i as u32, tcx.normalize_concrete_env(&subst(&f.ty, substs), &env))).collect()
                };
                if !a.is_enum {
                    let first = chain(body, &place, field_tys(0), target);
                    body.blocks[bi as usize].term = Some(Terminator { kind: TermKind::Goto(first), span });
                } else {
                    let mut arms = vec![];
                    for vi in 0..a.variants.len() {
                        let base = place.project(Proj::Downcast(vi as u32));
                        let first = chain(body, &base, field_tys(vi), target);
                        arms.push((vi as u128, first));
                    }
                    body.locals.push(LocalDecl { ty: Ty::int(IntTy::U32), mutable: true, name: None, span: Span::DUMMY, is_user: false });
                    let d = (body.locals.len() - 1) as Local;
                    let blk = &mut body.blocks[bi as usize];
                    blk.stmts.push(Statement { kind: StmtKind::Assign(Place::local(d), Rvalue::Discriminant(place.clone())), span });
                    blk.term = Some(Terminator { kind: TermKind::SwitchInt { discr: Operand::Copy(Place::local(d)), targets: arms, otherwise: target }, span });
                }
            }
            _ => {}
        }
    }
    true
}

pub fn elaborate_drops(tcx: &Tcx, body: &mut Body) {
    let mut rounds = 0;
    while rounds < 8 && open_partial_drops(tcx, body) {
        rounds += 1;
    }
    let mut md = MoveData::new(body);
    let entry = init_dataflow(body, &mut md);
    // 各 Drop 位置の状態
    let mut plans: Vec<(BB, DropPlan)> = vec![];
    for (bi, blk) in body.blocks.iter().enumerate() {
        let TermKind::Drop { place, target } = &blk.term().kind else { continue };
        if !tcx.may_need_drop(&place_ty(body, tcx, place)) {
            plans.push((bi as BB, DropPlan::Remove(*target)));
            continue;
        }
        let Some(mp) = md.path_of(place, false) else { continue };
        let mut s = entry[bi].clone();
        if s.maybe_init.is_empty() && s.maybe_uninit.is_empty() && bi != 0 {
            plans.push((bi as BB, DropPlan::Remove(*target)));
            continue;
        }
        let mut ia = InitAnalysis { md: &mut md };
        for st in &blk.stmts {
            ia.stmt(&mut s, st);
        }
        let mut d = vec![];
        md.descendants(mp, &mut d);
        let any_init = d.iter().any(|x| s.maybe_init.contains(*x));
        let all_init = d.iter().all(|x| !s.maybe_uninit.contains(*x));
        if !any_init {
            plans.push((bi as BB, DropPlan::Remove(*target)));
        } else if all_init {
            // 無条件に解放
        } else {
            let partial = d.len() > 1 && !s.maybe_uninit.contains(mp) || md.paths[mp].children.iter().any(|c| s.maybe_uninit.contains(*c) && s.maybe_init.contains(mp));
            let _ = partial;
            plans.push((bi as BB, DropPlan::Flag(mp)));
        }
    }
    // 条件付きのものはフラグを用意する
    // BTreeMap：フラグの更新を決まった順に出す（再現可能なビルド、N-S-05）
    let mut flags: std::collections::BTreeMap<usize, Local> = std::collections::BTreeMap::new();
    for (_, p) in &plans {
        if let DropPlan::Flag(mp) = p {
            if !flags.contains_key(mp) {
                body.locals.push(LocalDecl { ty: Ty::bool(), mutable: true, name: None, span: Span::DUMMY, is_user: false });
                flags.insert(*mp, (body.locals.len() - 1) as Local);
            }
        }
    }
    for (bi, p) in &plans {
        let blk = &mut body.blocks[*bi as usize];
        match p {
            DropPlan::Remove(t) => {
                let span = blk.term().span;
                blk.term = Some(Terminator { kind: TermKind::Goto(*t), span });
            }
            DropPlan::Flag(mp) => {
                let flag = flags[mp];
                let TermKind::Drop { place, target } = blk.term().kind.clone() else { continue };
                let span = blk.term().span;
                // 部分的にムーブされた構造体は、残ったフィールドごとに解放する
                let drop_bb = body.blocks.len() as BB;
                body.blocks.push(BlockData {
                    stmts: vec![],
                    term: Some(Terminator { kind: TermKind::Drop { place: place.clone(), target }, span }),
                    is_unsafe: false,
                });
                let blk = &mut body.blocks[*bi as usize];
                blk.term = Some(Terminator {
                    kind: TermKind::SwitchInt { discr: Operand::Copy(Place::local(flag)), targets: vec![(0, target)], otherwise: drop_bb },
                    span,
                });
            }
        }
    }
    if flags.is_empty() {
        body.elaborated = true;
        return;
    }
    // フラグの更新：初期化で true、ムーブ・解放で false
    let nb = body.blocks.len();
    for bi in 0..nb {
        let mut new_stmts = vec![];
        let stmts = std::mem::take(&mut body.blocks[bi].stmts);
        for st in stmts {
            let span = st.span;
            let mut after: Vec<Statement> = vec![];
            if let StmtKind::Assign(dest, rv) = &st.kind {
                visit_rvalue_ops(rv, &mut |o| {
                    if let Operand::Move(p) = o {
                        if let Some(mp) = md.path_of(p, false) {
                            for (fp, fl) in &flags {
                                if md.ancestors(mp).contains(fp) || md.ancestors(*fp).contains(&mp) {
                                    after.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(false))), span });
                                }
                            }
                        }
                    }
                });
                if let Some(mp) = md.path_of(dest, false) {
                    for (fp, fl) in &flags {
                        if *fp == mp || md.ancestors(*fp).contains(&mp) {
                            after.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(true))), span });
                        }
                    }
                }
            }
            if let StmtKind::StorageLive(l) | StmtKind::StorageDead(l) = &st.kind {
                let root = md.local_root[*l as usize];
                for (fp, fl) in &flags {
                    if md.paths[*fp].local == *l || *fp == root {
                        after.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(false))), span });
                    }
                }
            }
            new_stmts.push(st);
            new_stmts.extend(after);
        }
        // 呼出しの引数のムーブ・戻り値の初期化
        let term = body.blocks[bi].term.clone();
        if let Some(Terminator { kind: TermKind::Call { args, dest, target, .. }, span }) = &term {
            for a in args {
                if let Operand::Move(p) = a {
                    if let Some(mp) = md.path_of(p, false) {
                        for (fp, fl) in &flags {
                            if md.ancestors(mp).contains(fp) || md.ancestors(*fp).contains(&mp) {
                                new_stmts.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(false))), span: *span });
                            }
                        }
                    }
                }
            }
            if let (Some(t), Some(mp)) = (target, md.path_of(dest, false)) {
                let mut sets = vec![];
                for (fp, fl) in &flags {
                    if *fp == mp || md.ancestors(*fp).contains(&mp) {
                        sets.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(true))), span: *span });
                    }
                }
                if !sets.is_empty() {
                    // 戻り先の手前に新しいブロックを挟む
                    let nbb = body.blocks.len() as BB;
                    body.blocks.push(BlockData { stmts: sets, term: Some(Terminator { kind: TermKind::Goto(*t), span: *span }), is_unsafe: false });
                    if let Some(Terminator { kind: TermKind::Call { target, .. }, .. }) = &mut body.blocks[bi].term {
                        *target = Some(nbb);
                    }
                }
            }
        }
        if let Some(Terminator { kind: TermKind::Drop { place, .. }, span }) = &term {
            if let Some(mp) = md.path_of(place, false) {
                for (fp, fl) in &flags {
                    if *fp == mp {
                        new_stmts.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(false))), span: *span });
                    }
                }
            }
        }
        body.blocks[bi].stmts = new_stmts;
    }
    // 入口：引数は true、その他は false
    let mut init_stmts = vec![];
    for (fp, fl) in &flags {
        let l = md.paths[*fp].local as usize;
        let v = l >= 1 && l <= body.arg_count;
        init_stmts.push(Statement { kind: StmtKind::Assign(Place::local(*fl), Rvalue::Use(Operand::bool(v))), span: Span::DUMMY });
    }
    let mut b0 = std::mem::take(&mut body.blocks[0].stmts);
    init_stmts.append(&mut b0);
    body.blocks[0].stmts = init_stmts;
    body.elaborated = true;
}

enum DropPlan {
    Remove(BB),
    Flag(usize),
}

pub fn borrowck_all(tcx: &mut Tcx, mut front: Option<&mut crate::frontcache::FrontCache>) {
    // 増分コンパイル（§15.4.1）：前回のビルドで誤りなしと分かっている本体は検査を省く（frontcache.rs）
    let mut cache = crate::frontcache::CheckCache::open(tcx, if tcx.opts.test_mode { "borrowck-test.bin" } else { "borrowck-bin.bin" });
    // 型検査を省いた本体のうち、drop を展開した MIR だけを読み込んだもの：検査をやり直すなら MIR を作り直す
    let pre_mir = |tcx: &Tcx, front: &Option<&mut crate::frontcache::FrontCache>, d: DefId, sub: Option<u32>, body: Rc<Body>| -> Rc<Body> {
        if front.as_ref().map(|c| c.elaborated.contains(&(d, sub))).unwrap_or(false) {
            Rc::new(crate::mir_build::rebuild(tcx, d, sub))
        } else {
            body
        }
    };
    let key_of = |tcx: &Tcx, front: &Option<&mut crate::frontcache::FrontCache>, cache: &crate::frontcache::CheckCache, d: DefId, sub: Option<u32>, body: &Body| -> [u8; 32] {
        match front.as_ref().and_then(|c| c.bck.get(&(d, sub))) {
            Some((h, refs)) => cache.key_parts(tcx, h, refs),
            None => cache.key(tcx, body),
        }
    };
    let mut ds: Vec<DefId> = tcx.mir.keys().copied().collect();
    ds.sort();
    for d in &ds {
        let body = tcx.mir[d].clone();
        let params = tcx.all_generic_params(*d);
        let infers = params.iter().any(|p| p.infer_from_body);
        // 関係を推論する本体は、推論の結果を残すため毎回検査する
        let key = if infers { None } else { cache.as_ref().map(|c| key_of(tcx, &front, c, *d, None, &body)) };
        if let (Some(k), Some(c)) = (&key, cache.as_mut()) {
            if c.hit(k) {
                continue;
            }
        }
        let body = pre_mir(tcx, &front, *d, None, body);
        let before = tcx.diags.len();
        if let Some(v) = check_body_regions(tcx, &body, false) {
            if infers {
                tcx.inferred_outlives.borrow_mut().insert(*d, v);
            }
        }
        if let (Some(k), Some(c)) = (key, cache.as_mut()) {
            if tcx.diags.len() == before {
                c.insert(k);
            }
        }
    }
    let mut subs: Vec<(DefId, u32)> = tcx.mir_sub.keys().copied().collect();
    subs.sort();
    for k in &subs {
        let body = tcx.mir_sub[k].clone();
        let key = cache.as_ref().map(|c| key_of(tcx, &front, c, k.0, Some(k.1), &body));
        if let (Some(key), Some(c)) = (&key, cache.as_mut()) {
            if c.hit(key) {
                continue;
            }
        }
        let body = pre_mir(tcx, &front, k.0, Some(k.1), body);
        let before = tcx.diags.len();
        check_body_regions(tcx, &body, false);
        if let (Some(key), Some(c)) = (key, cache.as_mut()) {
            if tcx.diags.len() == before {
                c.insert(key);
            }
        }
    }
    if let Some(c) = &cache {
        // 誤りがあっても、誤りのなかった本体の鍵は正しいので残す
        c.save();
        if tcx.opts.timings {
            eprintln!("incremental: borrow check {} reused, {} checked", c.hits, c.misses);
        }
    }
    if tcx.diags.has_errors() {
        return;
    }
    for d in ds {
        // 増分コンパイル：型検査を省いた本体は、前回展開したものを使う
        if let Some(c) = front.as_deref_mut() {
            if c.elaborated.contains(&(d, None)) {
                continue;
            }
            if let Some(b) = c.elab.remove(&(d, None)) {
                tcx.mir.insert(d, Rc::new(b));
                continue;
            }
        }
        let mut b = (*tcx.mir[&d]).clone();
        elaborate_drops(tcx, &mut b);
        tcx.mir.insert(d, Rc::new(b));
    }
    for k in subs {
        if let Some(c) = front.as_deref_mut() {
            if c.elaborated.contains(&(k.0, Some(k.1))) {
                continue;
            }
            if let Some(b) = c.elab.remove(&(k.0, Some(k.1))) {
                tcx.mir_sub.insert(k, Rc::new(b));
                continue;
            }
        }
        let mut b = (*tcx.mir_sub[&k]).clone();
        elaborate_drops(tcx, &mut b);
        tcx.mir_sub.insert(k, Rc::new(b));
    }
}

/// impl の宣言側の型 `pat` を実際の型 `act` と構造的に照合し、型引数の番号から実際の型への対応を集める
/// 実装の見出しの型 pat（領域は実装のライフタイム引数 `Early(i)`）と呼出し側の型 act を並べて、
/// 同じライフタイム引数に対応する呼出し側の領域を集める（`'static` に対応するものは statics へ）
fn match_regions(pat: &Ty, act: &Ty, out: &mut HashMap<u32, Vec<Region>>, statics: &mut Vec<Region>) {
    match (pat.kind(), act.kind()) {
        (TyKind::Ref(r1, _, a), TyKind::Ref(r2, _, b)) => {
            region_pair(*r1, *r2, out, statics);
            match_regions(a, b, out, statics)
        }
        (TyKind::Ptr(_, a), TyKind::Ptr(_, b)) | (TyKind::Slice(a), TyKind::Slice(b)) | (TyKind::Array(a, _), TyKind::Array(b, _)) => match_regions(a, b, out, statics),
        (TyKind::Tuple(a), TyKind::Tuple(b)) => {
            for (x, y) in a.iter().zip(b.iter()) {
                match_regions(x, y, out, statics);
            }
        }
        (TyKind::Adt(da, sa), TyKind::Adt(db, sb)) if da == db => {
            for (x, y) in sa.iter().zip(sb.iter()) {
                match (x, y) {
                    (GenericArg::Ty(x), GenericArg::Ty(y)) => match_regions(x, y, out, statics),
                    (GenericArg::Region(x), GenericArg::Region(y)) => region_pair(*x, *y, out, statics),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn region_pair(p: Region, a: Region, out: &mut HashMap<u32, Vec<Region>>, statics: &mut Vec<Region>) {
    if matches!(a, Region::Erased | Region::Late(_)) {
        return;
    }
    match p {
        Region::Early(i) => out.entry(i).or_default().push(a),
        Region::Static => statics.push(a),
        _ => {}
    }
}

/// 型の中の領域のうち、関数項目・関数ポインタの型の中にないもの。クロージャは捕捉した値の型の領域を含める
/// （`|x| move || *x` が返すクロージャは参照を捕捉している）
fn data_regions(t: &Ty, out: &mut Vec<Region>) {
    match t.kind() {
        TyKind::FnDef(..) | TyKind::FnPtr(_) => {}
        TyKind::Closure(..) => {
            for u in t.closure_upvars().unwrap_or_default() {
                data_regions(&u, out);
            }
        }
        TyKind::Ref(r, _, x) => {
            out.push(*r);
            data_regions(x, out)
        }
        TyKind::Ptr(_, x) | TyKind::Slice(x) | TyKind::Array(x, _) => data_regions(x, out),
        TyKind::Tuple(xs) => {
            for x in xs.iter() {
                data_regions(x, out);
            }
        }
        TyKind::Adt(_, ss) | TyKind::Projection(_, ss, _) | TyKind::Opaque(_, _, ss) => {
            for a in ss.iter() {
                match a {
                    GenericArg::Ty(x) => data_regions(x, out),
                    GenericArg::Region(r) => out.push(*r),
                    _ => {}
                }
            }
        }
        _ => crate::collect::collect_regions(t, out),
    }
}

/// match_params と同じだが、型引数に当たったすべての型を集める
fn match_params_all(pat: &Ty, act: &Ty, out: &mut HashMap<u32, Vec<Ty>>) {
    match (pat.kind(), act.kind()) {
        (TyKind::Param(i, _), _) => out.entry(*i).or_default().push(act.clone()),
        (TyKind::Ref(_, _, a), TyKind::Ref(_, _, b)) | (TyKind::Ptr(_, a), TyKind::Ptr(_, b)) | (TyKind::Slice(a), TyKind::Slice(b)) | (TyKind::Array(a, _), TyKind::Array(b, _)) => {
            match_params_all(a, b, out)
        }
        (TyKind::Tuple(a), TyKind::Tuple(b)) => {
            for (x, y) in a.iter().zip(b.iter()) {
                match_params_all(x, y, out);
            }
        }
        (TyKind::Adt(da, sa), TyKind::Adt(db, sb)) if da == db => {
            for (x, y) in sa.iter().zip(sb.iter()) {
                if let (GenericArg::Ty(x), GenericArg::Ty(y)) = (x, y) {
                    match_params_all(x, y, out);
                }
            }
        }
        _ => {}
    }
}

/// 同じ形の2つの型の、対応する位置の領域の組
fn pair_regions(a: &Ty, b: &Ty, out: &mut Vec<(Region, Region)>) {
    match (a.kind(), b.kind()) {
        (TyKind::Ref(r1, _, x), TyKind::Ref(r2, _, y)) => {
            out.push((*r1, *r2));
            pair_regions(x, y, out)
        }
        (TyKind::Ptr(_, x), TyKind::Ptr(_, y)) | (TyKind::Slice(x), TyKind::Slice(y)) | (TyKind::Array(x, _), TyKind::Array(y, _)) => pair_regions(x, y, out),
        (TyKind::Tuple(x), TyKind::Tuple(y)) => {
            for (p, q) in x.iter().zip(y.iter()) {
                pair_regions(p, q, out);
            }
        }
        (TyKind::Adt(da, sa), TyKind::Adt(db, sb)) if da == db => {
            for (p, q) in sa.iter().zip(sb.iter()) {
                match (p, q) {
                    (GenericArg::Ty(p), GenericArg::Ty(q)) => pair_regions(p, q, out),
                    (GenericArg::Region(p), GenericArg::Region(q)) => out.push((*p, *q)),
                    _ => {}
                }
            }
        }
        (TyKind::Dyn(_, sa, ..), TyKind::Dyn(_, sb, ..)) => {
            for (p, q) in sa.iter().zip(sb.iter()) {
                if let (GenericArg::Ty(p), GenericArg::Ty(q)) = (p, q) {
                    pair_regions(p, q, out);
                }
            }
        }
        _ => {}
    }
}

fn match_params(pat: &Ty, act: &Ty, out: &mut HashMap<u32, Ty>) {
    match (pat.kind(), act.kind()) {
        (TyKind::Param(i, _), _) => {
            out.entry(*i).or_insert_with(|| act.clone());
        }
        (TyKind::Ref(_, _, a), TyKind::Ref(_, _, b)) | (TyKind::Ptr(_, a), TyKind::Ptr(_, b)) | (TyKind::Slice(a), TyKind::Slice(b)) | (TyKind::Array(a, _), TyKind::Array(b, _)) => {
            match_params(a, b, out)
        }
        (TyKind::Tuple(a), TyKind::Tuple(b)) => {
            for (x, y) in a.iter().zip(b.iter()) {
                match_params(x, y, out);
            }
        }
        (TyKind::Adt(da, sa), TyKind::Adt(db, sb)) if da == db => {
            for (x, y) in sa.iter().zip(sb.iter()) {
                if let (GenericArg::Ty(x), GenericArg::Ty(y)) = (x, y) {
                    match_params(x, y, out);
                }
            }
        }
        _ => {}
    }
}
