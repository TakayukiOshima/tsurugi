# Kura の形式検証（SR-12、詳細設計書 10.2）

## Z3（自動検証）：`python3 kura/verify/z3/check.py`

副作用のない関数は、Tsurugi の検証用 IR の出力（LR-12、`tsr verify-ir`、言語仕様 §15.5.4）でカーネルのソースから
SMT-LIB2 の定義に写し、`check.py` がそれを読み込んで証明します（下の表の「IR」）。ソースを変えれば証明の対象も変わるため、
手で写した写しとのずれは起こりません。メモリ・配列を扱うため写せない関数は、従来どおり手作業で写し（「手」）、
コードを変えたら対応する記述も更新してください。`check.py` は `target/release/tsr`（または環境変数 `TSR`）と
Z3 の Python 束縛（`python3 -m pip install z3-solver`）を使います。

| 検証項目 | 対象（kura/kernel/src） | 写し方 | 性質 | 結果 |
|---|---|---|---|---|
| retype_bounds / retype_no_panic | `object/untyped.tsr` の `plan` | IR | 切り出し範囲が親の範囲内・ウォーターマーク以降・整列。不変条件のもとで溢れ検査に掛からない | 証明 |
| map_wx / map_rx_needs_x | `mm/vspace.tsr` の `pte_flags`（IR）・`map_frame` の権限検査（手） | IR・手 | W と X を同時に持つエントリを作らない。実行可能には Execute 権が要る | 証明 |
| ipc_copy_bounds / ipc_set_mr_bounds | `ipc/ipc.tsr` の `transfer`・`mr`・`set_mr` | 手 | どのタグでも IPC バッファの使用領域の外を読み書きしない | 証明 |
| cptr_resolve_shift / cptr_resolve_index / cptr_resolve_progress | `object/cspace.tsr` の `resolve_level`（`resolve` は高々 2 回呼ぶ） | IR | どの 64 ビット入力でも panic しない（シフト量は 64 未満）、添字は CNode の範囲内、各段で必ず 1 ビット以上進む | 証明 |
| cap_mint_no_panic / cap_mint_rights / cap_mint_badge / cap_mint_object | `object/types.tsr` の `Cap.derive` | IR | 子の権限 ⊆ 親の権限。badge 付きの親から badge を変えられない。型・大きさ・対象は変わらない | 証明 |
| cdt_insert_remove / revoke_complete | `object/cdt.tsr`・`object/cnode.tsr` の `revoke` | 手 | 8 要素以下の到達可能な全状態（4,414）でリンクと深さ順が保たれ、revoke 後に子孫が残らない | 有限モデルで網羅 |
| sched_budget | `sched/sched.tsr` の `sc_charge` | 手 | 補充エントリの合計は常に予算に等しい | 証明 |

IR から証明する項目は、カーネルの該当箇所に誤りを入れると反例とともに失敗することを確かめています
（`plan` の整列を外す → retype_bounds、`derive` の `&` を `|` にする → cap_mint_rights）。

上限の理由：cdt_insert_remove は各操作が隣接する高々 3 要素だけを書き換えるため、8 要素で全ての隣接パターンを含みます。
上限なしの証明は下の Coq で行っています（cdt_insert_remove・revoke_complete を任意の大きさの木で）。

## LR-05（コンパイラによる検査）：`python3 kura/verify/lr05/check.py`

カーネルのケイパビリティ（`object/types.tsr` の `Cap`）は Copy を持たず、欄は非公開です。中身を読むときは読取専用の写し
`CapView`（スロットには置けない）を使い、スロットからスロットへ移すときは `Cte.take()` で元を空にします。検査はカーネルの
ソースを一時ディレクトリに写し、`types.tsr` の外に次の違反を 1 つずつ足して、コンパイラが止めることを確かめます
（何も足さない写しはビルドが通ること）：語から Cap を作る（E1020）・種別と権限の語や badge の語を書き換える（E1020）・
スロットから値で取り出して複製する（E3013）・移した Cap をもう一度使う（E3001）・`CapView` をスロットに置く（E2001）・
取り除いた `dup()` を呼ぶ（E2036）・語から `CapView` を作る（E1020）。

## TLA+（モデル検査）

```bash
java -cp tla2tools.jar tlc2.TLC -workers 4 KuraCap
```

| 仕様 | 性質 | 結果（TLC） |
|---|---|---|
| `tla/KuraCap.tla` | Mint・Delete・Revoke を任意の順で：権限が増えない、親は生きている、Revoke 後に子孫なし | 8,779 状態、違反なし |
| `tla/KuraIpcTimeout.tla` | 期限切れのスレッドだけが Timeout で起き、待ち行列とタイムアウト待ちの両方から外れる | 2,474 状態、違反なし |

## Coq（上限なしの証明）：`python3 scripts/check_proofs.py`

`coq/` の証明は Coq 8.18 で通り、`check_proofs.py` が Admitted・独自の公理がないこと（`Print Assumptions` が
「Closed under the global context」）も確かめます（CI の `proofs`）。モデルは上の Z3 の「手」と同じく手で写したもので、
対応するコードを変えたら記述も更新してください。

| ファイル | 対象（kura/kernel/src） | 性質 |
|---|---|---|
| `coq/Cdt.v` | `object/cdt.tsr`・`object/cnode.tsr` の `revoke` | CDT を深さ優先順の（CTE, 深さ）の列として、任意の長さで：insert_child・unlink（子なし）・revoke が正しい形（先頭の深さ 0、各深さは直前 + 1 以下）を保つ。insert_child の後に親は子を持つ。revoke の後に対象は子を持たず、取り除くのは子孫（直後の深さが大きい連なり）だけで、前後の CTE は残る。revoke は二度しても同じ。子孫の子孫は子孫 |
| `coq/Fastpath.v` | `syscall.tsr` の SYS_CALL の fastpath（`fastpath_target` と直後の切り替え）と SYS_REPLY_RECV の fastpath（返信で起きた呼出し元への切り替え）・`sched/sched.tsr` の `enqueue_nl`・`pick_next` | ReplyRecv も同じ形（キューの末尾に入れたスレッドを直接選ぶか、スケジューラが選ぶか）なので、replyrecv_fastpath_equiv・replyrecv_fastpath_equiv_strict が同じ性質を示す。fastpath_equiv：両方の道は同じ `ipc.send_op` を呼ぶため、違い得るのは実行キューと次に走るスレッドだけ。受信側より優先度が高いか等しいスレッドが待っていなければ二つの道の結果は完全に一致し、そうでなくても fastpath の選択はスケジューラの不変条件（走るスレッドの優先度 ≥ 待っているすべての優先度）を満たし、走るスレッドの優先度と「走る＋待つ」スレッドの集まりは slowpath と同じ |

Isabelle/HOL は使っていません（同じ性質を Coq で証明しています）。
