resolve-duplicate = 名前 `{ $name }` が重複して定義されています
    .previous = `{ $name }` は既にここで定義されています
resolve-bad-trait-item = トレイトには関数・関連型・関連定数だけを書けます
resolve-bad-impl-item = impl には関数・関連型・定数だけを書けます
resolve-unresolved-import = インポート `{ $path }` を解決できません
    .label = `{ $name }` が見つかりません
resolve-did-you-mean = 似た名前があります: `{ $suggestion }`
resolve-import-cycle = モジュール間の循環インポートがあります: { $cycle }
    .note = 並列コンパイルのため、モジュールの依存関係は木構造である必要があります。共有する定義を別のモジュールに移してください
resolve-unknown-type = 型 `{ $name }` がこのスコープに見つかりません
    .label = このスコープにありません
resolve-self-outside-impl = `Self` は `impl` または `trait` の内側でのみ使えます
resolve-bad-path = パスの形式が正しくありません
resolve-not-a-type = `{ $name }` は型ではありません
resolve-unknown-trait = トレイト `{ $name }` がこのスコープに見つかりません
resolve-not-found-in-module = モジュール `{ $module }` に `{ $name }` がありません
resolve-unknown-path = `{ $name }` がこのスコープに見つかりません
    .label = 見つかりません
resolve-unknown-name = 値 `{ $name }` がこのスコープに見つかりません
    .label = このスコープにありません
resolve-self-value = `self` は `self` 引数を持つメソッドの中でのみ使えます
resolve-not-a-struct = 構造体、または構造体形式の列挙型バリアントが必要です
resolve-type-as-value = 値が必要ですが、型 `{ $name }` が書かれています
resolve-module-as-value = 値が必要ですが、モジュール `{ $name }` が書かれています
resolve-trait-as-value = 値が必要ですが、トレイト `{ $name }` が書かれています
resolve-private = `{ $name }` は非公開です
    .package = `pub(package)` と宣言されているので、そのパッケージの中でしか使えません
resolve-private-field = `{ $ty }` のフィールド `{ $name }` は非公開です
    .package = `pub(package)` と宣言されているので、そのパッケージの中でしか使えません
internal-missing-lang = 内部エラー: 標準ライブラリに `{ $name }` が定義されていません
driver-cannot-read = `{ $path }` を読み込めません
resolve-undeclared-label = 宣言されていないラベル `{ $name }` です
    .note = ラベルは囲んでいる `loop`・`while`・`for` に付けた名前です（例：`'outer: loop { ... break 'outer }`）。クロージャの中から外側のラベルは指せません
resolve-cfg-key = `@cfg` のキー `{ $name }` は使えません（`os`・`arch`・`family` のどれか）
resolve-cfg-value = `@cfg` の値は `os = "windows"` のように文字列で書きます
resolve-cfg-predicate = `@cfg` の述語 `{ $name }` は使えません（`unix`・`windows`・`test`・`debug_assertions`・`キー = "値"`・`not`・`all`・`any` のどれか）
resolve-cfg-not = `@cfg` の `not` には述語を1つだけ書きます
resolve-cfg-operator = `@cfg` の演算子 `{ $name }` は使えません（`not`・`all`・`any` のどれか）
resolve-cfg-expected = `@cfg` には `os = "windows"` のような述語を書きます
resolve-cfg-arity = `@cfg` には述語を1つだけ書きます。複数の条件は `all(…)` か `any(…)` でまとめます
resolve-unknown-attr = 未知の属性 `@{ $name }` は無視されます

# トレイトの関連定数（§8.4.1）
resolve-const-without-value = 定数 `{ $name }` には値が必要です。値を省けるのはトレイトの中で宣言した定数だけです
