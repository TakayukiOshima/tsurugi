typeck-mismatch = 型が一致しません: `{ $expected }` が必要ですが `{ $found }` です
    .label = `{ $expected }` が必要です
typeck-hole-in-signature = 定義のシグネチャに `_` は書けません。型を明示してください
typeck-wrong-generic-count = `{ $name }` のジェネリクス引数の数が違います: { $expected } 個必要ですが { $found } 個あります
typeck-no-generics = 型 `{ $name }` はジェネリクス引数を取りません
typeck-expected-type-arg = 型引数が必要です
typeck-trait-as-type = トレイト `{ $name }` は型として使えません
    .fix = 動的ディスパッチには `dyn { $name }`、静的ディスパッチには `{ $name }` 境界付きの型引数を使ってください
typeck-not-a-trait = `{ $name }` はトレイトではありません
typeck-unknown-assoc-type = `{ $ty }` の関連型 `{ $name }` が見つかりません
typeck-fn-without-body = 関数に本体がありません
typeck-inherent-impl-foreign = `{ $ty }` を定義したパッケージの外では固有メソッドを定義できません
typeck-orphan-impl = ここでは `impl { $trait } for { $ty }` を書けません
    .note = トレイトの実装は、トレイトか型のどちらかを定義したパッケージでのみ可能です（一貫性規則）
typeck-missing-trait-item = トレイト `{ $trait }` の実装に `{ $name }` がありません
typeck-not-member-of-trait = `{ $name }` はトレイト `{ $trait }` のメンバーではありません
typeck-impl-sig-mismatch = メソッド `{ $name }` のシグネチャがトレイトの宣言と一致しません
    .trait = トレイトの宣言はここです
typeck-type-annotations-needed = 型を推論できません。型注釈を追加してください
typeck-trait-not-impl = `{ $ty }` はトレイト `{ $trait }` を実装していません
    .derive = 型の定義に `@derive({ $trait })` を追加する
typeck-const-needs-type = 定数 `{ $name }` をここで使うには型注釈が必要です
typeck-struct-variant-as-value = `{ $name }` は名前付きフィールドを持つため `{ $name } {"{"} ... {"}"}` の形で作ってください
typeck-no-assoc-fn = 型 `{ $ty }` に関数・定数 `{ $name }` がありません
    .label = 見つかりません
typeck-not-callable = `{ $ty }` は関数ではないため呼び出せません
typeck-arg-count = `{ $name }` の引数は { $expected } 個ですが、{ $found } 個渡されています
typeck-no-method = `{ $ty }` にメソッド `{ $name }` がありません
    .label = メソッドが見つかりません
    .is-field = `{ $name }` はフィールドです。読み出すには括弧を外してください
typeck-method-ambiguous = `{ $ty }` のメソッド `{ $name }` は `{ $a }` と `{ $b }` の両方にあり、どちらか決まりません
    .label = 曖昧なメソッド呼出し
    .note = トレイトを通して呼ぶと選べます（例：`{ $a }.{ $name }(&x)`・`{ $b }.{ $name }(&x)`）
typeck-no-field = 型 `{ $ty }` にフィールド `{ $name }` がありません
    .label = 不明なフィールドです
typeck-cannot-index = `{ $ty }` を `{ $idx }` で添字アクセスできません
    .str = 文字列はバイト位置の範囲で添字アクセスします（`&s[a..b]`）。文字は `s.chars().nth(i)`、バイトは `s.as_bytes()[i]` で取り出してください
    .comptime = comptime 引数にはコンパイル時に決まる値（整数・`bool`・`char` のリテラル、`const`、comptime 引数とそれらの式 `f[N * 2]()`）を書きます。局所変数などの実行時の値は使えません
