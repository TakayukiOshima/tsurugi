# Tsurugi 言語仕様書　v0.9

本書は プログラミング言語 Tsurugi（剣、ソースファイルの拡張子 `.tsr`）の詳細な言語仕様である。
`docs/spec.md`（v0.1、要約版）の内容をすべて含み、字句・構文・型・意味・所有権・処理系とツールチェーンの各規則を、参照実装 `tsr` の挙動に照らして詳しく定める。

- 対象：Tsurugi edition `2031`、参照実装 `tsr` 0.1 系
- 根拠となる文書：要件定義書・基本設計書・詳細設計書（2026-11-07 版）
- 版管理：本書は処理系とは独立した文書として版を付ける（N-Q-05）。条項番号（例：§7.3）は適合テスト `tests/conformance/` から参照する。
- 変更履歴：v0.3 で、外側の変数を捕捉するクロージャ（§5.11、§8.12）と、部分ムーブ後の drop（§7.3）を規定した。v0.4 で、`if let`（§5.5.3）、`while let` とラベル付きの `break`・`continue`（§5.6）、`let … else`（§6.1.1）を規定した。v0.5 で、`DerefMut`（§5.4.5）と `&mut U` → `&mut U.Target` の型強制（§5.8）を規定した。v0.6 で、`where` 節（§8.1.1）と関連型を束縛する境界（§8.1.2）を規定した。v0.7 で、トレイトオブジェクト `dyn Trait`（§8.10）を規定し、`let` で延長されない一時値の借用の検査（§7.3）を明確にした。v0.8 で、内部可変性の型 `UnsafeCell`・`Cell`・`RefCell` と弱参照 `Weak`（§7.11）、引数の型から導かれるライフタイムの関係と変性（§7.8）を規定した。v0.9 で、書式指定（幅・揃え・精度・符号・`#`・`0`、16進・2進・8進・指数、`{:#?}`、位置・名前による引数の参照、§13.3）を規定した。v1.0 で、スレッドと共有（自動トレイト `Send`・`Share`、`unsafe trait`・`unsafe impl`、`T: 'static` などライフタイムの境界、`std.thread`、`Arc`・`Mutex`・`Condvar`・チャネル、`static` の `Share` 制限、§7.12）を規定した。v1.1 で、局所変数を借用するスコープ付きスレッド `std.thread.scope`（§7.12.9）を規定した。v1.2 で、入れ子のスコープ付きスレッド（§7.12.9）と、読むだけの共有参照の変数をコピーして捕捉する規則（§5.11.1）を規定した。v1.3 で、関数のトレイトオブジェクト `dyn Fn`・`dyn FnMut`・`dyn FnOnce`（§8.10.6）と、自動トレイトを加えた `dyn Trait + Send`・`+ Share`（§8.10.1・§8.10.2）を規定した。v1.4 で、コレクション `HashSet`・`VecDeque`・`BTreeMap`・`BTreeSet` と範囲のトレイト `RangeBounds`・`Bound`（§13.6）、すべての反復子が `IntoIterator` であること（§13.7）、関連型の束縛から実装を決める推論（§8.11）を規定した。v1.5 で、`HashMap.entry` と `Entry`、優先度付きキュー `BinaryHeap` と `std.cmp.Reverse`（§13.6）を規定した。v1.6 で、`BTreeMap.entry`（`BTreeEntry`）と `BTreeMap.iter_mut`・`values_mut`（§13.6）を規定した。v1.7 で、`BTreeMap.range_mut` と `VecDeque.make_contiguous`・`as_slices`・`as_mut_slices`（§13.6）を規定した。v1.8 で、`VecDeque.drain`・`split_off`・`append`（§13.6）を規定した。v1.9 で、`VecDeque.range`・`range_mut`・`resize`・`resize_with`（§13.6）を規定した。v1.10 で、`BinaryHeap.into_iter_sorted`（§13.6）を規定した。v1.11 で、`BinaryHeap.drain_sorted`（§13.6）を規定した。v1.12 で、取り出して挿入し直す `BTreeSet.range_mut` と、`BTreeMap.extract_range`・`BTreeSet.extract_range`（§13.6）を規定した。v1.13 で、`BTreeMap.split_off`・`BTreeSet.split_off`（§13.6）を規定した。v1.14 で、`BTreeMap.append` の規則（同じキーは other の値になる）と `BTreeSet.append`（§13.6）を規定した。v1.15 で、`HashSet.extract_if`・`HashMap.extract_if`（§13.6）を規定した。v1.16 で、`BTreeMap.extract_if`・`BTreeSet.extract_if`（§13.6）を規定した。v1.17 で、`Vec.extract_if`（§13.6）を規定した。v1.18 で、`VecDeque.extract_if`（§13.6）を規定した。v1.19 で、`Iterator.collect`・`sum`・`product`・`chain`、`DoubleEndedIterator`（`next_back`・`rev`）、`FromIterator`・`Sum`・`Product`（§13.7）と、関連型を含む義務からの推論（§8.11 の 2a〜2c）を規定した。v1.20 で、`Vec.extend`・`Vec.drain`（§13.6）を規定した。v1.21 で、`Iterator.filter_map`・`flat_map`・`flatten`・`take_while`・`skip_while`・`peekable`・`min`・`max`・`min_by`・`max_by`・`min_by_key`・`max_by_key`（§13.7）と、impl の境界の中の関連型の具体化（§8.11 の 2d）を規定した。v1.22 で、スライスの `windows`・`chunks`（`Windows`・`Chunks`）と `concat`・`join`（§13.6）を規定した。v1.23 で、スライスの `sort_unstable`・`sort_unstable_by`・`sort_unstable_by_key`・`fill`・`fill_with`・`rotate_left`・`rotate_right`（§13.6）を規定した。v1.24 で、`Vec.dedup`・`dedup_by`・`dedup_by_key`・`resize`・`resize_with`・`swap_remove`・`retain_mut`・`splice`（§13.6）を規定した。v1.25 で、Option・Result のメソッドの一覧（`map_or`・`map_or_else`・`and`・`or`・`or_else`・`xor`・`is_some_and`・`is_ok_and`・`zip`・`inspect`・`get_or_insert_with`・`take_if`・`copied`・`cloned`・`flatten`・`transpose`・`expect_err`・反復子など、§13.2.1）を規定した。v1.26 で、`Iterator.reduce`・`find_map`・`partition`・`unzip`・`scan`・`inspect`・`map_while`・`fuse`・`cycle`・`try_fold`・`try_for_each`・`by_ref`・`copied`・`cloned`・`eq`・`cmp`・`lt` など・`is_sorted` 系、`DoubleEndedIterator.nth_back`・`rfind`・`rfold`、トレイト `Extend`・`std.ops.Try`、反復子の可変参照が反復子であること（§13.7、§5.6）、メソッドの探索で値渡しの self を先に選ぶ規則（§5.7）、型の形で1つに決まる実装の関連型による推論（§8.11 の 2e）を規定した。v1.27 で、文字列のパターン `std.str.Pattern`（`&str`・`char`・`FnMut(char) -> bool`）と、`split` 系・`split_whitespace`・`char_indices`・`split_once`・`strip_prefix`・`trim_matches`・`matches`・`replacen`・`lines` の行末規則、`String.insert`・`remove`・`pop`・`retain`、`char` の ASCII 判定と変換（§13.5）を規定した。v1.28 で、スライスの `select_nth_unstable`・`binary_search_by`・`partition_point`・条件の `split`・`chunks_exact`・`rchunks`・`chunks_mut`・`copy_from_slice` などと、6種類の範囲による `Vec`・スライスの添字（可変な部分スライスを含む）（§13.6）、`for` の反復対象の型をたまっている制約から決めること（§5.6）を規定した。v1.29 で、配列への範囲の添字が可変な場所として使われるとき、自動的な借用を可変借用にすること（`arr[1..4].reverse()`、§5.4.6）を規定した。v1.30 で、スライスの可変版の反復子 `chunks_exact_mut`・`rchunks_mut`・`rchunks_exact_mut`・`split_mut`・`splitn_mut`・`split_inclusive_mut`・`chunk_by_mut` と、`rchunks_exact`・`split_inclusive`・`chunk_by`（§13.6）を規定した。v1.31 で、配列のメソッド（`std.array.from_fn`・`map`・`each_ref`・`each_mut`・`zip`・値での反復・`Clone`・`Default`）とスライスの `as_array`・`first_chunk`（§13.6）、組込み関数 `uninit`（§11.6）、`&mut` を経由した書込みでは変数が `mut` でなくてよいこと（§7.4）を規定した。v1.32 で、配列・スライスのパターン `[a, b, rest @ ..]` と束縛して照合するパターン `name @ pat`、スライスの長さによる網羅性検査（§6.2・§6.4）、ムーブ後の値を添字で使うことの禁止（§7.4）を規定した。 v1.33 で、中身を自動では drop しない `std.mem.ManuallyDrop[T]`（§13）と、ヒープを使わない配列の反復子 `std.array.IntoIter[T, N]`（§13.6）を規定した。 v1.34 で、長さが型引数の配列のパターンでの残りの束縛と要素のムーブ（§6.2）、その網羅性検査（§6.4）、配列の長さの式 `N - k`（§4）を規定した。 v1.35 で、`match` のガードを束縛への共有参照で評価し、ガードが真になってから値を移すこと（§6.3）を規定した。 v1.36 で、配列の長さの式を `+`・`-`・`*`・`/`・`%` に広げ、式の正規化・型引数の逆算・後回しの等式（E2073）（§4）と、配列の `concat`・`split_array`・`flatten`（§13.6）を規定した。 v1.37 で、if・while の条件の let チェーン（`let p = e && 条件 && let …`）と、値を続く条件が真になってから移すこと（§5.5.3、§2.2）を規定した。 v1.38 で、長さの式を含む型（`[N + 1]T` など）を対象とするトレイト実装の選択と重なりの判定、comptime 引数が対象の型から決まることの要求（E2074）（§8.5・§8.6）と、型引数を含む式との記号的な逆算・成り立たない等式の判定（§4.7）を規定した。 v1.39 で、掛け算を含む長さの式の多項式による正規化、定数での割り算の簡約、その変数だけの多項式の値からの逆算と `?n × 単項式` の記号的な解法（§4.7）、多項式の長さを対象とする実装と comptime 引数が決まる条件（§8.5）を規定した。 v1.40 で、長さの推論変数が決まらないときの診断で comptime 引数の名前と持ち主・満たすべき等式を示すこと（§4.7）を規定した。 v1.41 で、解がない長さの等式への注記と、後回しの等式の矛盾を E2073 とすること（§4.7）を規定した。 v1.42 で、長さの式の表示で定数の係数を前に書くこと（§4.7）を規定した。 v1.43 で、長さの式の不一致で期待型を宣言した型注釈を指すこと（§4.7）を規定した。 v1.44 で、`@must_use` の警告（W0005、§9.3）と未知の属性の警告（W0006、§3.1）を規定した。 v1.45 で、型の違う値の比較（`String == &str`、`Vec[T] == [N]T` など。両辺を参照外しでそろえる。§5.4.3）を規定した。 v1.46 で、null ポインタ最適化を `Box`・`Rc`・`Arc` とそれらを持つ構造体・タプルに広げた（`Option[Box[T]]` は 8 バイト。§15.1.4）。 v1.47 で、`char` の文字の性質（`is_alphabetic` など）と大文字・小文字の変換（`char.to_uppercase()`・`str.to_lowercase()` など）、`trim`・`split_whitespace` を Unicode 15.0 に対応させた（§13.5）。 v1.48 で、ライフタイムどうしの境界 `'b: 'a`（型引数の並びと where 節。呼出し側で検査する。型の定義とトレイトの実装のメソッドには書けない E3023）を規定した（§7.8）。 v1.49 で、`ExactSizeIterator`（`len`・`is_empty`）と、それを使う `enumerate`・`take`・`skip`・`step_by`・`zip` の逆順の反復を規定した（§13.7）。 v1.50 で、関数の引数・戻り値の位置の `impl Trait`（引数は匿名の型引数、戻り値は不透明な型）を規定した（§8.13）。 v1.51 で、トレイトの関連定数（宣言・既定値・実装・型引数からの参照）を規定した（§8.4.1）。 v1.52 で、浮動小数点数の順序（`total_cmp`・`partial_cmp`、NaN を考慮した `min`・`max`・`clamp`）と関連定数・判定メソッドを規定し、型の決まっていない数値リテラルへのメソッド呼出しを既定型で探すことにした（§4.3、§4.13）。 v1.53 で、演算子のトレイトを拡充し（右辺の型 `Rhs`、`2.0 * v` のような左辺がプリミティブ型の組、複合代入の `AddAssign` など、ビット・シフト演算子と `!` の `BitAnd`・`BitOr`・`BitXor`・`Shl`・`Shr`・`Not`、プリミティブ型の実装）、型引数の既定値（`trait Add[Rhs = Self]`）を導入した（§8.1、§8.7）。 v1.54 で、ラベル付きブロック（`'a: { … break 'a 値 … }`）を導入し、`String` に `+ &str`・`+= &str` を追加した（§5.6.1、§13.5）。 v1.55 で、関連型の境界（`type IntoIter: Iterator[Item = Self.Item]`）と、標準ライブラリの `size_hint`・`rposition`・`as_deref`・整数の `from_str_radix` とビット操作・バイト列などのメソッド・`str.split_inclusive`・`str.get` を追加した（§8.4、§4.2、§13.2.1、§13.5、§13.7）。 v1.56 で、高階トレイト境界 `for['a]`（境界・where 節・`dyn`・関数ポインタ型）と、渡すクロージャ・関数が戻り値を作る引数の検査（E3024）を追加した。あわせて、Fn 境界を持つ値の呼出しの戻り値を呼び出す値の借用に紐づけないようにし、関数ポインタ・クロージャの呼出しの戻り値をそのまま返すときに `'static` などとの関係を調べていなかった誤りを直した（§8.12.1、§7.8）。 v1.57 で、ジェネリックな関連型（`type Item['a] where Self: 'a`・`type Member[T]`）と、その引数の数の検査（E2089・E2090）を追加した（§8.4.2）。 v1.58 で、共用体（`union`）を追加した（§3.4a、E2091〜E2093・E5007）。 v1.59 で、標準入出力 `std.io`（標準入力の読込み、`Read`・`Write`）を追加した（§13.9.1）。 v1.60 で、`f32` の表示（`Display`・`Debug`）を f32 として最短の桁数にした（§13.4。以前は f64 に広げた値の桁を出していた）。 同じ版で、組込みの型名をパッケージのルート名より先に探すようにした（§3.10。`f32.tsr` などの名前のファイルが標準ライブラリの型名を隠していた）。 v1.61 で、`ToString`（`Display` を実装する型の `to_string()`）をプレリュードに追加し、メソッドの探索で具体的な型への実装を包括実装より先に選ぶようにした（§13.4・§5.7）。 v1.62 で、終わりのない範囲 `a..` を反復子にし、`std.iter` に反復子を作る関数（`empty`・`once`・`once_with`・`repeat`・`repeat_n`・`repeat_with`・`from_fn`・`successors`）を加えた。型の決まらない整数リテラルを含む `zip` などの要素の型も推論できるようにした（§13.7）。 v1.63 で、データを持たない列挙型の判別値の明示（`A = 1`、整数の定数式）を加えた。判別値はメモリ上の判別子・`as`・`@derive(Ord)` の順序・デバッグ情報に使う（§3.4.1）。 v1.64 で、トレイトのメソッド（宣言と実装）の戻り値に `impl Trait` を書けるようにした（§8.13.1）。実装は境界を満たす具体的な型も返せ（満たさなければ E2098）、そのようなトレイトは `dyn` にできない。整形器が `move |x| …` の引数リストに空白を入れていた誤りも直した。 v1.65 で、実行時の型の識別 `std.any`（`TypeId`、`Any`、`dyn Any` の `is`・`downcast_ref`・`downcast_mut`、`Box[dyn Any]` の `downcast`、`dyn Any + Send`）、組込み関数 `type_id`、`impl dyn Trait` による固有メソッド（§8.10.4）、トレイトの実装が型引数に課す `'static` の境界の推移的な検査（§7.12.3）を加えた（§13.10a）。 v1.66 で、トレイトの関連定数を配列の長さに使えるようにした（`[T.N]u8`・`[Self.N + 1]T`・`[A.N]u8`。§8.4.1）。あわせて、長さが comptime 引数の `[v; N]` が単相化後の長さを使わず、要素が初期化されていなかった誤りを直した。

