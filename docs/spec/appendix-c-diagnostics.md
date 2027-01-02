# 付録C　診断一覧

> この付録は `scripts/gen_spec_appendix.py` が実装（コンパイラのソースと `locales/*.ftl`）から生成する。直接編集しないこと。

診断の構造・表示形式・言語の選び方は [第14章](14-diagnostics.md) を参照。`{ $name }` は差し込まれる値を表す。
「説明」欄に ✓ がある診断は `tsr explain <コード>` で長い説明（原因・誤った例・正しい例）を表示できる。

収録数：184 コード、225 種類のメッセージ。

## 字句・構文（E0xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E0001 | 不明な文字 `{ $ch }` です | unknown character `{ $ch }` |  |
| E0002 | 文字列リテラルが閉じていません | unterminated string literal |  |
| E0003 | 不正なエスケープシーケンス `{ $esc }` です | invalid escape sequence `{ $esc }` |  |
| E0004 | 数値リテラルの形式が正しくありません | invalid number literal |  |
| E0005 | ブロックコメントが閉じていません | unterminated block comment |  |
| E0006 | この語は将来の拡張のために予約されています | this word is reserved for future use |  |
| E0007 | 文字リテラルの形式が正しくありません | invalid character literal |  |
| E0010 | { $expected } が必要ですが、{ $found } があります | expected { $expected }, found { $found } |  |
| E0012 | `for` の前にはトレイト名が必要です | expected a trait name before `for` |  |
| E0013 | 範囲演算子は連続して使えません | range operators cannot be chained |  |
| E0014 | 比較演算子は連続して使えません（`{ $a }` の後に `{ $b }`） | comparison operators cannot be chained (`{ $a }` followed by `{ $b }`) | ✓ |
| E0015 | `..` はタプル・構造体・配列のパターンの中でのみ使えます（配列のパターンでは1つまで） | `..` is only allowed inside tuple, struct and slice patterns (at most once in a slice pattern) |  |
| E0016 | このパターンにはリテラルと、値がリテラルの定数しか書けません | only literals and constants with a literal value can be used in this pattern |  |
| E0017 | `let` 式は `if`・`while` の条件の中で、`&&` でつないだ項としてだけ書けます | `let` expressions are only allowed in `if` and `while` conditions, joined with `&&` |  |
| E0018 | `?{ $name }` は書けません。`?` で緩められる境界は `?Sized` だけです | `?{ $name }` is not allowed: only `?Sized` can relax a bound | ✓ |
| E0019 | `..=` の範囲のパターンには上端が必要です。「lo 以上」は `lo..` と書きます | an inclusive range pattern `..=` needs an upper bound; write `lo..` for “lo and above” | ✓ |
| E0020 | `self` の型は `Self`・`&Self`・`&mut Self`・`Box[Self]` のどれかでなければなりません | the type of `self` must be `Self`, `&Self`, `&mut Self` or `Box[Self]` | ✓ |

## 名前解決・モジュール（E1xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E1001 | インポート `{ $path }` を解決できません | unresolved import `{ $path }` | ✓ |
| E1002 | 名前 `{ $name }` が重複して定義されています | the name `{ $name }` is defined multiple times |  |
| E1003 | impl には関数・関連型・定数だけを書けます | only functions, associated types and constants can appear in an impl |  |
| E1003 | トレイトには関数・関連型・関連定数だけを書けます | only functions, associated types and associated constants can appear in a trait |  |
| E1004 | パスの形式が正しくありません | invalid path |  |
| E1005 | モジュール間の循環インポートがあります: { $cycle } | circular import between modules: { $cycle } | ✓ |
| E1006 | `Self` は `impl` または `trait` の内側でのみ使えます | `Self` can only be used inside an `impl` or `trait` |  |
| E1007 | 型 `{ $name }` がこのスコープに見つかりません | cannot find type `{ $name }` in this scope |  |
| E1008 | `{ $name }` は型ではありません | `{ $name }` is not a type |  |
| E1009 | トレイト `{ $name }` がこのスコープに見つかりません | cannot find trait `{ $name }` in this scope |  |
| E1011 | モジュール `{ $module }` に `{ $name }` がありません | cannot find `{ $name }` in module `{ $module }` |  |
| E1012 | `{ $name }` がこのスコープに見つかりません | cannot find `{ $name }` in this scope |  |
| E1013 | 値 `{ $name }` がこのスコープに見つかりません | cannot find value `{ $name }` in this scope |  |
| E1014 | `self` は `self` 引数を持つメソッドの中でのみ使えます | `self` is only available in methods with a `self` parameter |  |
| E1015 | 構造体、または構造体形式の列挙型バリアントが必要です | expected a struct or a struct-like enum variant |  |
| E1016 | 値が必要ですが、型 `{ $name }` が書かれています | expected a value, found type `{ $name }` |  |
| E1017 | 値が必要ですが、モジュール `{ $name }` が書かれています | expected a value, found module `{ $name }` |  |
| E1018 | 値が必要ですが、トレイト `{ $name }` が書かれています | expected a value, found trait `{ $name }` |  |
| E1019 | `{ $name }` は非公開です | `{ $name }` is private |  |
| E1020 | `{ $ty }` のフィールド `{ $name }` は非公開です | field `{ $name }` of `{ $ty }` is private |  |
| E1021 | 宣言されていないラベル `{ $name }` です | use of undeclared label `{ $name }` |  |