typeck-bad-index = 添字には式を1つだけ書いてください
typeck-invalid-assign-lhs = 代入の左辺が正しくありません
typeck-binop-unsupported = 演算子 `{ $op }` は型 `{ $ty }` に使えません
typeck-unop-unsupported = 演算子 `{ $op }` は型 `{ $ty }` に使えません
typeck-neg-unsigned = 符号なし型 `{ $ty }` の値は符号反転できません
typeck-break-outside-loop = ループの外で `break` / `continue` は使えません
typeck-break-value-in-while = 値付きの `break` は `loop` の中でのみ使えます
typeck-unused-result = `Result` の値が使われていません
    .label = この `Result` はエラーの可能性があり、処理する必要があります
    .fix = `?` か `match` でエラーを処理するか、`let _ =` で明示的に捨ててください
typeck-field-twice = フィールド `{ $name }` が複数回指定されています
typeck-missing-fields = `{ $ty }` の初期化にフィールド { $fields } がありません
typeck-not-iterable = `{ $ty }` は反復子ではなく、`IntoIterator` も実装していません
typeck-try-convert = `?` はエラー型 `{ $from }` を `{ $to }` に変換できません
typeck-try-convert.note = `impl From[{ $from }] for { $to }` を書いてください。戻り値のエラー型が `std.error.Error` なら、`{ $from }` に `Display` を実装するだけでも変換できます（§9.2）
    .note = 自動変換するには `From[{ $from }] for { $to }` を実装してください
typeck-try-wrong-return = `?` は `Result` か `Option` を返す関数の中でのみ使えます（この関数の戻り値は `{ $ty }`）
typeck-try-on-non-result = `?` は型 `{ $ty }` に使えません
typeck-await-outside-async = `.await` は `async fn` の本体か `async { … }` の中でしか書けません
typeck-fmt-not-literal = 最初の引数は書式文字列のリテラルである必要があります
typeck-fmt-invalid = 書式文字列が正しくありません: { $detail }
typeck-fmt-arg-count = 書式文字列のプレースホルダは { $holes } 個ですが、引数は { $args } 個です
typeck-fmt-arg-index = 引数 { $index } を参照していますが、引数は { $args } 個です（位置は 0 から数えます）
typeck-fmt-arg-unused = 引数 { $index } が書式文字列で使われていません
typeck-named-arg = 名前付きの引数（`名前 = 値`）は `println`・`format` などの書式文字列の組込み関数でのみ使えます
typeck-derive-bad-item = `@derive` は構造体と列挙型にのみ付けられます
typeck-derive-unknown = `{ $name }` は derive できません（対応: { $list }）
typeck-int-lit-range = リテラル `{ $value }` は `{ $ty }` の範囲（{ $min }..={ $max }）を超えています
typeck-bad-cast = `{ $from }` を `{ $to }` に変換（as）できません
typeck-repeat-not-copy = 配列の繰り返し式には `{ $ty }` が `Copy` である必要があります
typeck-or-pattern-binding = 変数 `{ $name }` がこのパターンのすべての選択肢で束縛されていません
typeck-pattern-arity = このパターンのフィールドは { $found } 個ですが、型のフィールドは { $expected } 個です
typeck-pattern-needs-fields = `{ $name }` はこのパターンの形と一致しません
typeck-pattern-missing-fields = パターンに `{ $ty }` のフィールド { $fields } がありません
    .fix = 残りのフィールドを無視するには `..` を追加してください
typeck-range-pattern-type = 範囲パターンは整数と `char` にのみ使えます（`{ $ty }` には使えません）
typeck-float-pattern = 浮動小数点のリテラルはパターンに使えません
typeck-not-a-pattern = `{ $name }` はパターンとして使えません
typeck-refutable-let = `let` のパターンが値を網羅していません: `{ $pat }` が漏れています
    .note = 他の場合も扱うには `match` を使ってください
typeck-non-exhaustive = パターンが網羅されていません: `{ $pat }` が漏れています
    .label = パターン `{ $pat }` が処理されていません
    .fix = `{ $pat }` に対応する腕を追加してください
