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
| §2.10 条項 1・2 | 構文の誤りがあれば型の誤り・未使用の警告を出さない、`}` の後の同じ行の文（E0010、注記と `};` の修正案、英語・日本語） | ui/stmt_after_brace、syntax/stmt_after_brace_same_line |
| §1.5.1 | 整数リテラルの範囲 | conformance/types/int_literal_range |
| §1.5.4（生文字列の #） | `r#"…"#`・`r##"…"##`（中の `"`・`"#`、改行、空）、`br"…"`・`br#"…"#`、パターン・書式文字列での使用、生識別子 `r#名前` との区別、閉じていなければ E0002、整形で変わらない | run/raw_string_hashes、syntax/raw_string_hash_ok、syntax/raw_string_hash_unterminated |
| §4.2 条項 4 | 整数の overflowing_*（add・sub・mul・neg・pow・div・rem・shl・shr）、wrapping_div/rem/shl/shr、checked_shl/shr、saturating_div、midpoint（丸めの向き・あふれない）、*_add_signed（全幅の型・3 バックエンド） | run/int_overflowing_ops、types/int_overflowing_ok |
| §4.3 | 浮動小数点数の順序（total_cmp・partial_cmp）、NaN を考慮した min・max・clamp、関連定数と判定メソッド | run/float_ordering |
| §4.3 | 浮動小数点数に Ord を求めたときの total_cmp の案内 | ui/float_not_ord |
| §4.3 | 浮動小数点の数学関数・算術の補助・数学定数（3 つの実行方式とコンパイル時の評価でビット単位まで一致、引数の型、整数には使えない） | run/float_math、run/float_math_bits、types/float_math_ok、types/float_atan2_mixed、types/float_math_on_int |
| §4.12 | 暗黙の型変換の禁止 | conformance/types/no_implicit_conversion、ui/type_mismatch |
| §4.13 | 型の決まっていない数値リテラルへのメソッド呼出し（既定型で探す） | conformance/types/literal_method_default |
| §4.13 | 型推論・型注釈の要求 | conformance/types/inference、annotations_needed |
| §4.14 条項 4 | Sized の組込みの実装（具体的な型・型引数・str と dyn は実装しない）、手での実装（E2102）、T: Sized を str で呼ぶ（E2020）、where Self: Sized のメソッドを持つトレイトの dyn と、具体的な型での呼出し（3 バックエンド） | run/sized_trait、types/sized_impl_by_hand、types/sized_bound_str、generics/sized_maybe_ok |
| §4.15 | null の不在 | conformance/types/no_null |
| §3.4a | 共用体（配置、ビット列の読み替え、ジェネリクス、ManuallyDrop のフィールド、導出、局所の共用体、文脈依存の語） | run/union, conformance/items/union_ok, conformance/items/union_ident_ok, conformance/items/union_read_unsafe, conformance/items/union_lit_fields, conformance/items/union_pattern, conformance/items/union_field_drop, conformance/items/union_borrow_overlap, conformance/items/union_derive_debug, ui/union_errors |
| §3.8 条項 2a | `pub(package)` の項目・フィールド・メソッド・定数・型別名（同じパッケージでは使え、依存する別のパッケージからは E1011・E1001・E1020・E1019 と注記）、`pub(crate)` などは E0010、`tsr fmt` が `pub(package)` を保つ | items/pub_package_ok、syntax/pub_crate_rejected、run/pub_package、suite pub_package_visibility、tsr_fmt pub_package |
| §3.9・§3.10 | インポート・名前の解決と候補の提示 | conformance/modules/unresolved_import、unknown_name_suggestion、conformance/modules/i32（組込みの型名と同じ名前のパッケージ） |
| §3.12 | 条件付きコンパイル @cfg・std.target | run/cfg_target（Linux・Windows で別の項目が残る）、ui/cfg_errors、suite cfg_test_predicate |
| §5.8 参照の参照 | `&&T` → `&T`（クロージャの引数・`max_by` の比較）、`&&String`・`&&&String` → `&str`、`&mut &mut T` → `&mut T`、`&&Vec[T]` → `&[]T`、`&&mut T` → `&mut T` は E2001、寿命の短い参照を外した結果は E3003（3 バックエンド） | run/coerce_nested_refs、types/coerce_shared_to_mut_nested、ownership/coerce_nested_ref_dangling |
| §5.2 条項 3a | 複合代入の右辺が同じ `Vec` を読む（累積和・2 次元の DP・`VecDeque`・`HashMap` の値）、`Copy` な型の `a *= a`、右辺が参照のまま重なる `v[0] += &v[1]` は E3002（3 バックエンド） | run/compound_assign_index_rhs、ownership/compound_assign_rhs_ref_overlap |
| §5.6 | for と範囲・配列・可変参照の反復 | run/numeric_casts、run/iter_mut、generics/for_over_copied |
| §5.4.5 | DerefMut | run/deref_mut、conformance/types/deref_mut_user_type、deref_mut_generic_missing、rc_no_deref_mut、rc_no_deref_mut_coerce、ui/rc_deref_mut、borrowck-reject/deref_mut_immutable_box、deref_mut_while_shared、deref_mut_twice |
| §5.4.6 | 配列への可変な範囲添字 | run/array_range_index_mut、ownership/array_range_mut_ok、array_range_mut_requires_mut、array_range_mut_conflict、array_range_mut_closure_fnmut |
| §5.4.6 推論で決まる添字 | `HashMap`・`BTreeMap` の `m[&1]`（キーが i32・u8・i64）・`grid[&(x, y)]`・`let k = 1; m[&k]`、値の型が未定の HashMap、`Index[i32]`・`Index[u8]` を持つ型の `t[1]`、`HashMap[String, V]` の `m[&1]` は E2017（3 バックエンド） | run/index_infer_key、types/index_infer_key_no_impl |
| §6.2 | 配列・スライスのパターンと束縛して照合（`name @ pat`） | run/slice_patterns、patterns/slice_exhaustive、slice_non_exhaustive、array_non_exhaustive、slice_let_refutable、array_pattern_length、slice_pattern_type、slice_rest_by_value、generic_array_rest_binding_ok、rest_twice、at_binding、let_through_ref_irrefutable、ownership/slice_pattern_disjoint_mut、slice_pattern_overlap、array_pattern_partial_move、index_after_move、slice_pattern_move_out_of_ref |
| §6.2・§4 | 長さが型引数の配列のパターン（残りの束縛 `[N - k]T`・要素のムーブ・網羅性） | run/generic_array_patterns、patterns/generic_array_rest_binding_ok、generic_array_len_unknown、generic_array_non_exhaustive、generic_array_exact_reachable、types/array_len_sub_mismatch、array_len_sub_return_ok、ownership/generic_array_pattern_moves、generic_array_index_move |
| §4 | 配列の長さの式（`[N + M]T` など）・正規化・逆算・後回しの等式 | run/array_len_expr、types/array_len_expr_normalize_ok、array_len_expr_solve_ok、array_len_expr_mismatch、array_len_expr_no_solution、array_len_expr_ambiguous、array_len_deferred_mismatch、array_len_div_zero |
| §13.4 | f32 の表示（Display・Debug・指数・精度・符号・幅、f32 として最短の桁数） | run/float32_display |
| §13.4・§5.7 | ToString（自分の型・列挙型・dyn Display・ジェネリックな境界、固有のメソッドと自分のトレイトの優先） | run/to_string |
| §13.7 | 終わりのない範囲 a..、std.iter の反復子を作る関数、整数リテラルを含む zip の推論 | run/iter_sources |
| §13.7 | a.. が型の最大値に達するとパニック | run/range_from_overflow |
| §3.4.1 | 判別値の明示（as・match・derive(Ord, Hash)・@repr(C)・i64 の範囲・comptime・メモリ上の値） | run/enum_discriminants, conformance/items/discr_ok, ffi/struct_value（C の enum との受け渡し） |
| §3.4.1 | 判別値の誤り（フィールドを持つ列挙型、定数式でない、あふれ、重複、@repr(C) の範囲） | conformance/items/discr_with_fields, conformance/items/discr_not_const, conformance/items/discr_implicit_overflow, conformance/items/discr_duplicate, conformance/items/discr_repr_c_range, ui/enum_discr_errors |
| §8.13.1 | トレイトのメソッドの戻り値の impl Trait（既定の本体、具体的な型を返す実装、トレイトとメソッドの型引数、self の借用、組の中の位置） | run/rpitit, conformance/generics/rpitit_ok, conformance/generics/rpitit_borrows_self |
| §8.13.1 | 誤り（境界を満たさない、関連型の束縛の違い、形の違い、dyn にできない、引数の位置） | conformance/generics/rpitit_bound_unmet, conformance/generics/rpitit_assoc_mismatch, conformance/generics/rpitit_shape_mismatch, conformance/generics/rpitit_not_object_safe, conformance/generics/impl_trait_in_trait, ui/rpitit_errors |
| §13.5 | 文字列の範囲の添字（6 種類の範囲、String と &str、複数バイトの文字、部分文字列の部分） | run/str_range_index, conformance/types/str_range_index_ok |
| §13.5 | 文字列の範囲の添字の誤り（文字の境界でない・長さを超えるときの呼出し元の位置でのパニック、整数の添字、& のない取り出し） | run/str_range_index_boundary, run/str_range_index_oob, conformance/types/str_index_int, conformance/types/str_range_by_value, ui/str_index_int |
| §13.10a | std.any（TypeId、dyn Any の is・downcast_ref・downcast_mut、Box[dyn Any] の downcast、dyn Any + Send、スレッドをまたぐ受け渡し、TypeId をキーにした表、コンパイル時評価） | run/any, conformance/generics/any_ok |
| §13.10a・§7.12.3 | 短い参照を dyn Any にする・Any を要求する関数に渡す・'static でない型引数 | conformance/generics/any_local_ref, conformance/generics/any_short_ref_coerce, conformance/generics/any_short_ref_bound, conformance/generics/any_param_not_static, ui/any_errors |
| §13.10b | From から導く Into、自分自身・Box・Option への From、情報を失わない数値・文字の From | run/from_into, conformance/generics/into_from_ok |
| §13.10b | 変換の誤り（情報を失いうる数値の into、From と Into の重なり、自分自身への From の重なり） | conformance/generics/into_lossy_int, conformance/generics/into_from_conflict, conformance/generics/from_reflexive_conflict |
| §13.10b | TryFrom・TryInto（整数の縮小・符号の変換、From からの包括実装と Infallible、char、スライス・Vec から配列、利用者の型、? での変換）、誤りの型の違い・実装のない組・From との重なり・配列への参照の借用・Vec のムーブ、@derive(Debug) のフィールドのない構造体（§8.8） | run/try_from、run/derive_debug_empty、generics/try_from_ok、types/try_from_wrong_error_type、generics/try_into_no_impl、items/try_from_overlaps_from、ownership/try_into_array_ref_outlives、ownership/try_into_vec_moved、types/try_into_returns_result |
| §13.10b 項目 7a | `AsMut`（境界 `T: AsMut[[]i32]`・`S: AsMut[str]`、`Vec`・配列・`&mut Vec`・`String`・`Box` の実装、`Option.as_mut` が先に選ばれる、`Rc` は実装しない：E2020、3 バックエンド） | run/as_mut、types/as_mut_rc |
| §13.10b 項目 3a | `Vec.from(&s[..])`・`(&s[..]).into()`・`Vec.from(&arr)`・`&mut []T`、`Vec[u8]` を `&str`・`String` から、`Vec.from(VecDeque)`・`Vec.from(BinaryHeap)`、`String` を `char`・`&String`・`&mut str` から、`map(String.from)`、`Clone` でない要素のスライスは E2020（3 バックエンド） | run/from_vec_string、types/vec_from_slice_not_clone |
| §13.10c・§7.8 | Cow・ToOwned（Borrowed・Owned・to_mut・into_owned・From）、借用元より長く生きる Cow、トレイトのメソッドの呼出しが実装の見出しのライフタイムを守ること（From・Into） | run/cow、types/cow_owned_wrong_type、ownership/cow_borrowed_outlives、ownership/trait_impl_lifetime_link、ownership/into_impl_lifetime_link |
| §8.10.4 | dyn Trait の固有メソッド（定義したパッケージの外では E2031） | conformance/generics/dyn_inherent_impl, run/any |
| §13.9.1 | 標準入出力 std.io（行・バイト単位の読込みの共有バッファ、空の入力、Read・Write、UTF-8 の誤り、コンパイル時の読込み） | run/stdin_io（標準入力は stdin_io.in）, run/stdin_empty, conformance/comptime/stdin_at_comptime |
| §13.9.2 | std.time の Duration・Instant・SystemTime（作り方・読み方・演算と検査付きの演算・書式と精度・合計・sleep・UNIX_EPOCH・負になる引き算のパニック、u32 以外を掛ける・整数を足す誤り） | run/time_duration、run/time_duration_overflow、types/duration_ok、types/duration_mul_u64、types/duration_add_int |
| §13.6 | 配列の `concat`・`split_array`・`flatten` | run/array_len_expr、generics/array_concat_flatten_ok |
| §8.5・§8.6 | 長さの式を含む型を対象とする実装（`impl[comptime N] … for [N + 1]T`）の選択・重なり・comptime 引数の決定（E2074） | run/impl_len_expr、generics/impl_len_expr_ok、impl_len_expr_overlap、impl_len_expr_unconstrained、impl_len_expr_generic_no_impl、impl_len_expr_no_match |
| §8.5 条項 2（解決できない型） | 解決できない型を含む実装は E1007 だけを報告し E2052 を出さない、同じファイルの本当の重なりは E2052 | ui/impl_unresolved_no_overlap |
| §4.7・§8.5 | 掛け算を含む長さの式（多項式の正規化・定数での割り算・多項式の逆算・`[N * N]T` を対象とする実装） | run/array_len_poly、types/array_len_poly_normalize_ok、array_len_poly_solve_ok、array_len_poly_ambiguous、array_len_poly_no_solution、array_len_poly_mismatch、generics/impl_len_poly_ok、impl_len_poly_param_coefficient、impl_len_poly_no_match |
| §4.7 | 長さが決まらないときの診断（comptime 引数の名前・持ち主・等式） | ui/len_param_unknown |
| §4.7 | 解がない長さの等式の注記・後回しの等式の矛盾（E2073） | ui/len_no_solution、types/array_len_deferred_no_solution |
| §4.7 | 長さの式の表示（定数の係数を前に・括弧） | ui/len_display |
| §4.7 | 長さの式の不一致で宣言の型注釈を指す | ui/len_decl_label、len_no_solution |
| §3.1・§9.3 | `@must_use` の警告（関数・型・トレイトのメソッド・理由の注記）と未知の属性の警告 | ui/must_use、unknown_attr |
| §3.5a | static・const の値の関数ポインタ（関数名・クロージャ・配列・構造体・Option） | run/static_fn_ptr、items/static_fn_ptr_ok |
| §3.2.1 条項 1〜3 | `self: Box[Self]`・`mut self: Box[Self]` のメソッド（具体的な型・`Box[dyn Trait]` からの呼出し、状態遷移、既定メソッド、ジェネリクス、連結リストの反転、drop の順序、大きさ 0 の型、3 バックエンド・valgrind）、`self: Self`・`&Self`・`&mut Self`、使えない self の型（E0020）、Box でない値・参照の先の Box・受け手の形の不一致（E2036・E3013・E2035） | run/box_self_state、run/box_self_methods、syntax/bad_self_type、types/box_self_not_boxed、ownership/box_self_through_ref、items/box_self_impl_mismatch |
| §5.4.3 | 型の違う値の比較（`String == &str`、`Vec[T] == [N]T`、`Box[T] == T`、`&T == T`）と、そろわない型の E2001 | run/cmp_mixed_types、types/cmp_mixed_no_common |
| §15.1.4 | null ポインタ最適化（`Option[Box[T]]`・`Rc`・`Arc`・`Box[dyn Tr]`・それらを持つ構造体とタプル、drop） | run/option_box_niche |
| §13.5 | 文字の性質（Alphabetic・Uppercase・Lowercase・White_Space・数字）と大文字・小文字の変換（`ß` → `SS`、語末のシグマ）、Unicode の空白での `trim`・`split_whitespace` | run/unicode_char |
| §7.2 | let の分割で場所から直接束縛する（Copy の欄の取り出し、Copy でない欄の部分的なムーブ、列挙型、入れ子の場所、参照の参照外し、drop の順序） | run/let_destructure_partial, conformance/ownership/let_destructure_copy_ok |
| §7.2・§7.3 | let の分割の誤り（ムーブした欄の使用、参照越しのムーブ、Drop を実装する型からのムーブ） | conformance/ownership/let_destructure_moved_field, conformance/ownership/let_destructure_ref_move, conformance/ownership/let_destructure_drop_type |
| §7.8 | ライフタイムどうしの境界 `'b: 'a`（型引数の並び・where 節・`'static`・メソッド・トレイトの宣言、呼出し側の検査、型の定義とトレイトの実装のメソッドでの禁止） | run/lifetime_bounds、conformance/ownership/lifetime_bound_caller、lifetime_bound_missing、lifetime_bound_on_struct、lifetime_bound_on_impl_method |
| §13.7 | `ExactSizeIterator`（スライス・Vec・配列・VecDeque・BTreeMap・範囲・適合子）と `enumerate`・`take`・`skip`・`step_by`・`zip` の末尾からの反復 | run/exact_size_iter |
| §6.3 | `match` のガードは束縛への共有参照で評価し、真になってから値を移す | run/match_guard_by_ref、ownership/guard_fallback_uses_value_ok、guard_then_mutate_ok、guard_move_binding、guard_mutate_binding、guard_mut_ref_binding_write、guard_moved_then_used |
| §6.3 条項 3 | match の let チェーンのガード：途中で失敗したときの一時的な値の drop・次の腕への移行・同じ名前の束縛・参照の対象・副作用の順序（3 バックエンド、valgrind）、腕の束縛からの移動（E3013）、ガードのある腕は網羅性に数えない（E2007） | run/match_if_let_guard、patterns/if_let_guard_move_binding、patterns/if_let_guard_not_exhaustive |
| §6.3.1 | `matches(式, パターン if ガード)`（列挙子・`|`・範囲・参照の既定の束縛・`ref`・ガード・let チェーンのガード・改行と末尾の `,`・struct のパターン、`matches` という関数・変数があれば普通の呼出し、`str.matches` メソッド、3 バックエンド）、反駁不能なら W0004 | run/matches_builtin、patterns/matches_ok、patterns/matches_user_fn、patterns/matches_irrefutable |
| §5.5.3 | let チェーン（`if`・`while` の条件で let と条件を `&&` でつなぐ。値は続く条件が真になってから移す） | run/let_chains、patterns/let_chain_ok、let_chain_not_in_else、syntax/let_outside_cond、let_in_parens、ownership/let_chain_fallback_ok、let_chain_move_in_cond、let_chain_mutate_in_cond、let_chain_moved_after、let_chain_committed_before_next_let |
| §7.4 | &mut を経由した書込みと変数の mut | ownership/write_through_mut_ref_field、write_through_shared_in_mut_ref、reassign_mut_ref_field_needs_mut |
| §5.5.3 | if let | run/if_let_labels、conformance/patterns/if_let_forms、types/if_let_without_else_unit、borrowck-reject/if_let_mut_borrow_then_read、if_let_moves_scrutinee |
| §5.6 | while let・ラベル付きの break/continue | run/if_let_labels、let_else_comptime、conformance/patterns/if_let_forms、syntax/undeclared_label、label_in_closure、label_on_block、types/labeled_break_value_in_while、borrowck-reject/while_let_borrow_then_push、labeled_break_dangling |
| §5.6.1 | ラベル付きブロック（値・入れ子のループからの脱出・ムーブ・定数の中） | run/labeled_block, conformance/syntax/labeled_block_ok |
| §5.6.1 | ラベル付きブロックの誤り（ラベルのない break、continue の対象、値の型の不一致） | conformance/syntax/labeled_block_unlabeled_break, conformance/syntax/labeled_block_continue, conformance/types/labeled_block_type_mismatch |
| §5.7 | メソッドの探索（値渡しの self を先に選ぶ） | generics/method_by_value_first |
| §5.7 | 単位構造体の `A.m(…)`：self を除いた引数の数なら値 A のメソッド呼出し（固有・トレイト・値渡しの self・型引数）、すべての引数なら関連関数としての呼出し | run/unit_struct_method, conformance/items/unit_struct_method_ok |
| §5.7 | 単位構造体の `A.m(…)` の誤り（引数の数が合わない、self を取らない関連関数） | conformance/items/unit_struct_method_arg_count, conformance/items/unit_struct_assoc_fn_no_self |
| §5.7.2 条項 5 | 別々のトレイトの同じ名前のメソッド：具体的な型への実装（E2101）・型引数の境界（E2101）、トレイトを通した呼出し、囲む impl のトレイトを選ぶ、値渡しの self を先に選ぶ（3 バックエンド） | run/method_ambiguity_explicit、types/method_ambiguous_traits、generics/method_ambiguous_bounds、generics/method_ambiguous_own_impl_ok |
| §5.9 | `as` の飽和変換・128 ビット演算 | run/numeric_casts |
| §5.9 | 型強制を明示する as（トレイトオブジェクト・スライス・関数ポインタ・上位トレイト・&mut → &、型強制できない組合せ） | run/as_coercion、types/as_coercion_ok、types/as_coercion_bad、types/as_coercion_not_impl |
| §5.11.1 | クロージャの捕捉と借用 | run/closures、closures_methods、conformance/ownership/closure_captures、closure_capture_shared_ref_copy、borrowck-reject/closure_capture_then_mutate、closure_mut_capture_then_read、closure_capture_then_move、move_closure_use_after、closure_mut_capture_immutable、closure_not_mut、two_mut_closures |
| §5.11.2 | Fn・FnMut・FnOnce | conformance/generics/closure_kind_mismatch、closure_fnonce_as_fnmut、call_fnmut_through_ref、call_fnonce_through_ref、borrowck-reject/fnonce_called_twice |
| §5.11.2 条項 7 | クロージャの Copy・Clone（Copy の捕捉だけなら値で何度も渡せる、String を捕捉するクロージャの clone、参照で捕捉するクロージャの複製、Map・Filter の clone、3 バックエンド・valgrind）、String を捕捉すると Copy でない E3001、可変参照で捕捉すると Copy・Clone でない | run/closure_copy_clone、ownership/closure_not_copy、ownership/closure_mut_not_copy |
| §5.11.3 | 関数ポインタへの変換・寿命・環境の drop | run/closures_fn_ptr、closures_drop、conformance/types/closure_to_fn_ptr、borrowck-reject/closure_escapes_scope、closure_in_loop_dangling、closure_result_borrows_capture、closure_returns_env |
| §5.6 | 文字の範囲の反復（`'a'..'f'`・`'a'..='z'`・`'a'..`、サロゲートを飛ばす、逆順、size_hint、U+10FFFF を越えるとパニック）、char と整数の混じった範囲、浮動小数点の範囲 | run/char_range、run/char_range_from_overflow_panic、types/char_range_ok、types/char_range_mixed_int、types/float_range_not_iterator |
| §5.6 項目 6b | 浮動小数点数の範囲の `contains`（f64・f32、`..`・`..=`、端・`-0.0`・NaN・端が NaN、整数の範囲と並べて、`Ord` のない型は E2020、3 バックエンド） | run/float_range_contains、types/range_contains_not_ord |
| §5.6 項目 6c | 範囲の `is_empty`（整数・i64・char・String・f64・f32、NaN の端、反復し終えた `a..=b`、`0u8..=255` を数え終えた後）、`RangeInclusive.new`・`start`・`end`・`into_inner`、`new` の範囲での添字、`Ord` のない型の is_empty は E2020（3 バックエンド） | run/range_methods、types/range_is_empty_not_ord |
| §6.2・§6.5 | パターンの種類・参照に対する束縛 | conformance/patterns/nested_or、string_literals、exhaustive_ranges |
| §6.2 条項 3a | 片側を省いた範囲のパターン（`1..`・`..=-1`・`..10`、`u8`・`char`・`i64` の最小値、`Some(40..)`・タプル・スライスの中、`matches`、`_` なしの網羅、3 バックエンド）、省いた端を含めた網羅性（E2007）、`a..=`（E0019） | run/range_pattern_half_open、patterns/range_half_open_ok、patterns/range_half_open_nonexhaustive、syntax/range_pattern_no_end |
| §6.2 条項 3b | 範囲の端点の const・型の関連定数・Self の関連定数・`-` 付き・整数の演算で作った定数・char の定数、関連定数のパターン（`u8.MAX`）、関連定数の値による網羅性、入れ子・`..=HI`・`HI..`（3 バックエンド・valgrind）、畳み込めない定数・局所変数の端点（E0016）、定数の型の不一致（E2001）、関連定数の範囲の網羅漏れ（E2007） | run/range_pat_consts、syntax/range_pat_const_not_literal、syntax/range_pat_local_bound、types/range_pat_const_type_mismatch、types/range_pat_assoc_const_nonexhaustive |
| §6.5 条項 1a | `ref`・`ref mut` の束縛（match・if let・let・構造体の省略形・`@`・スライスの残り・引数、照合の後も対象を使える、3 バックエンド）、不変の場所の `ref mut` は E3011、`&` の先は E3012、借用中の移動は E3006 | run/ref_patterns、patterns/ref_binding_ok、ownership/ref_mut_immutable、ownership/ref_move_while_borrowed |
| §6.4 | 網羅性検査 | conformance/patterns/non_exhaustive、through_reference、ui/non_exhaustive |
| §6.1 | `let` の反駁不能性、反駁不能な if let の警告 | conformance/patterns/refutable_let、irrefutable_if_let_warns |
| §6.1.1 | let … else | run/if_let_labels、let_else_comptime、conformance/types/let_else_must_diverge、ownership/let_else_immutable、ui/let_else_not_diverging、borrowck-reject/let_else_borrow_then_push |
| §6.8 | 分割代入（交換、関数の返す組、ムーブする値、ネスト・_・..、配列、構造体・タプル構造体・唯一のバリアント、フィールド・参照先・添字、式としての代入）、不変の変数・場所でない要素・反駁可能・要素の数・複合代入・_ の位置・.. の位置と数・借用中・型の不一致、1つの式の中での2度のムーブ | run/destructure_assign、patterns/destructure_assign_ok、ownership/destructure_assign_immutable、types/destructure_assign_not_place、patterns/destructure_assign_refutable、types/destructure_assign_arity、types/destructure_compound_assign、syntax/underscore_expr、syntax/struct_lit_bare_rest、syntax/destructure_assign_two_rests、ownership/destructure_assign_borrowed、types/destructure_assign_mismatch、ownership/destructure_assign_double_move、ownership/call_args_double_move、ownership/array_elems_double_move、ownership/struct_fields_double_move |
| §6 配列パターン | 長さが未定の配列を .. のないパターンで照合すると要素の数が長さになる（array_windows・array_chunks・get_disjoint_mut・from_fn、3 バックエンド）、決まった後の別の長さは E2070 | run/array_pattern_len_infer、generics/array_pattern_infer_len_ok、types/array_pattern_infer_len_mismatch |
| §7.2 | ムーブ・コピー | conformance/ownership/clone_fixes_move、copy_types、ui/use_after_move、borrowck-reject/use_after_move、move_in_loop、partial_move、move_out_of_ref、move_while_borrowed |
| §7.3 | drop の順序・drop フラグ・部分ムーブ後の drop・一時値の延長 | run/ownership_drop、closures_drop、temp_lifetime、conformance/ownership/partial_move_then_borrow、ui/temporary_dropped、borrowck-reject/temporary_dropped |
| §7.2a | Box の中身のムーブ（`*b`・引数・戻り値・値で取るメソッドの受け手・フィールド・`**b`・match・if let・let の分解、借りるだけなら Box は残る、Copy の中身、クロージャの捕捉、残りのフィールドの drop、3 バックエンド）、ムーブ後の使用は E3001、借用中は E3006、`&Box` からは E3013 | run/box_move_out、ownership/box_move_out_ok、ownership/box_move_out_twice、ownership/box_move_out_through_ref |
| §7.2a 条項 5 | Box の変数の中身のフィールドの個別のムーブ（連結リストの pop、引数・let・クロージャの引数、残りのフィールドの読み書きと drop の順序、`*b = v` で入れ直す、条件付きのムーブ、3 バックエンド・valgrind）、同じフィールドを2度ムーブ・ムーブしたフィールドを使う・丸ごと使う（E3001） | run/box_partial_move、ownership/box_partial_move_twice、ownership/box_partial_move_then_whole、ownership/box_move_out_twice |
| §7.4 | 借用規則 | ui/borrow_conflict、borrowck-reject/mut_while_shared、two_mut_borrows、use_while_mut_borrowed、assign_while_borrowed、assign_through_shared、mut_borrow_of_immutable |
| §7.4 条項 2 | drop の必要な値（String・フィールド）への借用中の代入は E3018 だけ（古い値の drop の E3003 を重ねない） | ui/assign_while_borrowed_drop |
| §7.5 | NLL・二段階借用・反復子の無効化 | conformance/ownership/nll_ok、two_phase、borrowck-reject/iterator_invalidation、for_shared_ref_invalidation、for_mut_ref_invalidation、into_iter_held_across_push、iter_mut_aliasing |
| §7.6〜§7.8 | ライフタイム | conformance/ownership/lifetime_elision、missing_lifetime_pub、borrowck-reject/dangling_scope、escaping_via_vec、return_ref_to_local、struct_holding_ref_outlives、lifetime_mismatch、implied_outlives_caller、conformance/ownership/implied_outlives、cell_invariant |
| §7.7 | impl の見出しでのライフタイムの省略（&T・'_・型の引数の省略、トレイトの引数と Self 型、借用検査、'static ではないこと） | run/impl_header_elision、ownership/impl_header_elision_ok、ownership/impl_header_elision_escape、ownership/impl_header_elision_not_static |
| §7.9 | 初期化 | borrowck-reject/immutable_and_uninit |
| §7.10 | 実行時検査（オーバーフロー・RefCell） | run/overflow、refcell_panic |
| §7.11 | 内部可変性（Cell・RefCell）と共有所有（Rc・Weak） | run/cell_refcell、rc_weak、refcell_panic、conformance/ownership/cell_invariant、borrowck-reject/refcell_ref_outlives、refcell_guard_outlives、cell_store_short_ref |
| §7.12 | スレッドと共有（Send・Share・unsafe impl・'static の境界・Arc・Mutex・Condvar・チャネル・static） | run/threads、sync、threads_contended、conformance/concurrency/rc_not_send、arc_cell_not_send、share_cell_ref、raw_ptr_not_send、structural_send_ok、unsafe_impl_send_ok、safe_impl_unsafe_trait、unsafe_impl_safe_trait、spawn_borrow_local、param_not_static、param_static_ok、static_str_ok、conformance/statics/static_not_share、static_atomic_ok、ui/thread_rc_not_send、borrowck-reject/spawn_borrow_local |
| §7.12.9 | スコープ付きスレッド（入れ子を含む） | run/scoped_threads、conformance/concurrency/scope_ok、scope_race、scope_borrow_inner_local、scope_move_capture、scope_closure_called_twice、scope_rc_not_send、ui/scope_race、borrowck-reject/scope_race、scope_borrow_inner_local、run/scoped_threads_nested、conformance/concurrency/scope_nested_race、scope_nested_borrow_thread_local、scope_nested_move_capture、scope_nested_other_scope、scope_nested_via_closure、scope_nested_rebind_ok、ui/scope_nested_other_scope、borrowck-reject/scope_nested_race、scope_nested_other_scope |
| §8.2 | 単相化 | conformance/generics/monomorphization、run/traits_generics |
| §8.1.1 | where 節 | run/where_bounds、conformance/generics/where_clause_forms、where_bound_missing、where_impl_unsatisfied |
| §8.1.1 条項 4a | 構造体のリテラル・タプル構造体・バリアントのコンストラクタ・単位バリアントで型の境界を課す（where 節・FnMut の &str 引数・後で代入して決まる単位バリアント、3 バックエンド・valgrind）、境界を満たさない構造体のリテラル・バリアント（E2020）、推論した引数の型にないメソッド（E2036） | run/struct_closure_infer、types/struct_lit_bound_unsatisfied、types/variant_ctor_bound_unsatisfied、types/struct_closure_bound_mismatch |
| §8.1.2 | 関連型を束縛する境界 | run/where_bounds、conformance/generics/assoc_binding_mismatch、assoc_binding_in_body、assoc_binding_outside_bound、assoc_binding_unknown、assoc_binding_duplicate、ui/assoc_binding_mismatch |
| §8.4 | 関連型の境界（射影を反復子として使う、Copy・Debug の境界、実装が満たさないときの誤り） | conformance/generics/assoc_bound_ok, conformance/generics/assoc_bound_copy, conformance/generics/assoc_bound_unmet, conformance/generics/assoc_bound_proj |
| §8.4 条項 5 | 正規化できない射影（`J.Item`・`C.IntoIter.Item`）を引数・戻り値に持つクロージャ（map・for_each・filter・fold・enumerate、`where C.Item: Display`・`Debug`・`Ord`、Vec・&Vec・配列・Chars、3 バックエンド）、クロージャの引数の型の不一致（E2020）、境界のないメソッド（E2036） | run/generic_iter_closure、types/generic_iter_closure_mismatch |
| §4.2、§13.2.1、§13.5、§13.7 | 標準ライブラリの追加（as_deref、size_hint・rposition、整数の from_str_radix・ビット操作・バイト列・ユークリッド除算・対数・平方根、split_inclusive・get） | run/std_additions |
| §4.2 | 符号付き整数の `signum`（6 つの型、MIN・MAX・0、`map` の中、3 バックエンド）、符号なし整数にはない（E2036） | run/int_signum、types/unsigned_no_signum |
| §4.2 reverse_bits | 12 の整数型の `reverse_bits`（境界の値・符号付き・MIN・2 回で元に戻る、3 バックエンド） | run/int_reverse_bits |
| §4.2 BITS・長さの as | 12 の整数型の `BITS`、`u32.BITS - x.leading_zeros()`、`const` の初期化式・配列の長さ・型の長さでの `u16.BITS as usize`・`u8.MAX as usize`・`A.N * 2`・`300 as u8`（44）、符号付きの型への越え（`u8.MAX as i8`）は E4005（3 バックエンド） | run/int_bits、types/array_len_cast_overflow |
| §8.4.1 | トレイトの関連定数（既定値、実装の値、型引数・Self からの参照、ジェネリックな実装） | run/trait_assoc_const, conformance/generics/trait_const_ok |
| §8.4.2 | ジェネリックな関連型（型引数の族、貸し出し反復子、境界と where 節、引数の数、借用） | run/gats, conformance/generics/gat_family_ok, conformance/generics/gat_bound_ok, conformance/generics/gat_arg_count, conformance/generics/gat_impl_generics, conformance/generics/gat_distinct_args, conformance/generics/gat_bound_unmet, conformance/generics/gat_lending_twice, conformance/generics/gat_lending_static, ui/gat_impl_generics |
| §8.1 | 型引数の既定値（宣言・省略・置き換え）と、書けない位置・順序の誤り | conformance/generics/param_default_ok, conformance/generics/param_default_fn, conformance/generics/param_default_order |
| §8.7 | 演算子のトレイト（右辺の型 Rhs、左辺がプリミティブ型の組、複合代入のトレイト、ビット・シフト・Not、プリミティブ型の実装を使うジェネリックなコード） | run/operator_traits |
| §8.7 | 複合代入の Op への後退（Output が左辺の型でなければ誤り）、実装のない右辺の型の案内 | conformance/generics/op_assign_fallback, conformance/generics/op_assign_output_mismatch, ui/binop_rhs_type |
| §8.7 | `Ord` の既定メソッド `max`・`min`・`clamp`（利用者の型・型引数、Ord を実装しない型の誤り） | generics/ord_max_min_ok、generics/ord_max_without_ord、run/collection_apis |
| §8.7 条項 3a | 右辺の参照外し（`String + &String`・`&&String`・`&Box[String]`・`&mut String`、`+=`、利用者の `Add[&V]` に Deref で `V` になる型の参照）、借用の規則は変わらない（`s + &s` は E3006）、見つからなければ E2025 | run/op_rhs_deref、types/op_rhs_deref_ok、types/op_rhs_deref_no_impl |
| §8.7 条項 3b | 参照型への演算子の実装（`&V + &V`・`&V + V`・`V + &V`・`&V * i64`・`-&V`・`!&F`、変数の参照 `r + r`、ループでの `&acc + v`、高階トレイト境界 `for['r] &'r T: Add[&'r T, Output = T]` のジェネリックな関数、数値の参照は組込みのまま、3 バックエンド・valgrind）、値の型にだけ実装があるときの `&a + &b`（E2025） | run/ref_op_impls、types/ref_op_value_impl_only |
| §8.8 条項 4 | 列挙型の `@derive(Default)` と `@default`（行を分けた属性・データを持つバリアントとの混在・ジェネリックな列挙型・構造体のフィールドとして、3 バックエンド）、`@default` がない・2つある・データを持つバリアント・導出しない列挙型（E2051）、未知のバリアントの属性（W0006） | run/derive_default_enum、items/derive_default_enum_none、items/derive_default_enum_many、items/derive_default_enum_not_unit、items/default_attr_without_derive |
| §8.4.1 | 関連定数の定義の不足・型の違い・トレイトにない定数・値のない定数・トレイトオブジェクトの禁止 | conformance/generics/trait_const_missing, conformance/generics/trait_const_ty_mismatch, conformance/generics/trait_const_not_member, conformance/items/const_without_value, conformance/generics/trait_const_not_object_safe |
| §8.4.1 | 配列の長さの関連定数（T.N・Self.N・A.N、固有の関連定数、長さの式の中、構造体のフィールド、トレイトの既定値、型引数を持つトレイト、関数で初期化した定数、[v; T.N]） | run/assoc_const_len, conformance/generics/assoc_const_len_ok |
| §8.4.1 | 配列の長さの関連定数の誤り（実装の長さの違い、別の型引数の定数、見つからない定数、境界のない型引数、値の違う具体的な型） | conformance/generics/assoc_const_len_impl_mismatch, conformance/generics/assoc_const_len_other_param, conformance/generics/assoc_const_len_unknown, conformance/generics/assoc_const_len_unbounded, conformance/generics/assoc_const_len_value_mismatch, ui/assoc_const_len_errors |
| §4 | 長さが comptime 引数の `[v; N]` を単相化した長さで作る | run/repeat_generic_len |
| §8.12 | 関数のトレイトの実装の禁止 | conformance/generics/fn_trait_impl |
| §8.12.1 | 高階トレイト境界 for['a]（境界・where 節・dyn・関数ポインタ型、許されていない引数から戻り値を作る値の検査） | run/hrtb, conformance/ownership/hrtb_ok, conformance/ownership/hrtb_closure_flow, conformance/ownership/hrtb_fn_flow, conformance/ownership/hrtb_dyn_flow, conformance/ownership/hrtb_fn_ptr_flow, conformance/ownership/hrtb_forward_bound, ui/hrtb_flow |
| §8.12.1 | Fn 境界の引数の省略した参照は高階：戻り値の型引数へ引数の参照を返すクロージャ・関数・内側の参照は拒否し、引数から作った値・束縛の外のライフタイムの参照・戻り値の省略した参照は許す | generics/fn_bound_elided_ref_escape、generics/fn_bound_elided_fn_item_escape、generics/fn_bound_elided_inner_escape、generics/fn_bound_elided_ok |
| §8.12.2 | クロージャが引数の参照を捕捉した値にしまう・捕捉した参照を引数にしまう（for_each・filter の重複除去・直接呼出し・&mut で何度も渡す・dyn Fn に入れるしまわないクロージャ、3 バックエンド・valgrind）、高階の Fn 境界・dyn Fn に渡す（E3020）、しまった参照が先に無効になる（E3003） | run/closure_store_param_ref、ownership/closure_param_ref_hrtb、ownership/closure_param_ref_dyn、ownership/closure_param_ref_outlived |
| §8.12.3 | 呼出し先の境界を通じた借用：`collect`・`Vec.from_iter`・`map(Some)`・`map(関数)`・`map(クロージャ)` の結果が元の値を借用する（ムーブ・drop は E3006）。参照を返さない `map` は借用しない | ownership/collect_borrows_source、ownership/from_iter_borrows_source、ownership/map_ctor_borrows_source、ownership/map_closure_borrows_source、run/ctor_fn_value |
| §8.12.3 条項 5・5a | 引数と関係のない参照を返すクロージャの結果は借用しない（文字列リテラル・static の要素、3 バックエンド）、引数の参照を捕捉したクロージャを集めた結果は借用する（E3006） | run/closure_flow_precise、ownership/collect_closures_capture_source |
| §7.8 | 関数ポインタ・Fn 境界を持つ値の呼出しの戻り値をそのまま返すときのライフタイムの検査 | conformance/ownership/fn_ptr_call_static, conformance/ownership/fn_bound_call_static |
| §7.12.6・§7.12.7 | recv_timeout・recv_deadline（Timeout・Disconnected・容量 0）、Condvar.wait_timeout・wait_timeout_while、Barrier（leader・複数回）、wait_timeout がガードをムーブすること、Duration 以外を渡すこと | run/sync_timeouts、run/barrier_rounds、concurrency/barrier_share_ok、ownership/wait_timeout_guard_moved、types/recv_timeout_not_duration |
| §7.12.11 | スレッドごとの値（with・Cell と RefCell の便利なメソッド・スレッドごとに別の値）、スレッドの終わりの drop の順序と後始末の中の try_with、init の中での再使用・後始末の中の with のパニック、Send でない T、参照の持ち出し・捕捉する init・局所変数の LocalKey・Rc をほかのスレッドへ | run/thread_local、run/thread_local_drop、run/thread_local_reinit_panic、run/thread_local_destroyed_panic、concurrency/thread_local_ok、concurrency/thread_local_ref_escape、concurrency/thread_local_capturing_init、concurrency/thread_local_not_static、concurrency/thread_local_rc_to_thread |
| §7.12.12 | スレッドの取っ手（最初のスレッドの ThreadId(1)・"main"、spawn と JoinHandle.thread() の識別子が同じ、Builder の名前・stack_size・spawn_scoped、先に unpark した park、別のスレッドからの unpark、park_timeout、`current().name()` の一時値の借用は E3003、3 バックエンド） | run/thread_api、ownership/thread_name_temporary |
| §7.11.6・§7.12.10 | OnceCell・LazyCell・OnceLock・LazyLock・Once（static、多数のスレッドからの同時初期化、get_or_try_init の失敗、参照がセルより長く生きないこと、Share でない型の static） | run/once_lock、run/once_lock_contention、concurrency/once_lock_static_ok、concurrency/oncecell_not_share、concurrency/lazylock_rc_static、ownership/oncecell_ref_outlives、types/once_lock_set_wrong_type |
| §7.11.4・§13.6 | Box・Rc・Arc がスライスと str を指す（配列からの型強制、From、collect、into_boxed_slice・into_boxed_str・into_vec・into_string、leak、HashMap のキー、別スレッドの Arc[str]、要素の drop、演算子の結果の drop）、push のない Box[[]T]・整数からの Rc[str]・要素の型の不一致・leak と into_vec のムーブ・Rc[str] は Send でない・Box.new("a")・中身への参照の生存期間 | run/unsized_ptrs、run/unsized_ptrs_drop、generics/unsized_ptrs_ok、types/boxed_slice_no_push、generics/rc_str_from_int、types/boxed_slice_elem_mismatch、ownership/vec_leak_moves、ownership/boxed_slice_into_vec_moves、concurrency/rc_str_not_send、types/box_str_from_ref、ownership/boxed_slice_ref_outlives |
| §7.11.4 条項 3a | `make_mut`（唯一の参照は複製しない、共有なら複製して付け替え、弱参照だけなら移して切り離す）・`unwrap_or_clone`（`Rc`・`Arc`、別のスレッドからも）、どの値も1回だけ drop、`T: Clone` でなければ E2020 | run/rc_make_mut、types/rc_make_mut_ok、types/rc_make_mut_not_clone |
| §8.13 | 引数・戻り値の位置の `impl Trait`（匿名の型引数、不透明な型の推論と境界、単相化） | run/impl_trait, conformance/generics/impl_trait_ok |
| §8.13 | `impl Trait` を書けない位置、中身の型の再帰・境界の不足、境界外のメソッド、別の不透明な型、自動トレイトを漏らさない | conformance/generics/impl_trait_in_let, conformance/generics/impl_trait_in_trait, conformance/generics/impl_trait_recursive, conformance/generics/impl_trait_bound_unmet, conformance/generics/impl_trait_hidden_method, conformance/generics/impl_trait_distinct, conformance/generics/impl_trait_no_send_leak |
| §8.13 | 不透明な型の生存期間（局所変数の借用、引数の借用の保持、境界のライフタイム） | conformance/ownership/impl_trait_borrows_local, conformance/ownership/impl_trait_captures_arg, conformance/ownership/impl_trait_bound_lifetime |
| §8.13 | 入れ子の impl Trait（関連型の束縛・Fn の戻り値、引数の位置、トレイトのメソッド、中身の推論と境界、呼び出す側からの不透明さ、書けない位置） | run/nested_impl_trait、generics/impl_trait_nested_ok、generics/impl_trait_nested_opaque、generics/impl_trait_nested_bound、generics/impl_trait_nested_trait_method、generics/impl_trait_nested_where |
| §8.13.1 条項 6 | トレイトのメソッドの戻り値の入れ子の impl Trait（Item = impl Display、impl Fn(i32) -> impl Display、二重の入れ子、ジェネリックな呼出し、3 バックエンド）、Fn の戻り値が境界を満たさない実装は E2098 | run/rpitit_nested_fn_output、types/rpitit_nested_fn_output_bound |
| §8.6 | 一貫性（孤児規則・重なり） | conformance/generics/orphan_rule、overlapping_impls、disjoint_by_bound |
| §8.10 | dyn Trait（型強制・vtable・上位トレイト・drop・ライフタイム） | run/dyn_trait、dyn_trait_std、conformance/generics/dyn_not_object_safe_static、dyn_not_object_safe_by_value、dyn_not_object_safe_generic、dyn_not_object_safe_uses_self、dyn_not_object_safe_gat、dyn_not_object_safe_supertrait、dyn_not_implemented、dyn_shared_to_mut、dyn_multiple_traits、dyn_lifetime_bound、ui/dyn_not_object_safe、borrowck-reject/dyn_box_borrowed_local、dyn_ref_outlives、dyn_borrow_then_assign |
| §8.10.1・§8.10.2 | `dyn Tr + Send`・`+ Share`（自動トレイトの要求、減らす変換） | conformance/generics/dyn_send_ok、dyn_send_not_send、dyn_add_auto_trait、dyn_without_send_to_thread、ui/dyn_fn_errors |
| §8.10.6 | `dyn Fn`・`dyn FnMut`・`dyn FnOnce`（呼出し・Box[dyn FnOnce] の消費・推論・ライフタイム） | run/dyn_fn、dyn_fn_threads、conformance/generics/dyn_fn_ok、dyn_fnonce_through_ref、dyn_fnmut_through_shared、dyn_fn_wrong_signature、dyn_fn_kind_too_weak、ui/dyn_fn_not_static、borrowck-reject/dyn_fn_captures_local、dyn_fn_ref_outlives |
| §8.10.3 | 関連型の値を書く dyn（`Box[dyn Iterator[Item = T]]`・`&mut dyn Iterator`・`+ Send`・自作トレイトと上位トレイト・上位トレイトへの変換・既定の総称メソッドを dyn から呼ぶ、書き忘れ・値の不一致・知らない名前・dyn から呼べないメソッド・ジェネリックな関連型） | run/dyn_assoc_iterator、run/dyn_assoc_trait、generics/dyn_assoc_ok、generics/dyn_assoc_missing、generics/dyn_assoc_mismatch、generics/dyn_assoc_unknown、generics/dyn_method_unavailable、generics/dyn_not_object_safe_gat |
| §8.10.2 | `Rc[T]`・`Arc[T]`・`Weak[T]` から `dyn Trait` への型強制・上位トレイトへの変換、`Rc[dyn Fn]`・`Arc[dyn Fn]` の呼出し、中身の drop と領域の解放 | run/rc_dyn、run/rc_dyn_fn、generics/rc_dyn_ok、generics/rc_dyn_fnmut_call、generics/rc_dyn_not_implemented、generics/arc_dyn_not_send、generics/rc_dyn_lifetime_escape |
| §8.10.1 条項 2a | dyn A + B：両方のメソッド・順序によらない同じ型・drop・Send/Share/関連型の値との組合せ・ジェネリックな引数・dyn A への変換（3 バックエンド）、重複（E2019）、Fn 系との組合せ（E2019）、オブジェクト安全でない主トレイト（E2066）、関連型の値の書き忘れ（E2099）、片方だけ実装する型（E2020） | run/dyn_multi_trait、generics/dyn_multi_trait_ok、generics/dyn_multiple_traits、types/dyn_multi_fn_trait、types/dyn_multi_not_object_safe、types/dyn_multi_missing_assoc、types/dyn_multi_not_implemented |
| §8.10.1 条項 2a（関数の中のトレイト） | 関数の中で宣言・`use` したトレイトの `dyn A + B`（局所の関数の引数・`Box`・`Vec` の要素・`Send` との組合せ・`Debug` との組合せ）、別の関数の同じ名前のトレイトは別の型、オブジェクト安全でなければ E2066 | run/dyn_multi_local_traits、generics/dyn_multi_local_ok、generics/dyn_multi_local_not_object_safe |
| §8.10.3 条項 5a・5b | where Self: Sized のメソッドを dyn から呼ぶ（E2100）、trait T: Sized を dyn にする（E2066）、?Clone（E0018） | generics/dyn_where_self_sized、generics/dyn_sized_supertrait、syntax/maybe_bound_not_sized |
| §8.11 | トレイトの境界の充足、関連型の束縛からの推論 | conformance/generics/trait_bound_missing、generics/iterator_into_iterator、types/deref_pending_int、run/infer_range_item、generics/collect_needs_type、run/iter_adapters、generics/int_range_into_iter |
| §8.11 条項 2e | 関連型が実装の型引数のまま残るとき、実装の Fn 境界から決める（`(0..3).map(…)`・`filter_map`・`scan`・`zip`・`enumerate` を `Vec[_]` に集めた要素の整数・Option・タプル、後で決まる整数型、3 バックエンド） | run/collect_infer_map、types/collect_infer_map_ok |
| §8.11 条項 3a | 受け手の型に推論変数が残るメソッド呼出し（collect[Vec[_]]() の後の join・concat・sort。3 バックエンド） | run/method_receiver_pending_infer、generics/method_receiver_pending_infer_ok |
| §8.1 条項 3a | 式の中の明示の値引数に囲む定義の値引数とその式（関数・メソッド・impl、長さの式、bool・char、型引数との組合せ、std のメソッド）、値引数の型の違い・コンパイル時に決まらない式・長さの不一致 | run/comptime_explicit_param_args、generics/comptime_param_explicit_ok、generics/comptime_param_explicit_kind、generics/comptime_param_explicit_runtime、generics/comptime_param_explicit_len |
| §9.2 | `?` と `From` の変換 | conformance/errors/try_conversion、run/errors_result |
| §9.2 | `?` の時点で誤りの型が決まっていない `s.parse()?`（決まった後に From で変換する） | run/try_infer_err_type |
| §9.2 | `?` で Display を実装するエラーを std.error.Error に変換する（列挙型・構造体・型引数 `E: Display`・クロージャ・`map_err(Error.from_display)`、From を優先、Display も From もない誤り） | run/try_display_to_error、errors/try_display_to_error_ok、errors/try_no_display_to_error |
| §9.3 | 未使用の Result | conformance/errors/unused_result、let_underscore_ok |
| §9.5 | パニックとフック | run/panic_hook |
| §9.5 | 実装のメソッドだけに付けた `@track_caller`（静的・総称・dyn・演算子の呼出し、付けていない実装は自分の位置）、Fn の値・関数ポインタ・`dyn Fn` として呼ぶ `@track_caller` の関数、Drop では効かないこと | run/track_caller_impl、run/track_caller_impl_panic、run/track_caller_untracked_impl_panic、run/track_caller_fn_ptr_panic、items/track_caller_impl_only_ok |
| §9.6 | main の戻り値 ExitCode・Result[ExitCode, E]・Err の報告と終了コード 1（3 バックエンド）、利用者の Termination の実装、Termination を実装しない戻り値（i32・Debug のない Err）、ExitCode のフィールドは非公開 | run/main_result_exit_code、run/main_result_err_exit、generics/termination_custom_ok、types/main_returns_i32、types/main_result_err_not_debug、types/exit_code_field_private |
| §10.2・§10.6 | コンパイル時評価・型の情報 | run/comptime_meta |
| §10.3 | サンドボックス | conformance/comptime/no_io、runtime_local、step_limit、panic_at_compile_time |
| §10.5 | 値引数 | run/comptime_params |
| §11.1 | unsafe 操作 | conformance/unsafe/raw_deref_requires_unsafe、extern_call_requires_unsafe |
| §11.5 | C FFI・`@repr(C)` | conformance/unsafe/ffi_ok、run/repr_c_enum |
| §13.2.1 | Option と Result のメソッド | run/option_result_combinators、run/result_expect_err_panic、generics/option_copied_requires_copy、generics/option_flatten_requires_nested、ownership/option_get_or_insert_borrows |
| §13.2 プレリュードの drop | `use` なしの `drop(v)`（Drop の順序、MutexGuard を早く外す、チャネルの送信側を閉じる）、ムーブ後の使用は E3001（3 バックエンド） | run/prelude_drop、ownership/prelude_drop_use_after |
| §13.3 | 書式文字列と書式指定 | run/format_spec、conformance/format/positional_named_ok、unknown_type、minus_flag、unterminated、arg_index_out_of_range、arg_unused、arg_count、hex_needs_integer、exp_needs_numeric、width_arg_usize、named_unknown、ui/fmt_invalid |
| §13.3 | assert_ne（等しければパニック、Debug の left / right）、assert_eq・assert_ne の書式のメッセージ（失敗したときだけ評価、名前で参照した変数）、引数の数の誤り E2030、3 バックエンド | run/assert_ne、run/assert_ne_fail、run/assert_eq_message_fail、errors/assert_ne_arity |
| §13.3 | dbg（位置・式の文字列・`{:#?}` の値を標準エラー出力へ、値を返す、複数の引数は組、引数なし、参照、ムーブ、ジェネリックな関数、`dbg` という関数があれば普通の呼出し、3 バックエンド）、Debug がなければ E2020、ムーブ後の使用は E3001 | run/dbg_builtin、errors/dbg_no_debug、ownership/dbg_moves |
| §13.3.1 | 組込み関数 write と std.fmt.Write（Formatter・String・利用者の型、入れ子の穴の指定、名前付きの引数） | run/fmt_write、format/write_ok |
| §13.3.1 | write の誤り（&mut でない書込み先、Write を実装しない型、結果の無視、書込み先と引数の借用の衝突） | format/write_not_mut_ref、format/write_not_write、format/write_result_unused、format/write_borrow_conflict |
| §13.3.1 条項 6・7 | `std.io.Write` への `write`・`writeln`（`Stdout`・`Stderr`・`Vec[u8]`・`BufWriter`・`&mut dyn Write`・総称の `W: Write`、`?` での伝播、結果の型）、`writeln(dst)`、`Formatter`・`String` への `writeln`、どちらの Write も実装しなければ E2020 | run/write_io_writeln、types/write_io_result_ok、types/write_neither_trait |
| §13.3.2 | Debug の組み立て（構造体・組・リスト・集合・マップ、finish_non_exhaustive、{:#?}、汎用の型）と pad_integral、Formatter の借用・Debug のない値・組でない要素・引数の型、DebugMap の誤用のパニック | run/fmt_builders、run/fmt_debug_map_value_first_panic、generics/debug_builders_ok、ownership/debug_builder_borrows_formatter、generics/debug_field_not_debug、generics/debug_map_entries_not_pairs、types/pad_integral_wrong_arg |
| §13.3 条項 11 | 書式の引数は評価した直後に借りて書式化が終わるまで保つ：前の引数を後の引数で可変に借りる（E3002）・代入する（E3018）、値を作る式の後の書換え・ブロックの副作用の順序はよい（format・write・assert・panic。3 バックエンド） | run/format_arg_borrow_order、ownership/format_arg_mutated_later、ownership/format_arg_assigned_later |
| §13.3 条項 13.3a | debug_assert・debug_assert_eq・debug_assert_ne（成功・書式の引数、`@cfg(debug_assertions)`、デバッグビルドの失敗の表示、リリースでは引数を評価しない、リリースでも型の誤り） | run/debug_assert、types/debug_assert_type_bad、suite の debug_assertions_profiles |
| §13.3 整数の e・E | 12 の整数型の `{:e}`・`{:E}`（0・末尾の 0・負・MIN・u128.MAX、精度と偶数への丸め・繰り上がり、幅・0 埋め・`+`、参照、3 バックエンド） | run/int_exp_fmt |
| §13.5 | 文字列のパターン・分割・検索、String・char のメソッド | run/str_char_methods、run/string_remove_panic、generics/str_pattern_required、ownership/split_borrows_string |
| §13.5 | f64・f32・bool・char の FromStr（構文、丸め、無限大・NaN、誤りの型と表示、std.error.Error への変換） | run/parse_float_bool_char, conformance/types/parse_float_ok |
| §13.5・§9.2 | 解析の誤りの型の食い違い（ParseFloatError と ParseIntError、注釈した String） | conformance/types/parse_float_err_type, conformance/types/parse_err_type_mismatch |
| §13.5 | 書き換えられる文字列（`&mut s[a..b]`・`as_mut_str`・`&mut String` から `&mut str`・`make_ascii_*`・`from_utf8_mut`・境界でない範囲のパニック、生きている間に元を使う誤り、`as_bytes_mut` は unsafe）と `powi`（指数は i32） | run/str_mut_apis、run/str_index_mut_boundary、types/str_mut_apis_ok、ownership/str_index_mut_conflict、unsafe/str_as_bytes_mut_needs_unsafe、types/float_powi_u32 |
| §13.5 | 文字の配列・スライスのパターン（`[N]char`・`&[N]char`・`&[]char` で split・rsplit・find・rfind・trim_matches・strip_prefix・replace・split_once・contains・starts_with、多バイト文字、3 バックエンド） | run/str_char_set_pattern、types/str_char_set_pattern_ok |
| §13.6 | コレクション | run/hashmap、run/strings_iter、run/collections_hashset、run/collections_extract_if、ownership/extract_if_borrows_set、run/collections_btree_extract_if、ownership/extract_if_borrows_btree、run/vec_extract_if、run/vec_extract_if_panic、ownership/extract_if_borrows_vec、run/vec_extend_drain、run/vec_drain_panic、run/vec_dedup_resize_splice、run/vec_swap_remove_panic、run/vec_splice_panic、generics/dedup_requires_eq、generics/resize_requires_clone、generics/splice_item_mismatch、ownership/splice_releases_vec、ownership/swap_remove_moves_out、run/slice_windows_chunks、run/slice_chunks_zero_panic、run/slice_sort_unstable_fill_rotate、run/slice_rotate_panic、generics/sort_unstable_requires_ord、generics/fill_requires_clone、ownership/fill_with_moves、run/slice_rest、run/slice_copy_from_slice_panic、run/slice_select_nth_panic、generics/copy_from_slice_requires_copy、ownership/chunks_mut_borrows_slice、ownership/split_first_mut_disjoint、run/slice_mut_rest、run/slice_chunks_exact_mut_zero_panic、ownership/split_mut_borrows_vec、ownership/chunk_by_mut_parts_disjoint、ownership/slice_windows_borrow、ownership/slice_chunks_outlive、ownership/drain_borrows_vec、run/collections_deque_extract_if、run/collections_deque_extract_if_panic、ownership/extract_if_borrows_deque、run/collections_vecdeque、run/collections_btree、run/collections_entry、run/collections_heap、run/collections_heap_sorted、run/collections_heap_drain_sorted、ownership/heap_drain_sorted_borrows、run/collections_btree_entry、run/collections_set_range_mut、run/collections_btree_split_off、run/collections_btree_append、ownership/set_range_mut_borrows、run/collections_range_mut、run/collections_vecdeque_model、run/collections_drain、run/collections_drain_panic、run/collections_deque_range、run/collections_deque_range_panic、ownership/deque_range_mut_borrows、ownership/drain_owns_elements、ownership/make_contiguous_borrows、ownership/btree_iter_mut_borrows_map、ownership/btree_iter_mut_key_immutable、ownership/entry_borrows_map、generics/binary_heap_requires_ord、generics/hashset_requires_hash、generics/btreemap_requires_ord、generics/range_bounds_type |
| §13.6 | 配列のメソッド | run/array_methods、generics/array_from_fn_needs_len、generics/array_clone_requires_clone、ownership/array_each_mut_borrows、ownership/array_into_iter_moves |
| §13.6 | 配列の値の反復子 `std.array.IntoIter` | run/array_into_iter、ownership/array_into_iter_refs_dangle_ok |
| §13.6.1 | 借用した形のキーで引く（HashMap・HashSet・BTreeMap・BTreeSet、String を &str で・Vec を &[]T で、Box のキー、利用者の型の Borrow） | run/borrow_lookup、generics/borrow_lookup_ok |
| §13.6.1 | キーの型が Borrow[Q] を実装しない Q では引けない | generics/borrow_lookup_wrong_key |
| §13.6 | `HashMap.from`（配列）・`iter_mut`・`values_mut`・`into_keys`・`into_values`・`drain`・`m[&k]`、配列からのコレクション、`String.extend`、反復中の表の使用の誤り | run/collection_apis、types/collection_apis_ok、types/hashmap_from_mixed_types、ownership/hashmap_iter_mut_conflict |
| §13.6 条項 5 | HashMap.get_disjoint_mut（ないキーは None、同じ要素を指すキーはパニック） | run/string_drain_utf16_misc、run/hashmap_get_disjoint_mut_dup |
| §13.6 LinkedList | 両端の操作・front/back(_mut)・iter/iter_mut/rev・append・split_off（範囲外はパニック）・remove・retain・contains・From/FromIterator・Clone/Eq/Hash/Debug・drop の順序・ほかのスレッドへ送る（3 バックエンド）、共通の操作と反復子のトレイト、添字アクセスなし（E2017）、反復中の追加（E3002） | run/linked_list、run/linked_list_split_off_oob、generics/linked_list_ok、types/linked_list_no_index、types/linked_list_iter_then_push |
| §13.6 共通の操作 4a | `HashMap.keys()`・`entries()`・`values()` の反復子（要素、`len`・`size_hint` の減り方、`clone`、空の表、削除済みの枠を飛ばす）、反復子を持ったままの変更は E3002 | run/hashmap_keys_iter、types/hashmap_keys_iter_ok、ownership/hashmap_keys_iter_mutate |
| §13.6 条項 1a | 参照の要素の `Extend`（`Vec`・`VecDeque`・`LinkedList`・`BinaryHeap`・`HashSet`・`BTreeSet`・`HashMap`・`BTreeMap`・`String`、`extend(w.iter())`・`extend(&w)`・値の反復子、`partition` で参照を値のコレクションへ、`Vec[&T]` への extend、3 バックエンド）、`Copy` でない要素の参照は不可 | run/extend_ref、types/extend_ref_not_copy |
| §5.7 条項 6・§13.6 | 配列の配列・配列の `Vec`・`[]Vec[T]`・`[]&[]T` の `concat`・`join`（区切りは要素1つ `&T`・`&[]T`・`&[N]T`・`&Vec[T]`、3 バックエンド・valgrind）、配列の `concat(other)` との引数の数による選び分け、区切りの型の誤り（E2020）・引数の数の誤り（E2030） | run/slice_concat_join、types/join_separator_bad、types/method_arity_fallback_bad |
| §13 | `std.mem.ManuallyDrop` | run/manually_drop、ownership/manually_drop_ok、manually_drop_into_inner_moves、manually_drop_move_out_of_deref、manually_drop_field_private、unsafe/manually_drop_drop_requires_unsafe、manually_drop_take_requires_unsafe |
| §13.7 | 反復子（collect・rev・chain・sum・product、DoubleEndedIterator・FromIterator・Sum・Product） | run/iter_collect、run/iter_rev_chain_sum、run/collections_btree_rev、run/infer_range_item、generics/collect_needs_type、generics/sum_not_numeric、generics/rev_not_double_ended、generics/chain_item_mismatch、run/iter_adapters、ownership/peek_borrows_iter、generics/max_needs_ord、generics/flat_map_not_iterable、run/iter_rest、generics/copied_requires_copy_items、generics/cycle_requires_clone、ownership/by_ref_borrows_iter |
| §13.7 条項 3a | `&[N]T`・`&mut [N]T` の IntoIterator（flatten・IntoIterator の境界・rev・入れ子の可変反復）と、IntoIterator を取る zip（&a・&v・Vec。3 バックエンド） | run/array_ref_into_iter、generics/array_ref_into_iter_ok |
| §13.7 条項 9a | `Option`・`Result` の `Sum`・`Product`（すべて Some・Ok、途中の None・最初の Err、空、参照の中身、`?` なしの `map(parse).sum()`、None・Err で反復をやめる） | run/sum_option_result、types/sum_option_result_ok、types/sum_option_no_inner |
| §13.7 条項 9b | `Sum`・`Product` の既定の型引数 `Self`（`impl Sum for M`・`impl Product for M`・`T: Sum` の境界、参照の要素の `Sum[&M]` と並べる、3 バックエンド） | run/sum_default_self |
| §13.7 項目 8a | `use` なしの `impl Extend`（`extend` だけ・`extend_one` だけの実装、境界 `E: Extend[i32]` からの両方の呼出し、`partition` の集め先、標準の `Vec`・`String` の extend）、どちらも定義しない実装は E2033（3 バックエンド） | run/extend_prelude、types/extend_missing_both |
| §13.7 項目 8b | `ControlFlow` を返す `try_for_each`・`try_fold`、再帰的な探索での `?`、`String` を持つ `Break` を `?` で返す、`is_break`・`break_value`・`continue_value`・`map_break`・`map_continue`・`==`。`Option` を返す関数での `?` は E2024、中断の型が異なると E2041（3 バックエンド） | run/control_flow、types/control_flow_try_wrong_return、types/control_flow_break_mismatch |
| §13.9.3 | std.path（構成要素・親・ファイル名・拡張子・join/push/pop・比較とハッシュ・strip_prefix・ancestors）、AsRef[Path] を受け取る std.fs、Path.new の借用、unsized の構造体（§4.9） | run/path、run/path_fs、generics/path_asref_ok、generics/path_join_not_path、ownership/path_new_escape、types/unsized_newtype_ok |
| §13.9.1 | BufRead・BufReader・BufWriter（バッファの境界・lines・split・read_until・&mut で包む・包んでいる間の使用）、File.create と File の Read・Write | run/bufio、run/bufio_file、generics/bufreader_not_read、ownership/bufwriter_borrows_target |
| §13.9.1 条項 7a | ファイル・ディレクトリ・作業ディレクトリ・子プロセスの失敗の io.Error（種類・OS の番号・メッセージ・? での変換・fs.IoError の別名・ErrorKind からの変換）、OS の番号のフィールドは非公開、旧 IoError の構造体式 | run/fs_io_error_kinds、generics/fs_io_error_question_ok、types/io_error_os_private、types/fs_io_error_old_literal |
| §13.9.1 条項 13〜16 | Cursor（Vec・&mut []u8・[N]u8 への書込み、読込み・BufRead・Seek）、io.copy・sink・empty・repeat、Read.bytes・take・chain・by_ref、Stdout.lock、Stdin.lock の BufRead と読み残しの共有（3 バックエンド）、総称の組合せ、共有の参照の Cursor には書けない、Read のない値の copy、Cursor の位置は非公開 | run/io_cursor_copy_lock、generics/io_adapters_ok、types/cursor_shared_slice_not_write、generics/io_copy_needs_read、types/cursor_pos_private |
| §13.9.4 | ファイルとディレクトリのメタデータ（大きさ・種類・更新時刻・読み取り専用、リンクをたどる・たどらない）、create_dir・remove_dir（空のときだけ）・copy（上書き、ディレクトリは誤り）、set_current_dir と相対パス、set_var・remove_var と var・vars・子プロセス、名前に = を含むとパニック、set_var・remove_var は unsafe、Metadata.len は u64、フィールドは非公開、copy の結果の型 | run/fs_metadata_copy、run/env_set_var、generics/fs_env_paths_ok、unsafe/env_set_var_requires_unsafe、unsafe/env_remove_var_requires_unsafe、types/fs_metadata_len_u64、types/fs_metadata_private_field、types/fs_copy_result_type |
| §13.9.4 条項 6〜8 | OpenOptions の各指定と組合せの誤り、create_new・set_len、Seek と SeekFrom（File・BufReader・BufWriter・既定メソッド・&mut S・総称の境界）、canonicalize、SeekFrom の型、Seek のない標準入力、OpenOptions のフィールドは非公開 | run/fs_open_options_seek、generics/seek_generic_ok、types/seek_from_end_unsigned、generics/seek_stdin_not_seek、types/open_options_fields_private |
| §13.9.4 条項 9・10 | 許可の取得と設定（mode・set_mode・set_readonly・from_mode、なければ NotFound）、シンボリックリンク（相対の行き先・ディレクトリへのリンク・read_link・symlink_metadata、すでにあれば AlreadyExists、リンクでなければ InvalidInput）、ハードリンク（内容の共有、original がなければ NotFound。機械語の 2 バックエンド） | run/fs_links_permissions、types/fs_permissions_ok |
| §13.9.5 | 子プロセスの標準入出力（piped・null・inherit・バイト列・パイプライン、行ごとの読込み、作業ディレクトリと環境変数、見つからないプログラム）、大きな入力と並行の読み書き、終わった子への書込み、stdout にバイト列・stdin に &str・つないだ ChildStdout の再使用・wait_with_output の後の Child・Stdio の非公開フィールド | run/process_stdio、run/process_stdio_large、generics/process_stdio_ok、types/process_stdout_bytes、generics/process_stdin_str、ownership/child_stdout_moved_to_stdin、ownership/wait_with_output_moves_child、types/stdio_kind_private |
| §13.9.5 条項 6 | Command.status（終了コード・シグナル・見つからないプログラムは NotFound）、spawn の io.Error（NUL は InvalidInput）、ExitStatus の code・signal・Display、main が返す ExitCode（3 バックエンド） | run/process_status_exit_code |
| §13.9.6 | IP アドレス・ソケットアドレスの解析と表示（RFC 5952）、名前の解決、1 つのスレッドでの TCP（接続・受付・半分閉じる・peek・拒否・使用中・時間切れ・try_clone）と UDP、スレッドで動くサーバーとの TCP（行ごとのエコー・incoming・大きなデータ・閉じた相手への書込み）、ToSocketAddrs の各形、整数のアドレス・非公開フィールド・UdpSocket の read・IPv4 と IPv6 の混同・incoming の間のリスナーの移動・スレッドへ移した TcpStream の使用 | run/net_basic、run/net_tcp_threads、generics/net_ok、generics/net_connect_int、types/net_stream_private、types/net_udp_not_read、types/net_addr_kind_mismatch、ownership/net_incoming_borrows_listener、ownership/net_stream_moved_to_thread |
| §13.5・§13.6.2・§13.7・§13.9 | env.vars、char.encode_utf8・encode_utf16（返す文字列の借用）、sort_by_cached_key（キーを作る回数・安定）、Ordering.then、DefaultHasher | run/misc_apis、ownership/encode_utf8_buf_borrowed、generics/misc_apis_ok |
| §13.5a・§13.5b | 文字のエスケープ（char・str の 3 種、表示できない文字・結合文字、{:?} の形）、array_windows・array_chunks・as_chunks・as_rchunks・as_chunks_mut、get_disjoint_mut（重なり・範囲外・空）、sleep_until、エスケープの反復子を文字列に代入・非公開の中身・Vec の添字・N が決まらない・借用中のスライスの使用 | run/char_escape_slice_arrays、generics/escape_array_windows_ok、types/escape_iter_wrong_item、types/escape_inner_private、types/disjoint_indices_not_array、generics/array_windows_len_unknown、ownership/get_disjoint_mut_borrows |
| §13.5c | std.char.from_u32・from_digit・decode_utf16（対でないサロゲート）、str.encode_utf16、String.from_utf16(_lossy)・drain（文字の境界でなければパニック）・replace_range・extend_from_within、char.MAX など、env.var_os | run/string_drain_utf16_misc、run/string_drain_not_boundary、generics/string_utf16_apis_ok、types/char_from_u32_is_option、types/decode_utf16_error_field_private |
| §13.5 | `str.bytes()` が `u8` の値を返す（`collect` で `Vec[u8]`、`for` で数字を読む、`rev`・`next_back`・`len`・`clone`・`nth`・`position`、3 バックエンド） | run/str_bytes_u8 |
| §13.5 | `Chars.as_str`・`CharIndices.as_str`・`offset`（前後から取り出した後、多バイト文字、使い切った後、空文字列、3 バックエンド）、結果は元の文字列より長く生きられない（E3003） | run/chars_as_str、ownership/chars_as_str_outlives |
| §13.5d | スライス・Vec・配列の `get`・`get_mut` に添字・6 種類の範囲（範囲外・逆順・`..=usize.MAX` は None、`len..` は空）、if let・メソッド・添字・比較で結果を使う、`get(i)?.1` のフィールド、3 バックエンド・valgrind）、usize でない添字（E2020） | run/slice_get_range、types/slice_get_bad_index |
| §13.5・§13.5d・§13.7 | `str.split_at`・`split_at_checked`（複数バイトの文字・String から・長さちょうど・範囲外）、スライスの `split_at_checked`・`split_at_mut_checked`、`&char` の反復子からの `String` の collect・extend（3 バックエンド・valgrind）、文字の境界でない split_at のパニック | run/str_split_at、run/str_split_at_boundary |
| §13.5e | `u8` の ASCII の判定・変換（境界の値・128 以上・関数の値として `filter(u8.is_ascii_digit)`）、`[]u8`・`Vec[u8]`・`[N]u8` の `is_ascii`・`eq_ignore_ascii_case`・`to_ascii_*`・`make_ascii_*`・`trim_ascii*`（3 バックエンド） | run/u8_ascii |
| §5.4.1・§13.5 | 128 ビット整数の checked・saturating・wrapping 系の溢れ（上位どうし・中央の項・下位の積の上位・符号）、算術の溢れのパニック、u128・i128 の解析（範囲の端・範囲外・符号・from_str_radix） | run/int128_overflow_checks |
| §5.4 条項 2 | 複合代入の右辺の参照を外す（`+=`・`*=`・`-=`・`/=`（浮動小数）・`&=`（bool）・`<<=`・`|=`、`scan` の `*s += x`、`for x in &v`、`iter_mut` の `*x += &10`、3 バックエンド）、型が違えば E2001 | run/op_assign_ref、types/op_assign_ref_mismatch |
| §5.10 条項 5.10 | 構築子を値として使う：`map(Some)`・`map(Ok)`・`map(W)`・`Fn` 境界・関数ポインタ・`Box[dyn Fn]`、参照を持つ構築子（3 バックエンド・valgrind）、名前付きフィールドのバリアント（E2028） | run/ctor_fn_value、types/struct_variant_as_value |
| §13.8a | 整数のアトミック型（各幅・符号付き・折り返し・fetch_max/min/nand/update）・AtomicBool・AtomicPtr、スレッド間での共有、不正なオーダーのパニック、compare_exchange の引数、値の型 | run/atomics、run/atomic_release_load_panic、concurrency/atomics_send_share_ok、types/compare_exchange_one_ordering、types/atomic_i32_wrong_value |
| §13.8b・§15.1.4 | Wrapping・Saturating（折り返し・張り付き・シフト・合計）、NonZero（new・解析・ParseIntError.Zero・非公開のフィールド）と Option[NonZero] の大きさ・drop | run/num_types、types/wrapping_mixed_width、items/nonzero_private_field |
| §13.8b 条項 6 | `std.num` の `ParseIntError`・`ParseFloatError`・`TryFromIntError`（`?` の戻り値の型、`try_from`、`std.str` の名前と同じ型、3 バックエンド） | run/num_error_reexports |
| §13.8 PhantomData | `std.marker.PhantomData[T]`（型で区別する ID と HashMap・HashSet・derive、生ポインタの窓の `PhantomData[&'a T]`、型状態、Default・Debug・Clone・大きさ 0、Send、std の Copied・Cloned、3 バックエンド）、`PhantomData[*mut u8]` を持つ型は Send でない（E2020）、借用先より長く生きる（E3003）、型引数の違う型の不一致（E2001） | run/phantom_data、concurrency/phantom_not_send、ownership/phantom_outlives、types/phantom_mismatch |
| §13.8 条項 13.8・§13.10b | size_of_val・align_of_val（整数・配列・スライス・`str`・`dyn`（具体型ごと）・大きさ 0・ジェネリックな関数の中）、`Box`・`Rc`・`Arc` の `AsRef`（3 バックエンド） | run/size_of_val |
| §13.8c | `std.hint.black_box`（整数・String・Vec・()）、スレッドが立てる旗を `spin_loop` で待つスピン待ち（インタプリタでも終わる）、`assert_unchecked`・`unreachable_unchecked`、unsafe の外での呼出しは E5001（3 バックエンド） | run/std_hint、unsafe/hint_unreachable_outside_unsafe |
| §14 | 診断の文面（日英） | ui/*.stderr.en・*.stderr.ja、tsr_diag の訳の欠落検出 |

## A.3 借用検査の反例集

`tests/borrowck-reject/` の 58 件は、それぞれ §7.1 の安全性の性質のどれかを破るプログラムである。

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
| closure_capture_then_mutate | 共有参照で捕捉中の変数の変更 | E3002 |
| closure_mut_capture_then_read | 可変参照で捕捉中の変数の読み出し | E3016 |
| closure_capture_then_move | 捕捉中の変数のムーブ | E3006 |
| move_closure_use_after | `move` で捕捉した変数の使用 | E3001 |
| fnonce_called_twice | `FnOnce` クロージャの2回目の呼出し | E3001 |
| closure_mut_capture_immutable | 不変の変数を変更するクロージャ | E3011 |
| closure_not_mut | `mut` でない変数に入れた `FnMut` クロージャの呼出し | E3011 |
| two_mut_closures | 同じ変数を可変参照で捕捉する2つのクロージャ | E3017 |
| closure_escapes_scope | 捕捉した変数より長く生きるクロージャ | E3003 |
| closure_in_loop_dangling | ループの各回の変数を借用するクロージャの保持 | E3018 |
| closure_result_borrows_capture | クロージャが返した参照による捕捉先の借用中の変更 | E3002 |
| closure_returns_env | 環境への参照を返すクロージャ | E3021 |
| let_else_borrow_then_push | let … else で束縛した参照が生きている間の変更 | E3002 |
| while_let_borrow_then_push | while let で束縛した参照が生きている間の変更 | E3002 |
| if_let_mut_borrow_then_read | if let で可変に借用している間の読み出し | E3016 |
| if_let_moves_scrutinee | if let でムーブした値の使用 | E3001 |
| labeled_break_dangling | ラベル付き break で抜けたループの局所変数への参照 | E3003 |
| deref_mut_immutable_box | mut でない Box の中身の DerefMut による変更 | E3011 |
| deref_mut_while_shared | deref で借用している間の deref_mut による変更 | E3002 |
| deref_mut_twice | deref_mut による可変借用の重複 | E3017 |
| dyn_box_borrowed_local | 局所変数を借用する値の `Box[dyn Trait]` への変換 | E3003 |
| dyn_ref_outlives | `&dyn Trait` より短く生きる借用を持つ具体型 | E3003 |
| dyn_borrow_then_assign | `&dyn Trait` で借用している間の代入 | E3018 |
| dyn_fn_captures_local | 局所変数を参照で捕捉したクロージャの `Box[dyn Fn]` への変換 | E3003 |
| dyn_fn_ref_outlives | `&dyn Fn` より短く生きる変数を捕捉したクロージャ | E3003 |
| temporary_dropped | 文の終わりで解放される一時値への参照の保持 | E3003 |
| implied_outlives_caller | `&'s &'a T` を通して `'a` より長く参照を使う | E3003 |
| refcell_ref_outlives | `RefCell` より長く生きる `Ref` | E3003 |
| refcell_guard_outlives | `Ref` より長く生きる中身への参照 | E3003 |
| cell_store_short_ref | `Cell[&'a T]` への短い参照の書込み（不変性） | E3003 |
