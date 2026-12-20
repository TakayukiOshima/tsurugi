(* Kura の能力導出木（CDT）の証明。上限なし（任意の大きさの木）。

   モデルは kernel/src/object/cdt.tsr と z3/check.py の cdt_insert_remove と同じ：
   CDT は深さ優先順に並べた CTE の列で、各 CTE は深さを持つ。
   ある CTE の子孫は、その直後に続く「深さがそれより大きい」CTE の連なり。

   列が正しい形（wf）であるとは、先頭の深さが 0 で、各 CTE の深さが直前の深さ + 1 以下であること。
   これを「次に置ける深さの上限 b」を持ち回る chain で表す（先頭は b = 0）。

   証明すること：
   - insert_child / unlink / revoke が正しい形を保つ
   - insert_child の後、親は子を持ち、新しい CTE は親の直下（深さ + 1）
   - revoke の後、対象は子を持たない（子孫がすべて消える）
   - revoke が消すのは子孫だけ（前と後ろの CTE はそのまま残る）
   - revoke を続けて二度しても結果は変わらない *)

From Coq Require Import List Arith Lia Bool.
Import ListNotations.

Definition node : Type := (nat * nat)%type.  (* (CTE の識別子, 深さ) *)
Definition depth (n : node) : nat := snd n.

(* b は次の CTE に許される深さの上限 *)
Fixpoint chain (b : nat) (l : list node) : Prop :=
  match l with
  | [] => True
  | n :: t => depth n <= b /\ chain (S (depth n)) t
  end.

Definition wf (l : list node) : Prop := chain 0 l.

(* 列 a の後に続く CTE に許される深さの上限 *)
Fixpoint next_bound (b : nat) (l : list node) : nat :=
  match l with
  | [] => b
  | n :: t => next_bound (S (depth n)) t
  end.

Lemma chain_app : forall a b c,
  chain b (a ++ c) <-> chain b a /\ chain (next_bound b a) c.
Proof.
  induction a as [| n t IH]; intros b c; simpl.
  - tauto.
  - rewrite IH. tauto.
Qed.

(* 上限を緩めても正しい形は保たれる *)
Lemma chain_weaken : forall l b b', b <= b' -> chain b l -> chain b' l.
Proof.
  intros [| n t] b b' Hle H; simpl in *; [exact I |].
  destruct H as [Hd Ht]. split; [lia | exact Ht].
Qed.

(* 先頭が新しい上限に収まれば、上限を付け替えられる *)
Lemma chain_rebase : forall n t b b',
  chain b (n :: t) -> depth n <= b' -> chain b' (n :: t).
Proof. simpl. intros n t b b' [_ H] Hd. auto. Qed.

(* 子を持つか：直後の CTE の深さが自分より大きい *)
Definition has_children_after (d : nat) (post : list node) : bool :=
  match post with
  | [] => false
  | n :: _ => d <? depth n
  end.

(* ---------- insert_child ---------- *)

(* pre ++ x :: post の x の直後に、深さ x + 1 の新しい CTE を入れる *)
Definition insert_child (pre : list node) (x : node) (post : list node) (id : nat) : list node :=
  pre ++ x :: (id, S (depth x)) :: post.

Theorem insert_child_wf : forall pre x post id,
  wf (pre ++ x :: post) -> wf (insert_child pre x post id).
Proof.
  unfold wf, insert_child. intros pre x post id H.
  apply chain_app in H as [Hpre Hx]. apply chain_app. split; [exact Hpre |].
  simpl in *. destruct Hx as [Hd Hpost]. repeat split; try lia.
  apply chain_weaken with (S (depth x)); [lia | exact Hpost].
Qed.

Theorem insert_child_makes_child : forall (x : node) post id,
  has_children_after (depth x) ((id, S (depth x)) :: post) = true.
Proof. intros. simpl. apply Nat.ltb_lt. unfold depth. simpl. lia. Qed.

(* ---------- unlink ---------- *)

(* 子を持たない CTE を取り除く *)
Definition unlink (pre : list node) (x : node) (post : list node) : list node := pre ++ post.

Theorem unlink_wf : forall pre x post,
  wf (pre ++ x :: post) ->
  has_children_after (depth x) post = false ->
  wf (unlink pre x post).
Proof.
  unfold wf, unlink. intros pre x post H Hnc.
  apply chain_app in H as [Hpre Hx]. apply chain_app. split; [exact Hpre |].
  simpl in Hx. destruct Hx as [Hd Hpost].
  destruct post as [| n t]; simpl; [exact I |].
  simpl in Hnc. apply Nat.ltb_ge in Hnc.
  apply (chain_rebase n t (S (depth x))); [exact Hpost | lia].