typeck-unreachable-arm = 到達しないパターンです。前の腕がすべての値を処理しています
typeck-no-trait-method = トレイト `{ $trait }` にメソッド `{ $name }` はありません
unsafe-call-requires-unsafe = unsafe 関数 `{ $name }` の呼出しには `unsafe` ブロックが必要です
    .fix = 文書化された安全条件を確認したうえで `unsafe { ... }` で囲んでください
unsafe-deref-raw = 生ポインタの参照外しには `unsafe` ブロックが必要です
typeck-overlapping-impls = トレイト `{ $trait }` の実装が型 `{ $ty }` について重複しています
    .first = 最初の実装はここです
    .specialize = 一方がもう一方より具体的です。一般的な側の実装で上書きさせたいメソッドを `default fn` にすると、特殊化になります（§8.6.1）
typeck-specialize-non-default = `{ $name }` は親の実装で `default` ではないため、特殊化する実装で上書きできません（トレイト `{ $trait }`）
    .note = より一般的な実装の側で `default fn { $name }` と書くと、より具体的な実装で上書きできます（§8.6.1）
    .parent = 親の実装の `{ $name }` はここです
typeck-specialize-assoc-item = 特殊化する実装では関連型・関連定数 `{ $name }` を定義できません（親の実装のものを継承します）
typeck-specialize-lifetime = 特殊化する実装は、ライフタイムで選び分けてはなりません
    .note = 対象の型に `'static` や同じライフタイムの繰返しを書いたり、ライフタイムの境界を付けたりすると、単相化でライフタイムを消すため正しく選べません（§8.6.1）
typeck-default-outside-impl = `default fn` はトレイトの実装の中にだけ書けます
typeck-closure-to-fn-ptr = `{ $name }` を捕捉するクロージャは関数ポインタに変換できません
    .note = 関数ポインタは環境を持てません。引数をジェネリクスにしてください（例：`F: Fn(i32) -> i32`）
typeck-call-fnmut-through-shared = `FnMut` のクロージャを共有参照を通して呼び出すことはできません
    .note = このクロージャは捕捉した変数を書き換えます。`&mut` を通して呼び出してください
typeck-call-fnonce-through-ref = `FnOnce` のクロージャを参照を通して呼び出すことはできません
    .note = このクロージャは捕捉した変数を消費するため、値として呼び出す必要があります
typeck-fn-trait-impl = トレイト `Fn`・`FnMut`・`FnOnce` を手で実装することはできません
typeck-closure-kind-fnmut = このクロージャは捕捉した変数 `{ $name }` を書き換えるため、`FnMut` にしかなりません
typeck-closure-kind-fnonce = このクロージャは捕捉した変数 `{ $name }` をムーブして取り出すため、`FnOnce` にしかなりません
unsafe-static-mut = `static mut` の `{ $name }` へのアクセスには `unsafe` ブロックが必要です（他の経路と同時に書き換えられうるため）
    .fix = 排他の根拠を確認したうえで `unsafe { ... }` で囲んでください
typeck-static-in-const = static `{ $name }` はコンパイル時評価（const・comptime・static の初期値）の中では使えません
unsafe-asm = インラインアセンブリ `asm(...)` には `unsafe` ブロックが必要です
typeck-asm-operand-type = `asm` の入力には整数・bool・生ポインタだけを渡せます（`{ $ty }` は渡せません）
typeck-core-heap-use = `std = "core"` のパッケージでは、ヒープや OS を使う `{ $name }`（{ $module }）は使えません（LR-07）
typeck-core-no-panic-handler = `std = "core"` の実行ファイルには、パニック処理の関数（`@panic_handler fn(msg: &str, loc: &str) -> !`）が必要です
typeck-alloc-os-use = `std = "alloc"` のパッケージでは、OS を使う `{ $name }`（{ $module }）は使えません（§12.2）
typeck-let-else-not-diverging = `let ... else` の `else` ブロックは、最後まで実行されて終わってはいけません
    .note = ブロックを `return`・`break`・`continue` か、`panic(...)` など戻らない呼出しで終えてください
