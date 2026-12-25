comptime-array-len = 配列の長さはコンパイル時定数（整数リテラル・`const`・`comptime` 引数・境界のトレイトの関連定数 `T.N`）である必要があります
comptime-runtime-local = 局所変数 `{ $name }` は実行時の値のため、`comptime` の中では使えません
comptime-io = `{ $name }` は入出力を行うため、コンパイル時には実行できません
comptime-unsafe = `unsafe` のコードはコンパイル時には実行できません
comptime-return = `comptime` ブロックの中では `return` を使えません
