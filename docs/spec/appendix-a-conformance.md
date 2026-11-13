# 付録A　適合テストとの対応

本書の条項と、参照実装のテスト（`tests/`）の対応を示す。テストは `cargo test --release` で実行する。

## A.1 テストの種類

| ディレクトリ | 形式 | 判定 |
|---|---|---|
| `tests/conformance/<分類>/` | 1行目に `// expect: ok` または `// expect: error <コード>` | `ok` は `tsr run` が成功すること。`error` は `tsr check` がそのコードを報告すること |
| `tests/borrowck-reject/` | 1行目に `// expect: error <コード>` | 安全性を破るプログラムが**必ず**拒否されること。1件でも受け入れられれば失敗（§7.1） |
| `tests/ui/` | `.tsr` と、期待する診断の全文 `.stderr.en`・`.stderr.ja` | 診断の文面・位置・ラベルが一致すること（更新は `TSR_BLESS=1`） |
| `tests/run/` | `.tsr` と、期待する出力 `.out` | Cranelift・LLVM・MIR インタプリタの3通りで実行し、すべてが `.out` と一致すること（差分テスト） |
| `docs/spec/` のコード例 | `fn main` を含むもの、または1行目が `// error: <コード>` のもの | `python3 scripts/check_spec_examples.py` |

## A.2 条項ごとの対応

| 条項 | 内容 | テスト |
|---|---|---|
| §1.4.2 | 予約語 | conformance/syntax/reserved_word |
| §1.7 | 改行による文の終端 | conformance/syntax/newline_rules |
| §2.3.1 | ビット演算子と比較の優先順位 | conformance/syntax/precedence_bitand |
| §2.3.2 | 比較演算子の連鎖の禁止 | conformance/syntax/chained_comparison |
| §1.5.1 | 整数リテラルの範囲 | conformance/types/int_literal_range |
| §4.12 | 暗黙の型変換の禁止 | conformance/types/no_implicit_conversion、ui/type_mismatch |
| §4.13 | 型推論・型注釈の要求 | conformance/types/inference、annotations_needed |
| §4.15 | null の不在 | conformance/types/no_null |
| §3.9・§3.10 | インポート・名前の解決と候補の提示 | conformance/modules/unresolved_import、unknown_name_suggestion |
| §5.6 | for と範囲・配列・可変参照の反復 | run/numeric_casts、run/iter_mut |
| §5.9 | `as` の飽和変換・128 ビット演算 | run/numeric_casts |
| §6.2・§6.5 | パターンの種類・参照に対する束縛 | conformance/patterns/nested_or、string_literals、exhaustive_ranges |
| §6.4 | 網羅性検査 | conformance/patterns/non_exhaustive、through_reference、ui/non_exhaustive |
| §6.1 | `let` の反駁不能性 | conformance/patterns/refutable_let |
| §7.2 | ムーブ・コピー | conformance/ownership/clone_fixes_move、copy_types、ui/use_after_move、borrowck-reject/use_after_move、move_in_loop、partial_move、move_out_of_ref、move_while_borrowed |
| §7.3 | drop の順序・drop フラグ | run/ownership_drop |
| §7.4 | 借用規則 | ui/borrow_conflict、borrowck-reject/mut_while_shared、two_mut_borrows、use_while_mut_borrowed、assign_while_borrowed、assign_through_shared、mut_borrow_of_immutable |
| §7.5 | NLL・二段階借用・反復子の無効化 | conformance/ownership/nll_ok、two_phase、borrowck-reject/iterator_invalidation、for_shared_ref_invalidation、for_mut_ref_invalidation、into_iter_held_across_push、iter_mut_aliasing |
| §7.6〜§7.8 | ライフタイム | conformance/ownership/lifetime_elision、missing_lifetime_pub、borrowck-reject/dangling_scope、escaping_via_vec、return_ref_to_local、struct_holding_ref_outlives、lifetime_mismatch |
| §7.9 | 初期化 | borrowck-reject/immutable_and_uninit |
| §7.10 | 実行時検査（オーバーフロー） | run/overflow |
| §8.2 | 単相化 | conformance/generics/monomorphization、run/traits_generics |
| §8.6 | 一貫性（孤児規則・重なり） | conformance/generics/orphan_rule、overlapping_impls、disjoint_by_bound |
| §8.10 | dyn Trait（v0.1 は未対応） | conformance/generics/dyn_unsupported |
| §8.11 | トレイトの境界の充足 | conformance/generics/trait_bound_missing |
| §9.2 | `?` と `From` の変換 | conformance/errors/try_conversion、run/errors_result |
| §9.3 | 未使用の Result | conformance/errors/unused_result、let_underscore_ok |
| §9.5 | パニックとフック | run/panic_hook |
| §10.2・§10.6 | コンパイル時評価・型の情報 | run/comptime_meta |
| §10.3 | サンドボックス | conformance/comptime/no_io、runtime_local、step_limit、panic_at_compile_time |
| §10.5 | 値引数 | run/comptime_params |
| §11.1 | unsafe 操作 | conformance/unsafe/raw_deref_requires_unsafe、extern_call_requires_unsafe |
| §11.5 | C FFI・`@repr(C)` | conformance/unsafe/ffi_ok、run/repr_c_enum |
| §13.6 | コレクション | run/hashmap、run/strings_iter |
| §14 | 診断の文面（日英） | ui/*.stderr.en・*.stderr.ja、tsr_diag の訳の欠落検出 |

## A.3 借用検査の反例集

`tests/borrowck-reject/` の 22 件は、それぞれ §7.1 の安全性の性質のどれかを破るプログラムである。

| テスト | 破る性質 | 期待するエラー |
|---|---|---|
| use_after_move | ムーブ後の使用 | E3001 |
| move_in_loop | ループの中のムーブ | E3001 |
| partial_move | 部分的にムーブした値の全体の使用 | E3001 |
| move_out_of_ref | 参照の先からのムーブ | E3013 |
| move_while_borrowed | 借用中のムーブ | E3006 |
| mut_while_shared | 共有借用中の可変借用 | E3002 |
| iterator_invalidation | 反復中のコレクションの変更（`iter()`） | E3002 |
| for_shared_ref_invalidation | 反復中のコレクションの変更（`for x in &v`） | E3002 |
| into_iter_held_across_push | 反復子を保持したままの変更 | E3002 |
| for_mut_ref_invalidation | 可変の反復中のコレクションの変更 | E3017 |
| two_mut_borrows | 可変借用の重複 | E3017 |
| use_while_mut_borrowed | 可変借用中の使用 | E3016 |
| assign_while_borrowed | 借用中の代入 | E3018 |
| iter_mut_aliasing | 可変の反復子を保持したままの代入 | E3018 |
| assign_through_shared | 共有参照を通した代入 | E3012 |
| mut_borrow_of_immutable | 不変の変数の可変借用 | E3011 |
| immutable_and_uninit | 不変の変数への再代入 | E3010 |
| dangling_scope | スコープを越えて生存する参照 | E3003 |
| escaping_via_vec | コレクションに入れた参照の逃避 | E3003 |
| struct_holding_ref_outlives | 参照を持つ構造体の生存期間 | E3003 |
| return_ref_to_local | 局所変数への参照を返す | E3004 |
| lifetime_mismatch | ライフタイムの関係の不足 | E3020 |