typeck-irrefutable-let = `if let`・`while let`・`let ... else` のパターンが反駁不能です
    .note = このパターンは常に一致するため、`else` 側は実行されません。通常の `let`（または `loop`）を使ってください
typeck-deref-mut-missing = `{ $ty }` の参照先は変更できません：`Deref` は実装していますが `DerefMut` は実装していません
    .note = `Deref` だけでは中身を読むことしかできません（たとえば `Rc` は所有権を共有します）。`Box` など `DerefMut` を実装する型か、`&mut` を返すメソッドを使ってください
typeck-binding-not-allowed = 関連型の束縛 `{ $name } = …` は境界の中でのみ書けます
typeck-duplicate-binding = 関連型 `{ $name }` を2回以上束縛しています
typeck-assoc-binding-mismatch = `{ $ty }` の `{ $assoc }` は `{ $found }` ですが、境界は `{ $expected }` を要求しています
typeck-dyn-multiple = ここでは `Send`・`Share` 以外のトレイトを2つ以上持つ `dyn` は使えません（トレイトは型を書いた場所で名前から解決できなければならず、`Fn` 系のトレイトは組み合わせられません）
typeck-dyn-duplicate = この `dyn` 型に同じトレイトが2回現れています
typeck-dyn-lifetime = トレイトオブジェクトのライフタイム境界は1つだけです
typeck-not-object-safe = トレイト `{ $trait }` はトレイトオブジェクト（`dyn { $trait }`）にできません
typeck-not-object-safe.assoc-type = 関連型 `{ $name }` を持つためです
typeck-not-object-safe.assoc-const = 関連定数 `{ $name }` を持ちます
typeck-not-object-safe.no-self = メソッド `{ $name }` に `self` の受け手がないためです。トレイトオブジェクトには `&self` か `&mut self` が必要です
typeck-not-object-safe.self-by-value = メソッド `{ $name }` が `self` を値で受け取るためです。トレイトオブジェクトには `&self` か `&mut self` が必要です
typeck-not-object-safe.generic = メソッド `{ $name }` が型引数を持つためです
typeck-not-object-safe.uses-self = メソッド `{ $name }` が引数か戻り値の型に `Self` を使うためです
typeck-not-object-safe.impl-trait = メソッド `{ $name }` が `impl Trait` を返す（中身の型が実装ごとに違う）ためです
typeck-dyn-missing-assoc = `dyn { $trait }` に関連型 { $names } の値を書いていません
typeck-dyn-missing-assoc.help = `dyn { $trait }[{ $hint }]` のように、すべての関連型の値を書いてください
typeck-dyn-method-unavailable = メソッド `{ $name }` はトレイトオブジェクト `{ $ty }` からは呼べません
typeck-dyn-method-unavailable.note = このメソッドは vtable に載らない（§8.10.3）ため、具体的な型の値で呼んでください
typeck-not-object-safe.assoc-type-generic = ジェネリックな関連型 `{ $name }` を持つためです
typeck-unsafe-impl-safe-trait = トレイト `{ $trait }` は unsafe ではありません。この impl から `unsafe` を外してください
typeck-safe-impl-unsafe-trait = トレイト `{ $trait }` の実装は unsafe です。`unsafe impl` と書き、それが健全である理由を `// SAFETY:` コメントに書いてください
typeck-unsafe-inherent-impl = 固有の impl は `unsafe` にできません
typeck-static-not-share = `static` は複数のスレッドから同時に使われうるため、その型 `{ $ty }` は `Share` を実装する必要があります
    .help = アクセスを同期する型（`std.sync.Mutex` やアトミック型など）を使うか、`static mut` と `unsafe` なコードを使ってください
