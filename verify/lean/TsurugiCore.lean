/-
N-S-01：Tsurugi の所有権（move・Box・drop）のコア計算体系の型安全性と記憶安全性。

対象は safe な Tsurugi の所有権の核で、次の文から成る小さな命令型言語（ヒープつき）：

  let x = n            lit x n
  let x = y            copy x y        （y は Copy な数）
  let x = y + z        add x y z
  let x = move y       mv x y          （y は使えなくなる）
  let x = Box::new(y)  alloc x y       （y はヒープへ move）
  let x = *y           deref x y       （y : Box<数>、中身を読む）
  let x = *move y      unbox x y       （Box を壊して中身を取り出し、箱の領域を解放）
  drop(x)              drop x T        （コンパイラが入れる drop。型 T の drop glue が箱の連なりを解放）
  s1; s2   if y == 0 { s1 } else { s2 }   while y != 0 { s }

変数の状態（生きている／move 済み・未初期化）は型検査が流れに沿って追う（typestate）。
小ステップ意味論は記憶の誤りでは進めない（未初期化・move 済みの変数を読む、解放済みの領域を読む、
二重解放）。したがって「行き詰まらない」ことが記憶安全性そのものになる。

証明したこと（公理・sorry なし。末尾の #print axioms を参照）：
- progress      ：型のついた文は skip か、必ず一歩進める
- preservation  ：一歩進んでも型と不変条件（OK）が保たれる
- soundness     ：型のついたプログラムは何歩進んでも行き詰まらない
                  ＝ use-after-move・use-after-free・二重解放・未初期化読みが起きない
- 不変条件 OK は「生きている変数はそれぞれ型どおりの値を持ち、変数ごとの所有する領域（足跡）は
  重複がなく、異なる変数の足跡は交わらない（唯一の所有者）」を含む
-/

namespace TsurugiCore

inductive Ty where
  | nat
  | box (t : Ty)
  deriving DecidableEq

inductive Val where
  | num (n : Nat)
  | ptr (l : Nat)

abbrev Heap := Nat → Option Val
abbrev Env := Nat → Option Val
abbrev Ctx := Nat → Option Ty

def upd {α : Type} (f : Nat → Option α) (x : Nat) (v : Option α) : Nat → Option α :=
  fun z => if z = x then v else f z

@[simp] theorem upd_same {α : Type} (f : Nat → Option α) (x : Nat) (v : Option α) :
    upd f x v x = v := by simp [upd]

@[simp] theorem upd_ne {α : Type} (f : Nat → Option α) (x z : Nat) (v : Option α) (h : z ≠ x) :
    upd f x v z = f z := by simp [upd, h]

/-- 値 v はヒープ H で型 T を持つ -/
def VT (H : Heap) : Val → Ty → Prop
  | .num _, .nat => True
  | .ptr l, .box t => ∃ w, H l = some w ∧ VT H w t
  | _, _ => False

/-- 値 v（型 T）が所有するヒープの領域（足跡）。drop glue が解放する領域でもある -/
def fp (H : Heap) : Val → Ty → List Nat
  | .ptr l, .box t => l :: (match H l with
      | some w => fp H w t
      | none => [])
  | _, _ => []

def freeAll (H : Heap) (ls : List Nat) : Heap := fun l => if l ∈ ls then none else H l

structure St where
  env : Env
  heap : Heap
  next : Nat

inductive Stmt where
  | skip
  | lit (x n : Nat)
  | copy (x y : Nat)
  | add (x y z : Nat)
  | mv (x y : Nat)
  | alloc (x y : Nat)
  | deref (x y : Nat)
  | unbox (x y : Nat)
  | drop (x : Nat) (T : Ty)
  | seq (s1 s2 : Stmt)
  | ifz (y : Nat) (s1 s2 : Stmt)
  | loop (y : Nat) (s : Stmt)

/-- 流れに沿った型検査：WT Γ s Γ' は「文脈 Γ で s を実行すると文脈 Γ' になる」 -/
inductive WT : Ctx → Stmt → Ctx → Prop
  | skip : WT Γ .skip Γ
  | lit : Γ x = none → WT Γ (.lit x n) (upd Γ x (some .nat))
  | copy : Γ x = none → Γ y = some .nat → WT Γ (.copy x y) (upd Γ x (some .nat))
  | add : Γ x = none → Γ y = some .nat → Γ z = some .nat →
      WT Γ (.add x y z) (upd Γ x (some .nat))
  | mv : Γ x = none → Γ y = some T → WT Γ (.mv x y) (upd (upd Γ y none) x (some T))
  | alloc : Γ x = none → Γ y = some T →
      WT Γ (.alloc x y) (upd (upd Γ y none) x (some (.box T)))
  | deref : Γ x = none → Γ y = some (.box .nat) → WT Γ (.deref x y) (upd Γ x (some .nat))
  | unbox : Γ x = none → Γ y = some (.box T) →
      WT Γ (.unbox x y) (upd (upd Γ y none) x (some T))
  | drop : Γ x = some T → WT Γ (.drop x T) (upd Γ x none)
  | seq : WT Γ s1 Γ1 → WT Γ1 s2 Γ2 → WT Γ (.seq s1 s2) Γ2
  | ifz : Γ y = some .nat → WT Γ s1 Γ' → WT Γ s2 Γ' → WT Γ (.ifz y s1 s2) Γ'
  | loop : Γ y = some .nat → WT Γ s Γ → WT Γ (.loop y s) Γ

