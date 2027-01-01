//! コンパイラ全体の文脈（定義表・シグネチャ・各段階の結果）

use crate::ty::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tsr_diag::{Diagnostic, Diags, SourceMap, Span};
use tsr_syntax::ast;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefKind {
    Mod,
    Struct,
    Enum,
    Variant,
    Trait,
    Impl,
    Fn,
    AssocFn,
    AssocTy,
    TypeAlias,
    Const,
    /// `static` / `static mut`（DefAst::Const を共有する）
    Static,
}

#[derive(Clone, Debug)]
pub enum DefAst {
    None,
    Fn(Rc<ast::FnDecl>),
    Struct(Rc<ast::StructDef>),
    Enum(Rc<ast::EnumDef>),
    Trait(Rc<ast::TraitDef>),
    Impl(Rc<ast::ImplDef>),
    TypeAlias(Rc<ast::TypeAlias>),
    Const(Rc<ast::ConstDef>),
}

#[derive(Clone, Debug)]
pub struct Def {
    pub kind: DefKind,
    pub name: String,
    pub span: Span,
    /// impl・trait・enum など直接の親
    pub parent: Option<DefId>,
    /// 名前解決に使うモジュール
    pub module: DefId,
    pub is_pub: bool,
    /// `pub(package)`：is_pub でも、別のパッケージからは使えない（§3.8）
    pub pkg_only: bool,
    pub ast: DefAst,
    pub attrs: Vec<ast::Attr>,
    pub package: u32,
    pub doc: String,
}