typeck-closure-capture-not-auto = クロージャが捕捉した `{ $name }` の型 `{ $capty }` が `{ $trait }` を実装していません
typeck-slice-pattern-type = 配列・スライスのパターンは配列とスライスにのみ使えます（`{ $ty }` には使えません）
typeck-slice-pattern-len = このパターンの要素は { $found } 個ですが、配列の長さは { $expected } です
typeck-slice-pattern-len-min = このパターンには少なくとも { $found } 個の要素が要りますが、配列の長さは { $expected } です
typeck-slice-rest-unsized = スライスの残り（`[]T`）は値では束縛できません。参照を通して照合すると `&[]T` として束縛できます
typeck-slice-pattern-generic-len = 配列（`{ $ty }`）の長さが決まっていないので、配列のパターンで照合できません。型注釈で長さを与えてください
typeck-array-len-mismatch = 配列の長さが一致しません：`{ $expected }` が必要ですが `{ $found }` です
typeck-unconstrained-comptime-param = comptime 引数 { $name } が実装の対象の型 `{ $ty }` から決まりません
    .note = comptime 引数は型の中にそのまま（`[N]T`）か、線形な長さの式（`[N + 1]T`・`[2 * N]T`）か、その引数だけの多項式（`[N * N]T`）で現れなければなりません
typeck-len-param-unknown = comptime 引数 { $names } の値を推論できません
    .note = 配列の長さは `{ $eq }` を満たす必要がありますが、これでは値が決まりません
    .help = comptime 引数を `{ $owner }[…]` のように明示してください
typeck-len-no-solution = `{ $eq }` を満たす comptime 引数 { $names } の値はありません
typeck-len-declared-here = 期待する長さはここで宣言されています
typeck-async-many-lifetimes = 借用を引数に取る `async fn` に書ける名前付きのライフタイムは1つまでです。戻り値の `std.task.Borrowed` はすべての借用と同じだけ生きるので、同じライフタイムにするか、省略してください
typeck-async-not-send-across-await = `{ $name }`（型 `{ $ty }`）は Send ではありませんが、`.await` をまたいで生きています。Future は Send でなければならないので、`.await` の前に drop するか、`Arc[T]` などの Send な型を使ってください
typeck-global-allocator-not-static = `@global_allocator` は `static` 項目にだけ付けられます
typeck-global-allocator-multiple = `@global_allocator` はプログラム全体で1つだけ定義できます
typeck-global-allocator-trait = `@global_allocator` の static の型 `{ $ty }` は `{ $trait }` を実装していません。グローバルアロケータは `std.alloc.Allocator` と `Share` を実装する必要があります
typeck-property-bad-item = `@property` は関数にだけ付けられます
typeck-property-bad-signature = プロパティ `{ $name }` は、総称でも async でもない、引数が1〜4個（型は `std.testing.Arbitrary` を実装する）の関数でなければなりません
typeck-unused-must-use-fn = 使わなければならない `{ $name }` の戻り値を捨てています
typeck-unused-must-use-ty = 使わなければならない型 `{ $ty }` の値を捨てています
typeck-unused-must-use-reason = { $reason }
typeck-unused-must-use-fix = 値を使うか、`let _ =` で明示的に捨ててください

# impl Trait（§8.13）
typeck-impl-trait-position = `impl Trait` は関数と固有 impl のメソッドの引数と戻り値の型、トレイトのメソッドの戻り値の型にだけ書けます
typeck-impl-trait-position.note = 代わりに型引数（`[T: Trait]`）かトレイトオブジェクト（`Box[dyn Trait]`）を使ってください
typeck-impl-trait-no-trait = `impl` にはトレイトを1つ以上書いてください
typeck-opaque-recursive = `impl Trait` の中身の型を推論できません。関数が自分自身を呼んだ結果を返しています
typeck-opaque-recursive.note = どの経路でも具体的な値を返すか、再帰する結果には `Box[dyn Trait]` を使ってください
typeck-opaque-unknown = `impl Trait` の中身の型を関数の本体から推論できません
typeck-opaque-distinct = 戻り値の型の `impl Trait` は、境界が同じでもそれぞれ別の型です

# トレイトの関連定数（§8.4.1）
typeck-impl-const-ty-mismatch = 関連定数 `{ $name }` の型がトレイトと違います: `{ $expected }` が必要ですが `{ $found }` です