## 目次

| 章 | 内容 |
|---|---|
| [第1章 字句構造](01-lexical.md) | ソースの文字、トークン、キーワード、リテラル、コメント、改行による文の終端 |
| [第2章 構文](02-syntax.md) | 完全な文法（EBNF）、演算子の優先順位、曖昧さの解消 |
| [第3章 項目・モジュール・名前解決](03-items-modules.md) | 関数・構造体・列挙型・トレイト・impl・定数・型別名・`use`、可視性、プレリュード |
| [第4章 型](04-types.md) | 基本型、複合型、参照とポインタ、型の等価性、型推論、`Copy`・`Sized` |
| [第5章 式と文の意味](05-expressions.md) | 評価順序、演算子、制御フロー、メソッド呼出し、型強制、`as` 変換、クロージャ |
| [第6章 パターン](06-patterns.md) | パターンの種類、反駁可能性、網羅性検査、束縛の方式 |
| [第7章 所有権・借用・ライフタイム](07-ownership.md) | ムーブとコピー、drop、借用規則（NLL）、二段階借用、ライフタイムの省略と推論、実行時検査 |
| [第8章 ジェネリクスとトレイト](08-generics-traits.md) | 型引数・値引数、境界、関連型、一貫性規則、演算子トレイト、`@derive` |
| [第9章 エラー処理とパニック](09-errors.md) | `Result`・`Option`・`?`、`From` 変換、未使用の `Result`、パニックとフック、`main` の終了コード |
| [第10章 コンパイル時評価](10-comptime.md) | `const`・`comptime` ブロック・`comptime` 引数、`type_info`、サンドボックスと上限 |
| [第11章 unsafe と FFI](11-unsafe-ffi.md) | unsafe 操作、`unsafe fn`、`extern`、`@export`、`@repr(C)`、組込み関数 |
| [第12章 パッケージとビルド](12-packages.md) | マニフェスト、依存関係、ロックファイル、レジストリと署名、edition、プロファイル |
| [第13章 標準ライブラリ](13-stdlib.md) | 層構成、プレリュード、組込みマクロ相当の関数、書式文字列、主要な型の規範的な要件 |
| [第14章 診断](14-diagnostics.md) | 診断の構造、エラーコード体系、表示形式、言語の選択、JSON 出力 |
| [第15章 処理系・ABI・ツールチェーン](15-implementation.md) | データレイアウト、呼出し規約、記号の名前修飾、バックエンド、`tsr` コマンド、環境変数、未実装の機能 |
| [付録A 適合テストとの対応](appendix-a-conformance.md) | 条項と `tests/` の対応表 |
| [付録B 用語集](appendix-b-glossary.md) | 本書で使う用語 |
| [付録C 診断一覧](appendix-c-diagnostics.md) | すべてのエラーコードと日英の文面（実装から自動生成） |
| [付録D 標準ライブラリ API](appendix-d-std-api.md) | 公開項目のシグネチャ（実装から自動生成） |

