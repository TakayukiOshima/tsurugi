# Tsurugi の形式証明（N-S-01）：`python3 scripts/check_proofs.py`

`TsurugiCore.lean` は Lean 4（4.24、Mathlib なし）で、safe な Tsurugi の所有権の核（move・`Box`・drop）を取り出した
コア計算体系の型安全性を証明します。小ステップ意味論は記憶の誤りでは進めないため、「行き詰まらない」ことが記憶安全性になります。

```bash
lean verify/lean/TsurugiCore.lean        # 末尾の #print axioms が [propext, Quot.sound] を出す
```

| 定理 | 内容 |
|---|---|
| `progress` | 型のついた文は終わっているか、必ず一歩進める |
| `preservation` | 一歩進んでも型と状態の不変条件 `OK` が保たれる |
| `soundness`・`memory_safety` | 型検査を通ったプログラムは何歩進んでも行き詰まらない：move 済み・未初期化の変数を読まない、解放済みの領域を読まない・解放しない、同じ領域を二度解放しない |
| `OK` の各項 | 生きている変数はそれぞれ型どおりの値を持つ。変数ごとの所有する領域（足跡）は重複がなく、異なる変数の足跡は交わらない（唯一の所有者）。未確保の領域は `next` 以降 |

計算体系：文は `let x = n`・`let x = y`（Copy）・`let x = y + z`・`let x = move y`・`let x = Box::new(move y)`・`let x = *y`・
`let x = *move y`（箱を壊して中身を取り出す）・`drop(x)`（コンパイラが入れる drop。型どおりに箱の連なりを解放）・
順接・`if`・`while`。型は数と `Box<T>`（入れ子あり）。変数の状態（生きている／move 済み）は型検査が流れに沿って追い、
分岐の後と繰り返しの前後で一致することを求めます（Tsurugi の move 検査と同じ）。

この計算体系に含まないもの：借用（`&`・`&mut` と生存期間）、トレイト・ジェネリクス、構造体・列挙型、関数呼出し、`unsafe`。
これらの安全性は今のところコンパイラの検査（言語仕様 §6〜§8）と差分テスト（N-S-02）で確かめています。