## 型検査・トレイト（E2xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E2001 | 型が一致しません: `{ $expected }` が必要ですが `{ $found }` です | mismatched types: expected `{ $expected }`, found `{ $found }` | ✓ |
| E2002 | 定義のシグネチャに `_` は書けません。型を明示してください | the placeholder `_` is not allowed in item signatures; write the type explicitly |  |
| E2003 | リテラル `{ $value }` は `{ $ty }` の範囲（{ $min }..={ $max }）を超えています | literal `{ $value }` out of range for `{ $ty }` ({ $min }..={ $max }) |  |
| E2004 | 符号なし型 `{ $ty }` の値は符号反転できません | cannot negate a value of unsigned type `{ $ty }` |  |
| E2005 | comptime 引数 { $names } の値を推論できません | cannot infer the value of comptime parameter(s) { $names } |  |
| E2005 | `impl Trait` の中身の型を関数の本体から推論できません | cannot infer the type hidden behind `impl Trait` from the function body |  |
| E2005 | 型を推論できません。型注釈を追加してください | type annotations needed: cannot infer the type here |  |
| E2006 | `Result` の値が使われていません | unused `Result` value | ✓ |
| E2007 | パターンが網羅されていません: `{ $pat }` が漏れています | non-exhaustive patterns: `{ $pat }` not covered | ✓ |
| E2010 | 型 `{ $name }` はジェネリクス引数を取りません | type `{ $name }` does not take generic arguments |  |
| E2010 | `{ $name }` のジェネリクス引数の数が違います: { $expected } 個必要ですが { $found } 個あります | wrong number of generic arguments for `{ $name }`: expected { $expected }, found { $found } |  |
| E2011 | 型引数が必要です | expected a type argument |  |
| E2012 | トレイト `{ $name }` は型として使えません | trait `{ $name }` cannot be used as a type |  |
| E2013 | `{ $ty }` の関連型 `{ $name }` が見つかりません | cannot find associated type `{ $name }` for `{ $ty }` |  |
| E2014 | `{ $name }` はトレイトではありません | `{ $name }` is not a trait |  |
| E2015 | 関数に本体がありません | function without a body |  |
| E2016 | トレイト `{ $trait }` にメソッド `{ $name }` はありません | trait `{ $trait }` has no method `{ $name }` |  |
| E2017 | 添字には式を1つだけ書いてください | expected a single index expression |  |
| E2017 | `{ $ty }` を `{ $idx }` で添字アクセスできません | cannot index `{ $ty }` with `{ $idx }` |  |
| E2018 | ループの外で `break` / `continue` は使えません | `break`/`continue` outside of a loop |  |
| E2019 | 借用を引数に取る `async fn` に書ける名前付きのライフタイムは1つまでです。戻り値の `std.task.Borrowed` はすべての借用と同じだけ生きるので、同じライフタイムにするか、省略してください | an `async fn` that borrows can use at most one named lifetime; the returned `std.task.Borrowed` lives as long as all the borrowed arguments, so give them the same lifetime or leave it out |  |
| E2019 | `{ $name }`（型 `{ $ty }`）は Send ではありませんが、`.await` をまたいで生きています。Future は Send でなければならないので、`.await` の前に drop するか、`Arc[T]` などの Send な型を使ってください | `{ $name }` (type `{ $ty }`) is not `Send` but is alive across an `.await`; the Future must be `Send`, so drop it before the `.await` or use a `Send` type such as `Arc[T]` |  |
| E2019 | `.await` は `async fn` の本体か `async { … }` の中でしか書けません | `.await` can only be used inside an `async fn` or an `async { … }` block |  |
| E2019 | トレイトオブジェクトのライフタイム境界は1つだけです | a trait object can have only one lifetime bound |  |
| E2020 | `{ $ty }` はトレイト `{ $trait }` を実装していません | the trait `{ $trait }` is not implemented for `{ $ty }` | ✓ |
| E2021 | `{ $ty }` は関数ではないため呼び出せません | `{ $ty }` is not a function and cannot be called |  |
| E2022 | 型 `{ $ty }` にフィールド `{ $name }` がありません | no field `{ $name }` on type `{ $ty }` |  |
| E2023 | 代入の左辺が正しくありません | invalid left-hand side of assignment |  |
| E2024 | `?` は型 `{ $ty }` に使えません | `?` cannot be applied to type `{ $ty }` |  |
| E2024 | `?` は `Result`・`Option`・`ControlFlow` を返す関数の中でのみ使えます（この関数の戻り値は `{ $ty }`） | `?` can only be used in a function returning `Result`, `Option` or `ControlFlow` (this returns `{ $ty }`) |  |
| E2025 | 演算子 `{ $op }` は型 `{ $ty }` に使えません | operator `{ $op }` cannot be applied to type `{ $ty }` |  |
| E2025 | 演算子 `{ $op }` は型 `{ $ty }` に使えません | operator `{ $op }` cannot be applied to type `{ $ty }` |  |
| E2026 | 値付きの `break` は `loop` の中でのみ使えます | `break` with a value is only allowed inside `loop` |  |
| E2027 | 定数 `{ $name }` をここで使うには型注釈が必要です | constant `{ $name }` needs a type annotation to be used here |  |
| E2028 | `{ $name }` は名前付きフィールドを持つため `{ $name } {"{"} ... {"}"}` の形で作ってください | `{ $name }` has named fields; construct it with `{ $name } {"{"} ... {"}"}` |  |
| E2029 | 型 `{ $ty }` に関数・定数 `{ $name }` がありません | no function or constant named `{ $name }` for type `{ $ty }` |  |
| E2030 | `{ $name }` の引数は { $expected } 個ですが、{ $found } 個渡されています | `{ $name }` takes { $expected } argument(s) but { $found } were given |  |
| E2031 | `{ $ty }` を定義したパッケージの外では固有メソッドを定義できません | cannot define inherent methods for `{ $ty }` outside the package that defines it |  |
| E2032 | ここでは `impl { $trait } for { $ty }` を書けません | `impl { $trait } for { $ty }` is not allowed here |  |
| E2033 | トレイト `{ $trait }` の実装に { $names } のどれもありません（既定の実装が互いを呼ぶので、少なくとも1つ必要です） | missing an implementation of one of { $names } in implementation of trait `{ $trait }` (each default calls the other) |  |
| E2033 | トレイト `{ $trait }` の実装に `{ $name }` がありません | missing `{ $name }` in implementation of trait `{ $trait }` |  |
| E2034 | `{ $name }` はトレイト `{ $trait }` のメンバーではありません | `{ $name }` is not a member of trait `{ $trait }` |  |
| E2035 | 関連定数 `{ $name }` の型がトレイトと違います: `{ $expected }` が必要ですが `{ $found }` です | the type of the associated constant `{ $name }` differs from the trait: expected `{ $expected }`, found `{ $found }` |  |
| E2035 | メソッド `{ $name }` のシグネチャがトレイトの宣言と一致しません | method `{ $name }` has a signature incompatible with the trait |  |
| E2036 | `{ $ty }` にメソッド `{ $name }` がありません | no method named `{ $name }` found for `{ $ty }` |  |
| E2037 | フィールド `{ $name }` が複数回指定されています | field `{ $name }` specified more than once |  |
| E2038 | `{ $ty }` の初期化にフィールド { $fields } がありません | missing field(s) { $fields } in initializer of `{ $ty }` |  |
| E2038 | パターンに `{ $ty }` のフィールド { $fields } がありません | pattern does not mention field(s) { $fields } of `{ $ty }` |  |
| E2039 | `{ $ty }` は反復子ではなく、`IntoIterator` も実装していません | `{ $ty }` is not an iterator and does not implement `IntoIterator` |  |
| E2040 | 変数 `{ $name }` がこのパターンのすべての選択肢で束縛されていません | variable `{ $name }` is not bound in all alternatives of this pattern |  |
| E2041 | `ControlFlow` の `?` は中断の値 `{ $from }` を `{ $to }` に変換できません（中断の型は同じでなければなりません） | `?` on `ControlFlow` cannot convert the break value `{ $from }` into `{ $to }` (the break types must be the same) | ✓ |
| E2041 | `?` はエラー型 `{ $from }` を `{ $to }` に変換できません | `?` cannot convert error type `{ $from }` into `{ $to }` | ✓ |
| E2042 | `let` のパターンが値を網羅していません: `{ $pat }` が漏れています | refutable pattern in `let`: `{ $pat }` not covered |  |
| E2043 | 範囲パターンは整数と `char` にのみ使えます（`{ $ty }` には使えません） | range patterns are only allowed for integers and `char`, not `{ $ty }` |  |
| E2044 | このパターンのフィールドは { $found } 個ですが、型のフィールドは { $expected } 個です | this pattern has { $found } field(s), but the type has { $expected } |  |
| E2045 | `{ $name }` はこのパターンの形と一致しません | `{ $name }` does not match the form of this pattern |  |
| E2046 | 浮動小数点のリテラルはパターンに使えません | floating point literals cannot be used in patterns |  |
| E2047 | `{ $name }` はパターンとして使えません | `{ $name }` cannot be used as a pattern |  |
| E2048 | 配列の繰り返し式には `{ $ty }` が `Copy` である必要があります | array repeat expression requires `{ $ty }` to be `Copy` |  |
| E2049 | `{ $from }` を `{ $to }` に変換（as）できません | cannot cast `{ $from }` as `{ $to }` |  |
| E2050 | `@derive` は構造体と列挙型にのみ付けられます | `@derive` can only be applied to structs and enums |  |
| E2051 | `@default` は `Default` を導出する列挙型のバリアントにだけ付けられます | `@default` can only be used on a variant of an enum that derives `Default` |  |
| E2051 | `@default` を付けたバリアントが2つ以上あります | more than one variant is marked `@default` |  |
| E2051 | 列挙型 `{ $name }` の `@derive(Default)` には、`@default` を付けたバリアントが必要です | `@derive(Default)` on enum `{ $name }` needs a variant marked `@default` |  |
| E2051 | `@default` を付けたバリアント `{ $name }` はデータを持ちます。既定値にできるのはデータのないバリアントだけです | the `@default` variant `{ $name }` has fields; only a variant without data can be the default |  |
| E2051 | 共用体には `{ $name }` を導出できません（導出できるのは `Copy` と `Clone` だけです） | `{ $name }` cannot be derived for a union; only `Copy` and `Clone` can |  |
| E2051 | `{ $name }` は derive できません（対応: { $list }） | cannot derive `{ $name }` (supported: { $list }) |  |
| E2052 | トレイト `{ $trait }` の実装が型 `{ $ty }` について重複しています | conflicting implementations of trait `{ $trait }` for type `{ $ty }` |  |
| E2054 | `{ $name }` を捕捉するクロージャは関数ポインタに変換できません | a closure that captures `{ $name }` cannot be converted to a function pointer |  |
| E2055 | `FnMut` のクロージャを共有参照を通して呼び出すことはできません | cannot call a `FnMut` closure through a shared reference |  |
| E2056 | `FnOnce` のクロージャを参照を通して呼び出すことはできません | cannot call a `FnOnce` closure through a reference |  |
| E2057 | トレイト `Fn`・`FnMut`・`FnOnce` を手で実装することはできません | the traits `Fn`, `FnMut` and `FnOnce` cannot be implemented manually |  |
| E2058 | `let ... else` の `else` ブロックは、最後まで実行されて終わってはいけません | the `else` block of `let ... else` must not finish normally | ✓ |
| E2059 | `{ $ty }` の参照先は変更できません：`Deref` は実装していますが `DerefMut` は実装していません | cannot modify the value behind `{ $ty }`: it implements `Deref` but not `DerefMut` | ✓ |
| E2060 | 最初の引数は書式文字列のリテラルである必要があります | the first argument must be a format string literal |  |
| E2061 | 書式文字列が正しくありません: { $detail } | invalid format string: { $detail } |  |
| E2062 | 書式文字列のプレースホルダは { $holes } 個ですが、引数は { $args } 個です | format string has { $holes } placeholder(s) but { $args } argument(s) were given |  |
| E2062 | 引数 { $index } を参照していますが、引数は { $args } 個です（位置は 0 から数えます） | invalid reference to argument { $index } (there are { $args } argument(s); positions start at 0) |  |
| E2062 | 引数 { $index } が書式文字列で使われていません | argument { $index } is never used in the format string |  |
| E2063 | 関連型の束縛 `{ $name } = …` は境界の中でのみ書けます | associated type binding `{ $name } = …` is only allowed in a trait bound |  |
| E2064 | 関連型 `{ $name }` を2回以上束縛しています | associated type `{ $name }` is bound more than once |  |
| E2065 | `{ $ty }` の `{ $assoc }` は `{ $found }` ですが、境界は `{ $expected }` を要求しています | `{ $assoc }` of `{ $ty }` is `{ $found }`, but the bound requires `{ $expected }` |  |
| E2066 | トレイト `{ $trait }` はトレイトオブジェクト（`dyn { $trait }`）にできません | the trait `{ $trait }` cannot be made into an object (`dyn { $trait }`) |  |
| E2067 | トレイト `{ $trait }` の実装は unsafe です。`unsafe impl` と書き、それが健全である理由を `// SAFETY:` コメントに書いてください | the trait `{ $trait }` is unsafe to implement; write `unsafe impl` and state why it is sound in a `// SAFETY:` comment |  |
| E2067 | トレイト `{ $trait }` は unsafe ではありません。この impl から `unsafe` を外してください | the trait `{ $trait }` is not unsafe; remove `unsafe` from this impl |  |
| E2067 | 固有の impl は `unsafe` にできません | an inherent impl cannot be `unsafe` |  |
| E2068 | `static` は複数のスレッドから同時に使われうるため、その型 `{ $ty }` は `Share` を実装する必要があります | the type `{ $ty }` of a `static` must implement `Share`, because a `static` can be used from several threads at once |  |
| E2069 | 配列・スライスのパターンは配列とスライスにのみ使えます（`{ $ty }` には使えません） | slice patterns can only match arrays and slices, not `{ $ty }` |  |
| E2070 | このパターンには少なくとも { $found } 個の要素が要りますが、配列の長さは { $expected } です | this pattern needs at least { $found } element(s), but the array has { $expected } |  |
| E2071 | スライスの残り（`[]T`）は値では束縛できません。参照を通して照合すると `&[]T` として束縛できます | the rest of a slice (`[]T`) cannot be bound by value; match through a reference to bind it as `&[]T` |  |
| E2072 | 配列（`{ $ty }`）の長さが決まっていないので、配列のパターンで照合できません。型注釈で長さを与えてください | the length of the array (`{ $ty }`) must be known before it is matched with a slice pattern; add a type annotation |  |
| E2073 | 配列の長さが一致しません：`{ $expected }` が必要ですが `{ $found }` です | mismatched array lengths: expected `{ $expected }`, found `{ $found }` |  |
| E2074 | comptime 引数 { $name } が実装の対象の型 `{ $ty }` から決まりません | comptime parameter(s) { $name } are not determined by the implemented type `{ $ty }` |  |
| E2075 | `@global_allocator` はプログラム全体で1つだけ定義できます | only one `@global_allocator` may be defined in a program |  |
| E2075 | `@global_allocator` は `static` 項目にだけ付けられます | `@global_allocator` can only be put on a `static` item |  |
| E2075 | `@global_allocator` の static の型 `{ $ty }` は `{ $trait }` を実装していません。グローバルアロケータは `std.alloc.Allocator` と `Share` を実装する必要があります | the type `{ $ty }` of the `@global_allocator` static does not implement `{ $trait }`; a global allocator must implement `std.alloc.Allocator` and `Share` |  |
| E2076 | `@property` は関数にだけ付けられます | `@property` can only be put on a function |  |
| E2076 | プロパティ `{ $name }` は、総称でも async でもない、引数が1〜4個（型は `std.testing.Arbitrary` を実装する）の関数でなければなりません | the property `{ $name }` must be a non-generic, non-async function with 1 to 4 parameters whose types implement `std.testing.Arbitrary` |  |
| E2077 | 名前付きの引数（`名前 = 値`）は `println`・`format` などの書式文字列の組込み関数でのみ使えます | named arguments (`name = value`) are only allowed in format builtins such as `println` and `format` |  |
| E2078 | `{ $name }` は親の実装で `default` ではないため、特殊化する実装で上書きできません（トレイト `{ $trait }`） | `{ $name }` is not `default` in the parent implementation, so a specializing implementation cannot override it (trait `{ $trait }`) | ✓ |
| E2079 | 特殊化する実装では関連型・関連定数 `{ $name }` を定義できません（親の実装のものを継承します） | a specializing implementation cannot define the associated type or constant `{ $name }` (it is inherited from the parent implementation) | ✓ |
| E2080 | 特殊化する実装は、ライフタイムで選び分けてはなりません | a specializing implementation must not be selected by lifetimes | ✓ |
| E2081 | `default fn` はトレイトの実装の中にだけ書けます | `default fn` is only allowed inside a trait implementation | ✓ |
| E2082 | `impl` にはトレイトを1つ以上書いてください | `impl` needs at least one trait | ✓ |
| E2082 | `impl Trait` は関数と固有 impl のメソッドの引数と戻り値の型、トレイトのメソッドの戻り値の型にだけ書けます | `impl Trait` is only allowed in the parameter and return types of functions and inherent methods, and in the return types of trait methods | ✓ |
| E2083 | `impl Trait` の中身の型を推論できません。関数が自分自身を呼んだ結果を返しています | cannot infer the type hidden behind `impl Trait`: the function returns the result of calling itself | ✓ |
| E2084 | 定数 `{ $name }` には値が必要です。値を省けるのはトレイトの中で宣言した定数だけです | the constant `{ $name }` needs a value; only a constant declared in a trait may omit it | ✓ |
| E2085 | 型引数の既定値を書けるのは、トレイト・構造体・列挙型・型別名の宣言だけです | type parameter defaults can only be given in trait, struct, enum and type alias declarations | ✓ |
| E2085 | 既定値のない型引数 `{ $name }` は、既定値のある型引数より前に書いてください | the type parameter `{ $name }` without a default must come before the parameters with defaults | ✓ |
| E2086 | ラベル付きブロックの直下ではラベルのない `{ $kw }` を使えません。抜けるループかブロックのラベルを書いてください | an unlabeled `{ $kw }` cannot be used directly inside a labeled block; write the label of the loop or block it leaves | ✓ |
| E2087 | `continue '{ $name }` はラベル付きブロックを対象にできません。continue できるのはループだけです | `continue '{ $name }` cannot target a labeled block; only loops can be continued | ✓ |
| E2088 | 関連型 `{ $name }` がトレイトの境界を満たしません: その `{ $assoc }` は `{ $expected }` でなければなりませんが `{ $found }` です | the associated type `{ $name }` does not satisfy the trait's bound: its `{ $assoc }` must be `{ $expected }`, found `{ $found }` | ✓ |
| E2088 | 関連型 `{ $name }` = `{ $ty }` は、トレイトが求める `{ $bound }` を実装していません | the associated type `{ $name }` = `{ $ty }` does not implement `{ $bound }`, which the trait requires | ✓ |
| E2089 | 関連型 `{ $name }` の引数は { $expected } 個ですが、{ $found } 個与えられました | the associated type `{ $name }` takes { $expected } generic argument(s), but { $found } were given | ✓ |
| E2090 | 関連型 `{ $name }` の引数はトレイトの宣言と同じでなければなりません：宣言はライフタイム { $elt } 個・型と定数 { $ety } 個、実装はライフタイム { $flt } 個・型と定数 { $fty } 個です | the associated type `{ $name }` must have the same generic parameters as in the trait: the trait declares { $elt } lifetime and { $ety } type/constant parameter(s), the implementation { $flt } and { $fty } | ✓ |
| E2091 | 共用体のリテラルはちょうど1つのフィールドを初期化します（{ $found } 個書かれています） | a union literal must initialize exactly one field, found { $found } | ✓ |
| E2092 | 共用体はパターンで分解できません。`unsafe` ブロックの中でフィールドを読んでください | a union cannot be destructured with a pattern; read a field in an `unsafe` block instead | ✓ |
| E2093 | 共用体には `Drop` を実装できません（`{ $ty }`） | a union cannot implement `Drop` (`{ $ty }`) | ✓ |
| E2093 | 共用体のフィールド `{ $name }` の型 `{ $ty }` は `Copy` ではありません。共用体はフィールドを解放しません | the union field `{ $name }` has type `{ $ty }`, which is not `Copy`; a union never drops its fields | ✓ |
| E2094 | 列挙型 `{ $name }` はバリアント `{ $variant }` がフィールドを持つので、判別値を明示できません | the enum `{ $name }` cannot give explicit discriminants because its variant `{ $variant }` has fields | ✓ |
| E2095 | 判別値は整数の定数式（整数リテラル、`-`・`!`、算術とビット演算、括弧）でなければなりません | a discriminant must be an integer constant expression (integer literals, `-`, `!`, arithmetic and bit operators, parentheses) | ✓ |
| E2095 | `{ $variant }` の判別値（前の値 + 1）が `i64` に収まりません | the discriminant of `{ $variant }` (the previous value + 1) does not fit in `i64` | ✓ |
| E2096 | `{ $b }` の判別値 `{ $value }` は `{ $a }` がすでに使っています | the discriminant `{ $value }` of `{ $b }` is already used by `{ $a }` | ✓ |
| E2097 | `{ $variant }` の判別値 `{ $value }` は、`@repr(C)` の列挙型が使う C の `int` に収まりません | the discriminant `{ $value }` of `{ $variant }` does not fit in a C `int`, which `@repr(C)` enums use | ✓ |
| E2098 | `{ $name }` の戻り値の型 `{ $ty }` は、トレイトの `impl Trait` の境界を満たしません | the return type `{ $ty }` of `{ $name }` does not satisfy the bounds of the trait's `impl Trait` | ✓ |
| E2099 | `dyn { $trait }` に関連型 { $names } の値を書いていません | the value of the associated type { $names } must be specified in `dyn { $trait }` | ✓ |
| E2100 | メソッド `{ $name }` はトレイトオブジェクト `{ $ty }` からは呼べません | the method `{ $name }` cannot be called on the trait object `{ $ty }` | ✓ |
| E2101 | `{ $ty }` のメソッド `{ $name }` は `{ $a }` と `{ $b }` の両方にあり、どちらか決まりません | multiple applicable methods named `{ $name }` for `{ $ty }`: `{ $a }` and `{ $b }` | ✓ |
| E2102 | `Sized` は手で実装できません。大きさの決まる型すべてにコンパイラが実装します | `Sized` cannot be implemented by hand; the compiler implements it for every type whose size is known | ✓ |