# 浮動小数点数の順序（§4.3）
typeck-float-not-ord = 浮動小数点数は NaN があるため全順序ではありません。`total_cmp`（例：`v.sort_by(|a, b| a.total_cmp(b))`）か `partial_cmp` で比べてください

# 演算子のトレイト・型引数の既定値（§8.7、§8.1）
typeck-binop-unsupported.rhs = 右辺の型は `{ $rhs }` です。その型を `Rhs` として演算子のトレイトを実装してください（例：`impl { $trait }[{ $rhs }] for { $ty }`）
typeck-param-default-here = 型引数の既定値を書けるのは、トレイト・構造体・列挙型・型別名の宣言だけです
typeck-param-default-order = 既定値のない型引数 `{ $name }` は、既定値のある型引数より前に書いてください

# ラベル付きブロック（§5.6.1）
typeck-unlabeled-in-labeled-block = ラベル付きブロックの直下ではラベルのない `{ $kw }` を使えません。抜けるループかブロックのラベルを書いてください
typeck-continue-labeled-block = `continue '{ $name }` はラベル付きブロックを対象にできません。continue できるのはループだけです

# 関連型の境界（§8.4）
typeck-assoc-bound-unmet = 関連型 `{ $name }` = `{ $ty }` は、トレイトが求める `{ $bound }` を実装していません
typeck-assoc-bound-proj = 関連型 `{ $name }` がトレイトの境界を満たしません: その `{ $assoc }` は `{ $expected }` でなければなりませんが `{ $found }` です
typeck-assoc-generic-count = 関連型 `{ $name }` の引数は { $expected } 個ですが、{ $found } 個与えられました
    .note = ライフタイムの引数は省略できますが、型・定数の引数はすべて書きます（`Self.Member[T]`）
typeck-impl-assoc-generics = 関連型 `{ $name }` の引数はトレイトの宣言と同じでなければなりません：宣言はライフタイム { $elt } 個・型と定数 { $ety } 個、実装はライフタイム { $flt } 個・型と定数 { $fty } 個です
unsafe-union-read = 共用体のフィールド `{ $name }` を読むには `unsafe` ブロックが必要です（どのフィールドが値を持つかコンパイラには分かりません）
typeck-union-lit-fields = 共用体のリテラルはちょうど1つのフィールドを初期化します（{ $found } 個書かれています）
typeck-union-pattern = 共用体はパターンで分解できません。`unsafe` ブロックの中でフィールドを読んでください
typeck-union-field-drop = 共用体のフィールド `{ $name }` の型 `{ $ty }` は `Copy` ではありません。共用体はフィールドを解放しません
    .note = フィールドの型を `std.mem.ManuallyDrop[...]` で包み、値は自分で解放してください
typeck-union-drop-impl = 共用体には `Drop` を実装できません（`{ $ty }`）
typeck-derive-union = 共用体には `{ $name }` を導出できません（導出できるのは `Copy` と `Clone` だけです）
typeck-discr-with-fields = 列挙型 `{ $name }` はバリアント `{ $variant }` がフィールドを持つので、判別値を明示できません
    .label = このバリアントがフィールドを持ちます
typeck-discr-not-const = 判別値は整数の定数式（整数リテラル、`-`・`!`、算術とビット演算、括弧）でなければなりません
    .note = 定数の名前は使えません。値は `i64` に収まらなければなりません
typeck-discr-overflow = `{ $variant }` の判別値（前の値 + 1）が `i64` に収まりません
typeck-discr-duplicate = `{ $b }` の判別値 `{ $value }` は `{ $a }` がすでに使っています
    .previous = `{ $a }` がこの値を持ちます
typeck-discr-repr-c = `{ $variant }` の判別値 `{ $value }` は、`@repr(C)` の列挙型が使う C の `int` に収まりません
typeck-rpitit-bound = `{ $name }` の戻り値の型 `{ $ty }` は、トレイトの `impl Trait` の境界を満たしません
    .trait = トレイトのメソッドの戻り値の型がこの境界を求めます
