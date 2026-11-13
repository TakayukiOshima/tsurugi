# Tsurugi 言語仕様

言語仕様は [`docs/spec/`](spec/README.md) に章ごとに分けて置いている（v0.2）。

- [目次と本書の読み方](spec/README.md)
- [第1章 字句構造](spec/01-lexical.md) ／ [第2章 構文](spec/02-syntax.md) ／ [第3章 項目・モジュール・名前解決](spec/03-items-modules.md)
- [第4章 型](spec/04-types.md) ／ [第5章 式と文の意味](spec/05-expressions.md) ／ [第6章 パターン](spec/06-patterns.md)
- [第7章 所有権・借用・ライフタイム](spec/07-ownership.md) ／ [第8章 ジェネリクスとトレイト](spec/08-generics-traits.md)
- [第9章 エラー処理とパニック](spec/09-errors.md) ／ [第10章 コンパイル時評価](spec/10-comptime.md) ／ [第11章 unsafe と FFI](spec/11-unsafe-ffi.md)
- [第12章 パッケージとビルド](spec/12-packages.md) ／ [第13章 標準ライブラリ](spec/13-stdlib.md) ／ [第14章 診断](spec/14-diagnostics.md)
- [第15章 処理系・ABI・ツールチェーン](spec/15-implementation.md)
- 付録：[A 適合テストとの対応](spec/appendix-a-conformance.md) ／ [B 用語集](spec/appendix-b-glossary.md) ／ [C 診断一覧](spec/appendix-c-diagnostics.md) ／ [D 標準ライブラリ API](spec/appendix-d-std-api.md)

v0.1 の要約版（1ファイル）は git の履歴（コミット 59dc666 以前）にある。v0.1 から v0.2 への主な変更：節の番号を付け直し（改行規則は §1.7）、完全な文法・評価順序・型強制・`as` の規則・drop の順序・ライフタイムの省略規則・データレイアウト・ロックファイルの形式などを詳述し、付録 C・D を実装から自動生成するようにした。