## 所有権・借用・初期化・ライフタイム（E3xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E3001 | ムーブ済みの値 `{ $name }` が使われています | use of moved value: `{ $name }` | ✓ |
| E3002 | `{ $name }` は共有借用されているため、可変借用できません | cannot borrow `{ $name }` as mutable because it is also borrowed as immutable | ✓ |
| E3003 | `{ $name }` の生存期間が足りません | `{ $name }` does not live long enough | ✓ |
| E3003 | 借用されている一時値が解放されます | temporary value dropped while borrowed | ✓ |
| E3004 | 局所変数 `{ $name }` への参照は返せません | cannot return a reference to local data `{ $name }` | ✓ |
| E3005 | 初期化前の変数 `{ $name }` が使われています | used binding `{ $name }` before it is initialized | ✓ |
| E3006 | `{ $name }` は借用されているためムーブできません | cannot move out of `{ $name }` because it is borrowed |  |
| E3007 | `{ $name }` が返す参照のライフタイムを推論できません | cannot infer the lifetime of the returned reference in `{ $name }` | ✓ |
| E3007 | `{ $name }` は参照を返しますが、借用元になる参照の引数がありません | `{ $name }` returns a reference but has no reference arguments to borrow from | ✓ |
| E3008 | 構造体に格納する参照にはライフタイム注釈が必要です | references stored in a struct need a lifetime annotation |  |
| E3009 | 宣言されていないライフタイム `'{ $name }` が使われています | use of undeclared lifetime `'{ $name }` |  |
| E3010 | 不変の変数 `{ $name }` に2回代入できません | cannot assign twice to immutable variable `{ $name }` | ✓ |
| E3011 | `{ $name }` は `mut` で宣言されていないため、可変借用できません | cannot borrow `{ $name }` as mutable, as it is not declared as mutable |  |
| E3012 | `*const` ポインタを通して書き込めません。`*mut` を使ってください | cannot write through a `*const` pointer; use `*mut` | ✓ |
| E3012 | `&` 参照の先にある `{ $name }` には代入できません | cannot assign to `{ $name }`, which is behind a `&` reference | ✓ |
| E3012 | `&` 参照の先にある `{ $name }` は可変借用できません | cannot borrow `{ $name }` as mutable, as it is behind a `&` reference | ✓ |
| E3013 | 参照の先にある `{ $name }` からはムーブできません | cannot move out of `{ $name }`, which is behind a reference | ✓ |
| E3014 | 添字で取り出した要素 `{ $name }` からはムーブできません | cannot move out of an indexed element `{ $name }` |  |
| E3015 | `Drop` を実装する `{ $ty }` のフィールドからはムーブできません | cannot move out of a field of `{ $ty }`, which implements `Drop` |  |
| E3016 | `{ $name }` は可変借用されているため使えません | cannot use `{ $name }` because it is mutably borrowed |  |
| E3017 | `{ $name }` を同時に2回可変借用することはできません | cannot borrow `{ $name }` as mutable more than once at a time | ✓ |
| E3018 | `{ $name }` は借用されているため代入できません | cannot assign to `{ $name }` because it is borrowed |  |
| E3020 | このクロージャは引数の参照を捕捉した値の中にしまうが、呼出しの間だけ有効な参照で呼ばれうる | a reference passed to this closure is stored in a captured value, but the closure may be called with references that live only during the call | ✓ |
| E3020 | ライフタイムが足りない可能性があります: `{ $a }` のデータを `{ $b }` が必要な位置で返しています | lifetime may not live long enough: data with lifetime `{ $a }` is returned where `{ $b }` is required | ✓ |
| E3020 | ライフタイムが足りない可能性があります: 引数から借りた `{ $a }` のデータを `'static` が必要な位置で使っています | lifetime may not live long enough: data borrowed with lifetime `{ $a }` from a parameter is used where `'static` is required | ✓ |
| E3020 | このクロージャは捕捉した参照をスコープ付きスレッドへ渡していますが、それらが scope の間有効であることが分かりません | this closure passes captured references to a scoped thread, but they are not known to live as long as the scope | ✓ |
| E3021 | クロージャは値で捕捉した変数への参照を返せません | a closure cannot return a reference to a variable it captured by value |  |
| E3022 | 型引数 `{ $name }` の生存期間が足りない可能性があります。ここでは `'static` の間有効である必要があります | the type parameter `{ $name }` may not live long enough; it must be valid for `'static` here |  |
| E3023 | トレイトの実装のメソッドには `'b: 'a` のようなライフタイムの境界を書けません | a method in a trait implementation cannot declare lifetime bounds like `'b: 'a` |  |
| E3023 | `'b: 'a` のようなライフタイムの境界は、型・トレイト・型の別名の定義には書けません | lifetime bounds like `'b: 'a` cannot be written on a type, trait or type alias definition |  |
| E3024 | この関数・クロージャは引数 { $arg } から作った参照を返しうるが、高階のシグネチャはそれを許さない | this function or closure can return a reference made from argument { $arg }, which the higher-ranked signature does not allow | ✓ |