/-- 小ステップ意味論。記憶の誤りになる操作には規則がない（その状態で行き詰まる） -/
inductive Step : Stmt → St → Stmt → St → Prop
  | lit : Step (.lit x n) σ .skip { σ with env := upd σ.env x (some (.num n)) }
  | copy : σ.env y = some (.num n) →
      Step (.copy x y) σ .skip { σ with env := upd σ.env x (some (.num n)) }
  | add : σ.env y = some (.num a) → σ.env z = some (.num b) →
      Step (.add x y z) σ .skip { σ with env := upd σ.env x (some (.num (a + b))) }
  | mv : σ.env y = some v →
      Step (.mv x y) σ .skip { σ with env := upd (upd σ.env y none) x (some v) }
  | alloc : σ.env y = some v →
      Step (.alloc x y) σ .skip
        ⟨upd (upd σ.env y none) x (some (.ptr σ.next)), upd σ.heap σ.next (some v), σ.next + 1⟩
  | deref : σ.env y = some (.ptr l) → σ.heap l = some (.num n) →
      Step (.deref x y) σ .skip { σ with env := upd σ.env x (some (.num n)) }
  | unbox : σ.env y = some (.ptr l) → σ.heap l = some w →
      Step (.unbox x y) σ .skip ⟨upd (upd σ.env y none) x (some w), upd σ.heap l none, σ.next⟩
  /-- drop は足跡のすべてが確保済みで（解放済みの領域を解放しない）、重複がない（同じ領域を
      二度解放しない）ときにだけ進める -/
  | drop : σ.env x = some v → (∀ l ∈ fp σ.heap v T, σ.heap l ≠ none) → (fp σ.heap v T).Nodup →
      Step (.drop x T) σ .skip ⟨upd σ.env x none, freeAll σ.heap (fp σ.heap v T), σ.next⟩
  | seqSkip : Step (.seq .skip s) σ s σ
  | seq : Step s1 σ s1' σ' → Step (.seq s1 s2) σ (.seq s1' s2) σ'
  | ifzT : σ.env y = some (.num 0) → Step (.ifz y s1 s2) σ s1 σ
  | ifzF : σ.env y = some (.num (n + 1)) → Step (.ifz y s1 s2) σ s2 σ
  | loop : Step (.loop y s) σ (.ifz y .skip (.seq s (.loop y s))) σ

/-- 変数 x が所有する領域 -/
def own (Γ : Ctx) (E : Env) (H : Heap) (x : Nat) : List Nat :=
  match Γ x, E x with
  | some T, some v => fp H v T
  | _, _ => []

/-- 状態の不変条件 -/
structure OK (Γ : Ctx) (σ : St) : Prop where
  typed : ∀ x T, Γ x = some T → ∃ v, σ.env x = some v ∧ VT σ.heap v T
  nodup : ∀ x, (own Γ σ.env σ.heap x).Nodup
  disj : ∀ x y, x ≠ y → ∀ l, l ∈ own Γ σ.env σ.heap x → l ∉ own Γ σ.env σ.heap y
  fresh : ∀ l, σ.next ≤ l → σ.heap l = none

/-! ### ヒープについての補題 -/

theorem frame (H H' : Heap) : ∀ (T : Ty) (v : Val), (∀ l ∈ fp H v T, H' l = H l) →
    fp H' v T = fp H v T ∧ (VT H v T → VT H' v T)
  | .nat, v, _ => by cases v <;> simp [fp, VT]
  | .box _, .num _, _ => by simp [fp, VT]
  | .box t, .ptr l, h => by
      have hl : H' l = H l := h l (by simp [fp])
      cases hH : H l with
      | none => simp [fp, VT, hl, hH]
      | some w =>
        have ih := frame H H' t w (fun l' hl' => h l' (by simp [fp, hH, hl']))
        refine ⟨?_, ?_⟩
        · simp [fp, hl, hH, ih.1]
        · intro hv
          simp only [VT, hH, Option.some.injEq, exists_eq_left'] at hv
          exact ⟨w, by rw [hl, hH], ih.2 hv⟩

theorem fp_alloc (H : Heap) : ∀ (T : Ty) (v : Val), VT H v T → ∀ l ∈ fp H v T, H l ≠ none
  | .nat, v, _ => by cases v <;> simp [fp]
  | .box _, .num _, hv => by simp [VT] at hv
  | .box t, .ptr l, hv => by
      obtain ⟨w, hw, hwt⟩ := hv
      intro l' hl'
      simp only [fp, hw, List.mem_cons] at hl'
      rcases hl' with rfl | hl'
      · simp [hw]
      · exact fp_alloc H t w hwt l' hl'

theorem own_some {Γ : Ctx} {E : Env} {H : Heap} {x : Nat} {T : Ty} {v : Val}
    (h1 : Γ x = some T) (h2 : E x = some v) : own Γ E H x = fp H v T := by
  simp [own, h1, h2]

theorem own_none {Γ : Ctx} {E : Env} {H : Heap} {x : Nat} (h : Γ x = none) :
    own Γ E H x = [] := by
  simp [own, h]

/-- 変数 z の文脈と値が変わらず、その足跡の上でヒープが変わらなければ、足跡も変わらない -/
theorem own_frame {Γ Γ' : Ctx} {E E' : Env} {H H' : Heap} {z : Nat}
    (hΓ : Γ' z = Γ z) (hE : E' z = E z) (hH : ∀ l ∈ own Γ E H z, H' l = H l) :
    own Γ' E' H' z = own Γ E H z := by
  unfold own at *
  rw [hΓ, hE]
  cases hg : Γ z with
  | none => simp
  | some T =>
    cases he : E z with
    | none => simp
    | some v =>
      simp only [hg, he] at hH
      exact (frame H H' T v hH).1

/-- 確保済みの領域はすべて next より前にある -/
theorem own_lt {Γ : Ctx} {σ : St} (ok : OK Γ σ) (z l : Nat) (hl : l ∈ own Γ σ.env σ.heap z) :
    l < σ.next := by
  unfold own at hl
  cases hg : Γ z with
  | none => simp [hg] at hl
  | some T =>
    obtain ⟨v, hv, hvt⟩ := ok.typed z T hg
    simp only [hg, hv] at hl
    have := fp_alloc σ.heap T v hvt l hl
    by_cases h : σ.next ≤ l
    · exact absurd (ok.fresh l h) this
    · omega

/-! ### 各操作が不変条件を保つ -/

theorem typed_of {Γ : Ctx} {σ : St} {y : Nat} {T : Ty} {v : Val} (ok : OK Γ σ)
    (hy : Γ y = some T) (hv : σ.env y = some v) : VT σ.heap v T := by
  obtain ⟨w, hw, hwt⟩ := ok.typed y T hy
  rw [hv] at hw
  injection hw with hw
  rw [hw]; exact hwt

/-- 足跡の交わらなさの移し替え：新しい足跡はそれぞれ「元の変数 src a の足跡」に含まれるか、
    a = x0 だけが持つまったく新しい領域。src は足跡を持つ変数どうしで単射 -/
theorem disj_of_src {own own' : Nat → List Nat} (src : Nat → Nat) (x0 : Nat)
    (hold : ∀ a b, a ≠ b → ∀ l, l ∈ own a → l ∉ own b)
    (hsrc : ∀ a l, l ∈ own' a → l ∈ own (src a) ∨ (a = x0 ∧ ∀ z, l ∉ own z))
    (hinj : ∀ a b l, a ≠ b → l ∈ own' a → l ∈ own' b → src a ≠ src b) :
    ∀ a b, a ≠ b → ∀ l, l ∈ own' a → l ∉ own' b := by
  intro a b hab l ha hb
  have hs := hinj a b l hab ha hb
  rcases hsrc a l ha with ha' | ⟨ea, hna⟩ <;> rcases hsrc b l hb with hb' | ⟨eb, hnb⟩
  · exact hold _ _ hs l ha' hb'
  · exact hnb _ ha'
  · exact hna _ hb'
  · exact hab (ea.trans eb.symm)

theorem nodup_ite {c1 c2 : Prop} [Decidable c1] [Decidable c2] {a d : List Nat}
    (ha : a.Nodup) (hd : d.Nodup) : (if c1 then a else if c2 then [] else d).Nodup := by
  by_cases h1 : c1
  · simp [h1, ha]
  · by_cases h2 : c2
    · simp [h1, h2]
    · simp [h1, h2, hd]

/-- x に数を入れる（lit・copy・add・deref） -/
theorem ok_num {Γ : Ctx} {σ : St} {x n : Nat} (ok : OK Γ σ) (hx : Γ x = none) :
    OK (upd Γ x (some .nat)) { σ with env := upd σ.env x (some (.num n)) } := by
  have hown : ∀ z, own (upd Γ x (some .nat)) (upd σ.env x (some (.num n))) σ.heap z =
      if z = x then [] else if z = x then [] else own Γ σ.env σ.heap z := by
    intro z
    by_cases h : z = x
    · subst h; simp [own, fp]
    · simp only [h, if_false]; exact own_frame (by simp [h]) (by simp [h]) (fun _ _ => rfl)
  refine ⟨?_, ?_, ?_, ok.fresh⟩
  · intro z T hz
    by_cases h : z = x
    · subst h; simp at hz; subst hz; exact ⟨.num n, by simp, by simp [VT]⟩
    · simp [h] at hz ⊢; exact ok.typed z T hz
  · intro z; simp only [hown]; exact nodup_ite List.nodup_nil (ok.nodup z)
  · refine disj_of_src id x ok.disj ?_ ?_
    · intro a l h; simp only [hown] at h
      by_cases h1 : a = x
      · simp [h1] at h
      · simp only [h1, if_false] at h; exact Or.inl h
    · intro a b l hab _ _; exact hab

/-- let x = move y -/
theorem ok_mv {Γ : Ctx} {σ : St} {x y : Nat} {T : Ty} {v : Val} (ok : OK Γ σ)
    (hx : Γ x = none) (hy : Γ y = some T) (hv : σ.env y = some v) :
    OK (upd (upd Γ y none) x (some T)) { σ with env := upd (upd σ.env y none) x (some v) } := by
  have hxy : x ≠ y := by intro h; subst h; simp [hx] at hy
  have hown : ∀ z, own (upd (upd Γ y none) x (some T)) (upd (upd σ.env y none) x (some v)) σ.heap z =
      if z = x then own Γ σ.env σ.heap y else if z = y then [] else own Γ σ.env σ.heap z := by
    intro z
    by_cases h1 : z = x
    · subst h1; simp [own, hy, hv]
    · by_cases h2 : z = y
      · subst h2; simp [own, h1]
      · simp only [h1, h2, if_false]
        exact own_frame (by simp [h1, h2]) (by simp [h1, h2]) (fun _ _ => rfl)
  refine ⟨?_, ?_, ?_, ok.fresh⟩
  · intro z U hz
    by_cases h1 : z = x
    · have hvt := typed_of ok hy hv
      subst h1; simp at hz; subst hz
      exact ⟨v, by simp, hvt⟩
    · by_cases h2 : z = y
      · subst h2; simp [h1] at hz
      · simp [h1, h2] at hz ⊢; exact ok.typed z U hz
  · intro z; simp only [hown]; exact nodup_ite (ok.nodup y) (ok.nodup z)
  · have hne : ∀ a l, l ∈ own (upd (upd Γ y none) x (some T)) (upd (upd σ.env y none) x (some v))
        σ.heap a → a ≠ y := by
      intro a l h e; subst e; rw [hown] at h; simp [Ne.symm hxy] at h
    refine disj_of_src (fun a => if a = x then y else a) x ok.disj ?_ ?_
    · intro a l h; left
      have := h; rw [hown] at this
      by_cases h1 : a = x
      · simp [h1] at this ⊢; exact this
      · have h2 := hne a l h; simp [h1, h2] at this ⊢; exact this
    · intro a b l hab ha hb
      have h1 := hne a l ha; have h2 := hne b l hb
      dsimp only; split <;> split <;> omega

/-- let x = Box::new(move y) -/
theorem ok_alloc {Γ : Ctx} {σ : St} {x y : Nat} {T : Ty} {v : Val} (ok : OK Γ σ)
    (hx : Γ x = none) (hy : Γ y = some T) (hv : σ.env y = some v) :
    OK (upd (upd Γ y none) x (some (.box T)))
      ⟨upd (upd σ.env y none) x (some (.ptr σ.next)), upd σ.heap σ.next (some v), σ.next + 1⟩ := by
  have hxy : x ≠ y := by intro h; subst h; simp [hx] at hy
  -- 新しい領域 next は誰の足跡にもない
  have hnot : ∀ z, σ.next ∉ own Γ σ.env σ.heap z := by
    intro z h; have := own_lt ok z _ h; omega
  have hfr : ∀ z, ∀ l ∈ own Γ σ.env σ.heap z, upd σ.heap σ.next (some v) l = σ.heap l := by
    intro z l hl
    have := own_lt ok z l hl
    simp [upd, Nat.ne_of_lt this]
  have hvt : VT σ.heap v T := typed_of ok hy hv
  have hfy : own Γ σ.env σ.heap y = fp σ.heap v T := own_some hy hv
  have hfr' : ∀ l ∈ fp σ.heap v T, upd σ.heap σ.next (some v) l = σ.heap l := by
    rw [← hfy]; exact hfr y
  have hown : ∀ z, own (upd (upd Γ y none) x (some (.box T)))
      (upd (upd σ.env y none) x (some (.ptr σ.next))) (upd σ.heap σ.next (some v)) z =
      if z = x then σ.next :: own Γ σ.env σ.heap y
      else if z = y then [] else own Γ σ.env σ.heap z := by
    intro z
    by_cases h1 : z = x
    · subst h1
      simp only [own, upd_same, if_true, fp]
      rw [(frame σ.heap _ T v hfr').1]; simp [hy, hv]
    · by_cases h2 : z = y
      · subst h2; simp [own, h1]
      · simp only [h1, h2, if_false]
        exact own_frame (by simp [h1, h2]) (by simp [h1, h2]) (hfr z)
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro z U hz
    by_cases h1 : z = x
    · subst h1; simp at hz; subst hz
      exact ⟨.ptr σ.next, by simp, v, by simp, (frame σ.heap _ T v hfr').2 hvt⟩
    · by_cases h2 : z = y
      · subst h2; simp [h1] at hz
      · simp [h1, h2] at hz ⊢
        obtain ⟨w, hw, hwt⟩ := ok.typed z U hz
        refine ⟨w, hw, ?_⟩
        have hzo : own Γ σ.env σ.heap z = fp σ.heap w U := own_some hz hw
        exact (frame σ.heap _ U w (by rw [← hzo]; exact hfr z)).2 hwt
  · intro z; simp only [hown]
    exact nodup_ite (List.nodup_cons.mpr ⟨hnot y, ok.nodup y⟩) (ok.nodup z)
  · have hne : ∀ a l, l ∈ own (upd (upd Γ y none) x (some (.box T)))
        (upd (upd σ.env y none) x (some (.ptr σ.next))) (upd σ.heap σ.next (some v)) a → a ≠ y := by
      intro a l h e; subst e; rw [hown] at h; simp [Ne.symm hxy] at h
    refine disj_of_src (fun a => if a = x then y else a) x ok.disj ?_ ?_
    · intro a l h
      have := h; rw [hown] at this
      by_cases h1 : a = x
      · rw [if_pos h1, List.mem_cons] at this
        dsimp only; rw [if_pos h1]
        rcases this with e | this
        · exact Or.inr ⟨h1, fun z => e ▸ hnot z⟩
        · exact Or.inl this
      · have h2 := hne a l h
        rw [if_neg h1, if_neg h2] at this
        dsimp only; rw [if_neg h1]; exact Or.inl this
    · intro a b l hab ha hb
      have h1 := hne a l ha; have h2 := hne b l hb
      dsimp only; split <;> split <;> omega
  · intro l hl
    have hl' : σ.next + 1 ≤ l := hl
    have : l ≠ σ.next := by omega
    simp [upd, this]; exact ok.fresh l (by omega)

/-- let x = *move y（箱を壊して中身を取り出し、箱の領域を解放する） -/
theorem ok_unbox {Γ : Ctx} {σ : St} {x y l : Nat} {T : Ty} {w : Val} (ok : OK Γ σ)
    (hx : Γ x = none) (hy : Γ y = some (.box T)) (hv : σ.env y = some (.ptr l))
    (hl : σ.heap l = some w) :
    OK (upd (upd Γ y none) x (some T)) ⟨upd (upd σ.env y none) x (some w), upd σ.heap l none, σ.next⟩ := by
  have hxy : x ≠ y := by intro h; subst h; simp [hx] at hy
  have hfy : own Γ σ.env σ.heap y = l :: fp σ.heap w T := by rw [own_some hy hv]; simp [fp, hl]
  have hly : l ∈ own Γ σ.env σ.heap y := by rw [hfy]; simp
  have hnd := ok.nodup y
  rw [hfy] at hnd
  have hlw : l ∉ fp σ.heap w T := (List.nodup_cons.mp hnd).1
  have hfrw : ∀ l' ∈ fp σ.heap w T, upd σ.heap l none l' = σ.heap l' := by
    intro l' h'; have : l' ≠ l := fun e => hlw (e ▸ h'); simp [upd, this]
  have hfr : ∀ z, z ≠ y → ∀ l' ∈ own Γ σ.env σ.heap z, upd σ.heap l none l' = σ.heap l' := by
    intro z hz l' h'
    have : l' ≠ l := fun e => ok.disj y z (Ne.symm hz) l hly (e ▸ h')
    simp [upd, this]
  have hwt : VT σ.heap w T := by
    have hut := typed_of ok hy hv
    simp only [VT, hl, Option.some.injEq, exists_eq_left'] at hut; exact hut
  have hown : ∀ z, own (upd (upd Γ y none) x (some T)) (upd (upd σ.env y none) x (some w))
      (upd σ.heap l none) z =
      if z = x then fp σ.heap w T else if z = y then [] else own Γ σ.env σ.heap z := by
    intro z
    by_cases h1 : z = x
    · subst h1; simp only [own, upd_same, if_true]; exact (frame σ.heap _ T w hfrw).1
    · by_cases h2 : z = y
      · subst h2; simp [own, h1]
      · simp only [h1, h2, if_false]
        exact own_frame (by simp [h1, h2]) (by simp [h1, h2]) (hfr z h2)
  have hsub : ∀ l', l' ∈ fp σ.heap w T → l' ∈ own Γ σ.env σ.heap y := by
    intro l' h'; rw [hfy]; exact List.mem_cons_of_mem _ h'
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro z U hz
    by_cases h1 : z = x
    · subst h1; simp at hz; subst hz
      exact ⟨w, by simp, (frame σ.heap _ _ w hfrw).2 hwt⟩
    · by_cases h2 : z = y
      · subst h2; simp [h1] at hz
      · simp [h1, h2] at hz ⊢
        obtain ⟨u, hu, hut⟩ := ok.typed z U hz
        refine ⟨u, hu, ?_⟩
        have hzo : own Γ σ.env σ.heap z = fp σ.heap u U := own_some hz hu
        exact (frame σ.heap _ U u (by rw [← hzo]; exact hfr z h2)).2 hut
  · intro z; simp only [hown]; exact nodup_ite (List.nodup_cons.mp hnd).2 (ok.nodup z)
  · have hne : ∀ a l', l' ∈ own (upd (upd Γ y none) x (some T)) (upd (upd σ.env y none) x (some w))
        (upd σ.heap l none) a → a ≠ y := by
      intro a l' h e; subst e; rw [hown] at h; simp [Ne.symm hxy] at h
    refine disj_of_src (fun a => if a = x then y else a) x ok.disj ?_ ?_
    · intro a l' h; left
      have := h; rw [hown] at this
      by_cases h1 : a = x
      · simp only [h1, if_true] at this ⊢; exact hsub l' this
      · have h2 := hne a l' h; simp [h1, h2] at this ⊢; exact this
    · intro a b l' hab ha hb
      have h1 := hne a l' ha; have h2 := hne b l' hb
      dsimp only; split <;> split <;> omega
  · intro l' h'
    by_cases e : l' = l
    · subst e; simp [upd]
    · simp [upd, e]; exact ok.fresh l' h'

/-- drop(x)：x の足跡をすべて解放する -/
theorem ok_drop {Γ : Ctx} {σ : St} {x : Nat} {T : Ty} {v : Val} (ok : OK Γ σ)
    (hx : Γ x = some T) (hv : σ.env x = some v) :
    OK (upd Γ x none) ⟨upd σ.env x none, freeAll σ.heap (fp σ.heap v T), σ.next⟩ := by
  have hfx : own Γ σ.env σ.heap x = fp σ.heap v T := own_some hx hv
  have hfr : ∀ z, z ≠ x → ∀ l ∈ own Γ σ.env σ.heap z, freeAll σ.heap (fp σ.heap v T) l = σ.heap l := by
    intro z hz l hl
    have : l ∉ fp σ.heap v T := by
      rw [← hfx]; intro h; exact ok.disj x z (Ne.symm hz) l h hl
    simp [freeAll, this]
  have hown : ∀ z, own (upd Γ x none) (upd σ.env x none) (freeAll σ.heap (fp σ.heap v T)) z =
      if z = x then [] else if z = x then [] else own Γ σ.env σ.heap z := by
    intro z
    by_cases h : z = x
    · subst h; simp [own]
    · simp only [h, if_false]; exact own_frame (by simp [h]) (by simp [h]) (hfr z h)
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro z U hz
    by_cases h : z = x
    · subst h; simp at hz
    · simp [h] at hz ⊢
      obtain ⟨u, hu, hut⟩ := ok.typed z U hz
      refine ⟨u, hu, ?_⟩
      have hzo : own Γ σ.env σ.heap z = fp σ.heap u U := own_some hz hu
      exact (frame σ.heap _ U u (by rw [← hzo]; exact hfr z h)).2 hut
  · intro z; simp only [hown]; exact nodup_ite List.nodup_nil (ok.nodup z)
  · refine disj_of_src id x ok.disj ?_ ?_
    · intro a l h; simp only [hown] at h
      by_cases h1 : a = x
      · simp [h1] at h
      · simp only [h1, if_false] at h; exact Or.inl h
    · intro a b l hab _ _; exact hab
  · intro l hl
    simp only [freeAll]; split
    · rfl
    · exact ok.fresh l hl

/-! ### progress と preservation -/

theorem num_of_nat {H : Heap} {v : Val} (h : VT H v .nat) : ∃ n, v = .num n := by
  cases v with
  | num n => exact ⟨n, rfl⟩
  | ptr _ => simp [VT] at h

theorem progress {Γ Γo : Ctx} {s : Stmt} {σ : St} (wt : WT Γ s Γo) (ok : OK Γ σ) :
    s = .skip ∨ ∃ s' σ', Step s σ s' σ' := by
  induction wt generalizing σ with
  | skip => left; rfl
  | lit => right; exact ⟨_, _, .lit⟩
  | copy _ hy =>
    obtain ⟨v, hv, hvt⟩ := ok.typed _ _ hy
    obtain ⟨n, rfl⟩ := num_of_nat hvt
    right; exact ⟨_, _, .copy hv⟩
  | add _ hy hz =>
    obtain ⟨v, hv, hvt⟩ := ok.typed _ _ hy
    obtain ⟨a, rfl⟩ := num_of_nat hvt
    obtain ⟨u, hu, hut⟩ := ok.typed _ _ hz
    obtain ⟨b, rfl⟩ := num_of_nat hut
    right; exact ⟨_, _, .add hv hu⟩
  | mv _ hy =>
    obtain ⟨v, hv, _⟩ := ok.typed _ _ hy
    right; exact ⟨_, _, .mv hv⟩
  | alloc _ hy =>
    obtain ⟨v, hv, _⟩ := ok.typed _ _ hy
    right; exact ⟨_, _, .alloc hv⟩
  | deref _ hy =>
    obtain ⟨v, hv, hvt⟩ := ok.typed _ _ hy
    cases v with
    | num _ => simp [VT] at hvt
    | ptr l =>
      obtain ⟨w, hw, hwt⟩ := hvt
      obtain ⟨n, rfl⟩ := num_of_nat hwt
      right; exact ⟨_, _, .deref hv hw⟩
  | unbox _ hy =>
    obtain ⟨v, hv, hvt⟩ := ok.typed _ _ hy
    cases v with
    | num _ => simp [VT] at hvt
    | ptr l =>
      obtain ⟨w, hw, _⟩ := hvt
      right; exact ⟨_, _, .unbox hv hw⟩
  | @drop _ T x hx =>
    obtain ⟨v, hv, hvt⟩ := ok.typed _ _ hx
    have hnd := ok.nodup x
    rw [own_some hx hv] at hnd
    right; exact ⟨_, _, .drop hv (fp_alloc _ _ _ hvt) hnd⟩
  | seq _ _ ih1 _ =>
    right
    rcases ih1 ok with rfl | ⟨s', σ', h⟩
    · exact ⟨_, _, .seqSkip⟩
    · exact ⟨_, _, .seq h⟩
  | ifz hy _ _ _ _ =>
    obtain ⟨v, hv, hvt⟩ := ok.typed _ _ hy
    obtain ⟨n, rfl⟩ := num_of_nat hvt
    right
    cases n with
    | zero => exact ⟨_, _, .ifzT hv⟩
    | succ n => exact ⟨_, _, .ifzF hv⟩
  | loop => right; exact ⟨_, _, .loop⟩

theorem wt_skip_inv {Γ Γ' : Ctx} (h : WT Γ .skip Γ') : Γ' = Γ := by
  cases h; rfl

theorem preservation {Γ Γo : Ctx} {s s' : Stmt} {σ σ' : St}
    (wt : WT Γ s Γo) (ok : OK Γ σ) (st : Step s σ s' σ') :
    ∃ Γ', WT Γ' s' Γo ∧ OK Γ' σ' := by
  induction st generalizing Γ Γo with
  | lit => cases wt with | lit hx => exact ⟨_, .skip, ok_num ok hx⟩
  | copy _ => cases wt with | copy hx _ => exact ⟨_, .skip, ok_num ok hx⟩
  | add _ _ => cases wt with | add hx _ _ => exact ⟨_, .skip, ok_num ok hx⟩
  | deref _ _ => cases wt with | deref hx _ => exact ⟨_, .skip, ok_num ok hx⟩
  | mv hv => cases wt with | mv hx hy => exact ⟨_, .skip, ok_mv ok hx hy hv⟩
  | alloc hv => cases wt with | alloc hx hy => exact ⟨_, .skip, ok_alloc ok hx hy hv⟩
  | unbox hv hl => cases wt with | unbox hx hy => exact ⟨_, .skip, ok_unbox ok hx hy hv hl⟩
  | drop hv _ _ => cases wt with | drop hx => exact ⟨_, .skip, ok_drop ok hx hv⟩
  | seqSkip =>
    cases wt with
    | seq w1 w2 => rw [wt_skip_inv w1] at w2; exact ⟨_, w2, ok⟩
  | seq _ ih =>
    cases wt with
    | seq w1 w2 =>
      obtain ⟨Γ', w1', ok'⟩ := ih w1 ok
      exact ⟨Γ', .seq w1' w2, ok'⟩
  | ifzT _ => cases wt with | ifz _ w1 _ => exact ⟨_, w1, ok⟩
  | ifzF _ => cases wt with | ifz _ _ w2 => exact ⟨_, w2, ok⟩
  | loop =>
    cases wt with
    | loop hy wb => exact ⟨_, .ifz hy .skip (.seq wb (.loop hy wb)), ok⟩

/-! ### 型安全性（＝記憶安全性） -/

inductive Steps : Stmt → St → Stmt → St → Prop
  | refl : Steps s σ s σ
  | step : Step s σ s1 σ1 → Steps s1 σ1 s2 σ2 → Steps s σ s2 σ2

/-- 行き詰まり：まだ終わっていないのに進めない（記憶の誤りが起きる） -/
def Stuck (s : Stmt) (σ : St) : Prop := s ≠ .skip ∧ ∀ s' σ', ¬ Step s σ s' σ'

theorem soundness {Γ Γo : Ctx} {s s' : Stmt} {σ σ' : St}
    (wt : WT Γ s Γo) (ok : OK Γ σ) (steps : Steps s σ s' σ') : ¬ Stuck s' σ' := by
  induction steps generalizing Γ with
  | refl =>
    intro ⟨hne, hno⟩
    rcases progress wt ok with h | ⟨s1, σ1, h⟩
    · exact hne h
    · exact hno s1 σ1 h
  | step st _ ih =>
    obtain ⟨Γ', wt', ok'⟩ := preservation wt ok st
    exact ih wt' ok'

/-- 空の文脈・空の状態から始まるプログラム -/
def empty : St := ⟨fun _ => none, fun _ => none, 0⟩

theorem ok_empty : OK (fun _ => none) empty := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro x T h; cases h
  · intro x; simp [own]
  · intro x y _ l h; simp [own] at h
  · intro l _; rfl

/-- 主定理：型検査を通ったプログラムは、空の状態から何歩進んでも記憶の誤りで止まらない -/
theorem memory_safety {s : Stmt} {Γo : Ctx} {s' : Stmt} {σ' : St}
    (wt : WT (fun _ => none) s Γo) (steps : Steps s empty s' σ') : ¬ Stuck s' σ' :=
  soundness wt ok_empty steps

/-! ### 例：型検査が誤りを弾く -/

/-- use-after-move：let b = move a; let c = a は型がつかない -/
example : ¬ ∃ Γo, WT (fun _ => none) (.seq (.lit 0 1) (.seq (.mv 1 0) (.copy 2 0))) Γo := by
  intro ⟨Γo, h⟩
  cases h with
  | seq h1 h2 =>
    cases h1 with
    | lit _ =>
      cases h2 with
      | seq h3 h4 =>
        cases h3 with
        | mv _ _ =>
          cases h4 with
          | copy _ hy => simp [upd] at hy

/-- 二重解放：drop(b); drop(b) は型がつかない -/
example : ¬ ∃ Γo, WT (fun _ => none)
    (.seq (.lit 0 1) (.seq (.alloc 1 0) (.seq (.drop 1 (.box .nat)) (.drop 1 (.box .nat))))) Γo := by
  intro ⟨Γo, h⟩
  cases h with
  | seq h1 h2 =>
    cases h1 with
    | lit _ =>
      cases h2 with
      | seq h3 h4 =>
        cases h3 with
        | alloc _ _ =>
          cases h4 with
          | seq h5 h6 =>
            cases h5 with
            | drop _ =>
              cases h6 with
              | drop hx => simp [upd] at hx

/-- 正しいプログラムには型がつく：Box を作って読み、中身を取り出して解放する -/
example : ∃ Γo, WT (fun _ => none)
    (.seq (.lit 0 7) (.seq (.alloc 1 0) (.seq (.deref 2 1) (.seq (.unbox 3 1) (.drop 3 .nat))))) Γo :=
  ⟨_, .seq (.lit rfl) (.seq (.alloc rfl rfl)
    (.seq (.deref rfl rfl)
      (.seq (.unbox rfl rfl) (.drop rfl))))⟩

end TsurugiCore

#print axioms TsurugiCore.memory_safety
