# 第9章　エラー処理とパニック

Tsurugi は失敗を2種類に分ける（L-E-01〜05）。

| 種類 | 表し方 | 例 | 呼出し側 |
|---|---|---|---|
| **回復可能なエラー** | 戻り値の `Result[T, E]`・`Option[T]` | ファイルがない、入力の形式が違う | 処理する（`match`・`?`・`unwrap_or`…） |
| **回復不能なエラー（バグ）** | パニック | 範囲外の添字、不変条件の破れ | 捕まえられない。プロセスが停止する |

例外（try/catch）・巻き戻しはない。

## 9.1 Result と Option

```
enum Result[T, E] { Ok(T), Err(E) }
enum Option[T]    { Some(T), None }
```
どちらもプレリュードにあり、`Ok`・`Err`・`Some`・`None` を直接書ける。主なメソッドは [付録D](appendix-d-std-api.md) の `std.result`・`std.option` を参照。

## 9.2 ? 演算子

**条項 9.2**：後置の `e?` は次の意味を持つ。

| `e` の型 | 関数の戻り値の型 | 意味 |
|---|---|---|
| `Result[T, E]` | `Result[U, F]` | `Ok(x)` なら `x`。`Err(e)` なら `return Err(From.from(e))` |
| `Option[T]` | `Option[U]` | `Some(x)` なら `x`。`None` なら `return None` |
| `std.ops.ControlFlow[B, C]` | `ControlFlow[B, D]` | `Continue(x)` なら `x`。`Break(b)` なら `return Break(b)`（v1.176） |

1. `?` は `Result`・`Option`・`ControlFlow` を返す関数（またはクロージャ）の中でのみ使える（E2024）。この3つを混ぜることはできない。
1a. `ControlFlow` の `?` は中断の値 `B` を変換しない。戻り値の `ControlFlow` の中断の型が `B` と異なれば E2041（§13.7 項目 8b）。
2. エラー型が同じ（`E` = `F`）なら変換しない。異なる場合は `F: From[E]` の実装で変換する。実装がなければエラー（E2041）。`?` を検査する時点で `E` がまだ決まっていなければ（`let x: f64 = s.parse()?` の `E` は `f64` の `FromStr.Err` で、後から決まる）、`E` を `F` と同じとは決めず、決まった後に `F: From[E]` で変換する（同じ型なら自分自身からの `From`、§13.10b）。
   - `F` が `std.error.Error` で `F: From[E]` の実装がなければ、`E: Display` のとき `std.error.Error.from_display` で変換する（`E` の表示がメッセージになる）。自作のエラー型は `Display` を実装するだけで、`std.error.Error` を返す関数の中で `?` を使える。`From` の実装があればそちらを優先する。どちらもなければ E2041。
3. `?` で関数を抜けるとき、その時点で生きている局所変数は drop される（§7.3）。

```tsurugi
use std.fmt
struct Timeout { ms: u32 }
impl fmt.Display for Timeout {
    fn fmt(&self, f: &mut fmt.Formatter) -> fmt.Result { write(f, "timed out after {}ms", self.ms) }
}
fn wait() -> Result[(), Timeout] { Err(Timeout { ms: 50 }) }
fn run() -> Result[(), std.error.Error] {
    wait()?                              // Timeout → Error（Display による）
    Ok(())
}
fn main() {
    assert(run().unwrap_err().message() == "timed out after 50ms")
}
```

```tsurugi
@derive(Debug)
enum AppError { Parse, TooBig(u32) }
impl From[std.str.ParseIntError] for AppError {
    fn from(e: std.str.ParseIntError) -> AppError { AppError.Parse }
}
fn port(s: &str) -> Result[u16, AppError] {
    let n = s.parse[u32]()?              // ParseIntError → AppError
    if n > 65535 { return Err(AppError.TooBig(n)) }
    Ok(n as u16)
}
fn main() {
    assert(port("8080").is_ok())
    assert(port("x").is_err())
}
```

## 9.3 Result を無視してはならない

**条項 9.3（L-E-02）**：値が `Result` 型の式文（値を使わずに捨てる式）はエラー（E2006）である。エラーを見落とすことを防ぐ。

```tsurugi
// error: E2006
fn save() -> Result[(), String] { Ok(()) }
fn main() {
    save()
}
```
意図して捨てるときは `let _ = save()` と書く。`Option` を捨てることは許す。関数・型に `@must_use` を付けると、その戻り値を捨てたときに警告する（W0005）。

1. 式文、または値を捨てるブロックの末尾の式が、`@must_use` の関数・メソッドの呼出しなら警告する。トレイトの宣言のメソッドに付けた `@must_use` は、その実装のメソッドにも及ぶ。
2. そうでなく、捨てた値の型が `@must_use` を付けた構造体・列挙型なら警告する。
3. `@must_use("理由")` の理由は注記に示す。`let _ = 式` で明示的に捨てれば警告しない。代入式の値は対象外。
4. `Result` を捨てることはこれとは別に E2006 のエラーである。

## 9.4 エラーへの説明の追加

`r.context("説明")`（`E: Display` の `Result[T, E]` のメソッド）は、`Err(e)` を `Err(std.error.Error)` に変換し、メッセージを `"説明: 元のエラー"` とする（L-E-04）。`std.error.Error` はアプリケーション向けの汎用エラー型で、`&str`・`String`・`ParseIntError`・`IoError` から `From` で変換できる。