## コンパイル時評価（E4xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E4001 | 局所変数 `{ $name }` は実行時の値のため、`comptime` の中では使えません | the local variable `{ $name }` is a run-time value and cannot be used inside `comptime` | ✓ |
| E4002 | `{ $name }` は入出力を行うため、コンパイル時には実行できません | `{ $name }` performs I/O and cannot run at compile time | ✓ |
| E4003 | `unsafe` のコードはコンパイル時には実行できません | `unsafe` code cannot run at compile time |  |
| E4004 | { $what } の評価に失敗しました: { $detail } | evaluation of { $what } failed: { $detail } | ✓ |
| E4004 | { $what } の評価中にパニックしました: { $detail } | evaluation of { $what } panicked: { $detail } | ✓ |
| E4005 | 配列の長さはコンパイル時定数（整数リテラル・`const`・`comptime` 引数・境界のトレイトの関連定数 `T.N`）である必要があります | array length must be a compile-time constant (an integer literal, a `const`, a `comptime` parameter, or an associated constant `T.N` of a trait bound) |  |
| E4006 | `comptime` ブロックの中では `return` を使えません | `return` is not allowed inside a `comptime` block |  |

## unsafe・FFI（E5xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E5001 | unsafe 関数 `{ $name }` の呼出しには `unsafe` ブロックが必要です | call to unsafe function `{ $name }` requires an `unsafe` block | ✓ |
| E5002 | 生ポインタの参照外しには `unsafe` ブロックが必要です | dereference of a raw pointer requires an `unsafe` block |  |
| E5003 | `static mut` の `{ $name }` へのアクセスには `unsafe` ブロックが必要です（他の経路と同時に書き換えられうるため） | access to `static mut` `{ $name }` requires an `unsafe` block (it may be modified through other paths) | ✓ |
| E5004 | static `{ $name }` はコンパイル時評価（const・comptime・static の初期値）の中では使えません | static `{ $name }` cannot be used during compile-time evaluation (const, comptime or a static initializer) | ✓ |
| E5005 | インラインアセンブリ `asm(...)` には `unsafe` ブロックが必要です | inline assembly `asm(...)` requires an `unsafe` block | ✓ |
| E5006 | `asm` の入力には整数・bool・生ポインタだけを渡せます（`{ $ty }` は渡せません） | `asm` operands must be integers, bool or raw pointers (found `{ $ty }`) | ✓ |
| E5007 | 共用体のフィールド `{ $name }` を読むには `unsafe` ブロックが必要です（どのフィールドが値を持つかコンパイラには分かりません） | reading the union field `{ $name }` requires an `unsafe` block (the compiler does not know which field holds a value) | ✓ |
| E5010 | `std = "core"` のパッケージでは、ヒープや OS を使う `{ $name }`（{ $module }）は使えません（LR-07） | `{ $name }` ({ $module }) uses the heap or the operating system and is not available in a `std = "core"` package (LR-07) | ✓ |
| E5011 | `std = "core"` の実行ファイルには、パニック処理の関数（`@panic_handler fn(msg: &str, loc: &str) -> !`）が必要です | a `std = "core"` executable needs a panic handler (`@panic_handler fn(msg: &str, loc: &str) -> !`) | ✓ |
| E5012 | `std = "alloc"` のパッケージでは、OS を使う `{ $name }`（{ $module }）は使えません（§12.2） | `{ $name }` ({ $module }) uses the operating system and is not available in a `std = "alloc"` package (§12.2) | ✓ |