impl Def {
    pub fn has_attr(&self, n: &str) -> bool {
        self.attrs.iter().any(|a| a.name.name == n)
    }
    pub fn attr(&self, n: &str) -> Option<&ast::Attr> {
        self.attrs.iter().find(|a| a.name.name == n)
    }
    /// `@name(整数)` の値
    pub fn attr_int(&self, n: &str) -> Option<u128> {
        self.attr(n)?.args.iter().find_map(|a| if let ast::AttrArg::Int(v, _) = a { Some(*v) } else { None })
    }
    /// `@name("文字列")` の値
    pub fn attr_str(&self, n: &str) -> Option<String> {
        self.attr(n)?.args.iter().find_map(|a| if let ast::AttrArg::Str(v, _) = a { Some(v.clone()) } else { None })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrimTy {
    Int(IntTy),
    Float(FloatTy),
    Bool,
    Char,
    Str,
}

impl PrimTy {
    pub fn from_name(s: &str) -> Option<PrimTy> {
        if let Some(i) = IntTy::from_name(s) {
            return Some(PrimTy::Int(i));
        }
        Some(match s {
            "f32" => PrimTy::Float(FloatTy::F32),
            "f64" => PrimTy::Float(FloatTy::F64),
            "bool" => PrimTy::Bool,
            "char" => PrimTy::Char,
            "str" => PrimTy::Str,
            _ => return None,
        })
    }
    pub fn to_ty(self) -> Ty {
        Ty::new(match self {
            PrimTy::Int(i) => TyKind::Int(i),
            PrimTy::Float(f) => TyKind::Float(f),
            PrimTy::Bool => TyKind::Bool,
            PrimTy::Char => TyKind::Char,
            PrimTy::Str => TyKind::Str,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Res {
    Def(DefId),
    Prim(PrimTy),
    Err,
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub res: Res,
    pub is_pub: bool,
    /// `pub(package)` の名前（同じパッケージのモジュールからだけ見える）
    pub pkg_only: bool,
    pub span: Span,
}

#[derive(Clone, Debug, Default)]
pub struct ModData {
    pub parent: Option<DefId>,
    pub types: HashMap<String, Binding>,
    pub values: HashMap<String, Binding>,
    pub uses: Vec<(Rc<ast::UseDecl>, bool, bool)>,
    pub globs: Vec<(DefId, bool, bool)>,
    pub package: u32,
    pub path: Vec<String>,
    pub file: u32,
    /// 利用者のモジュールが use で参照するモジュール（循環検出用）
    pub use_deps: Vec<(DefId, Span)>,
    /// 関数本体のブロックに書いた項目の置き場（§3.1）。見つからない名前は親のスコープで探す
    pub block: bool,
}

/// 標準ライブラリの層（§12.2 `package.std`、§13.1）。core ＜ alloc ＜ full
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum StdLayer {
    /// OS とヒープを使わない
    Core,
    /// ヒープを使うが OS を使わない
    Alloc,
    #[default]
    Full,
}

impl StdLayer {
    pub fn parse(s: &str) -> Option<StdLayer> {
        match s {
            "core" => Some(StdLayer::Core),
            "alloc" => Some(StdLayer::Alloc),
            "full" => Some(StdLayer::Full),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            StdLayer::Core => "core",
            StdLayer::Alloc => "alloc",
            StdLayer::Full => "full",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub root: DefId,
    pub is_std: bool,
    /// マニフェストの `package.std`
    pub layer: StdLayer,
    /// 循環インポートの検査やunsafe監査の対象か
    pub is_user: bool,
}

// ---------------- signatures ----------------

#[derive(Clone, Debug, PartialEq)]
pub enum GenericParamKind {
    Type,
    Lifetime,
    Const(Ty),
}

#[derive(Clone, Debug)]
pub struct GenericParamDef {
    pub name: String,
    pub index: u32,
    pub kind: GenericParamKind,
    pub span: Span,
    /// 省略されたライフタイムを補った仮の引数
    pub synthetic: bool,
    /// 非公開関数の戻り値の領域を本体から推論する（詳細設計 7.5）
    pub infer_from_body: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Generics {
    pub parent: Option<DefId>,
    pub parent_count: usize,
    pub params: Vec<GenericParamDef>,
    pub has_self: bool,
}

impl Generics {
    pub fn count(&self) -> usize {
        self.parent_count + self.params.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TraitRef {
    pub def: DefId,
    /// [0] は Self 型
    pub substs: Substs,
}

impl TraitRef {
    pub fn self_ty(&self) -> Ty {
        self.substs[0].ty()
    }
}

#[derive(Clone, Debug)]
pub enum Predicate {
    Trait(TraitRef),
    /// 関連型の束縛：`<T as Trait>.Item == ty`（`T: Iterator[Item = ty]`）
    Projection(TraitRef, DefId, Ty),
    /// 'a: 'b
    Outlives(Region, Region),
    /// T: 'a（T の中の参照はすべて 'a より長く生きる。`F: 'static` など）
    TypeOutlives(Ty, Region),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfKind {
    Value,
    Ref,
    RefMut,
    /// `self: Box[Self]`（§3.2.1）
    Box,
}

/// 戻り値の位置の `impl Trait`（§8.13）の境界。Self は恒等代入の `Opaque(関数, 番号, …)`
#[derive(Clone, Debug)]
pub struct OpaqueDef {
    pub preds: Vec<Predicate>,
    pub span: Span,
}

#[derive(Clone, Debug)]

pub struct FnSig {
    pub inputs: Vec<Ty>,
    pub output: Ty,
    pub is_unsafe: bool,
    pub abi_c: bool,
    pub variadic: bool,
    pub self_kind: Option<SelfKind>,
    pub has_body: bool,
    pub is_intrinsic: bool,
    pub must_use: bool,
    /// パニックの位置として呼出し元の位置を報告する（隠れ引数で受け取る）
    pub track_caller: bool,
    /// 呼出し元の位置を隠れ引数で受け取る（呼出し規約）。track_caller の関数と、実装のどれかが @track_caller の
    /// トレイトのメソッドとそのすべての実装（トレイトのメソッドとして呼ぶ側が実装を知らなくても引数をそろえる）
    pub loc_param: bool,
    /// 引数の型注釈の位置（self を含む。診断で宣言を指すのに使う）
    pub input_spans: Vec<Span>,
    /// 戻り値の型注釈の位置
    pub output_span: Option<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtorKind {
    Unit,
    Tuple,
    Named,
}

#[derive(Clone, Debug)]
pub struct FieldDef {
    pub name: String,
    pub ty: Ty,
    pub is_pub: bool,
    /// `pub(package)` のフィールド
    pub pkg_only: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub def: DefId,
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub ctor: CtorKind,
}

#[derive(Clone, Debug)]
pub struct AdtDef {
    pub def: DefId,
    pub is_enum: bool,
    /// 共用体（§3.4a）：フィールドはすべて同じ場所（オフセット 0）に置く
    pub is_union: bool,
    /// 判別値を明示した列挙型（§3.4.1）の各バリアントの値。明示がなければ None（値はバリアントの番号）
    pub discrs: Option<Vec<i64>>,
    pub variants: Vec<VariantDef>,
    pub repr_c: bool,
}

impl Tcx {
    /// 大きさが実行時に決まる型（§4.9）：`str`・`[]T`・`dyn Trait` と、ただ1つのフィールドがそれらである構造体
    /// （`struct Path { inner: str }`）。それへの参照・ポインタは長さ（メタデータ）を伴う太いポインタになる
    pub fn is_unsized(&self, t: &Ty) -> bool {
        if t.is_unsized() {
            return true;
        }
        if let TyKind::Adt(d, s) = t.kind() {
            if self.def(*d).kind != DefKind::Struct {
                return false;
            }
            let a = self.adt(*d);
            if a.is_enum || a.is_union || a.variants.len() != 1 || a.variants[0].fields.len() != 1 {
                return false;
            }
            let ft = crate::ty::subst(&a.variants[0].fields[0].ty, s);
            return ft.is_unsized();
        }
        false
    }

    /// 型の識別子（§13.10a）：単相化した型（ライフタイムは消去）の正規の表記の 128 ビットの FNV-1a ハッシュ。
    /// 表記は定義の番号を含むので、名前が同じ別の型は別の値になる
    pub fn type_id_of(&self, t: &Ty) -> u128 {
        let t = self.normalize_concrete(&crate::ty::erase_regions(t));
        let key = format!("{:?}", t);
        let mut h: u128 = 0x6c62272e07bb014262b821756295c58d;
        for b in key.as_bytes() {
            h ^= *b as u128;
            h = h.wrapping_mul(0x0000000001000000000000000000013B);
        }
        h
    }
}

impl AdtDef {
    /// バリアント v のタグに書く値（判別値の明示がなければ番号）
    pub fn discr_value(&self, v: u32) -> i64 {
        match &self.discrs {
            Some(ds) => ds[v as usize],
            None => v as i64,
        }
    }
    /// 判別値に負の値があるか（タグを符号付きで読む）
    pub fn discr_signed(&self) -> bool {
        self.discrs.as_ref().is_some_and(|ds| ds.iter().any(|x| *x < 0))
    }
    pub fn non_enum_variant(&self) -> &VariantDef {
        &self.variants[0]
    }
    pub fn variant_index(&self, def: DefId) -> Option<usize> {
        self.variants.iter().position(|v| v.def == def)
    }
}

#[derive(Clone, Debug, Default)]
pub struct TraitData {
    pub methods: Vec<(String, DefId)>,
    pub assoc_tys: Vec<(String, DefId)>,
    /// 関連定数（§8.4.1）
    pub consts: Vec<(String, DefId)>,
    pub supertraits: Vec<TraitRef>,
    pub is_marker_builtin: bool,
    /// `unsafe trait`：実装には `unsafe impl` が必要
    pub is_unsafe: bool,
}

#[derive(Clone, Debug)]
pub struct ImplData {
    pub trait_ref: Option<TraitRef>,
    pub self_ty: Ty,
    pub items: HashMap<String, DefId>,
    pub assoc_tys: HashMap<String, Ty>,
    pub span: Span,
    /// `unsafe impl`
    pub is_unsafe: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SimpleTy {
    Adt(DefId),
    Int(IntTy),
    Float(FloatTy),
    Bool,
    Char,
    Str,
    Slice,
    Array,
    Ref,
    Ptr,
    Tuple,
    Never,
    FnPtr,
    Dyn(DefId),
}

pub fn simplify_ty(t: &Ty) -> Option<SimpleTy> {
    Some(match t.kind() {
        TyKind::Adt(d, _) => SimpleTy::Adt(*d),
        TyKind::Int(i) => SimpleTy::Int(*i),
        TyKind::Float(f) => SimpleTy::Float(*f),
        TyKind::Bool => SimpleTy::Bool,
        TyKind::Char => SimpleTy::Char,
        TyKind::Str => SimpleTy::Str,
        TyKind::Slice(_) => SimpleTy::Slice,
        TyKind::Array(..) => SimpleTy::Array,
        TyKind::Ref(..) => SimpleTy::Ref,
        TyKind::Ptr(..) => SimpleTy::Ptr,
        TyKind::Tuple(_) => SimpleTy::Tuple,
        TyKind::Never => SimpleTy::Never,
        TyKind::FnPtr(_) => SimpleTy::FnPtr,
        TyKind::Dyn(d, ..) => SimpleTy::Dyn(*d),
        _ => return None,
    })
}

#[derive(Default)]
pub struct Options {
    pub overflow_checks: bool,
    pub release: bool,
    /// debug_assert・debug_assert_eq・debug_assert_ne を検査するか、`@cfg(debug_assertions)` が真か（§13.3a。
    /// 既定はデバッグビルドで真、リリースビルドで偽。`[profile.*] debug-assertions` で変える）
    pub debug_assertions: bool,
    pub comptime_max_steps: u64,
    pub comptime_max_memory: u64,
    pub comptime_max_depth: u32,
    pub test_mode: bool,
    /// フリースタンディング（std = "core"）：OS・ヒープなし。@panic_handler を使い、alloc/std 層を禁止する（LR-01、LR-07）
    pub freestanding: bool,
    /// std = "core" のパッケージ（alloc・std 層の使用を E5010 で拒否する）。
    /// フリースタンディングでも std = "alloc" / "full" なら、ランタイムの関数（malloc・tsr_write など）は利用者が別のパッケージで用意する
    pub core_only: bool,
    /// 出力の対象（"x86_64-unknown-none-elf" など）。空なら Linux x86_64
    pub target_triple: String,
    /// 増分コンパイルのキャッシュを置くディレクトリ（§15.4.1。None ならフロントエンドの結果を覚えない）
    pub incr_dir: Option<std::path::PathBuf>,
    /// 段階ごとの時間を表示する（`--timings`）
    pub timings: bool,
    /// マニフェストの `[profile.*] debug`（None なら、デバッグビルドだけデバッグ情報を出す）
    pub debug_override: Option<bool>,
}

impl Options {
    /// デバッグ情報を出すか（§15.4.3。Windows 向けは CodeView）。環境変数 TSR_DEBUGINFO=0 で止める。UEFI 向けには出さない
    pub fn debuginfo(&self) -> bool {
        !self.target_triple.contains("unknown-windows")
            && self.debug_override.unwrap_or(!self.release)
            && std::env::var("TSR_DEBUGINFO").map(|v| v != "0").unwrap_or(true)
    }
}

pub struct Tcx {
    pub sm: SourceMap,
    pub diags: Diags,
    pub opts: Options,
    pub defs: Vec<Def>,
    pub mods: HashMap<DefId, ModData>,
    /// 項目を含むブロック（の範囲）→ その項目を置いたブロックのモジュール
    pub block_mods: HashMap<Span, DefId>,
    pub enum_ns: HashMap<DefId, HashMap<String, DefId>>,
    pub packages: Vec<Package>,
    pub roots: HashMap<String, DefId>,
    pub prelude: Option<DefId>,
    pub lang: HashMap<String, DefId>,
    pub generics: HashMap<DefId, Generics>,
    pub predicates: HashMap<DefId, Vec<Predicate>>,
    pub fn_sigs: HashMap<DefId, FnSig>,
    /// 宣言には @track_caller がないが、実装のどれかに付いているトレイトのメソッド（FnSig.loc_param）
    pub loc_trait_methods: std::collections::HashSet<DefId>,
    /// 戻り値の位置の `impl Trait`：(関数, 番号) → 境界（§8.13）
    pub opaques: HashMap<(DefId, u32), OpaqueDef>,
    /// トレイトの関連型の境界 `type IntoIter: Iterator[Item = Self.Item]`：関連型 → 述語
    /// （主語は `Self.IntoIter` の射影、トレイトの代入は恒等。§8.4）
    pub assoc_bounds: HashMap<DefId, Vec<Predicate>>,
    pub adts: HashMap<DefId, Rc<AdtDef>>,
    pub traits: HashMap<DefId, TraitData>,
    pub impls: HashMap<DefId, ImplData>,
    pub trait_impls: HashMap<DefId, Vec<DefId>>,
    pub inherent_impls: HashMap<SimpleTy, Vec<DefId>>,
    /// 特殊化：impl → それが特殊化する直近の impl（§8.6.1）
    pub spec_parent: HashMap<DefId, DefId>,
    pub alias_tys: HashMap<DefId, Ty>,
    pub const_tys: HashMap<DefId, Ty>,
    pub hir: HashMap<DefId, Rc<crate::hir::Body>>,
    pub typeck: HashMap<DefId, Rc<crate::typeck::TypeckResults>>,
    pub mir: HashMap<DefId, Rc<crate::mir::Body>>,
    /// クロージャ・comptime ブロックの本体（定義元関数, 式番号）
    pub mir_sub: HashMap<(DefId, u32), Rc<crate::mir::Body>>,
    /// 非公開関数の推論されたライフタイム関係（戻り値の領域 → 紐づく引数の領域）
    pub inferred_outlives: RefCell<HashMap<DefId, Vec<(u32, u32)>>>,
    /// クロージャのシグネチャ（定義元関数, 式番号）。型検査中は推論変数を含みうる
    pub closure_sigs: RefCell<HashMap<(DefId, u32), ClosureSig>>,
    /// 単相化した本体（クロージャ呼出しを具体的な呼出しに置き換えたもの）
    pub mono_bodies: RefCell<HashMap<crate::mono::Instance, Rc<crate::mir::Body>>>,
    pub const_values: RefCell<HashMap<(DefId, Substs), Result<crate::interp::ConstValue, ()>>>,
    /// 長さに使う関連定数 `A.N` の値（長さの式）の表（§8.4.1）
    pub assoc_len_cache: RefCell<HashMap<(DefId, Substs), Option<Const>>>,
    pub comptime_blocks: RefCell<HashMap<(DefId, u32, Substs), Result<crate::interp::ConstValue, ()>>>,
    /// 関数ごとの unsafe ブロックの位置（tsr audit）
    pub unsafe_sites: RefCell<Vec<(DefId, Span)>>,
    /// dyn 型に使ったトレイト（シグネチャの収集が終わってからオブジェクト安全性を検査する）
    pub dyn_checks: RefCell<Vec<(DefId, Span)>>,
    /// 名前解決の前に集めた `dyn A + B` の境界と、それを書いたモジュール
    pub dyn_pending: Vec<(DefId, Vec<ast::Path>)>,
    /// `dyn A + B` の合成トレイト：主トレイトの並び（DefId の昇順）→ (合成トレイト, その包括実装)（§8.10）
    pub dyn_synth: HashMap<Vec<DefId>, (DefId, DefId)>,
    pub sigs_done: std::cell::Cell<bool>,
    pub test_fns: Vec<DefId>,
    pub empty_generics: Generics,
    /// 定義の安定な番号（stable_ids）
    pub stable_ids: RefCell<Option<Rc<Vec<[u8; 16]>>>>,
    /// 増分コンパイルの本体の外の指紋（frontcache）
    pub outline: RefCell<Option<Rc<crate::frontcache::Outline>>>,
}

impl Tcx {
    pub fn new(sm: SourceMap, opts: Options) -> Tcx {
        Tcx {
            sm,
            diags: Diags::default(),
            opts,
            defs: vec![],
            mods: HashMap::new(),
            block_mods: HashMap::new(),
            stable_ids: RefCell::new(None),
            outline: RefCell::new(None),
            enum_ns: HashMap::new(),
            packages: vec![],
            roots: HashMap::new(),
            prelude: None,
            lang: HashMap::new(),
            generics: HashMap::new(),
            predicates: HashMap::new(),
            fn_sigs: HashMap::new(),
            loc_trait_methods: Default::default(),
            opaques: HashMap::new(),
            assoc_bounds: HashMap::new(),
            adts: HashMap::new(),
            traits: HashMap::new(),
            impls: HashMap::new(),
            trait_impls: HashMap::new(),
            inherent_impls: HashMap::new(),
            spec_parent: HashMap::new(),
            alias_tys: HashMap::new(),
            const_tys: HashMap::new(),
            hir: HashMap::new(),
            typeck: HashMap::new(),
            mir: HashMap::new(),
            mir_sub: HashMap::new(),
            inferred_outlives: RefCell::new(HashMap::new()),
            closure_sigs: RefCell::new(HashMap::new()),
            mono_bodies: RefCell::new(HashMap::new()),
            const_values: RefCell::new(HashMap::new()),
            assoc_len_cache: RefCell::new(HashMap::new()),
            comptime_blocks: RefCell::new(HashMap::new()),
            unsafe_sites: RefCell::new(vec![]),
            dyn_checks: RefCell::new(vec![]),
            dyn_pending: vec![],
            dyn_synth: HashMap::new(),
            sigs_done: std::cell::Cell::new(false),
            test_fns: vec![],
            empty_generics: Generics::default(),
        }
    }

    pub fn def(&self, d: DefId) -> &Def {
        &self.defs[d.0 as usize]
    }
    pub fn add_def(&mut self, def: Def) -> DefId {
        self.defs.push(def);
        DefId((self.defs.len() - 1) as u32)
    }
    pub fn emit(&self, d: Diagnostic) {
        self.diags.emit(d);
    }
    pub fn lang(&self, name: &str) -> Option<DefId> {
        self.lang.get(name).copied()
    }
    pub fn lang_item(&self, name: &str) -> DefId {
        match self.lang.get(name) {
            Some(d) => *d,
            None => panic!("lang item `{}` missing from the standard library", name),
        }
    }
    pub fn is_lang(&self, d: DefId, name: &str) -> bool {
        self.lang.get(name) == Some(&d)
    }

    /// 利用者向けの完全な名前（例 Option、std.fmt.Formatter は Formatter）
    pub fn def_name(&self, d: DefId) -> String {
        let def = self.def(d);
        match def.kind {
            DefKind::Variant => {
                let p = def.parent.map(|p| self.def(p).name.clone()).unwrap_or_default();
                format!("{}.{}", p, def.name)
            }
            DefKind::AssocFn => {
                let p = def.parent.map(|p| self.container_name(p)).unwrap_or_default();
                format!("{}.{}", p, def.name)
            }
            _ => def.name.clone(),
        }
    }
    fn container_name(&self, p: DefId) -> String {
        match self.def(p).kind {
            DefKind::Impl => {
                let i = &self.impls[&p];
                self.ty_str(&i.self_ty)
            }
            _ => self.def(p).name.clone(),
        }
    }
    /// static 項目の記号名（`@export` なら名前そのもの）
    pub fn static_sym(&self, d: DefId) -> String {
        let def = self.def(d);
        if def.has_attr("export") {
            def.name.clone()
        } else {
            format!("_T{}$s{}", self.def_path(d), d.0)
        }
    }
    /// 定義の安定な番号（128 ビット）：DefId は定義を集めた順に振るので、前に関数を足すと後ろの番号がずれる。
    /// 増分コンパイル（§15.4.1）と記号名は、代わりにこの番号を使う。材料は、モジュールならパッケージ名と
    /// パス、ほかは親（impl・trait・enum。なければモジュール）の番号・種類・名前と、同じ親の中で種類と名前が
    /// 同じ定義のうち何番目か
    pub fn stable_ids(&self) -> Rc<Vec<[u8; 16]>> {
        if let Some(v) = self.stable_ids.borrow().as_ref() {
            if v.len() == self.defs.len() {
                return v.clone();
            }
        }
        use sha2::{Digest, Sha256};
        let n = self.defs.len();
        let scope = |i: usize| -> Option<usize> {
            let def = &self.defs[i];
            if def.kind == DefKind::Mod && self.mods.contains_key(&DefId(i as u32)) {
                return None;
            }
            match def.parent {
                Some(p) => Some(p.0 as usize),
                None if def.module.0 as usize != i => Some(def.module.0 as usize),
                None => None,
            }
        };
        let mut nth = vec![0u32; n];
        let mut seen: HashMap<(Option<usize>, u8, &str), u32> = HashMap::new();
        for (i, def) in self.defs.iter().enumerate() {
            let c = seen.entry((scope(i), def.kind as u8, def.name.as_str())).or_insert(0);
            nth[i] = *c;
            *c += 1;
        }
        let mut out: Vec<Option<[u8; 16]>> = vec![None; n];
        fn go(tcx: &Tcx, i: usize, scope: &dyn Fn(usize) -> Option<usize>, nth: &[u32], out: &mut Vec<Option<[u8; 16]>>, depth: u32) -> [u8; 16] {
            if let Some(h) = out[i] {
                return h;
            }
            let def = &tcx.defs[i];
            let mut h = Sha256::new();
            match scope(i) {
                Some(s) if depth < 64 && s < out.len() => h.update(go(tcx, s, scope, nth, out, depth + 1)),
                _ => {
                    let pkg = tcx.packages.get(def.package as usize).map(|p| p.name.as_str()).unwrap_or("");
                    h.update(format!("root {} {:?};", pkg, tcx.mods.get(&DefId(i as u32)).map(|m| &m.path)).as_bytes());
                }
            }
            h.update(format!("{} {} {}", def.kind as u8, def.name, nth[i]).as_bytes());
            let d: [u8; 32] = h.finalize().into();
            let r: [u8; 16] = d[..16].try_into().unwrap();
            out[i] = Some(r);
            r
        }
        for i in 0..n {
            go(self, i, &scope, &nth, &mut out, 0);
        }
        let v = Rc::new(out.into_iter().map(|x| x.unwrap()).collect::<Vec<_>>());
        *self.stable_ids.borrow_mut() = Some(v.clone());
        v
    }

    /// 位置の文字列（`ファイル:行:列`。panic の位置などに使う）
    pub fn loc_str(&self, span: Span) -> String {
        if span.is_dummy() {
            return "<unknown>".into();
        }
        let f = self.sm.file(span.file);
        let (l, c) = f.line_col(span.lo);
        format!("{}:{}:{}", f.loc_path, l, c)
    }

    pub fn def_path(&self, d: DefId) -> String {
        let def = self.def(d);
        let m = &self.mods[&def.module];
        let mut p = m.path.join(".");
        if def.kind != DefKind::Mod {
            if !p.is_empty() {
                p.push('.');
            }
            p.push_str(&self.def_name(d));
        }
        p
    }
    pub fn ty_str(&self, t: &Ty) -> String {
        let f = |d: DefId| self.def_name(d);
        let lits = |d: DefId, i: usize, v: u64| self.const_param_ty(d, i).and_then(|ty| crate::ty::const_lit(&ty, v));
        let op = |d: DefId, i: u32, s: &Substs| self.opaque_str(d, i, s);
        let own = |a: DefId| {
            let parent = self.def(a).parent.map(|p| self.all_generic_params(p).len()).unwrap_or(0);
            self.all_generic_params(a).len().saturating_sub(parent)
        };
        let da = |d: DefId, s: &Substs| (self.dyn_own_count(d), self.dyn_assoc_list(&Ty::error(), d, s).into_iter().map(|(_, _, n)| n).collect());
        format!("{}", TyDisplay { ty: t, names: &f, lits: &lits, opaque: &op, assoc_own: &own, dyn_assoc: &da })
    }

    /// 不透明な型の表示：`impl Iterator[Item = i32] + Send`
    pub fn opaque_str(&self, d: DefId, i: u32, s: &Substs) -> String {
        let Some(od) = self.opaques.get(&(d, i)) else { return "impl ?".into() };
        let mut parts: Vec<String> = vec![];
        let mut traits: Vec<(DefId, String, Vec<String>)> = vec![];
        for p in &od.preds {
            match p {
                Predicate::Trait(tr) => {
                    let tr = TraitRef { def: tr.def, substs: subst_substs(&tr.substs, s) };
                    let name = self.def_name(tr.def);
                    let fn_sugar = matches!(name.as_str(), "Fn" | "FnMut" | "FnOnce");
                    let args: Vec<String> = tr.substs[1..]
                        .iter()
                        .filter_map(|a| match a {
                            GenericArg::Ty(t) => Some(self.ty_str(t)),
                            GenericArg::Const(c) => Some(format!("{:?}", c)),
                            GenericArg::Region(_) => None,
                        })
                        .collect();
                    let text = if fn_sugar && tr.substs.len() == 3 {
                        let (GenericArg::Ty(a), GenericArg::Ty(r)) = (&tr.substs[1], &tr.substs[2]) else { unreachable!() };
                        let a = match a.kind() {
                            TyKind::Tuple(v) => v.iter().map(|x| self.ty_str(x)).collect::<Vec<_>>().join(", "),
                            _ => self.ty_str(a),
                        };
                        if r.is_unit() { format!("{}({})", name, a) } else { format!("{}({}) -> {}", name, a, self.ty_str(r)) }
                    } else if args.is_empty() {
                        name.clone()
                    } else {
                        format!("{}[{}]", name, args.join(", "))
                    };
                    traits.push((tr.def, text, vec![]));
                }
                Predicate::Projection(tr, a, t) => {
                    if let Some(x) = traits.iter_mut().rev().find(|x| x.0 == tr.def) {
                        x.2.push(format!("{} = {}", self.def(*a).name, self.ty_str(&subst(t, s))));
                    } else {
                        traits.push((tr.def, self.def_name(tr.def), vec![format!("{} = {}", self.def(*a).name, self.ty_str(&subst(t, s)))]));
                    }
                }
                _ => {}
            }
        }
        for (_, mut text, binds) in traits {
            if !binds.is_empty() {
                if text.ends_with(']') {
                    text.pop();
                    text.push_str(&format!(", {}]", binds.join(", ")));
                } else {
                    text.push_str(&format!("[{}]", binds.join(", ")));
                }
            }
            parts.push(text);
        }
        format!("impl {}", parts.join(" + "))
    }

    /// 定義 d の引数リストの i 番目（親の引数を含む）が値引数なら、その型
    pub fn const_param_ty(&self, d: DefId, i: usize) -> Option<Ty> {
        let mut cur = Some(d);
        while let Some(c) = cur {
            let g = self.generics.get(&c)?;
            if let Some(p) = g.params.iter().find(|p| p.index as usize == i) {
                return match &p.kind {
                    GenericParamKind::Const(ty) => Some(ty.clone()),
                    _ => None,
                };
            }
            cur = g.parent;
        }
        None
    }

    pub fn generics_of(&self, d: DefId) -> &Generics {
        self.generics.get(&d).unwrap_or(&self.empty_generics)
    }
    /// 定義自身の引数をすべて Param / Early にした恒等代入
    /// トレイトの引数の数（Self を含む）。ジェネリックな関連型の射影の引数から、トレイトの引数を切り出すのに使う（§8.4.2）
    pub fn trait_param_count(&self, tr: DefId) -> usize {
        self.all_generic_params(tr).len()
    }

    pub fn identity_substs(&self, d: DefId) -> Substs {
        let mut out = vec![];
        self.push_identity(d, &mut out);
        out.into()
    }
    fn push_identity(&self, d: DefId, out: &mut Vec<GenericArg>) {
        let g = self.generics_of(d).clone();
        if let Some(p) = g.parent {
            self.push_identity(p, out);
        }
        for p in &g.params {
            out.push(match &p.kind {
                GenericParamKind::Type => GenericArg::Ty(Ty::new(TyKind::Param(p.index, p.name.as_str().into()))),
                GenericParamKind::Lifetime => GenericArg::Region(Region::Early(p.index)),
                GenericParamKind::Const(_) => GenericArg::Const(Const::Param(p.index, p.name.as_str().into())),
            });
        }
    }
    /// 代入列が定義のジェネリクスより短い場合（メソッド自身の省略ライフタイムなど）に補う
    pub fn complete_substs(&self, d: DefId, s: &Substs) -> Substs {
        let params = self.all_generic_params(d);
        if s.len() >= params.len() {
            return s.clone();
        }
        let mut v = s.to_vec();
        for p in &params[s.len()..] {
            v.push(match p.kind {
                GenericParamKind::Lifetime => GenericArg::Region(Region::Erased),
                GenericParamKind::Type => GenericArg::Ty(Ty::error()),
                GenericParamKind::Const(_) => GenericArg::Const(Const::Error),
            });
        }
        v.into()
    }
    pub fn all_generic_params(&self, d: DefId) -> Vec<GenericParamDef> {
        let mut out = vec![];
        let g = self.generics_of(d);
        if let Some(p) = g.parent {
            out.extend(self.all_generic_params(p));
        }
        out.extend(g.params.iter().cloned());
        out
    }
    /// 親を含む全ての述語
    pub fn all_predicates(&self, d: DefId) -> Vec<Predicate> {
        let mut out = vec![];
        if let Some(p) = self.generics_of(d).parent {
            out.extend(self.all_predicates(p));
        }
        if let Some(v) = self.predicates.get(&d) {
            out.extend(v.iter().cloned());
        }
        out
    }
    pub fn adt(&self, d: DefId) -> Rc<AdtDef> {
        self.adts[&d].clone()
    }
    pub fn fn_sig(&self, d: DefId) -> &FnSig {
        &self.fn_sigs[&d]
    }
    pub fn trait_of_method(&self, d: DefId) -> Option<DefId> {
        let def = self.def(d);
        if def.kind == DefKind::AssocFn {
            let p = def.parent?;
            if self.def(p).kind == DefKind::Trait {
                return Some(p);
            }
        }
        None
    }
    /// ビルド対象（最後に読み込んだ利用者パッケージ）の定義か
    pub fn is_root_def(&self, d: DefId) -> bool {
        let p = self.def(d).package as usize;
        self.packages.iter().rposition(|x| x.is_user) == Some(p)
    }
    pub fn is_user_def(&self, d: DefId) -> bool {
        let p = self.def(d).package;
        self.packages.get(p as usize).map(|p| p.is_user).unwrap_or(false)
    }
    /// 可視性 (is_pub, pkg_only) の名前を、owner_mod で定義されたものとしてモジュール from から使えるか（§3.8）。
    /// 非公開は定義したモジュールとその子孫から、`pub(package)` は同じパッケージから、`pub` はどこからでも使える
    pub fn vis_allows(&self, is_pub: bool, pkg_only: bool, owner_mod: DefId, from: DefId) -> bool {
        if is_pub && (!pkg_only || self.def(owner_mod).package == self.def(from).package) {
            return true;
        }
        self.module_is_descendant(from, owner_mod)
    }

    pub fn module_is_descendant(&self, m: DefId, ancestor: DefId) -> bool {
        // ブロックの項目（§3.1）の非公開は、囲む（ブロックでない）モジュールの中から見える
        let mut ancestor = ancestor;
        while let Some(md) = self.mods.get(&ancestor) {
            match md.parent {
                Some(p) if md.block => ancestor = p,
                _ => break,
            }
        }
        let mut cur = Some(m);
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            cur = self.mods.get(&c).and_then(|x| x.parent);
        }
        false
    }

    pub fn option_ty(&self, t: Ty) -> Ty {
        Ty::new(TyKind::Adt(self.lang_item("Option"), vec![GenericArg::Ty(t)].into()))
    }
    pub fn string_ty(&self) -> Ty {
        Ty::new(TyKind::Adt(self.lang_item("String"), empty_substs()))
    }
    pub fn is_result(&self, t: &Ty) -> bool {
        matches!(t.kind(), TyKind::Adt(d, _) if self.is_lang(*d, "Result"))
    }
}