## 本書の読み方

### 規範性
- 「〜する」「〜でなければならない」「〜できない」と書いた文は**規範**である。適合する処理系はこれに従う。
- 「〜してよい」は処理系に許された自由を表す。
- **[v0.1 実装]** で始まる注記は参照実装 `tsr` の現状を示す情報であり、規範ではない。規範と実装が異なる場合は注記で明示する。
- 「例」「注」は説明のためのもので、規範ではない。

### 表記
- 文法は EBNF で書く。`{ X }` は0回以上の繰り返し、`[ X ]` は省略可、`X | Y` は選択、`"..."` は字句どおりのトークンを表す。
- 「エラー」と書いたものはコンパイル時に検出され、コンパイルを失敗させる。括弧内のコード（例：E3002）は報告される診断コードであり、一覧は[付録C](appendix-c-diagnostics.md)にある。
- 「パニック」は実行時に検出されてプログラムを停止させる（[第9章](09-errors.md)）。
- 「未定義動作」は `unsafe` の中でのみ起こりうる。安全なコード（`unsafe` を含まないコード）は未定義動作を起こさない（[§7.1](07-ownership.md)）。

### 設計の原則（要件定義書より）
1. **安全が既定**：メモリ安全性・データ競合の不在は、`unsafe` を書かない限りコンパイラが保証する。
2. **コストは見える**：暗黙の型変換、暗黙のヒープ確保、例外、ガベージコレクタはない。実行時の検査（範囲・オーバーフロー）はソースから予測できる位置でのみ行う。
3. **推論は局所的**：関数のシグネチャは明示する。推論は関数本体の中に閉じる（非公開関数のライフタイムを除く）。
4. **文法は文脈自由**：構文解析に型や名前の情報を必要としない。
5. **マクロはない**：コード生成は `comptime` と `@derive` で行う。

### 付録の生成
付録C・D は `python3 scripts/gen_spec_appendix.py` で実装から再生成する。本文中のコード例のうち完全なプログラムは `python3 scripts/check_spec_examples.py` で検査する（[付録A](appendix-a-conformance.md)）。