## コンパイラ内部エラー（E9xxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| E9001 | 内部エラー: 標準ライブラリに `{ $name }` が定義されていません | internal error: the standard library does not define `{ $name }` |  |

## 警告（Wxxx）

| コード | 日本語 | English | 説明 |
|---|---|---|---|
| W0001 | 変数 `{ $name }` は使われていません | unused variable: `{ $name }` |  |
| W0002 | 変数 `{ $name }` は mut にする必要がありません | variable `{ $name }` does not need to be mutable |  |
| W0003 | 到達しないパターンです。前の腕がすべての値を処理しています | unreachable pattern: earlier arms already cover every value |  |
| W0004 | `if let`・`while let`・`let ... else`・`matches` のパターンが反駁不能です | irrefutable pattern in `if let`, `while let`, `let ... else` or `matches` |  |
| W0005 | 使わなければならない `{ $name }` の戻り値を捨てています | unused return value of `{ $name }` that must be used |  |
| W0005 | 使わなければならない型 `{ $ty }` の値を捨てています | unused value of type `{ $ty }` that must be used |  |
| W0006 | 未知の属性 `@{ $name }` は無視されます | unknown attribute `@{ $name }`; it is ignored |  |
| W0010 | unsafe 関数 `{ $name }` のドキュメントコメントに `# Safety` 節がありません | unsafe function `{ $name }` has no `# Safety` section in its documentation comment |  |
| W0020 | 操作 `{ $name }` は取り消しにくい操作の名前ですが、危険度が normal です。`risk = needs_approval` を付けてください | operation `{ $name }` looks hard to undo but its risk is `normal`; add `risk = needs_approval` |  |