Qed.

(* ---------- revoke ---------- *)

(* 深さ d の CTE の子孫：直後の「深さが d より大きい」連なり *)
Fixpoint descendants (d : nat) (l : list node) : list node :=
  match l with
  | [] => []
  | n :: t => if d <? depth n then n :: descendants d t else []
  end.

Fixpoint after_descendants (d : nat) (l : list node) : list node :=
  match l with
  | [] => []
  | n :: t => if d <? depth n then after_descendants d t else l
  end.

Lemma descendants_split : forall d l, l = descendants d l ++ after_descendants d l.
Proof.
  induction l as [| n t IH]; simpl; [reflexivity |].
  destruct (d <? depth n); simpl; [f_equal; exact IH | reflexivity].
Qed.

Lemma descendants_deeper : forall d l n, In n (descendants d l) -> d < depth n.
Proof.
  induction l as [| m t IH]; simpl; [contradiction |].
  intros n. destruct (d <? depth m) eqn:E; simpl; [| contradiction].
  intros [<- | H]; [apply Nat.ltb_lt; exact E | auto].
Qed.

Lemma after_descendants_no_child : forall d l,
  has_children_after d (after_descendants d l) = false.
Proof.
  induction l as [| n t IH]; simpl; [reflexivity |].
  destruct (d <? depth n) eqn:E; [exact IH |]. simpl. exact E.
Qed.

(* revoke：対象 x の子孫をすべて取り除き、x と前後の CTE は残す *)
Definition revoke (pre : list node) (x : node) (post : list node) : list node :=
  pre ++ x :: after_descendants (depth x) post.

Theorem revoke_wf : forall pre x post,
  wf (pre ++ x :: post) -> wf (revoke pre x post).
Proof.
  unfold wf, revoke. intros pre x post H.
  apply chain_app in H as [Hpre Hx]. apply chain_app. split; [exact Hpre |].
  simpl in Hx |- *. destruct Hx as [Hd Hpost]. split; [exact Hd |].
  rewrite (descendants_split (depth x) post) in Hpost.
  apply chain_app in Hpost as [_ Hrest].
  pose proof (after_descendants_no_child (depth x) post) as Hnc.
  destruct (after_descendants (depth x) post) as [| n t]; simpl; [exact I |].
  simpl in Hnc. apply Nat.ltb_ge in Hnc.
  eapply chain_rebase; [exact Hrest | lia].
Qed.

(* revoke の後、対象は子を持たない *)
Theorem revoke_complete : forall (x : node) post,
  has_children_after (depth x) (after_descendants (depth x) post) = false.
Proof. intros. apply after_descendants_no_child. Qed.

(* revoke が取り除くのは子孫だけ：前と後ろの CTE はそのまま残る *)
Theorem revoke_removes_only_descendants : forall pre x post,
  pre ++ x :: post = pre ++ x :: descendants (depth x) post ++ after_descendants (depth x) post
  /\ (forall n, In n (descendants (depth x) post) -> depth x < depth n).
Proof.
  intros. split.
  - f_equal. f_equal. apply descendants_split.
  - apply descendants_deeper.
Qed.

(* 続けて二度 revoke しても結果は変わらない *)
Theorem revoke_idempotent : forall pre x post,
  revoke pre x (after_descendants (depth x) post) = revoke pre x post.
Proof.
  intros. unfold revoke. f_equal. f_equal.
  pose proof (after_descendants_no_child (depth x) post) as Hnc.
  destruct (after_descendants (depth x) post) as [| n t]; simpl; [reflexivity |].
  simpl in Hnc. rewrite Hnc. reflexivity.
Qed.

(* 子孫の子孫も子孫：x の子孫 c をさらに revoke しても、x の子孫の外には出ない
   （子孫の連なりは部分木で閉じている） *)
Theorem descendants_closed : forall d e l,
  d <= e -> forall n, In n (descendants e l) -> In n (descendants d l).
Proof.
  intros d e l Hde. induction l as [| m t IH]; simpl; [contradiction |].
  intros n. destruct (e <? depth m) eqn:E; [| contradiction].
  apply Nat.ltb_lt in E.
  assert (E' : (d <? depth m) = true) by (apply Nat.ltb_lt; lia).
  rewrite E'. intros [<- | H]; [left; reflexivity | right; auto].
Qed.
