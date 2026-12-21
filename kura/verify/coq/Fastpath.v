(* IPC fastpath と slowpath が同じ結果になることの証明（fastpath_equiv）。上限なし。

   kernel/src/syscall.tsr の SYS_CALL：
   - どちらの道も同じ ipc.send_op を呼ぶ（メッセージの転送・応答能力・受信側の状態は共通）。
     そのため send_op の後の「実行可能キュー」と「次に走るスレッド」だけが違い得る。
   - send_op は受信側 r をその優先度のキューの末尾に入れる（sched.enqueue_nl）。
   - slowpath：スケジューラが pick_next で「最も高い優先度のキューの先頭」を選び、取り出す。
   - fastpath：r の優先度がキューの最高優先度以上なら、r を取り出して直接 current にする。

   キューは、優先度ごとの FIFO を優先度つきの一本の列で表す（同じ優先度どうしの順は保たれる）。
   pick は「最高優先度を持つ最初の要素」で、これは優先度ごとのキューの先頭を選ぶことと同じ。

   証明すること：
   - r と同じ優先度のスレッドが先に待っていなければ、fastpath と slowpath の結果は完全に一致する
   - そうでなくても、fastpath の選択はスケジューラの不変条件（走るスレッドの優先度 ≥ 待っている
     すべてのスレッドの優先度）を満たし、走るスレッドの優先度も「走る＋待つ」スレッドの集まりも
     slowpath と同じ *)

From Coq Require Import List Arith Lia Bool Permutation.
Import ListNotations.

Definition thread : Type := (nat * nat)%type.  (* (TCB, 優先度) *)
Definition prio (t : thread) : nat := snd t.

Definition thread_eqb (a b : thread) : bool := (fst a =? fst b) && (snd a =? snd b).

Lemma thread_eqb_eq : forall a b, thread_eqb a b = true <-> a = b.
Proof.
  intros [a1 a2] [b1 b2]. unfold thread_eqb. simpl.
  rewrite andb_true_iff, !Nat.eqb_eq. split; [intros [-> ->]; reflexivity | intros H; inversion H; auto].
Qed.

Fixpoint top (q : list thread) : nat :=
  match q with
  | [] => 0
  | t :: r => Nat.max (prio t) (top r)
  end.

Fixpoint pick (p : nat) (q : list thread) : option thread :=
  match q with
  | [] => None
  | t :: r => if prio t =? p then Some t else pick p r
  end.

Fixpoint remove_first (x : thread) (q : list thread) : list thread :=
  match q with
  | [] => []
  | t :: r => if thread_eqb t x then r else t :: remove_first x r
  end.

(* 状態：(current, 実行可能キュー) *)
Definition state : Type := (thread * list thread)%type.

