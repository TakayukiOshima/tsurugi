driver-no-manifest = このディレクトリと親ディレクトリに `Tsurugi.toml` がありません。`tsr new <名前>` を実行するか、`.tsr` ファイルを指定してください
driver-no-main = パッケージのルートに `main` 関数がありません
driver-created = パッケージ `{ $name }` を { $path } に作成しました
driver-already-project = `{ $path }` には既に Tsurugi.toml があります
driver-added = 依存を追加しました: { $dep }
driver-built = { $path } をビルドしました
driver-updated = 依存を解決しました。Tsurugi.lock は最新です
driver-running-tests = { $count } 件のテストを実行します
driver-test-result = テスト結果: { $result }。成功 { $passed } 件、失敗 { $failed } 件（{ $time }）
driver-lint-summary = 静的解析が終了しました: エラー { $errors } 件、警告 { $warnings } 件
driver-no-explain = `{ $code }` の説明はありません
driver-login = 署名鍵を用意しました。公開鍵: { $key }
driver-published = { $name } { $version } を公開しました（sha256 { $sha }）
driver-doc-written = ドキュメントを { $path } に出力しました
audit-header = unsafe の使用箇所:
audit-summary = { $pkg }: unsafe 箇所 { $count } 件（うち SAFETY コメント・# Safety 節あり { $documented } 件）
audit-deps = 依存パッケージ（Tsurugi.lock と照合済み）:
lint-unused-variable = 変数 `{ $name }` は使われていません
    .fix = 意図的であれば名前の先頭に `_` を付けてください: `_{ $name }`
lint-unused-mut = 変数 `{ $name }` は mut にする必要がありません
lint-unsafe-fn-no-safety = unsafe 関数 `{ $name }` のドキュメントコメントに `# Safety` 節がありません
comptime-eval-failed = { $what } の評価に失敗しました: { $detail }
comptime-panic = { $what } の評価中にパニックしました: { $detail }
manifest-invalid = アプリのマニフェスト属性が正しくありません: { $detail }
manifest-risky-normal = 操作 `{ $name }` は取り消しにくい操作の名前ですが、危険度が normal です。`risk = needs_approval` を付けてください
driver-manifest-written = マニフェストを { $path } に出力しました
driver-no-app = このパッケージには `@app` 属性がありません
driver-std-layer-dep = `std = "{ $layer }"` のパッケージ `{ $package }` は、上の層の `std = "{ $dep_layer }"` のパッケージ `{ $dep }` に依存できません（§12.2。層は core ＜ alloc ＜ full）