```tsurugi
use std.error.Error
fn load(path: &str) -> Result[String, Error] {
    let text = std.fs.read_to_string(path).context("設定ファイルを読めません")?
    Ok(text)
}
fn main() {
    match load("/nonexistent/x.toml") {
        Ok(_) => {}
        Err(e) => assert(e.message().starts_with("設定ファイルを読めません: ")),
    }
}
```

## 9.5 パニック

**条項 9.5（L-E-03）**：
1. パニックは次の場合に起こる：範囲外の添字・整数オーバーフロー・ゼロ除算（§7.10）、`unwrap`・`expect` の失敗、`panic(…)`・`assert(…)`・`assert_eq(…)`・`assert_ne(…)`・`unreachable()`・`todo()` の呼出し、標準ライブラリの関数が文書化した事前条件の違反、メモリ確保の失敗。
2. パニックが起こると、**パニックフック**を1回呼び、その後プロセスを直ちに停止（abort）する。巻き戻し（unwinding）とデストラクタ（`drop`）の実行は行わない。
3. 既定のフックは標準エラー出力に `panic at <ファイル>:<行>:<列>: <メッセージ>` を出す。環境変数 `TSR_BACKTRACE=1` があれば呼出し履歴も出す。
4. フックは `std.panic.set_hook(f)` で差し替えられる（`f: fn(&PanicInfo)`）。`PanicInfo` は `message` と `location` を持つ。
5. フックの中でパニックすると、フックを呼ばずに直ちに停止する。
6. 停止したプロセスの終了状態は SIGABRT による異常終了（シェルでは終了コード 134）である。

**`@track_caller`**：関数に付けると、その関数の中で起きたパニックの位置として、関数の**呼出し元**の位置を報告する。`unwrap`・`expect`・`Index.index` などに付いており、利用者のコードの位置が表示される。

1. 呼出し元の位置は隠れた引数で渡す。トレイトの宣言に付けると、すべての実装のメソッドが呼出し元の位置を報告する。
2. 宣言に付けず、実装のメソッドだけに付けてもよい。そのメソッドは、具体的な型での呼出し・総称関数からの呼出し・`dyn` を通した呼出し・演算子のいずれでも、呼出し元の位置を報告する。呼出しの形をそろえるため、同じトレイトのメソッドの実装はすべて位置を受け取るが、付けていない実装は自分の位置を報告する。
3. 関数の値として呼ぶとき（`Fn` 境界の型引数）は、その呼出しの位置を報告する。関数ポインタ・`dyn Fn` にして呼ぶときは、関数自身の定義の位置を報告する。
4. `Drop` の `drop` に付けても効かない（処理系が暗黙に呼ぶため、呼出し元の位置がない）。

```tsurugi
use std.panic
fn log_panic(info: &panic.PanicInfo) {
    eprintln("fatal: {} ({})", info.message, info.location)
}
fn main() {
    panic.set_hook(log_panic)
    let v = Vec[i32].new()
    if v.len() > 0 { println("{}", v[0]) }
}
```

注：パニックを回復可能なエラーとして扱う手段（Rust の `catch_unwind` に相当するもの）は提供しない。テストの実行器はテストを1件ずつ別プロセスで実行する（§15.5）。

## 9.6 main の戻り値と終了コード

| `main` の戻り値 | 終了コード |
|---|---|
| `()` | 0 |
| `std.process.ExitCode` | その値（`ExitCode.SUCCESS` は 0、`FAILURE` は 1、`ExitCode.from(n: u8)` は n） |
| `Result[T, E]`（`T: Termination`、`E: Debug`） | `Ok(v)` なら `v` の終了コード（`Result[(), E]` なら 0）。`Err(e)` なら `Error: {e:?}` を標準エラー出力に書き、1 |
| `Termination` を実装した利用者の型 | `report(&self)` の値 |
| `std.process.exit(code)` を呼んだ | `code`（drop を実行せずに終了する） |
| パニック | SIGABRT による異常終了（134） |

1. `main` の戻り値の型は `std.process.Termination`（`fn report(&self) -> i32`）を実装しなければならない（E2020）。`()`・`ExitCode`・`Result[T, E]`（`T: Termination`、`E: Debug`）が実装し、利用者の型にも実装できる。`i32` などは実装しないので、終了コードを返すには `ExitCode` を使う。
2. `ExitCode` の値のフィールドは非公開で、`ExitCode.from(u8)`・`SUCCESS`・`FAILURE` で作り、`to_i32()` で読む。`exit_process(self)` はその値でただちに終える（`std.process.exit` と同じく drop を実行しない）。

> **[v0.1 実装]** 入口（ネイティブの `tsr_main`、MIR インタプリタの `run_program`）は、単位型でない `main` の戻り値を置いた場所への参照を `std.process.report_main_error[T]`（`r.report()` を呼ぶ）に渡し、その値を終了コードにする。v1.105 より前は `Result` だけを特別に扱い、MIR インタプリタは `Err` でも 0 で終わっていた。

## 9.7 将来の拡張

> **[v0.1 実装]** 要件 L-E-06（Supervisor による障害の隔離と再起動）は、プロセス単位の監督として `std.process.Supervisor` で提供する。子プロセスが異常終了すると、期間 `window_ms` 内の再起動回数が `max_restarts` を超えるまで再起動する。スレッド単位の監督は `std.task.Supervisor`（§7.13.7）で提供する。子のスレッドが `Err` を返すと再起動し（`OneForOne`・`OneForAll`）、上限を超えたらすべての子を止めて `GaveUp` を返す。パニックはプロセスを終えるので、パニックからの回復はプロセス単位の監督で行う。