(* slowpath：r を末尾に入れ、スケジューラが選ぶ *)
Definition slowpath (cur : thread) (q : list thread) (r : thread) : state :=
  let q' := q ++ [r] in
  match pick (top q') q' with
  | Some t => (t, remove_first t q')
  | None => (cur, q')
  end.

(* fastpath：r を末尾に入れたあと、条件を満たせば取り出して直接走らせる *)
Definition fastpath (cur : thread) (q : list thread) (r : thread) : state :=
  let q' := q ++ [r] in
  if top q' <=? prio r then (r, remove_first r q') else slowpath cur q r.

Lemma top_ge : forall q t, In t q -> prio t <= top q.
Proof.
  induction q as [| a q IH]; simpl; [contradiction |].
  intros t [<- | H]; [lia | specialize (IH t H); lia].
Qed.

Lemma top_app_single : forall q r, top (q ++ [r]) = Nat.max (top q) (prio r).
Proof. induction q as [| a q IH]; intros r; simpl; [lia | rewrite IH; lia]. Qed.

Lemma pick_none_lt : forall p q, (forall t, In t q -> prio t < p) -> pick p q = None.
Proof.
  induction q as [| a q IH]; simpl; intros H; [reflexivity |].
  assert (prio a < p) by auto.
  destruct (prio a =? p) eqn:E; [apply Nat.eqb_eq in E; lia | apply IH; auto].
Qed.

Lemma pick_app_none : forall p q r, pick p q = None -> pick p (q ++ r) = pick p r.
Proof.
  induction q as [| a q IH]; simpl; intros r H; [reflexivity |].
  destruct (prio a =? p); [discriminate | auto].
Qed.

Lemma remove_first_app_absent : forall x q r,
  ~ In x q -> remove_first x (q ++ r) = q ++ remove_first x r.
Proof.
  induction q as [| a q IH]; simpl; intros r H; [reflexivity |].
  destruct (thread_eqb a x) eqn:E.
  - apply thread_eqb_eq in E. exfalso. auto.
  - f_equal. auto.
Qed.

Lemma remove_first_single : forall x, remove_first x [x] = [].
Proof.
  intros x. simpl. destruct (thread_eqb x x) eqn:E; [reflexivity |].
  exfalso. assert (x = x) as H by reflexivity. apply thread_eqb_eq in H. congruence.
Qed.

Lemma top_le : forall q p, (forall t, In t q -> prio t <= p) -> top q <= p.
Proof.
  induction q as [| a q IH]; simpl; intros p H; [lia |].
  assert (prio a <= p) by auto. assert (top q <= p) by (apply IH; auto). lia.
Qed.

Lemma top_attained : forall q, q <> [] -> exists t, In t q /\ prio t = top q.
Proof.
  induction q as [| a q IH]; intros Hne; [congruence |].
  destruct q as [| b q'].
  - exists a. simpl. split; [left; reflexivity | lia].
  - destruct (IH ltac:(discriminate)) as [t [Hin Ht]].
    simpl in Ht |- *. destruct (Nat.le_ge_cases (prio a) (top (b :: q'))) as [Hle | Hge].
    + exists t. split; [right; exact Hin |]. simpl in Hle. lia.
    + exists a. split; [left; reflexivity |]. simpl in Hge. lia.
Qed.

Lemma pick_some : forall p q t, pick p q = Some t -> In t q /\ prio t = p.
Proof.
  induction q as [| a q IH]; simpl; intros t H; [discriminate |].
  destruct (prio a =? p) eqn:E.
  - inversion H; subst. apply Nat.eqb_eq in E. split; [left; reflexivity | exact E].
  - destruct (IH t H) as [Hin Hp]. split; [right; exact Hin | exact Hp].
Qed.

Lemma pick_none : forall p q, pick p q = None -> forall t, In t q -> prio t <> p.
Proof.
  induction q as [| a q IH]; simpl; intros H t Hin; [contradiction |].
  destruct (prio a =? p) eqn:E; [discriminate |].
  destruct Hin as [<- | Hin]; [apply Nat.eqb_neq; exact E | exact (IH H t Hin)].
Qed.

Lemma remove_first_perm : forall x q, In x q -> Permutation q (x :: remove_first x q).
Proof.
  induction q as [| a q IH]; simpl; intros Hin; [contradiction |].
  destruct (thread_eqb a x) eqn:E.
  - apply thread_eqb_eq in E. subst. reflexivity.
  - destruct Hin as [-> | Hin].
    + exfalso. assert (x = x) as H by reflexivity. apply thread_eqb_eq in H. congruence.
    + eapply perm_trans; [apply perm_skip; exact (IH Hin) | apply perm_swap].
Qed.

Lemma remove_first_incl : forall x q t, In t (remove_first x q) -> In t q.
Proof.
  induction q as [| a q IH]; simpl; intros t H; [contradiction |].
  destruct (thread_eqb a x); [right; exact H |].
  destruct H as [<- | H]; [left; reflexivity | right; auto].
Qed.

(* スケジューラの不変条件：走るスレッドの優先度は、待っているどのスレッドの優先度以上 *)
Definition sched_inv (s : state) : Prop :=
  forall t, In t (snd s) -> prio t <= prio (fst s).

(* 1. r より優先度が高いか等しいスレッドが待っていなければ、二つの道は完全に一致する *)
Theorem fastpath_equiv_strict : forall cur q r,
  (forall t, In t q -> prio t < prio r) ->
  fastpath cur q r = slowpath cur q r.
Proof.
  intros cur q r Hlt.
  assert (Htop : top (q ++ [r]) = prio r).
  { rewrite top_app_single.
    assert (top q <= prio r) by (apply top_le; intros t Ht; specialize (Hlt t Ht); lia).
    lia. }
  unfold fastpath, slowpath. rewrite Htop, Nat.leb_refl.
  rewrite pick_app_none by (apply pick_none_lt; exact Hlt).
  simpl. rewrite Nat.eqb_refl. rewrite remove_first_app_absent.
  - rewrite remove_first_single. reflexivity.
  - intros Hin. specialize (Hlt r Hin). lia.
Qed.

(* 2. 一般の場合：fastpath の選択はスケジューラの不変条件を満たし、走るスレッドの優先度と
      「走る＋待つ」スレッドの集まり（重複を含めて）は slowpath と同じ *)
Theorem fastpath_equiv : forall cur q r,
  let f := fastpath cur q r in
  let s := slowpath cur q r in
  sched_inv f /\ sched_inv s /\ prio (fst f) = prio (fst s)
  /\ Permutation (fst f :: snd f) (fst s :: snd s).
Proof.
  intros cur q r f s.
  set (q' := q ++ [r]).
  assert (Hin_r : In r q') by (apply in_or_app; right; left; reflexivity).
  assert (Hne : q' <> []) by (intros H; rewrite H in Hin_r; contradiction).
  (* slowpath は必ず誰かを選ぶ *)
  destruct (pick (top q') q') as [t |] eqn:Hp.
  2: { destruct (top_attained q' Hne) as [u [Hu Hpu]]. exfalso. exact (pick_none _ _ Hp u Hu Hpu). }
  destruct (pick_some _ _ _ Hp) as [Hin_t Hpt].
  assert (Hs : s = (t, remove_first t q')) by (unfold s, slowpath; fold q'; rewrite Hp; reflexivity).
  assert (Hsinv : sched_inv s).
  { rewrite Hs. intros u Hu. simpl. rewrite Hpt. apply top_ge. eapply remove_first_incl; exact Hu. }
  unfold f, fastpath. fold q'. destruct (top q' <=? prio r) eqn:Hle.
  - apply Nat.leb_le in Hle.
    assert (Hr : prio r = top q') by (pose proof (top_ge q' r Hin_r); lia).
    repeat split.
    + intros u Hu. simpl in Hu |- *. rewrite Hr. apply top_ge. eapply remove_first_incl; exact Hu.
    + exact Hsinv.
    + rewrite Hs. simpl. lia.
    + rewrite Hs. simpl. eapply perm_trans.
      * apply Permutation_sym. apply remove_first_perm. exact Hin_r.
      * apply remove_first_perm. exact Hin_t.
  - fold s. split; [exact Hsinv |]. split; [exact Hsinv |]. split; [reflexivity | apply Permutation_refl].
Qed.

(* ReplyRecv の fastpath（kernel/src/syscall.tsr の SYS_REPLY_RECV）：
   - どちらの道も同じ ipc.reply_op と受信（do_recv）を行う。reply_op は呼出し元 c を起こし、その優先度の
     キューの末尾に入れる（sched.make_ready → enqueue_nl）。サーバが受信待ちに入れば current から外れる。
   - slowpath：kura_prepare_return が pick_next で次に走るスレッドを選ぶ。
   - fastpath：c の優先度がキューの最高優先度以上なら、c を取り出して直接 current にする。
   サーバが受信待ちに入らない（メッセージが届いていた）ときは、どちらの道もサーバが走り続ける。
   受信待ちに入ったときの形は Call の fastpath と同じ（キューの末尾に入れたスレッドを直接選ぶか、
   スケジューラが選ぶか）なので、同じ定義と定理がそのまま当てはまる。 *)

Definition replyrecv_slowpath (srv : thread) (q : list thread) (c : thread) : state := slowpath srv q c.
Definition replyrecv_fastpath (srv : thread) (q : list thread) (c : thread) : state := fastpath srv q c.

Theorem replyrecv_fastpath_equiv_strict : forall srv q c,
  (forall t, In t q -> prio t < prio c) ->
  replyrecv_fastpath srv q c = replyrecv_slowpath srv q c.
Proof. intros srv q c H. unfold replyrecv_fastpath, replyrecv_slowpath. apply fastpath_equiv_strict. exact H. Qed.

Theorem replyrecv_fastpath_equiv : forall srv q c,
  let f := replyrecv_fastpath srv q c in
  let s := replyrecv_slowpath srv q c in
  sched_inv f /\ sched_inv s /\ prio (fst f) = prio (fst s)
  /\ Permutation (fst f :: snd f) (fst s :: snd s).
Proof. intros srv q c. unfold replyrecv_fastpath, replyrecv_slowpath. apply fastpath_equiv. Qed.
