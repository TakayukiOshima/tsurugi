# 第13章　標準ライブラリ

本章は標準ライブラリの構成と、言語仕様の一部として規範的に定める性質を述べる。公開項目の一覧とシグネチャは[付録D](appendix-d-std-api.md)にある。

## 13.1 層の構成

標準ライブラリは依存する環境によって3つの層に分かれる。`std.` の下にまとめて置き、`core.`・`alloc.` は `std.` の別名である。

| 層 | 前提 | モジュール |
|---|---|---|
| core | OS・ヒープなし | `option` `result` `cmp` `clone` `marker` `default` `convert` `ops` `iter` `mem` `ptr` `intrinsics` `meta` `fmt`（トレイトのみ） `hash` `slice` `array` `str` `prim` `atomic` `hint` `alloc`（`Layout`・`Allocator`・`Arena.from_buffer`・`Counting`） |
| alloc | ヒープあり | `vec` `string` `boxed` `rc` `collections` `error` |
| std | OS あり | `panic` `process` `env` `fs` `net` `io` `time` `thread` `sync` `task` `sys`、および出力の組込み関数 |

1. 標準ライブラリは Tsurugi で書かれており、OS とのやり取りだけを小さな C のランタイム（`runtime/tsr_rt.c`）に任せる。
2. 標準ライブラリの `unsafe` には、すべて `// SAFETY:` の根拠を付ける（§11.7）。

## 13.2 プレリュード

次の名前は、すべてのモジュールで `use` なしに使える。

| 分類 | 名前 |
|---|---|
| 型 | `Option` `Some` `None` `Result` `Ok` `Err` `Vec` `String` `Box` `Rc` `HashMap` |
| トレイト | `Clone` `Copy` `Default` `Eq` `Ord` `Ordering` `Drop` `Iterator` `IntoIterator` `DoubleEndedIterator` `ExactSizeIterator` `FromIterator` `Extend` `Display` `Debug` `ToString` `From` `Into` `AsRef` `AsMut` `TryFrom` `TryInto` `FromStr` `Hash` |
| 関数 | `drop`（`std.mem.drop`。値をムーブして捨て、その場でデストラクタを呼ぶ。v1.169） |
| 組込み関数 | `print` `println` `eprint` `eprintln` `format` `panic` `assert` `assert_eq` `assert_ne` `debug_assert` `debug_assert_eq` `debug_assert_ne` `dbg` `matches` `unreachable` `todo` |

利用者の定義はプレリュードの名前を隠す（§3.10）。

### 13.2.1 Option と Result

`Option[T]`（`Some(T)`・`None`）と `Result[T, E]`（`Ok(T)`・`Err(E)`）は次のメソッドを持つ。f・d などの関数は必要なときだけ呼ばれ、値を取る（`self`）メソッドは中身をムーブする。

| 分類 | Option | Result |
|---|---|---|
| 調べる | `is_some`・`is_none`・`is_some_and(f)`・`is_none_or(f)` | `is_ok`・`is_err`・`is_ok_and(f)`・`is_err_and(f)` |
| 取り出す | `unwrap`・`expect(msg)`・`unwrap_or(v)`・`unwrap_or_else(f)`・`unwrap_or_default()` | `unwrap`・`expect(msg)`・`unwrap_err`・`expect_err(msg)`・`unwrap_or(v)`・`unwrap_or_else(f)`・`unwrap_or_default()` |
| 変換する | `map(f)`・`map_or(v, f)`・`map_or_else(d, f)`・`filter(p)`・`inspect(f)`・`ok_or(e)`・`ok_or_else(f)`・`zip(o)` | `map(f)`・`map_err(f)`・`map_or(v, f)`・`map_or_else(d, f)`・`inspect(f)`・`inspect_err(f)`・`ok()`・`err()`・`context(msg)` |
| 組み合わせる | `and(o)`・`and_then(f)`・`or(o)`・`or_else(f)`・`xor(o)` | `and(r)`・`and_then(f)`・`or(r)`・`or_else(f)` |
| 参照 | `as_ref()`・`as_mut()`・`as_deref()`・`as_deref_mut()`（`T: Deref`。`Option[String]` → `Option[&str]`） | `as_ref()`・`as_mut()`・`as_deref()`（`T: Deref`） |
| 書き換える | `take()`・`take_if(f)`・`replace(v)`・`insert(v)`・`get_or_insert(v)`・`get_or_insert_with(f)`（後ろの3つは中身への `&mut T` を返し、Option を可変で借りる） | — |
| 中身の型による | `Option[&T]` の `copied()`（`T: Copy`）・`cloned()`（`T: Clone`、`Option[&mut T]` も）、`Option[Option[T]]` の `flatten()`、`Option[Result[T, E]]` の `transpose()`、`Option[(T, U)]` の `unzip()` | `Result[&T, E]` の `copied()`・`cloned()`、`Result[Result[T, E], E]` の `flatten()`、`Result[Option[T], E]` の `transpose()` |
| 反復 | `iter()`・`iter_mut()`・`IntoIterator`（`Option[T]`・`&Option[T]`・`&mut Option[T]`）。中身を0個か1個返し（`DoubleEndedIterator`）、`Iterator.flatten` で None を飛ばせる | `iter()`・`iter_mut()`・`IntoIterator`（`Ok` の中身を0個か1個返す。`Err` は飛ばす） |

`expect_err` は Ok のとき `msg: 中身` を示してパニックする（`@track_caller`）。`xor` はちょうど一方だけが Some のときそれを返す。`take_if(f)` は f が `true` を返したときだけ中身を取り出して None にし、f は中身を `&mut` で受け取る。

## 13.3 組込み関数と書式文字列

| 関数 | 型 | 内容 |
|---|---|---|
| `print(fmt, args…)` / `println(fmt, args…)` | `()` | 標準出力に書く（`println` は改行を加える） |
| `eprint(fmt, args…)` / `eprintln(fmt, args…)` | `()` | 標準エラー出力に書く |
| `format(fmt, args…)` | `String` | 書式化した文字列を返す |
| `write(dst, fmt, args…)` | `std.fmt.Result`（`std.io.Write` へは `Result[(), std.io.Error]`） | `dst`（`&mut W`、`W: std.fmt.Write` または `W: std.io.Write`）に書式化して書き足す（§13.3.1） |
| `writeln(dst, fmt, args…)` / `writeln(dst)` | `write` と同じ | `write` の後に改行を書く（§13.3.1） |
| `panic(fmt, args…)` | `!` | パニックする（§9.5） |
| `assert(cond)` / `assert(cond, fmt, args…)` | `()` | `cond` が `false` ならパニックする |
| `assert_eq(a, b)` / `assert_eq(a, b, fmt, args…)` | `()` | `a != b` ならパニックし、両方の値を `Debug` で示す。書式があれば、失敗したときだけ評価して `assertion `left == right` failed: メッセージ` の形で示す（v1.131） |
| `assert_ne(a, b)` / `assert_ne(a, b, fmt, args…)` | `()` | `a == b` ならパニックする。表示は `assert_eq` と同じで、見出しが `assertion `left != right` failed` になる（v1.131） |
| `debug_assert(…)` / `debug_assert_eq(…)` / `debug_assert_ne(…)` | `()` | 検査するビルドでだけ `assert`・`assert_eq`・`assert_ne` と同じに働く（条項 13.3a、v1.160） |
| `dbg(e)` / `dbg(e1, e2, …)` / `dbg()` | `e` の型（複数なら組、なしなら `()`） | 値を評価し、`[ファイル:行:列] 式 = 値` を標準エラー出力に書いて値をそのまま返す（値は `{:#?}` で示し、`Debug` が要る）。値は移るので、残したければ `dbg(&x)` と書く。引数ごとに1行書き、引数がなければ位置だけを書く。`dbg` という名前の関数・変数が見えていれば普通の呼出しになる（v1.132） |
| `matches(e, P)` / `matches(e, P if g)` | `bool` | `e` がパターン `P` に一致し、ガード `g` が真なら `true`（§6.3.1） |
| `unreachable()` / `todo()` | `!` | 到達しないはずの箇所・未実装の箇所でパニックする |

**条項 13.3a（debug_assert）**（v1.160）：
1. `debug_assert(…)`・`debug_assert_eq(…)`・`debug_assert_ne(…)` は、引数の形・型の規則・失敗したときの表示が `assert`・`assert_eq`・`assert_ne` と同じで、`if <検査するか> { assert…(…) }` と同じ意味を持つ。
2. 検査するのは既定でデバッグビルド（`tsr build`・`tsr run`・`tsr run --interp`・`tsr test`）で、リリースビルド（`--release`）では検査しない。マニフェストの `[profile.debug]`・`[profile.release]` の `debug-assertions = true | false` で変えられる（§12.1）。
3. 検査しないビルドでも引数の型は検査する（型の誤りはどちらのビルドでも報告する）が、引数は評価しない。そのため引数の副作用は起こらない。
4. 借用検査は `if` の中の式として扱うので、引数で値をムーブすると、検査しないビルドでも後で使えない（Rust の `debug_assert!` と同じ）。
5. `@cfg(debug_assertions)` は検査するビルドで真になる（§3.12）。検査のための補助の関数や、デバッグビルドだけで行う重い検証に使う。

```tsurugi
fn mean(xs: &[]f64) -> f64 {
    debug_assert(!xs.is_empty(), "mean of an empty slice")
    let mut s = 0.0
    for x in xs { s += *x }
    s / xs.len() as f64
}

fn main() {
    debug_assert_eq(mean(&[1.0, 2.0, 3.0]), 2.0)
    debug_assert_ne(mean(&[4.0]), 0.0)
}
```

**条項 13.3（書式文字列）**：
1. 書式文字列は文字列リテラルでなければならない（E2060）。`println()` のように引数なしで呼べるものもある。
2. `{{` と `}}` はそれぞれ `{`・`}` を表す。それ以外の `{…}` はプレースホルダ（穴）で、次の形をとる。形に合わなければエラー（E2061）。

```text
穴     := '{' [引数] [':' 指定] '}'
引数   := 整数 | 識別子
指定   := [[埋め文字] 揃え] ['+' | '-'] ['#'] ['0'] [幅] ['.' 精度] [種類]
揃え   := '<' | '^' | '>'
幅     := 整数 | 整数 '$' | 識別子 '$'
精度   := 整数 | 整数 '$' | 識別子 '$' | '*'
種類   := '' | '?' | 'x?' | 'X?' | 'x' | 'X' | 'b' | 'o' | 'e' | 'E'
```

3. **引数**：省略すると次の位置引数（`{}` が現れるたびに 0, 1, 2, … と進む）、整数はその位置の引数（0 から数える。`{0} {0:?}` のように同じ引数を何度でも使える）、識別子はその名前の引数か変数（`{x}` は `x` を書式化する）。
   - 名前付きの引数 `名前 = 式` を位置引数の後ろに書ける：`format("{who}: {n:>w$}", who = "a", n = 1 + 2, w = 4)`。位置引数を名前付きの引数より後ろに書く、同じ名前を2回書くと E2061。使われない名前付きの引数は E2062。
   - 名前付きの引数にない名前は、スコープの変数を指す（スコープにない名前は E1013）。
   - 名前付きの引数は書式文字列を取る組込み関数でだけ使える。ほかの関数・メソッドの呼出しに書くと E2077。
4. **種類**と、引数の型が実装しなければならないトレイト（実装していなければ E2020）：

| 種類 | トレイト | 実装する型 | 例 |
|---|---|---|---|
| なし | `Display` | | `{}` |
| `?` | `Debug` | | `{:?}` |
| `x?`・`X?` | `Debug` | | `{:x?}`：Debug の中の整数を16進で書く（`[10, 255]` → `[a, ff]`） |
| `x`・`X` | `LowerHex`・`UpperHex` | 整数 | `255` → `ff`・`FF` |
| `b` | `Binary` | 整数 | `5` → `101` |
| `o` | `Octal` | 整数 | `8` → `10` |
| `e`・`E` | `LowerExp`・`UpperExp` | 浮動小数点数・整数（v1.167） | `1234.5` → `1.2345e3`・`1.2345E3`。整数は末尾の 0 を指数に回す（`1500` → `1.5e3`、`0` → `0e0`）。精度で桁を落とすときは最も近い値に丸め、ちょうど中間なら偶数へ（`{:.2e}` で `1245` → `1.24e3`、`1255` → `1.26e3`）、落とす桁に 0 以外が続けば切り上げる（`{:.1e}` で `1251` → `1.3e3`）。繰り上がりは指数に回す（`{:.2e}` で `9999` → `1.00e4`） |

   負の整数の `x`・`b`・`o` は、その型の幅の2の補数のビット列を表す（`-1i8` → `ff`）。`e` は、精度がなければ読み戻したときに同じ値になる最短の仮数で、指数に `+` や先頭の `0` を付けない（`0.00012` → `1.2e-4`）。

5. **幅**：書式化した結果が幅（文字数）に満たなければ、埋め文字（既定は空白）で埋める。揃えは `<` 左、`^` 中央（余りは右側）、`>` 右で、省略すると数値（整数・浮動小数点数）は右、それ以外は左に揃える。幅は穴の出力全体に対して適用する（`{:20?}` は構造体の Debug 出力全体を 20 文字に揃える）。
6. **精度**：浮動小数点数では小数点以下の桁数（最も近い値に丸め、ちょうど中間なら偶数側：`{:.1}` で `0.25` → `0.2`）、`e`・`E` では仮数の小数点以下の桁数、`str`・`String` の `Display` では最大の文字数（`{:.3}` で `"abcdef"` → `abc`）。それ以外の型の扱いは各実装による（標準の Debug は、`Vec[f64]` の要素など中の浮動小数点数に精度を伝える）。
7. **幅・精度の引数**：`N$` は位置 N の引数、`名前$` はその名前の変数を幅・精度に使い、`.*` は次の位置引数を精度に、その次を値に使う。これらの引数の型は `usize` でなければならない（E2001）。
8. **フラグ**：`+` は 0 以上の数にも `+` を付ける。`-` は標準の実装では意味を持たず、実装が `Formatter.sign_minus()` で読める。`0` は、符号（と `#` の接頭辞）の後ろを `0` で埋めて幅に合わせる（揃え・埋め文字は無視する）。`#` は `x`・`b`・`o` に接頭辞 `0x`・`0b`・`0o` を付け、`?` と組み合わせた `{:#?}` は Debug の出力を整形する：括弧 `{ } [ ] ( )` ごとに改行して 4 文字ずつ字下げし、要素の後ろに `,` を付ける（文字列・文字のリテラルの中は変えない）。
9. 引数の数の検査：位置を明示せず名前も使わない書式文字列で、穴の数と引数の数が一致しなければエラー（E2062）。存在しない位置の参照、使われない引数もエラー（E2062）。
10. これらの検査はすべてコンパイル時に行い、実行時に書式文字列を解析しない。
11. 引数は借用して書式化する（ムーブしない）。引数は左から順に評価し、それぞれ評価した直後に共有参照を取って、書式化が終わるまで保つ（Rust の `format_args!` と同じ）。したがって、後の引数が前の引数の値を書き換えたり可変で借りたりすると借用の誤り（可変の借用は E3002、代入は E3018）になる（`println("{:?} {}", v, v.pop().unwrap())`）。前の引数が値を作る式（`v.len()`）なら、その結果を借りるので衝突しない。`format`・`print`・`write`・`panic`・`assert` の書式の引数すべてに当てはまる。

```tsurugi
fn main() {
    let mut v = Vec.from_slice(&[1, 2, 3])
    // println("{:?} {}", v, v.pop().unwrap()) は E3002（v を借りている間に v.pop() で可変に借りる）
    let last = v.pop().unwrap()
    println("{:?} {}", v, last)
    println("{} {}", v.len(), v.pop().unwrap())   // v.len() の結果を借りるのでよい
}
```

```tsurugi
@derive(Debug)
struct Point { x: i32, y: i32 }
fn main() {
    let name = "pi"
    let w = 8
    assert(format("[{:>6}|{:<6}|{:^6}]", 42, "ab", 'c').as_str() == "[    42|ab    |  c   ]")
    assert(format("{:.2} {:+} {:05} {:08.3}", 3.14159, 7, -42, -1.5).as_str() == "3.14 +7 -0042 -001.500")
    assert(format("{:x} {:#X} {:#010b} {:o}", 255, 255, 5, 8).as_str() == "ff 0xFF 0b00000101 10")
    assert(format("{:e} {:.1e}", 1234.5, 0.00012).as_str() == "1.2345e3 1.2e-4")
    assert(format("{name}={:>w$.3}", 3.14159).as_str() == "pi=   3.142")
    assert(format("{0}-{0:?}-{1:*^5}", "a", 1).as_str() == "a-\"a\"-**1**")
    assert(format("{:#?}", Point { x: 1, y: 2 }).as_str() == "Point {\n    x: 1,\n    y: 2,\n}")
    assert(format("{who}={v:>w$}", who = "n", v = 2 + 3, w = 3).as_str() == "n=  5")
    assert(format("{:x?} {:X?}", [10, 255], Point { x: 255, y: 16 }).as_str() == "[a, ff] Point { x: FF, y: 10 }")
}
```

### 13.3.1 書込み先への書式化（write）

```tsurugi
trait Write {
    fn write_str(&mut self, s: &str) -> fmt.Result
    fn write_char(&mut self, c: char) -> fmt.Result    // 既定の実装は write_str を呼ぶ
}
```

**条項 13.3.1**：
1. `write(dst, fmt, args…)` は、書式文字列（§13.3 と同じ規則。名前付きの引数も使える）で書式化した結果を `dst` に書き足し、`std.fmt.Result` を返す。`dst` は `&mut W`（`W: std.fmt.Write`）でなければならない（E2001・E2020）。`dst` は移さずに再借用するので、続けて使える。結果は `Result` なので無視できない（E2006。§9.3）。
2. `std.fmt.Write` は `String` と `Formatter` が実装する。利用者の型も `write_str` を実装すれば書込み先にできる。
3. `Formatter` に書くとき（`Display`・`Debug` の実装の中の `write(f, …)`）と `String` に書くときは、一時的な文字列を作らずに直接書き足す。`Formatter` への `write` の間、外側の穴の指定（幅・揃えなど）は退避され、`write` の中の穴は自分の指定だけで書式化する。外側の指定は `write` が書いた全体に対して働く（`format("{:>10}", p)` は `p` の `Display` の出力全体を右に揃える）。そのほかの書込み先には、書式化した文字列を `write_str` で1度に渡す。
4. 引数を書式化する実装が返した誤りは、`format` と同じく無視する。`write` が返す誤りは、書込み先の `write_str` が返したものだけである（`String`・`Formatter` では常に `Ok(())`）。
5. `write` という名前の関数・変数が見える場所では、その名前はそちらを指す（組込み関数はほかの名前に隠される）。`writeln` も同じ。
6. **`std.io.Write` への書込み**：`W` が `std.fmt.Write` を実装せず `std.io.Write` を実装するとき（`Stdout`・`Stderr`・`File`・`Vec[u8]`・`BufWriter[W]`・`&mut dyn std.io.Write`・境界 `W: std.io.Write` の型引数など）、`write(dst, …)` は書式化した結果を UTF-8 のバイト列として `write_all` でまとめて書き、`Result[(), std.io.Error]` を返す（`?` で io の誤りとして伝えられる）。どちらを使うかは `dst` の型で決まり、両方を実装する型では `std.fmt.Write` を使う。どちらも実装しなければ E2020（`std.fmt.Write` を求める）。
7. **`writeln`**：`writeln(dst, fmt, args…)` は書式化した結果の後に改行（`\n`）を1つ書き、`writeln(dst)` は改行だけを書く。書込み先・戻り値の型は `write` と同じ。改行は書式化した結果と一緒に1回の書込みで渡す。

```tsurugi
use std.fmt.{Display, Formatter}
struct Point { x: i32, y: i32 }
impl Display for Point {
    fn fmt(&self, f: &mut Formatter) -> std.fmt.Result {
        write(f, "({}, {})", self.x, self.y)
    }
}
fn main() {
    let p = Point { x: 1, y: 2 }
    assert(format("[{:>8}]", p) == "[  (1, 2)]")
    let mut s = String.from("p = ")
    write(&mut s, "{} / {:.1}", p, 0.25).unwrap()
    assert(s == "p = (1, 2) / 0.2")
}
```

### 13.3.2 Debug の組み立てと pad_integral

**条項 13.3.2**：`Formatter` は、`Debug` を手で実装するための組み立て用の値を返すメソッドを持つ。どれも `@derive(Debug)` と同じ1行の形を書き、`{:#?}` の改行・字下げは処理系が穴の出力全体に対して行う（§13.3）。組み立て中の値は `Formatter` を可変に借用するので、その間は `Formatter` に直接は書けない（E3016）。

| メソッド | 返す値 | 加えるメソッド | 出力の形 |
|---|---|---|---|
| `debug_struct(name)` | `DebugStruct` | `field(name, &dyn Debug)` | `Name { a: 1, b: 2 }`（フィールドがなければ `Name`） |
| `debug_tuple(name)` | `DebugTuple` | `field(&dyn Debug)` | `Name(1, 2)`（名前が空で1要素なら `(1,)`） |
| `debug_list()` | `DebugList` | `entry(&dyn Debug)`・`entries(it)` | `[1, 2]` |
| `debug_set()` | `DebugSet` | `entry(&dyn Debug)`・`entries(it)` | `{1, 2}` |
| `debug_map()` | `DebugMap` | `entry(&dyn Debug, &dyn Debug)`・`key(k)`・`value(v)`・`entries(it)` | `{"a": 1, "b": 2}` |

1. 加えるメソッドは `&mut Self` を返すので続けて呼べる。`finish()` で閉じて `fmt.Result` を返す。`finish_non_exhaustive()` は省略した要素があることを `..` で示して閉じる（`Name { a: 1, .. }`）。途中の書込みが誤りを返せば、以後は何も書かず、その誤りを `finish` が返す。
2. `entries(it)` は `IntoIterator` の要素を順に加える。`DebugMap.entries` の要素は `(K, V)` の組でなければならない（E2065）。値はすべて `Debug` を実装していなければならない（E2020）。
3. `DebugMap.key` の後には `value` を呼ばなければならない。`key` を2度続けて呼ぶ、`key` より先に `value` を呼ぶ、`key` の後に `value` を呼ばずに `finish` を呼ぶと、パニックする。
4. `pad_integral(is_nonnegative, prefix, digits)` は符号のない数字の列 `digits` を、負なら `-`、`{:+}` で非負なら `+`、`{:#}` なら接頭辞 `prefix` を前に付けて書く。幅と `0` 埋め（符号と接頭辞の後ろを埋める）は穴全体に対して処理系が行う。
5. 1要素の組 `(A,)` も `Debug` を実装する（`(1,)`）。

```tsurugi
use std.fmt.{Debug, Formatter}
struct Point { x: i32, y: i32, cache: u64 }
impl Debug for Point {
    fn fmt(&self, f: &mut Formatter) -> std.fmt.Result {
        f.debug_struct("Point").field("x", &self.x).field("y", &self.y).finish_non_exhaustive()
    }
}
fn main() {
    let p = Point { x: 1, y: 2, cache: 0 }
    assert(format("{:?}", p) == "Point { x: 1, y: 2, .. }")
    assert(format("{:#?}", p) == "Point {\n    x: 1,\n    y: 2,\n    ..\n}")
}
```

## 13.4 書式化のトレイト

```
trait Display { fn fmt(&self, f: &mut Formatter) -> fmt.Result }
trait Debug   { fn fmt(&self, f: &mut Formatter) -> fmt.Result }
```
- `Display` は利用者向けの表示、`Debug` は開発者向けの表示である。`@derive(Debug)` で生成できる。
- `ToString`（`fn to_string(&self) -> String`）は、`Display` を実装するすべての型が実装する（`impl[T: Display] ToString for T`）。値は `format("{}", x)` と同じ。`dyn Display` にも使える。整数・浮動小数点数・`bool`・`char`・`str` は同じ名前の固有のメソッドも持ち、それが優先する（結果は同じ）。
- `LowerHex`・`UpperHex`・`Binary`・`Octal`・`LowerExp`・`UpperExp`（§13.3 の種類 `x`・`X`・`b`・`o`・`e`・`E`）も同じ形のトレイトで、標準ライブラリは整数（6つすべて。v1.167 から後の2つも）・浮動小数点数（後の2つ）に実装する。
- `Formatter` は、実装から書式の指定を参照するメソッドを持つ：`width()`・`precision()`（`Option[usize]`）、`fill()`、`align()`（`Option[Alignment]`）、`sign_plus()`・`sign_minus()`・`alternate()`・`sign_aware_zero_pad()`、`{:x?}`・`{:X?}` を示す `debug_lower_hex()`・`debug_upper_hex()`（標準の整数の Debug はこれを見て16進で書く）、精度で切り詰めて書く `pad(s)`、符号と接頭辞を付けて整数を書く `pad_integral`（§13.3.2）。幅の埋めは処理系が穴の出力全体に対して行うので、実装が幅を扱う必要はない。
- 基本型の表示：

| 型 | `Display` | `Debug` |
|---|---|---|
| 整数 | 10 進数 | 同じ |
| 浮動小数点 | 下記 | `Display` と同じ。ただし整数値で `1e16` 未満なら `.0` を付ける |
| `bool` | `true` / `false` | 同じ |
| `char` | 文字そのもの | `'a'`（`escape_debug` の形。`"` はエスケープしない、§13.5a） |
| `str` / `String` | 内容そのもの | `"…"`（各文字を `escape_debug` の形。`'` はエスケープしない、§13.5a） |
| `Option`・`Result`・`Vec`・タプル・配列 | — | `Some(1)`、`Ok("x")`、`[1, 2]`、`(1, 'a')` |

**浮動小数点の表示**：NaN は `NaN`、無限大は `inf`・`-inf`。絶対値が `1e16` 未満の整数値は整数として（`2.0` → `2`、`-0.0` → `-0`）。それ以外は、読み戻したときに同じ値になる最小の有効桁数 *p*（1〜17）で、C の `printf("%.*g", p, v)` と同じ形式にする（`0.1`、`1e-05`、`1e+16`、`6.02e+23`、`0.3333333333333333`）。`f32` は、同じ形式で、*p* を f32 として読み戻したときに同じ値になる最小の有効桁数（1〜9）にする（`0.1f32` → `0.1`、`1.0f32 / 3.0` → `0.33333334`。f64 に広げた値の桁 `0.10000000149011612` は出さない）。`e`・`E` の最短の仮数も f32 として判定する。

## 13.5 文字列

- `str` は UTF-8 のバイト列のスライス、`String` は所有する可変長の UTF-8 文字列である。`String` は `Deref[Target = str]` を実装し、`&String` は `&str` に変換される。
- 長さ（`len()`）はバイト数である。文字の反復は `chars()`、バイトは `as_bytes()`。
- `String` は `Extend[char]`・`Extend[&str]`・`Extend[String]` を実装し、`s.extend(it)` で反復子の文字・文字列を末尾に加えられる（`extend` は `std.iter.Extend` の既定メソッド、§13.7）。
- 部分文字列の境界が文字の途中にあればパニックする。
- `s.parse[T]()` は `T: FromStr` について文字列を解析し、`Result[T, T.Err]` を返す。標準ライブラリの型は次のとおり。前後の空白は受け付けない（先に `trim` する）。
  - 整数：10 進の数字列（先頭に `+` を付けてよく、符号付きの型は `-` も付けてよい。符号なしの型の `-` は `-0` でも不正な数字）。`i128`・`u128` を含め、型の範囲ちょうど（`i128.MIN` など）まで受け付ける。誤りは `ParseIntError`（空・不正な数字・範囲外）。`T.from_str_radix(s, radix)` も同じ規則で radix 進を読む。
  - `f64`・`f32`：`[+|-] 数字列 [. 数字列] [(e|E) [+|-] 数字列]`（小数点の前後のどちらかに数字が要る。`1.`・`.5` は可）と、大文字・小文字を区別しない `inf`・`infinity`・`nan`（符号を付けてよい）。値はその型で表せる最も近い値に丸める（`f32` も `f64` を経由せず直接丸める）。表せないほど大きければ無限大、小さければ 0。`_`・16 進は受け付けない。誤りは `ParseFloatError`（`Empty`・`Invalid`）。
  - `bool`：`"true"`・`"false"` だけ（大文字・小文字を区別する）。誤りは `ParseBoolError`。
  - `char`：ちょうど 1 文字。誤りは `ParseCharError`（`Empty`・`TooManyChars`）。
  - これらの誤りの型は `Display` を実装し、`std.error.Error` に `From` で変換できる（`?` で使える）。
- **書き換えられる文字列** `&mut str`：`String` は `DerefMut` を実装し、`&mut String` は `&mut str` に変換される。`s.as_mut_str()` も同じ。`&mut str` に対して `make_ascii_uppercase()`・`make_ascii_lowercase()`（ASCII の英字だけをその場で変える。長さは変わらない）と `as_mut_ptr()` が使える。`std.str.from_utf8_mut(b)` は `&mut []u8` を検査して `&mut str` にする。`unsafe fn as_bytes_mut()` はバイト列として書き換えさせるが、書いた後も有効な UTF-8 にしておくのは呼ぶ側の責任である（`unsafe` の外では E5001）。
- `std.str.from_utf8(b)`・`String.from_utf8(v)` はバイト列を検査して文字列にする（不正なら `Utf8Error`）。`String.from_utf8_lossy(b)` は不正な部分を U+FFFD に置き換える。
- **パターン**：検索・分割のメソッドの引数は、トレイト `std.str.Pattern` を実装する型（`&str`：部分文字列、`char`：その1文字、`FnMut(char) -> bool`：条件を満たす1文字（`char.is_whitespace` のような関数も）、`[N]char`・`&[N]char`・`&[]char`：どれかの文字と等しい1文字（`s.split([',', ';'])`。v1.133）、`&String`、`&&str`）である。空の文字列は、すべての文字の境界に長さ 0 で一致する（`"ab".split("")` は `["", "a", "b", ""]`）。それ以外の型を渡すと E2020。
- 検索：`find(p)`・`rfind(p)`（一致の始まりのバイト位置）、`contains(p)`・`starts_with(p)`・`ends_with(p)`、`matches(p)`（一致した部分の反復子）・`match_indices(p)`（位置との組）。
- 分割：`split(p)`（区切りが続けば空の部分も返す。空の文字列は `[""]`）、`split_terminator(p)`（末尾の空の部分を返さない）、`rsplit(p)`（末尾から）、`splitn(n, p)`・`rsplitn(n, p)`（最大 n 個で、最後の部分は残り全体）、`split_once(p)`・`rsplit_once(p)`（最初・最後の一致で2つに分けた `Option[(&str, &str)]`）、`split_at(mid)`（バイト位置 mid で2つに分けた `(&str, &str)`。mid が長さを超えるか文字の境界でなければパニック）・`split_at_checked(mid)`（そのときは `None`。v1.153）、`split_whitespace()`（空白で区切った空でない部分。末尾からも）、`lines()`（`\n` で区切り、行末の `\r` を取り除く。最後が改行なら空の行を返さない）。返す部分文字列は元の文字列を借用する。
- 取り除く：`strip_prefix(p)`・`strip_suffix(p)`（一致すれば残りを `Some`）、`trim_matches(p)`・`trim_start_matches(p)`・`trim_end_matches(p)`（くり返し取り除く）、`trim`・`trim_start`・`trim_end`（Unicode の White_Space。全角空白 U+3000 を含む）。置き換え：`replace(p, to)`・`replacen(p, to, n)`（先頭から n 個まで。空の文字列のパターンはすべての境界に一致するので `"x".replace("", "y")` は `"yxy"`）。
- 文字：`chars()`、`char_indices()`（バイト位置との組。末尾からも。`Chars`・`CharIndices` の `as_str()` はまだ返していない部分を元の文字列を借りた `&str` で返し、`CharIndices.offset()` は前から次に返す文字のバイト位置を返す。v1.141）、`bytes()`（各バイトを `u8` の値で返す反復子 `Bytes`。末尾からも取り出せ、`len()` で残りの数がわかる。`"hi".bytes().collect[Vec[u8]]()` は `[104, 105]`。v1.138 より前は `&u8` を返していた）、`char_count()`、`is_char_boundary(i)`。大文字・小文字：`to_uppercase`・`to_lowercase`（Unicode の対応。`"Straße".to_uppercase()` は `"STRASSE"` のように長さが変わることがあり、`to_lowercase` は語末の `Σ`（前に Cased の文字があり、後ろに続かないもの。Case_Ignorable の文字は読み飛ばす）を `ς` にする）。ASCII：`is_ascii`・`eq_ignore_ascii_case`・`to_ascii_uppercase`・`to_ascii_lowercase`（ASCII の英字だけを変える）。
- **範囲の添字**：`&s[a..b]`・`&s[a..]`・`&s[..b]`・`&s[a..=b]`・`&s[..=b]`・`&s[..]` はバイト位置の範囲の部分文字列（`&str`）を返す（`str` と `String` の `Index` の実装）。範囲が逆向きか長さを超えるか、両端が文字の境界でなければ、添字を書いた位置でパニックする（`@track_caller`）。パニックさせずに調べるには `get(r)` を使う。

```tsurugi
fn main() {
    let s = String.from("héllo wörld")
    assert(&s[..3] == "hé" && &s[7..] == "wörld" && &s[1..=2] == "é")
    let j = "日本語"
    assert(&j[3..6] == "本" && j.get(0..1).is_none())
}
```
  - 結果は大きさの決まらない `str` なので、`&` を付けずに値として取り出せない（E3013）。
  - 整数の添字 `s[i]` は書けない（E2017。文字は `s.chars().nth(i)`、バイトは `s.as_bytes()[i]` を案内する）。
  - `&mut s[a..b]` などは書き換えられる部分文字列（`&mut str`）を返す（`str` と `String` の `IndexMut` の実装）。範囲の検査は `&s[a..b]` と同じで、元の文字列はその参照が生きている間は使えない（E3016）。
- `split_inclusive(p)` は区切りを各部分の末尾に含めて区切る（末尾が空の部分は返さない）。`get(r)` はバイト位置の範囲 r の部分を、範囲外か文字の境界でなければ `None` として返す（パニックしない）。
- `String` は `push`・`push_str`・`pop`（末尾の文字）・`insert(i, c)`・`insert_str(i, s)`・`remove(i)`（バイト位置 i の文字を取り除いて返す）・`retain(f)`・`truncate`・`split_off`・`clear`・`make_ascii_uppercase`・`make_ascii_lowercase`・`capacity`・`reserve` を持つ。`s + "…"`（`s` をムーブして付け足す、`Add[&str]`）と `s += "…"`（`AddAssign[&str]`）も使える（§8.7）。位置が文字の境界でないか範囲外ならパニックする（`@track_caller`）。
- `char` は `is_digit`・`is_alphabetic`・`is_alphanumeric`・`is_numeric`・`is_uppercase`・`is_lowercase`・`is_whitespace`・`is_control`、`is_ascii`・`is_ascii_digit`・`is_ascii_alphabetic`・`is_ascii_alphanumeric`・`is_ascii_uppercase`・`is_ascii_lowercase`・`is_ascii_hexdigit`・`is_ascii_whitespace`・`is_ascii_punctuation`・`is_ascii_graphic`・`is_ascii_control`、`to_uppercase()`・`to_lowercase()`（`std.unicode.ToUppercase`・`ToLowercase`：1〜3文字を返す反復子で、`{}` で表示すると文字を並べる。`'ß'.to_uppercase()` は `S`・`S`）、`to_ascii_uppercase`・`to_ascii_lowercase`・`eq_ignore_ascii_case`、`to_digit()`（10進）・`to_digit_radix(r)`、`char.from_digit(d, r)`・`char.from_u32(v)`（サロゲートと範囲外は `None`）、`len_utf8`・`len_utf16`・`to_string`、`encode_utf8(&mut buf) -> &mut str`・`encode_utf16(&mut buf) -> &mut []u16`（バッファの先頭に書いて、書いた部分を返す。バッファが短ければパニック）を持つ。

- 文字の性質は Unicode 15.0 の文字データベースに従う：`is_alphabetic` は Alphabetic（`é`・`漢`・`ア`・`Ｔ`）、`is_uppercase`・`is_lowercase` は Uppercase・Lowercase、`is_whitespace` は White_Space（`split_whitespace`・`trim` も同じ）、`is_numeric` は一般カテゴリ Nd・Nl・No（`٣`・`Ⅻ`・`½`）、`is_alphanumeric` はそのどちらか。`is_digit`・`is_control`・`is_ascii_*` は従来どおりである（`is_digit` は `0`〜`9`）。表は `std.unicode` にあり、`scripts/gen_unicode_tables.pl` で生成する。

```tsurugi
fn main() {
    assert('é'.is_alphabetic() && '漢'.is_alphabetic() && !'1'.is_alphabetic())
    assert('Ⅻ'.is_numeric() && 'Ω'.is_uppercase() && '\u{3000}'.is_whitespace())
    assert("Straße".to_uppercase() == "STRASSE" && "ΟΔΟΣ".to_lowercase() == "οδος")
    assert('ß'.to_uppercase().count() == 2 && "\u{3000}全角\u{3000}".trim() == "全角")
}
```

> **[v0.1 実装]** 大文字・小文字の対応は言語や地域に依らない（トルコ語の `i` → `İ` などは扱わない）。タイトルケース（`ǅ`）への変換はない。`is_digit()`・`to_digit()` は引数を取らない10進の版で、基数を指定するときは `to_digit_radix(r)` を使う（Rust の `is_digit(radix)`・`to_digit(radix)` と異なる）。`&str` のパターンは素朴な探索（最悪 O(nm)）で、`String.retain` は新しい文字列を作って置き換える。

### 13.5a 文字のエスケープ

**条項 13.5a**：
1. `c.escape_unicode()` は `\u{16 進}`（小文字、先頭の 0 を書かない。`\u{0}`〜`\u{10ffff}`）。
2. `c.escape_default()` はタブ・復帰・改行を `\t`・`\r`・`\n`、`'`・`"`・`\` を `\'`・`\"`・`\\`、表示できる ASCII（U+0020〜U+007E）はそのまま、ほかはすべて `escape_unicode` の形にする。
3. `c.escape_debug()` は NUL・タブ・復帰・改行を `\0`・`\t`・`\r`・`\n`、`'`・`"`・`\` を逆スラッシュ付きにし、表示できない文字（`c.is_printable()` が偽：一般カテゴリ Cc・Cf・Co・Cn・Zl・Zp・Zs。ただし空白 U+0020 は表示できる）と結合文字（`c.is_grapheme_extend()`：Unicode の Grapheme_Extend）を `escape_unicode` の形にし、ほかはそのまま（`é`・`日`・`😀`）。表は Unicode 15.0 による。
4. 3 つとも、文字の反復子（`std.char.EscapeUnicode`・`EscapeDefault`・`EscapeDebug`。`Iterator[Item = char]`・`ExactSizeIterator`・`Clone`）を返し、`Display` で書ける（`to_string()`・`collect[String]()` で文字列になる）。文字列ではない（`let s: String = c.escape_debug()` は E2001）。中身は非公開（E1020）。
5. `s.escape_debug()`・`escape_default()`・`escape_unicode()`（`str`）は各文字を同じ形にした文字の反復子（`std.str.EscapeDebug` など、`Display` で書ける）。`str.escape_debug` は結合文字を先頭の 1 文字だけエスケープする。
6. `{:?}` は `char` を `'…'`、`str` を `"…"` で囲み、各文字を `escape_debug` の形にする。ただし `char` では `"` を、`str` では `'` をエスケープせず、`str` では結合文字をどの位置でもエスケープする（`"e\u{301}"`）。

```tsurugi
fn main() {
    assert('\n'.escape_default().to_string() == "\\n" && 'é'.escape_default().to_string() == "\\u{e9}")
    assert('é'.escape_debug().to_string() == "é" && '\u{200b}'.escape_debug().to_string() == "\\u{200b}")
    assert(format("{:?}", "a\u{1}'\"") == "\"a\\u{1}'\\\"\"" && 'x'.escape_unicode().len() == 6)
}
```

> **[v1.99 実装]** これまで `{:?}` は改行・タブ・復帰・逆スラッシュ・引用符だけをエスケープし、ほかの制御文字（NUL・ESC など）をそのまま書いていた。v1.99 から上の規則に従う。

### 13.5b 配列として見る部分スライス

**条項 13.5b**：
1. `s.array_windows[N]()` は長さ N の連続した部分を 1 つずつずらしながら（重なりあり）`&[N]T` として返す反復子 `std.array.ArrayWindows`、`s.array_chunks[N]()` は先頭から N ずつ区切った部分（重なりなし）を `&[N]T` として返す反復子 `ArrayChunks` で、最後の N 未満の部分は返さず `remainder()` で得る。どちらも両端から反復でき（`DoubleEndedIterator`）、`ExactSizeIterator`・`Clone` を実装し、元のスライスを借用し続ける。
2. `s.as_chunks[N]()` は `(&[][N]T, &[]T)`（先頭から N ずつの配列のスライスと残り）、`as_rchunks[N]()` は `(&[]T, &[][N]T)`（先頭の残りと末尾側の配列のスライス）、`as_chunks_mut[N]()` は可変版を返す。
3. N は明示するか、型注釈・クロージャの引数の型（`|w: &[3]i32| …`）から決まる。決まらなければ E2005。配列のパターン（`for [a, b] in s.array_windows()`）の要素の数からも決まる（§6 の配列パターン。`..` のあるパターンからは決まらず E2072）。N が 0 ならどれもパニックする（`@track_caller`）。
4. `s.get_disjoint_mut(idx)`（`idx: [N]usize`）は互いに異なる添字の要素の可変参照を同時に返す：`Result[[N]&mut T, std.slice.GetDisjointMutError]`。範囲外の添字があれば `IndexOutOfBounds`、同じ添字が 2 回あれば `OverlappingIndices`（`Display` を実装）。添字は長さの決まった配列で、`Vec` などは渡せない（E2001）。可変参照を持つ間はもとのスライスを使えない（E3016）。`unsafe fn get_disjoint_unchecked_mut(idx)` は確かめない。

```tsurugi
fn main() {
    let v = [1, 2, 3, 4, 5]
    let sums: Vec[i32] = v.as_slice().array_windows[2]().map(|w| w[0] + w[1]).collect()
    assert(sums == Vec.from_slice(&[3, 5, 7, 9]))
    let c = v.as_slice().array_chunks[2]()
    assert(c.len() == 2 && c.remainder() == &[5][..])
    let mut m = [10, 20, 30]
    let [a, b] = m.as_mut_slice().get_disjoint_mut([0, 2]).unwrap()
    std.mem.swap(a, b)
    assert(m == [30, 20, 10] && m.as_mut_slice().get_disjoint_mut([1, 1]).is_err())
}
```

### 13.5c 値からの文字・UTF-16・範囲の編集

1. `std.char.from_u32(v)`（`char.from_u32` と同じ）は有効な Unicode スカラー値（0x10FFFF 以下でサロゲート 0xD800〜0xDFFF でない）なら `Some(c)`、そうでなければ `None`。`std.char.from_digit(d, radix)` は radix 進の 1 桁（10 以上は小文字の英字）。`from_u32_unchecked` は確かめない `unsafe fn`。`char.MAX`（U+10FFFF）・`char.REPLACEMENT_CHARACTER`（U+FFFD）・`char.UNICODE_VERSION`（`(15, 0, 0)`、§13.5）を定数に持つ。
2. `str.encode_utf16()` は UTF-16 の符号単位（`u16`）の反復子で、基本多言語面の外の文字は高・低サロゲートの組になる。`std.char.decode_utf16(iter)`（`iter: IntoIterator[Item = u16]`）は `Result[char, DecodeUtf16Error]` の反復子で、対になっていないサロゲートごとに `Err` を 1 つ返して続ける（`unpaired_surrogate()` でその符号単位を読む）。
3. `String.from_utf16(v: &[]u16)` は `Result[String, FromUtf16Error]`（対になっていないサロゲートがあれば `Err`）、`from_utf16_lossy` はそれを置き換え文字にする。
4. `String.drain(r)`（r はバイト位置の範囲、`RangeBounds[usize]`）は範囲を取り除き、その文字の反復子（`DoubleEndedIterator`、`as_str()` で残りを見る）を返す。範囲は反復子を使い切らなくても呼んだ時点で取り除かれる。`replace_range(r, s)` は範囲を `s` で置き換え、`extend_from_within(r)` は範囲の写しを後ろに足す。範囲が長さを超える・端が文字の境界でなければパニック（文字列は変わらない）。

```tsurugi
fn main() {
    let u: Vec[u16] = "a𝄞".encode_utf16().collect()
    assert(u.len() == 3 && String.from_utf16(u.as_slice()).unwrap() == "a𝄞")
    assert(String.from_utf16_lossy(&[0x61u16, 0xD800u16]) == "a\u{FFFD}")
    assert(std.char.from_u32(0xD800) == None && std.char.from_digit(11, 16) == Some('b'))
    let mut s = String.from("héllo")
    let d: String = s.drain(1..3).collect()
    s.replace_range(..1, "J")
    assert(d == "é" && s == "Jllo")
}
```

> **[v0.1 実装]** `String.drain` は取り除いた部分を別の `String` に写してから詰める（反復子は `String` を借りない）。


### 13.5d 添字・範囲による get（SliceIndex）

**条項 13.5d**（v1.149）：
1. `[]T`・`Vec[T]`（と、スライスとして使える配列）の `get(i)`・`get_mut(i)` は、添字の型 `I: std.slice.SliceIndex[T]` に応じて `Option[&I.Output]`・`Option[&mut I.Output]` を返す。`usize` は要素 `T`、範囲（`a..b`・`a..`・`..b`・`a..=b`・`..=b`・`..`）は部分スライス `[]T` である。
2. 範囲外（`b > len`）・逆順（`a > b`）・端のあふれ（`..=usize.MAX`）は `None`（パニックしない）。`len..` は空のスライス。
3. 添字の型は `usize` か `usize` の範囲に限る（`i32` などは E2020）。整数リテラルの添字・範囲は、実装がただ1つに決まることから `usize` になる。結果の参照の先の型は、フィールド・メソッド・添字に使う時点で保留中の義務を解いて決める（`v.get(0)?.1`）。
4. スライスの `split_at_checked(mid)`・`split_at_mut_checked(mid)` は、`split_at`・`split_at_mut` と同じく mid で2つに分けたものを `Some` で返し、mid が長さを超えれば `None`（パニックしない。v1.153）。

```tsurugi
fn main() {
    let v = Vec.from([10, 20, 30, 40])
    assert(v.get(1) == Some(&20) && v.get(9).is_none())
    assert(v.get(1..3) == Some(&v[1..3]) && v.get(2..9).is_none() && v.get(4..) == Some(&v[4..]))
    let mut w = v.clone()
    if let Some(t) = w.get_mut(..2) { t[0] = 0 }
    assert(w[0] == 0)
}
```

### 13.5e バイトの ASCII（u8・[]u8）

**条項 13.5e**（v1.159）：
1. `u8` は `char` と同じ名前の ASCII の判定を持つ：`is_ascii`・`is_ascii_digit`・`is_ascii_uppercase`・`is_ascii_lowercase`・`is_ascii_alphabetic`・`is_ascii_alphanumeric`・`is_ascii_hexdigit`・`is_ascii_octdigit`・`is_ascii_whitespace`（空白・`\t`・`\n`・改ページ・`\r`。垂直タブは含まない）・`is_ascii_graphic`・`is_ascii_punctuation`・`is_ascii_control`。
   - これらは `&self` を取る（Rust の `u8` と同じ）。そのため `bytes().filter(u8.is_ascii_digit)` と書ける。
2. 変換は `to_ascii_uppercase`・`to_ascii_lowercase`（新しい `u8`）、`make_ascii_uppercase`・`make_ascii_lowercase`（その場で書き換える）。`eq_ignore_ascii_case(&other)` は大文字・小文字を区別せずに比べる。
3. 128 以上のバイトはどの分類にも入らず、変換しても変わらない。
4. `[]u8`（と `Vec[u8]`・`[N]u8`）の操作：
   - `is_ascii`：すべてのバイトが ASCII か。
   - `eq_ignore_ascii_case(other)`：長さが違えば `false`。
   - `to_ascii_uppercase`・`to_ascii_lowercase`：変換した新しい `Vec[u8]` を返す。
   - `make_ascii_uppercase`・`make_ascii_lowercase`：その場で書き換える。
   - `trim_ascii`・`trim_ascii_start`・`trim_ascii_end`：前後の ASCII の空白を除いた部分を返す。

```tsurugi
fn main() {
    let line = "  GET /Index.HTML  ".as_bytes().trim_ascii()
    let (method, path) = line.split_at(3)
    assert(method.eq_ignore_ascii_case(b"get"))
    let lower = path.to_ascii_lowercase()
    assert(lower.as_slice() == b" /index.html".as_slice())
    let digits: u32 = "a1b2c3".bytes().filter(u8.is_ascii_digit).fold(0, |n, d| n * 10 + (d - b'0') as u32)
    assert(digits == 123)
}
```

## 13.6 コレクション

| 型 | 規範的な性質 |
|---|---|
| `Vec[T]` | 連続したメモリに要素を置く可変長配列。`push` は償却 O(1)、添字アクセスは O(1) で範囲検査付き。容量が足りなければ再確保し、要素はムーブされる（要素への参照は再確保をまたいで生存できない。借用検査で保証される）。`extract_if(r, f)` は範囲 r（`RangeBounds[usize]`）の要素のうち f（`FnMut(&mut T) -> bool`）が `true` を返すものを取り除いて先頭から返す遅延の反復子で、残す要素は順序を保って前へ詰める。f は残す要素も書き換えられる。進んだ分だけ調べ、途中で手放すとまだ調べていない要素は残る。範囲が長さを超えるとパニックし、反復子は配列を可変で借りる。`extend(items)` は `items: IntoIterator[Item = T]` の要素をすべて末尾に追加する（`T: Copy` なら `&T` の反復子も渡せる。条項 1a）。`drain(r)` は範囲 r の要素を取り除き、それを先頭から値で返す反復子 `Drain`（`next_back`・`len` も持つ）にする。反復子を最後まで使わなくても、手放した時点で範囲の要素はすべて取り除かれ（使い残しは drop する）、後ろの要素が前へ詰まる。容量は変わらない。範囲が長さを超えるとパニックし、反復子は配列を可変で借りる（`let _ = v.drain(r)` の反復子はスコープの終わりまで生存する（§7.3）ので、すぐ手放すには文として `v.drain(r)` と書く）。`dedup()`（`T: Eq`）は連続する等しい要素を1つにまとめ（最初の1つを残す。離れた重複は残る）、`dedup_by_key(key)` はキーの値が等しい連続要素を、`dedup_by(same)` は `same(今の要素, 直前に残した要素)`（どちらも `&mut`）が `true` を返す要素を取り除く。`resize(n, value)`（`T: Clone`）は長さを n にし（短くするときは末尾を drop、長くするときは value の複製を足し、最後の1つには value そのものを移す）、`resize_with(n, f)` は f() の値を足す。`swap_remove(i)` は添字 i の要素を取り除いて返し、空いた位置へ末尾の要素を移す（O(1)、順序は保たない。範囲外はパニック）。`retain_mut(f)` は `retain` と同じだが f が要素を `&mut` で受け取る。`splice(r, items)` は範囲 r の要素を取り除いて `items: IntoIterator[Item = T]` の要素に置き換え、取り除いた要素を先頭から値で返す反復子 `Splice`（`next_back`・`len` も持つ）にする。範囲が長さを超えるとパニックする |
| `[]T`（スライス） | 連続した要素の借用した並び（`Vec[T]`・`[N]T` から自動参照外しで呼べる）。`windows(n)` は長さ n の部分スライス `&[]T` を1つずつずらしながら（重なりあり）先頭から返す反復子 `Windows`、`chunks(n)` は先頭から n ずつに区切った部分スライス（重なりなし、最後の1つは n より短いことがある）を返す反復子 `Chunks` で、どちらも `DoubleEndedIterator` を実装する（`chunks(n).rev()` の最初は短い末尾の区切り）。長さが n 未満なら `windows` は何も返さず、n が 0 ならどちらもパニックする（`@track_caller`）。部分スライスは元のスライスを借用し続ける。`concat()` は部分の並び（`[]Vec[T]`・`[]&[]T`・`[][M]T`、`T: Clone`）を1つの `Vec[T]` に、文字列の並び（`[]&str`・`[]String`）を1つの `String` につなげ、`join(sep)` は部分の間に区切りを挟んでつなげる（空の並びは空、1つなら区切りを挟まない）。部分の並びの区切りは `std.slice.Separator[T]` を実装する型で、要素1つ `&T` か要素の並び `&[]T`・`&[N]T`・`&Vec[T]`（v1.155。`[[1, 2], [3, 4]].join(&0)` は `[1, 2, 0, 3, 4]`）、文字列の並びの区切りは `&str`。配列の配列の `concat()` は、配列の `concat(other)` と引数の数が違うので、スライスの `concat()` に当たる（条項 5.7 の 6）。`sort_unstable()`（`T: Ord`）・`sort_unstable_by(cmp)`・`sort_unstable_by_key(f)` は等しい要素の順序を保たない並べ替えで、作業領域を確保せず、最悪でも O(n log n) で終わる（`sort` 系は安定で、長さ n の作業領域を使う）。比較関数がパニックしても要素は失われず、重複もしない。`fill(value)`（`T: Clone`）はすべての要素を value の複製で置き換え（最後の要素には value そのものを移す）、`fill_with(f)` は f() の値で先頭から置き換える（古い要素は drop する）。`rotate_left(mid)` は先頭の mid 個を末尾へ、`rotate_right(k)` は末尾の k 個を先頭へ回し（O(n)、作業領域なし）、量が長さを超えるとパニックする（`@track_caller`）。`get_mut`・`first_mut`・`last_mut` は可変参照、`split_first`・`split_last`（と `_mut`）は端の要素と残りの組を返す（空なら `None`）。`binary_search_by(f)`・`binary_search_by_key(b, key)` は比較関数・キーで2分探索し（見つかれば `Ok(位置)`、なければ `Err(挿入位置)`）、`partition_point(pred)` は pred が真の要素が前に並んだスライスで最初の偽の位置を返す。`select_nth_unstable(k)`（`T: Ord`）・`_by(k, cmp)`・`_by_key(k, f)` は添字 k に並べ替えたときそこへ来る要素を置き、前に以下、後ろに以上の要素を集めて `(&mut 前, &mut 要素, &mut 後ろ)` を返す（平均 O(n)、最悪 O(n log n)。k が範囲外ならパニック）。`split(pred)`・`rsplit(pred)`・`splitn(n, pred)` は pred が真の要素で区切った部分スライスを返し（区切りの要素は含めず、隣り合う区切りの間や端には空のスライスを返す）、`chunks_exact(n)` は長さちょうど n の部分だけを返して余りを `remainder()` で、`rchunks(n)` は末尾から n ずつ区切り（先頭側の1つが短いことがある）、`chunks_mut(n)` は `chunks` と同じ区切りの `&mut []T` を返す（いずれも両端から反復でき、n が 0 ならパニック）。可変版として `chunks_exact_mut(n)`（余りは `into_remainder()`）・`rchunks_mut(n)`・`rchunks_exact(n)`／`rchunks_exact_mut(n)`（先頭側の余りは `remainder()`・`into_remainder()`）・`split_mut(pred)`・`rsplit_mut(pred)`・`splitn_mut(n, pred)` もある。`split_inclusive(pred)`・`split_inclusive_mut(pred)` は区切りの要素を前の部分の末尾に含め（最後の要素が区切りでも空の部分を返さず、空のスライスなら何も返さない）、`chunk_by(pred)`・`chunk_by_mut(pred)` は隣どうしの組について pred(前, 後) が真の間を1つの部分にまとめる（`[1, 1, 2, 3, 3]` を `==` で `[1, 1]`・`[2]`・`[3, 3]`）。可変版の部分スライスは互いに重ならないので、同時に持って書き換えられる。`is_sorted()`（`T: Ord`）・`is_sorted_by(f)`・`is_sorted_by_key(f)`、`ends_with`・`strip_prefix`・`strip_suffix`（`T: Eq`）、`swap_with_slice`・`copy_from_slice`（`T: Copy`）・`clone_from_slice`（`T: Clone`）は長さが違えばパニックし（`@track_caller`）、`repeat(n)`（`T: Clone`）は n 回つなげた `Vec[T]` を返す。添字には `usize` と6種類の範囲（`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..`）を使え、`Vec[T]` とスライスでは範囲の添字から可変な部分スライスも得られる（`v[2..].reverse()`） |
| `[N]T`（配列） | 長さが型で決まる並び（スライスのメソッドも自動参照外しで呼べる）。`std.array.from_fn(f)` は f(0)…f(N−1) を要素とする配列を作る（N は結果の型から決まり、決まらなければ E2005）。`map(f)` は要素を先頭から順に f へ移して `[N]U` を、`each_ref()`・`each_mut()` は各要素への参照・可変参照の配列（可変参照は互いに重ならない）を、`zip(other)` は同じ位置の要素の組の配列を、`into_vec()`・`Vec.from(a)` は要素を移した `Vec[T]` を返す。`concat(other)` は2つの配列をつなげた `[N + M]T` を、`split_array[K]()` は先頭の K 個と残りの組 `([K]T, [N - K]T)` を（K > N ならパニック、`@track_caller`）、配列の配列の `flatten()` は `[N][M]T` を平らにした `[N * M]T` を返す（いずれも要素を移す。長さの式は §4）。配列は値で反復でき（`for s in [a, b]`、`IntoIterator`。反復子 `std.array.IntoIter[T, N]` は要素を移し、両端から反復でき、残りを `as_slice()`・`as_mut_slice()` で見られ、途中で手放すと残りを drop する。`T` に応じて `Clone`・`Debug` を実装する）、`Clone`（`T: Clone`、要素ごとに複製）・`Default`（`T: Default`、長さによらない）を実装する。スライスの `as_array()`・`as_mut_array()` は長さがちょうど N なら `&[N]T`・`&mut [N]T` として見た参照を、`first_chunk()`・`last_chunk()` は先頭・末尾の N 個を、`to_array()`（`T: Copy`）は複製した配列を `Option` で返す（N は型注釈か `s.as_array[3]()` で与える） |
| `HashMap[K, V]` | `K: Hash + Eq`。挿入・検索・削除は平均 O(1)。既定のハッシュ関数は HashDoS 耐性のある鍵付きハッシュ（SipHash-1-3）で、反復の順序は定めない。`HashMap.from([(k, v), …])`（配列）・`From[Vec[(K, V)]]` で作れる。`m[&k]`（`Index`、`BTreeMap` も同じ）はキーがなければパニックする。`iter_mut()`・`for (k, v) in &mut m` は `(&K, &mut V)` を、`values_mut()` は `&mut V` を返し、値だけを書き換えられる。`into_keys()`・`into_values()` は表を消費してキー・値を値で返す。`drain()` はすべての要素を取り除いて `(K, V)` で返す反復子で、最後まで使わなくても表は空になる |
| `HashMap.entry(k)` | キーの入口 `Entry`（`Occupied(OccupiedEntry)`・`Vacant(VacantEntry)`）を返し、探索1回で調べて書き換えられる。`or_insert(v)`・`or_insert_with(f)`・`or_insert_with_key(f)`・`or_default()` は値への `&mut V` を返し、`and_modify(f)` は値があれば書き換えて `Entry` を返す。`OccupiedEntry` は `get`・`get_mut`・`into_mut`・`insert`・`remove`・`remove_entry`、`VacantEntry` は `insert`・`into_key`。入口は表を可変で借りる |
| `std.collections.HashSet[T]` | `T: Hash + Eq` の重複のない集合（`HashMap[T, ()]` と同じ性質）。`insert` は新しく入ったとき `true` を返す。集合演算 `union`・`intersection`・`difference`・`symmetric_difference` は要素の参照を返す反復子、`is_subset`・`is_superset`・`is_disjoint`。`extract_if(f)` は f が true を返す要素を取り除いて値で返す反復子で、集合を可変で借り、進んだ分だけ調べて取り除く（途中で手放すと、まだ調べていない要素は残る）。`HashMap.extract_if(f)`（`f: FnMut(&K, &mut V) -> bool`）も同じ |
| `std.collections.VecDeque[T]` | 両端キュー。`push_front`・`push_back`・`pop_front`・`pop_back` は償却 O(1)、添字アクセス（`d[i]`・`get`）は O(1) で範囲検査付き。`insert`・`remove` は近い方の端から詰めて O(min(i, n−i))。`rotate_left`・`rotate_right`・`iter().rev()`（§13.7 の `DoubleEndedIterator`）。`as_slices()`・`as_mut_slices()` は要素を先頭から順に並べた2つのスライス（折り返していなければ2つ目は空）、`make_contiguous()` は要素を連続に並べ直してその全体を `&mut []T` で返す。`split_off(at)` は位置 `at` 以降を新しい `VecDeque` に移して返し、`append(&mut other)` は other の要素をすべて末尾へ移す。`drain(r)`（`r: RangeBounds[usize]`）は範囲の要素を呼んだ時点で取り除き、それを先頭から値で返す反復子 `DequeDrain`（`next_back` も持つ）にする。範囲が長さを超えるとパニックする。`range(r)`・`range_mut(r)` は範囲の要素の参照・可変参照を先頭から返す反復子（範囲が長さを超えるとパニック）、`resize(n, value)`（`T: Clone`）・`resize_with(n, f)` は長さを n にする（短くするときは末尾を捨て、長くするときは value の複製か f() の値を末尾に足す）。`extract_if(r, f)` は `Vec.extract_if` と同じく、範囲 r の要素のうち f（`FnMut(&mut T) -> bool`）が `true` を返すものを取り除いて先頭から返す遅延の反復子で、残す要素は順序を保って前へ詰める（途中で手放すとまだ調べていない要素は残り、範囲が長さを超えるとパニックする） |
| `std.collections.BTreeMap[K, V]` | `K: Ord`。キーの昇順に並ぶ表で、挿入・検索・削除は O(log n)、反復（`iter`・`keys`・`values`・`into_iter`）はキーの昇順。`first_key_value`・`last_key_value`・`pop_first`・`pop_last`、`range(r)` は `r: RangeBounds[K]`（`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..`・`(Bound, Bound)`）に入る要素を昇順に返す。`iter_mut`・`values_mut`・`for (k, v) in &mut m`・`range_mut(r)` はキーの昇順に `(&K, &mut V)` を返す（キーは書き換えられない）。`entry(k)` は `BTreeEntry`（`Occupied(BTreeOccupiedEntry)`・`Vacant(BTreeVacantEntry)`）を返し、`HashMap.entry` と同じメソッドを持つ。`split_off(&k)` はキーが k 以上の要素を新しい `BTreeMap` に移して返し、`append(&mut other)` は other の要素をすべて移す（同じキーは other の値になり、other は空になる）。`extract_if(f)` は f（`FnMut(&K, &mut V) -> bool`）が `true` を返す要素を取り除いて `(K, V)` をキーの昇順に返す遅延の反復子で、進んだ分だけ調べ、途中で手放すとまだ調べていない要素は残る（反復子は表を可変で借りる）。`BTreeSet` も `split_off`・`append`・`extract_if`（f は `FnMut(&T) -> bool`）を持つ |
| `std.collections.BTreeSet[T]` | `T: Ord` の順序付き集合（`BTreeMap[T, ()]` と同じ性質）。`first`・`last`・`pop_first`・`pop_last`・`range`、集合演算は新しい `BTreeSet` を返す。`extract_range(r)` は範囲の要素を取り除いて昇順の `Vec[T]` で返す（`BTreeMap.extract_range` も同じ）。`range_mut(r)` は範囲の要素をいったん取り除いて入れ物 `BTreeSetRangeMut` に移し、入れ物（`iter_mut`・`for x in &mut g`・`&mut []T`）で書き換えたあと、入れ物を手放すときに挿入し直す。要素を直接 `&mut` で渡さないので順序は壊れず、書き換えで等しくなった要素は1つにまとまる。入れ物は集合を可変で借りる |
| `std.collections.BinaryHeap[T]` | `T: Ord` の優先度付きキュー（2分ヒープ）。`pop` は最大の要素を返す。`push`・`pop` は O(log n)、`peek` は O(1)、`From[Vec[T]]` は O(n)。`peek_mut()` が返す `PeekMut` で最大の要素を書き換えると、手放すときに位置を直す。`into_sorted_vec()` は昇順、`into_iter_sorted()` は大きい順に値で返す反復子 `HeapIntoIterSorted`（1つ取り出すごとに O(log n) で、使った分だけ並べる）、`drain_sorted()` は同じ順で取り出す反復子 `HeapDrainSorted` でヒープを可変で借り、手放すと残りの要素も取り除く（ヒープは空になる）、`iter`・`into_iter`・`drain` の順序は定めない。最小値から取り出すには `std.cmp.Reverse[T]`（順序を逆にする包み）で包む |
| `std.collections.LinkedList[T]` | 双方向連結リスト（要素ごとに節を1つ確保する）。`push_front`・`push_back`・`pop_front`・`pop_back`・`front`・`back`（`_mut`）・`append`（other の要素をすべて末尾へ移し、other は空になる）は O(1)。`split_off(at)`・`remove(i)` は近い端からたどる O(min(i, n − i))（範囲外はパニック）。`iter`・`iter_mut`・`into_iter` は `DoubleEndedIterator`・`ExactSizeIterator`。`contains`・`Clone`・`Eq`・`Hash`・`Debug`（`[1, 2]`）・`Default` を持ち、`Send`・`Share` は要素に従う。添字アクセス（`Index`）は持たない（E2017）。drop は先頭から順に要素を drop する |
| `Box[T]` | ヒープ上の1つの値を所有する。drop で中身を drop して解放する。`Deref`・`DerefMut`（`Target = T`）を実装し、`*b = v`・`b.field = v`・`b.method()` で中身を扱える |
| `Box[[]T]`・`Box[str]` | 長さの変わらないヒープ上のスライス・文字列。`Box[[N]T]` からの型強制（`let b: Box[[]i32] = Box.new([1, 2])`）、`Vec.into_boxed_slice()`（容量を長さに縮める）・`String.into_boxed_str()`・`From[Vec[T]]`・`From[&[]T]`（`T: Clone`）・`From[&str]`・`From[String]`・`collect()` で作る。`into_vec()`・`into_string()`・`Vec.from(b)`・`String.from(b)` は領域を複写せずに戻す。drop で要素をすべて drop する。`Box.new("a")` は `Box[&str]` である（E2001）。`Vec.leak()`・`String.leak()` は領域を解放せずに手放し、任意の生存期間の `&mut []T`・`&mut str` を返す。`Vec.shrink_to_fit()`・`String.shrink_to_fit()`・`Vec.from_raw_parts`（unsafe）・`String.from_utf8_unchecked`（unsafe）・`std.ptr.slice_from_raw_parts_mut(p, n)`（`*mut []T` を作る）もある |
| `Rc[T]` | 参照カウントによる共有所有（§7.11）。`Deref` だけを実装する（中身を変更するには `Rc[RefCell[T]]`） |
| `std.rc.Weak[T]` | 中身を生かさない弱参照（§7.11.5）。`Rc.downgrade` で作り `upgrade()` で `Option[Rc[T]]` を得る |
| `std.cell.Cell[T]` | 値を丸ごと出し入れする内部可変の入れ物（§7.11.2） |
| `std.cell.RefCell[T]` | 借用規則を実行時に検査する内部可変の入れ物（§7.11.3）。`borrow()`・`borrow_mut()` |
| `std.cell.UnsafeCell[T]` | 内部可変性の土台（§7.11.1）。中身への `*mut T` を返す |
| `std.sync.Arc[T]`・`std.sync.Weak[T]` | スレッド間で共有できる参照カウント（参照数をアトミックに数える、§7.12.5） |
| `std.sync.Mutex[T]`・`Condvar`・`Barrier` | 排他ロック・条件変数（時間切れつきの `wait_timeout` も）・待ち合わせ（§7.12.6）。`lock()` が `MutexGuard` を返す |
| `std.sync.Sender[T]`・`Receiver[T]` | `std.sync.channel()` が作る、複数の送り手から1つの受け手への通路（§7.12.7） |
| `std.task.Future[T]`・`Task[T]` | `async fn`・`async { … }` が作る未実行の計算と、`spawn` で実行を始めたタスク。`join`・`join_all`・`block_on`（§7.13） |
| `std.task.Borrowed['a, T]`・`Waker` | 借用を引数に取る `async fn` の Future（借用した値より長く生きられない）と、待っているものが進んだときにタスクを起こす値（`waker(cx)`・`wake()`）（§7.13） |
| `std.task.CancelToken`・`TaskGroup[T, E]` | 協調的な取消しの合図と、構造化並行性のタスクの集まり（§7.13.5・§7.13.6） |
| `std.task.Supervisor[E]` | スレッド単位の監督。Err で戻った子を再起動する（L-E-06、§7.13.7） |

共通の操作：
1. どのコレクションも（`BinaryHeap` の `Eq` を除き）`new()`・`len()`・`is_empty()`・`clear()`・`retain(f)`・`extend(items)`・`from_iter(items)`（`items: IntoIterator`）を持ち、`Default`・`Clone`（要素が `Clone` のとき）・`Eq`・`Debug` を実装する。`Debug` は表を `{k: v, …}`、集合を `{a, …}`、`VecDeque` を `[a, …]` と書く。
1a. `Vec`・`VecDeque`・`LinkedList`・`BinaryHeap`・`HashSet`・`BTreeSet` は `std.iter.Extend[T]` と、`T: Copy` なら `Extend[&T]` を実装する（v1.140）。`HashMap`・`BTreeMap` は `Extend[(K, V)]` と、`K`・`V` が `Copy` なら `Extend[(&K, &V)]` を、`String` は `Extend[char]`・`Extend[&char]`・`Extend[&str]`・`Extend[String]` を実装する。各コレクションの `extend(items)` は、要素の型 `A` について `Self: Extend[A]` を満たす反復子を受け取るので、`v.extend(w.iter())`・`m.extend(&other)` と書け、`partition`・`unzip` で参照の要素を値のコレクションに分けられる。要素の型がまだ決まっていない（`let mut v = Vec.new()` の直後の）`v.extend(w.iter())` は、`Vec[i32]` か `Vec[&i32]` か決まらず E2005 になる。

```tsurugi
fn main() {
    let w = [3, 1, 2].to_vec()
    let mut v: Vec[i32] = [0].to_vec()
    v.extend(w.iter())                     // &i32 を複製して加える
    assert(v == [0, 3, 1, 2].to_vec())
    let (small, big): (Vec[i32], Vec[i32]) = w.iter().partition(|x| **x < 3)
    assert(small == [1, 2].to_vec() && big == [3].to_vec())
}
```
2. `From[Vec[T]]`（表は `From[Vec[(K, V)]]`）で `Vec` から作れる。
3. 所有する値・共有参照について `IntoIterator` を実装し、`for x in c`・`for x in &c` で反復できる（`VecDeque` は `&mut` も）。
4. 範囲の型 `std.ops.Bound[T]`（`Included(T)`・`Excluded(T)`・`Unbounded`）と、範囲を表すトレイト `std.ops.RangeBounds[T]`（`start_bound`・`end_bound`）は `core` 層に置く。
4a. `HashMap` の `keys()`・`values()`・`iter()`・`entries()`（`iter()` と同じ）は、表を借用して要素を順に返す反復子（`Keys`・`Values`・`Iter`）で、`Vec` を作らない（`keys()`・`entries()` は v1.124 まで `Vec` を返していた）。どれも `ExactSizeIterator` で、`keys()`・`iter()` は `Clone`。反復子を持っている間は表を変更できない（E3002）。キーを集めてから表を書き換えるには `m.keys().cloned().collect[Vec[_]]()` などで先に複製する。
5. `HashMap.get_disjoint_mut(ks: [N]&Q)` は N 個のキーの値への可変参照を同時に返す（`[N]Option[&mut V]`、ないキーは `None`）。同じ要素を指すキーが 2 つあればパニック（ないキーどうしは重なりとみなさない）。

> **[v0.1 実装]** `HashMap`・`HashSet` は開番地法（線形探索）で実装し、削除済みの印を含めた負荷率で作り直す。`VecDeque` は `Vec` と同じく生ポインタの領域を使う環状バッファで、満杯になると容量を2倍にし、折り返していた部分を広げた領域の続きへ移す。`make_contiguous` は折り返していれば容量と同じ大きさの領域を新しく確保して移す（O(n)）。`drain` は `split_off` を2回と `append` で実装し、`DequeDrain` は取り除いた要素を持つ `VecDeque` なので元の `VecDeque` を借りない（Rust の `Drain` と異なり、反復中も元の `VecDeque` を使える）。`range_mut` は `as_mut_slices` の2つのスライスを範囲で切り分けて反復する。`BTreeMap`・`BTreeSet` は最小次数 6（節のキーは 5〜11 個）の B 木で、削除は兄弟から借りるか併合して節の下限を保つ（CLRS の方式）。`BinaryHeap` は `Vec[T]` 上の2分ヒープである。`BTreeMap.iter_mut` は各節のキー・値・子の反復子を積んだスタックで、節のフィールドを別々に借りるので unsafe を使わない。`BTreeOccupiedEntry` は探したキーを持ち、値をそのキーで引き直す（O(log n)）。`extract_range` は下限だけを手がかりに「下限を満たす最小のキー」を取り除く操作（子の最大のキーで降りる先を決め、節の下限を保つ）を k 回くり返す（O(k log² n)）。`split_off` も同じ操作で k 以上の要素を取り出して新しい木に挿入する（移す要素の数を m として O(m log² n)。Rust の O(log n) の分割とは異なる）。`BTreeMap.range_mut` は下限まで降りる道の各節の反復子を、飛ばすキーと子の分だけ進めて積む。`Vec.extract_if` は作るときに長さを 0 にしておき（反復子が手放されずに忘れられても要素が二重に drop されない）、調べた位置と取り除いた個数を持って、残す要素をその個数だけ前へ移す。手放すときにまだ調べていない後ろの部分を詰めて長さを戻す。全体で O(n)。`Vec.splice` は範囲の後ろと範囲を `split_off` で切り離し、置き換えの要素を足してから後ろを `append` で戻す（O(n)）。置き換えは呼んだ時点で終わり、`Splice` は取り除いた要素を持つので元の `Vec` を借りない（Rust の `Splice` は手放すときに置き換え、反復中は元の `Vec` を借りる）。`dedup_by`・`retain_mut` は `swap` だけで要素を動かして最後に `truncate` する。スライスの `sort_unstable_by` は内省ソート（3つの中央値を基準値とする Hoare 分割のクイックソートで、大きい方の区間はループ、小さい方は再帰で扱う。再帰の深さが 2⌊log₂ n⌋+2 を超えた区間はヒープソートに切り替え、長さ 16 以下の区間は挿入ソート）で、要素を `swap` だけで動かす。`rotate_left`・`rotate_right` は3回の反転で実装する。`select_nth_unstable_by` は内省ソートと同じ分割で k を含む側だけを続けて調べるクイックセレクトで、分割の回数が 2⌊log₂ n⌋+2 を超えたらヒープソートに切り替える。配列の `from_fn` は `std.intrinsics.uninit` で作った配列に要素を先頭から書く（パニックは巻き戻さずに中断するので、書いていない要素を drop しない）。`map`・`zip`・`into_vec` は要素を `ptr_read` で移して元の配列を `forget` する。配列を値で反復する `IntoIterator` の `std.array.IntoIter[T, N]` は配列を `ManuallyDrop[[N]T]` に包んで持ち、まだ返していない添字の範囲だけを `ptr_read` で移し、手放すときに `drop_in_place` で drop する（ヒープを使わない）。その drop は要素を drop するだけなので、`Vec` などと同じく、要素の型が参照の先を読まなければ借用の生存期間を延ばさない（§7.4）。`chunks_mut` などスライスの可変版の反復子はすべて、残りの部分を `Option[&mut []T]` で持ち、`split_at_mut` で切り分けるので unsafe を使わない。`Vec.drain` も作るときに長さを範囲の先頭にしておき、手放すときに使い残しを drop して後ろの要素を詰め、長さを戻す（O(n)）。`VecDeque.extract_if` も同じ方式で、論理位置を物理位置に直して1要素ずつ移す（全体で O(n)）。`BTreeMap.extract_if`・`BTreeSet.extract_if` は作るときに表全体を反復子へ移し、`pop_first` で昇順に1つずつ調べて、残す要素は表へ挿入し直す。反復子を手放すとき、まだ調べていない要素を `append` で表へ戻す。全体で O(n log n)。

### 13.6.1 借用した形のキーで引く（std.borrow）

```tsurugi
trait Borrow[Q] { fn as_borrowed(&self) -> &Q }
```

**条項 13.6.1**：
1. `HashMap`・`HashSet` の `get`・`get_mut`・`contains_key`・`contains`・`remove` は、キー `K` そのものの参照の代わりに、`K: Borrow[Q]` を満たす `&Q` を受け取る（`Q: Hash + Eq`）。`BTreeMap`・`BTreeSet` の `get`・`get_mut`・`contains_key`・`contains`・`remove`・`remove_entry` も同じ（`Q: Ord`）。`HashMap[String, V]` を `m.get("key")`（`&str`）で、`BTreeSet[Vec[u8]]` を `&[]u8` で引ける。`Q` は引数から推論する（`m.get(&k)` は `Q = K`）。
2. 標準ライブラリの実装：どの型も自分自身（`T: Borrow[T]`）、`&T`・`&mut T`・`Box[T]`・`Rc[T]`・`Arc[T]` → `T`、`String` → `str`、`Vec[T]`・`[N]T` → `[]T`。
3. `K: Borrow[Q]` を実装する型は、`as_borrowed()` が返す `&Q` について `Eq`・`Ord`・`Hash` の結果が `K` 自身と同じでなければならない（違えば表の検索が正しく働かない。未定義動作にはならない）。標準ライブラリの実装はこれを満たす（`String` と `str`、`Vec[T]` と `[]T`、`Box`・`Rc`・`Arc` と中身は、比較・順序・ハッシュ値が同じ）。
4. 引数が参照を重ねた型（`&&String`、反復子の要素の `&&T` など）なら、いちばん内側の型を `Q` とし、参照を外して渡す（`k: &String` のとき `m.get(&k)` は `m.get(k)` と同じ。`s.contains(x)` で `x: &&i32` も同じ）。`get_mut` など共有参照を受け取るメソッドすべてに適用し、`K` 自身が参照の型（`HashMap[&str, V]`）でも同じ規則で引ける。
5. トレイトのメソッドは取り込まなくても使える（§5.7.2）ため、メソッドの名前は `borrow` ではなく `as_borrowed` とする（`RefCell.borrow` などと衝突しない）。

```tsurugi
use std.collections.{HashMap, BTreeSet}
fn main() {
    let mut m: HashMap[String, i32] = HashMap.new()
    m.insert(String.from("apple"), 3)
    assert(m.get("apple") == Some(&3) && !m.contains_key("pear"))
    if let Some(v) = m.get_mut("apple") { *v += 1 }
    assert(m.remove("apple") == Some(4))
    let s = BTreeSet.from(Vec.from([Vec.from([1u8, 2u8])]))
    let key: &[]u8 = &[1u8, 2u8]
    assert(s.contains(key))
}
```

### 13.6.2 ハッシュ（std.hash）

**条項 13.6.2**：`Hash` を実装する値は `h: &mut Hasher` に書き込める（`v.hash(&mut h)`）。`std.hash.DefaultHasher` は既定のハッシュ関数 `Hasher`（SipHash-1-3）の別名で、`DefaultHasher.new()`・`Default.default()` で作り、`finish()` で `u64` を得る。鍵は固定で、同じ入力には常に同じ値を返す（`HashMap` が使うハッシュと同じ）。`write`・`write_u8`〜`write_u64`・`write_usize`・`write_i8`〜`write_isize`・`write_str`（`str` の `Hash` と同じ値）を持ち、`Clone` できる。

## 13.7 反復子

```
trait Iterator {
    type Item
    fn next(&mut self) -> Option[Self.Item]
    // 既定メソッド：count last nth enumerate take skip step_by zip map filter fold any all
    //               for_each find position to_vec collect sum product chain
    //               filter_map flat_map flatten take_while skip_while peekable
    //               min max min_by max_by min_by_key max_by_key
    //               reduce find_map partition unzip scan inspect map_while fuse cycle
    //               try_fold try_for_each by_ref copied cloned eq ne cmp lt le gt ge
    //               is_sorted is_sorted_by is_sorted_by_key
}
impl[I: Iterator] Iterator for &mut I                // by_ref・for x in &mut it
trait IntoIterator { type Item; type IntoIter; fn into_iter(self) -> Self.IntoIter }
trait DoubleEndedIterator: Iterator {
    fn next_back(&mut self) -> Option[Self.Item]
    fn rev(self) -> Rev[Self]                       // 既定メソッド：rev nth_back rfind rfold
}
trait ExactSizeIterator: Iterator {
    fn len(&self) -> usize                          // 残りの要素の数。既定メソッド：is_empty
}
trait Extend[A] { fn extend[I: IntoIterator[Item = A]](&mut self, items: I); fn extend_one(&mut self, item: A) }  // 片方を実装する。partition・unzip の集め先
trait std.ops.Try { type Output; fn from_output(v: Self.Output) -> Self; fn branch(self) -> Result[Self.Output, Self] }
enum std.ops.ControlFlow[B, C = ()] { Continue(C), Break(B) }   // Try を実装する
trait FromIterator[A] { fn from_iter[I: IntoIterator[Item = A]](items: I) -> Self }
trait Sum[A = Self] { fn sum[I: Iterator[Item = A]](it: I) -> Self }
trait Product[A = Self] { fn product[I: Iterator[Item = A]](it: I) -> Self }
```
1. `for` 文は `IntoIterator`（または `Iterator`）を使う（§5.6）。すべての `Iterator` は自分自身を返す `IntoIterator` でもある（`impl[I: Iterator] IntoIterator for I`）ので、`IntoIterator[Item = T]` を取る関数に範囲や反復子をそのまま渡せる。
2. 反復子の適合子（`map`・`filter` など）は遅延評価で、`next` が呼ばれたときに1要素ずつ計算する。
3. 標準の実装：`Vec[T]`（要素をムーブ）、`&Vec[T]`・`&[]T`・`&[N]T`（共有参照）、`&mut Vec[T]`・`&mut []T`・`&mut [N]T`（可変参照）、整数の範囲 `a..b`・`a..=b`、文字の範囲 `'a'..='z'`（§5.6 の項 6a）、`str.chars()`・`split()`、§13.6 のコレクションなど。
3a. `&[N]T`・`&mut [N]T` の実装はトレイトの実装（`impl['a, T, comptime N: usize] IntoIterator for &'a [N]T`、反復子は `slice.Iter`・`slice.IterMut`）で、`for` 文に限らず `IntoIterator` を取る所で使える（`[[1, 2], [3, 4]].iter().flatten()`）。`zip(o)` は Rust と同じく o に `IntoIterator` を取る（`it.zip(&v)`・`it.zip(&a)`。`zip[U: IntoIterator](self, other: U) -> Zip[Self, U.IntoIter]`）。

4. クロージャを受け取るメソッドの境界：`map[B, F: FnMut(Self.Item) -> B]`、`filter[P: FnMut(&Self.Item) -> bool]`、`fold[B, F: FnMut(B, Self.Item) -> B]`、`any`・`all`・`find`・`position`（`FnMut`）、`for_each[F: FnMut(Self.Item)]`。`map`・`filter` は適合子 `Map[I, F]`・`Filter[I, P]` を返す。
5. クロージャを受け取るその他のメソッド：`Option.map`・`and_then`・`unwrap_or_else`・`filter`、`Result.map`・`map_err`・`and_then`・`unwrap_or_else`（`FnOnce`）、`Vec.retain`、`[]T.sort_by`・`sort_by_key`・`sort_by_cached_key`（`FnMut`。`Vec[T]` でも使える。`sort_by_cached_key` は安定で、キーを各要素について1回だけ作る）。比較をつなぐには `Ordering.then(o)`・`then_with(f)`（自分が `Equal` のときだけ後ろの比較を使う）。
6. `collect[B: FromIterator[Self.Item]](self) -> B` は要素を集めて B を作る。B は受け取る側の型（`let v: Vec[i32] = it.collect()`）か `collect[B]()` で決め、決まらなければ E2005。標準の実装は `Vec[T]`、`String`（`char`・`&char`（v1.153）・`&str`・`String` の反復子から）、`HashMap`・`HashSet`・`BTreeMap`・`BTreeSet`・`VecDeque`・`BinaryHeap`、`Option[V]`（すべて `Some` なら `Some(集めた値)`、`None` があれば `None`）、`Result[V, E]`（すべて `Ok` なら `Ok(集めた値)`、そうでなければ最初の `Err`）。`Option`・`Result` は `None`・`Err` に出会うと、それ以降の要素を取り出さない。集める先の型から要素の型が決まる（`let v: Vec[i64] = (0..5).collect()` の範囲は `Range[i64]`）。
7. `DoubleEndedIterator` は末尾からも取り出せる反復子で、`next` と `next_back` は同じ並びの両端から取り、出会ったら両方とも `None` を返す。`rev()` は逆順に返す適合子 `Rev[I]` を返す。実装するのは、整数の範囲 `a..b`・`a..=b`、スライスの `iter`・`iter_mut`、`Vec.into_iter`、`str.chars()`・`bytes()`、`VecDeque` の `iter`・`iter_mut`・`into_iter`・`drain`、`BTreeMap` の `iter`・`keys`・`values`・`into_iter`、`BTreeSet` の `iter`・`into_iter`、適合子 `map`・`filter`・`rev`・`chain`（元の反復子が実装するとき）。順序のない `HashMap`・`HashSet` の反復子は実装しない。
8. `chain(other)` は自分の要素を返し終えたら `other`（`IntoIterator[Item = Self.Item]`）の要素を返す適合子 `Chain[A, B]` を返す。要素の型が違えば E2065。
9. `sum[S: Sum[Self.Item]]()`・`product[P: Product[Self.Item]]()` は要素の合計・積を返す。結果の型は受け取る側の型か `sum[S]()` で決める。`Sum`・`Product` はすべての整数型・浮動小数点型について、値の反復子と参照（`&T`）の反復子の両方で実装する。空なら 0・1。整数のオーバーフローは `+`・`*` と同じく検査する（§4.2）。
8a. `Extend[A]` はプレリュードにある（v1.173）。`extend`（反復子の要素をすべて加える）と `extend_one`（1つ加える）は既定の実装で互いを呼ぶので、実装は少なくとも一方を定義する（Rust と同じく `extend` だけでもよい）。どちらも定義しなければ E2033。
8b. `std.ops.ControlFlow[B, C = ()]`（v1.176）は続ける（`Continue(c)`）か値 b を持ってやめる（`Break(b)`）かを表し、`Try` を実装する（`Output` は `C`）。`try_for_each`・`try_fold` の f が返せば、最初の `Break` で反復をやめてそれを返す。`ControlFlow` を返す関数の中では `?` が使える（§9.2）。`is_break`・`is_continue`・`break_value`・`continue_value`（`Option` を返す）・`map_break`・`map_continue` を持ち、`Debug`・`Clone`・`Copy`・`Eq` を導出する。プレリュードにはない（`use std.ops.ControlFlow`）。
9a. `Option[T]` は `Sum[Option[A]]`・`Product[Option[A]]`（`T: Sum[A]`・`T: Product[A]`）を、`Result[T, E]` は `Sum[Result[A, E]]`・`Product[Result[A, E]]` を実装する（v1.121 で追加）。すべて `Some`・`Ok` なら中身の合計・積を `Some`・`Ok` で包んで返し、`None`・`Err` があれば `None`・最初の `Err` を返す。そこで反復をやめ、それ以降の要素は取り出さない。空なら `Some(0)`・`Ok(0)`（積は 1）。`A` は `T` の `Sum` が受け取る型で、参照（`Option[&i32]` の合計を `Option[i32]` に）でもよい。
9b. `Sum`・`Product` の型引数 `A` の既定は `Self` である（v1.134）。自分の型の要素を集める実装は `impl Sum for M`、境界は `T: Sum`（`T: Sum[T]` と同じ）と書ける。参照の要素を集める実装は `impl['a] Sum[&'a M] for M` のように型引数を明示する。

10. `filter_map[B, F: FnMut(Self.Item) -> Option[B]]` は f が `Some(y)` を返した要素の y だけを返す。`flat_map[U: IntoIterator, F: FnMut(Self.Item) -> U]` は各要素に f を適用し、返された反復子の要素を順に返す。`flatten()`（`Self.Item: IntoIterator`）は要素の反復子をつなげる。3つとも元の反復子（`flat_map`・`flatten` は内側の反復子も）が `DoubleEndedIterator` なら末尾からも反復でき、前後から交互に取り出すと、まだ返していない要素だけが残る。
11. `take_while(p)` は p が `true` を返す間だけ要素を返し、最初に `false` になった要素で終わる（その要素は捨てられ、以後は元の反復子を進めない）。`skip_while(p)` は p が `true` を返す先頭の要素を飛ばし、最初に `false` になった要素から後をすべて返す。
12. `peekable()` は `Peekable[I]` を返す。`peek()` は次の要素の共有参照、`peek_mut()` は可変参照を取り出さずに返し（書き換えると次の `next` はその値を返す）、`next_if(f)` は次の要素が f を満たせば取り出し、`next_if_eq(&x)`（`Item: Eq`）は x と等しければ取り出す。`peek` の参照は反復子を可変で借りたままにする。
13. `max()`・`min()`（`Self.Item: Ord`）は最大・最小の要素を `Option` で返す（空なら `None`）。等しいものが複数あれば、`max` 系は最後のもの、`min` 系は最初のものを返す。`max_by(cmp)`・`min_by(cmp)` は比較関数で、`max_by_key(f)`・`min_by_key(f)` は f の値（`K: Ord`）で比べる。`f64` などの `Ord` を実装しない型には `max_by`・`min_by` を使う。

14. `reduce(f)` は最初の要素を初期値として畳み込む（空なら `None`）。`find_map(f)` は f が `Some` を返す最初の値。`partition(f)` は f（`FnMut(&Self.Item) -> bool`）が `true` の要素と `false` の要素を、順序を保って2つの集まり（`B: Default + Extend[Self.Item]`。`Vec[T]`、`String` は `char`・`&str`・`String` から）に分ける。`unzip()` は組 `(A, Z)` の反復子を2つの集まりに分ける。集まりの型は受け取る側の型で決める（`let (a, b): (Vec[i32], Vec[i32]) = it.partition(f)`）。
15. `scan(init, f)` は状態（f が `&mut St` で受け取る）を持ち回りながら f の `Some` の値を返し、f が `None` を返すと終わる。`inspect(f)` は各要素を f に参照で渡してからそのまま返す。`map_while(f)` は f が `Some` を返す間だけその値を返し、最初の `None` で終わる（以後は元の反復子を進めない）。`fuse()` は一度 `None` を返したら以後も `None` だけを返す（元の反復子を手放す）。`cycle()`（`Self: Clone`）は終わると最初の状態の複製からくり返す（空なら何も返さない）。`Clone` を実装するのは、整数の範囲、スライスの `iter`・`windows`・`chunks`、`str.chars()`、適合子 `enumerate`・`take`・`skip`・`step_by`・`zip`・`rev`・`chain`・`copied`・`cloned`・`fuse`・`cycle`（元の反復子が `Clone` のとき）。クロージャを持つ適合子（`map` など）は複製できない（E2020）。
16. `try_fold(init, f)`・`try_for_each(f)` は f が失敗（`None`・`Err`）を返したらそこで止まってそれを返し、最後まで成功すれば `Some(値)`・`Ok(値)` を返す。成功と失敗の区別はトレイト `std.ops.Try`（`Option[T]`・`Result[T, E]` が実装する。`branch` は成功なら `Ok(値)`、失敗なら `Err(そのまま返す値)`）で決める。反復子を `&mut self` で使うので、止まった後も残りの要素を取り出せる。
17. `by_ref()` は反復子の可変参照を返す。反復子の可変参照 `&mut I` も反復子（`DoubleEndedIterator` も）なので、`it.by_ref().take(3)`・`for x in &mut it` で一部を使い、残りを it から続けて使える。参照を使っている間は it を使えない（E3016）。
18. `copied()`・`cloned()` は参照の要素（`&T`）をコピー（`T: Copy`）・複製（`T: Clone`）した値にする（元が `DoubleEndedIterator` なら末尾からも）。`eq(other)`・`ne`（`Item: Eq`）は2つの並びが同じ長さで要素がすべて等しいか、`cmp(other)`・`lt`・`le`・`gt`・`ge`（`Item: Ord`）は辞書式の比較（先に尽きた方が小さい）。other は要素の型が同じ `IntoIterator`。`is_sorted()`（`Item: Ord`）・`is_sorted_by(f)`（隣どうしの組すべてで f(前, 後) が `true`）・`is_sorted_by_key(f)` は並びが昇順か。
19. `DoubleEndedIterator` の `nth_back(n)` は末尾から n 個飛ばした要素、`rfind(p)` は末尾から探した最初の要素、`rfold(init, f)` は末尾から畳み込んだ値。
20. `ExactSizeIterator` は残りの要素の数 `len()` がちょうど分かる反復子で、`is_empty()` も持つ（プレリュードにある）。実装するのは、スライスの `iter`・`iter_mut`・`windows`・`chunks`・`chunks_exact`・`chunks_mut`・`chunks_exact_mut`・`array_windows`・`array_chunks`、文字のエスケープの反復子（§13.5a）、`Vec` の `into_iter`・`drain`・`splice`、配列の `into_iter`、`VecDeque` の `iter`・`iter_mut`・`into_iter`・`drain`、`BTreeMap` の `iter`・`keys`・`values`・`into_iter`、`HashMap` の `iter`・`entries`・`keys`・`values`、`Option`・`Result` の反復子、整数の範囲 `a..b`（128 ビットの整数を除く）と `a..=b`（32 ビット以下の整数。全体の長さが `usize` に収まるもの）、およびそれらに付けた `rev`・`map`・`inspect`・`fuse`・`copied`・`cloned`・`peekable`・`enumerate`・`take`・`skip`・`step_by`・`zip`、`&mut I`。
21. 元の反復子が `DoubleEndedIterator` かつ `ExactSizeIterator` なら、`enumerate`・`take`・`skip`・`step_by`・`zip` も末尾から取り出せる。`enumerate` の末尾の番号は、それまでに返した数と残りの数から決まる（`v.iter().enumerate().rev()` は `(n - 1, …)` から始まる）。`take(n)` は先頭の n 個の範囲の外にある末尾の要素を、`zip` は長い方の末尾の余りを捨ててから返す。`step_by(k)` は先頭から k ごとの位置に当たる要素だけを末尾から返す。
22. `size_hint()` は残りの要素数の `(下限, 上限)` を返す（上限が分からなければ `None`）。既定は `(0, None)` で、スライス・`Vec`・範囲・コレクションの反復子と `map`・`filter`・`take`・`skip`・`zip`・`chain`・`step_by`・`peekable` などのアダプタは正しい値を返す。`collect` で `Vec` を作るときは下限の数だけ先に確保する。誤った値を返す実装があっても安全性は損なわれない（確保の量が変わるだけ）。
23. `DoubleEndedIterator` の `rposition(f)`（`Self: ExactSizeIterator`）は末尾から探して、最初に f が真になる要素の先頭からの位置を返す。
24. 終わりのない範囲 `a..`（`RangeFrom[T]`、T は整数型）は `a`、`a + 1`、… を限りなく返す反復子で、`take`・`zip`・`take_while` などで止める（`size_hint` は `(usize.MAX, None)`）。値を返すときに次の値を計算するので、型の最大値を返す前にオーバーフローとしてパニックする（`for x in 254u8..` は `254` を返した後、`255` を返す前にパニックする）。整数リテラルの範囲（`(1..).zip(v)`、`for i in 0..`）は型が決まっていなくても反復でき、要素の型は整数の既定型の規則（§4.2）で決まる。`a..b`・`a..=b` の `zip` なども同じ。
25. `std.iter` は反復子を作る関数を持つ（プレリュードにはない）。
    | 関数 | 返す反復子 |
    |---|---|
    | `empty[T]()` | 何も返さない（`Empty[T]`） |
    | `once(x)` | x を1回返す（`Once[T]`） |
    | `once_with(f)` | 最初の `next` で f() を呼んで、その値を1回返す（`OnceWith[F]`） |
    | `repeat(x)`（`T: Clone`） | x の複製を限りなく返す（`Repeat[T]`） |
    | `repeat_n(x, n)`（`T: Clone`） | x を n 回返す。最後の1回は複製せず x そのものを返す（`RepeatN[T]`） |
    | `repeat_with(f)` | f() の値を限りなく返す（`RepeatWith[F]`） |
    | `from_fn(f)` | f()（`FnMut() -> Option[T]`）が `None` を返すまでその値を返す。状態はクロージャが捕捉した変数に持つ（`FromFn[F]`） |
    | `successors(first, f)` | first（`Option[T]`）から始めて、直前の値 x への f(&x) を次の値として返し、`None` で終わる（`Successors[T, F]`） |

    `empty`・`once`・`repeat_n` は `DoubleEndedIterator` と `ExactSizeIterator` を、`repeat` は `DoubleEndedIterator` を実装する。

```tsurugi
fn main() {
    let words = ["a", "b", "c"]
    let numbered: Vec[String] = (1..).zip(words.iter()).map(|(i, w)| format("{}:{}", i, w)).collect()
    assert(numbered == [String.from("1:a"), String.from("2:b"), String.from("3:c")])
    let mut n = 0
    let v: Vec[i32] = std.iter.from_fn(|| { n += 1; if n <= 3 { Some(n * n) } else { None } }).collect()
    assert(v == [1, 4, 9])
    let p: Vec[u32] = std.iter.successors(Some(1u32), |x| if *x < 100 { Some(*x * 10) } else { None }).collect()
    assert(p == [1, 10, 100])
    let line: String = std.iter.repeat('-').take(5).collect()
    assert(line == "-----")
}
```

```tsurugi
fn main() {
    let v = [10, 20, 30, 40, 50]
    let r: Vec[(usize, i32)] = v.iter().copied().enumerate().rev().take(2).collect()
    assert(r == [(4, 50), (3, 40)])
    let s: Vec[i32] = (0..10).step_by(4).rev().collect()
    assert(s == [8, 4, 0] && v.iter().skip(1).len() == 4)
    let z: Vec[(i32, char)] = (1..4).zip(['a', 'b'].into_iter()).rev().collect()
    assert(z == [(2, 'b'), (1, 'a')])
}
```

> **[v0.1 実装]** `copied`・`cloned` の適合子 `Copied['a, I, T]`・`Cloned['a, I, T]` は、要素の型 T を大きさ 0 の欄（`[0]&'a T`）で持つ（impl の型引数が self の型に現れる必要があるため）。`partition`・`unzip` は1要素ずつ `Extend.extend_one` で足す。`size_hint` はなく、`ExactSizeIterator` の `len` は各反復子が直接数える（`chain`・`filter`・`flat_map`・`str.chars()` などは実装しない）。`BTreeMap.range`・`range_mut`、`iter_mut` も末尾から反復しない。`BTreeMap.iter` の `next_back` は最初に呼ばれたときに根から右端の葉まで降り、まだ返していない要素の数で前後が出会ったことを判定する。`Option`・`Result` への `collect` は、いったん `Vec` に集めてから目的の型を作る。`take_while`・`skip_while`・`Peekable` は `DoubleEndedIterator` のうち `Peekable` だけを実装する。

## 13.8 メモリとポインタ

- `std.mem`：`swap(&mut a, &mut b)`、`replace(&mut dst, v)`、`take(&mut v)`（`Default` で置き換える）、`drop(v)`、`size_of`・`align_of`・`size_of_val`・`align_of_val`（条項 13.8）・`forget`、`ManuallyDrop[T]`。`ManuallyDrop.new(v)` で包んだ値は、スコープを抜けても、構造体のフィールドや配列の要素として親が drop されても、中身の drop が呼ばれない（`needs_drop[ManuallyDrop[T]]()` は偽）。中身は `Deref`・`DerefMut` で使い、`ManuallyDrop.into_inner(m)` で取り出す（以後は普通に drop される）。`unsafe fn ManuallyDrop.drop(&mut m)` は中身をその場で drop し、`unsafe fn ManuallyDrop.take(&mut m)` は中身を読み出して返す（どちらも、その後に同じ中身を使うと未定義動作）。`T` に応じて `Clone`・`Default`・`Eq`・`Debug` を実装する。
- `std.ptr`：生ポインタのメソッド（`add`・`is_null`・`null`・`null_mut`）。

**条項 13.8**（値の大きさ。v1.161）：
1. `std.mem.size_of_val(&v)`・`std.mem.align_of_val(&v)` は参照先の値の大きさ・整列（バイト）を返す。大きさの決まらない型にも使える：
   - 大きさの決まった型 `T` では `size_of[T]()`・`align_of[T]()` と同じ値になる。
   - スライス `[]T` は要素数 × `size_of[T]()`、`str` はバイト数。整列は要素の整列。
   - `dyn Trait` は中身の具体型の大きさ・整列（vtable から読む。§8.10）。
   - 大きさ 0 の型は 0。

```tsurugi
trait Shape { fn area(&self) -> f64 }
struct Sq { s: f64 }
struct Big { a: [4]u64, tag: u8 }
impl Shape for Sq { fn area(&self) -> f64 { self.s * self.s } }
impl Shape for Big { fn area(&self) -> f64 { 0.0 } }

fn main() {
    let xs = [1u32, 2, 3]
    assert(std.mem.size_of_val(&xs[1..]) == 8 && std.mem.align_of_val(&xs[1..]) == 4)
    assert(std.mem.size_of_val("héllo") == 6)
    let shapes: Vec[Box[dyn Shape]] = Vec.from([Box.new(Sq { s: 2.0 }) as Box[dyn Shape], Box.new(Big { a: [0; 4], tag: 1 })])
    assert(std.mem.size_of_val(shapes[0].as_ref()) == 8)
    assert(std.mem.size_of_val(shapes[1].as_ref()) == 40)
}
```
- メモリ確保に失敗するとパニックする（`tsr_alloc_failed`）。
- `std.marker.PhantomData[T]`（v1.148）：型引数 `T` を値を持たずに持つものとして扱う、大きさ 0 の単位構造体。値は `PhantomData`（型を明示するなら `PhantomData[T]`）。使わない型引数・ライフタイム引数の印に使う（型だけで区別する ID、生ポインタで借用先を指す型の `PhantomData[&'a T]`、型状態）。
  1. `T` によらず `Clone`・`Copy`・`Default`・`Debug`（`PhantomData[型名]`）・`Eq`（常に等しい）・`Ord`・`Hash` を実装する。`@derive` は型引数にも同じ境界を付けるので、`@derive(Debug)` した `Id[T]` が `Debug` になるには `T: Debug` が要る（Rust と同じ）。
  2. `Send`・`Share`（§7.12）は `T` の値を持つのと同じに判定する（`PhantomData[*mut u8]` を持つ型はどちらも実装しない）。
  3. `PhantomData[&'a T]` を持つ型は `'a` を型引数に持つので、借用先より長く生きられない（E3003）。

```tsurugi
use std.marker.PhantomData
struct Meters {}
struct Feet {}
@derive(Clone, Copy)
struct Len[U] { v: f64, _u: PhantomData[U] }
impl[U] Len[U] {
    fn new(v: f64) -> Len[U] { Len { v, _u: PhantomData } }
    fn add(self, o: Len[U]) -> Len[U] { Len.new(self.v + o.v) }
}
fn main() {
    let a: Len[Meters] = Len.new(1.5)
    let b = a.add(Len.new(2.0))
    let _f: Len[Feet] = Len.new(3.0)
    assert(b.v == 3.5 && std.mem.size_of[Len[Feet]]() == 8)
}
```

### 13.8.1 アロケータ（std.alloc、L-M-09）

- `Layout`：確保する領域の大きさと整列（2 の冪）。`Layout.new(size, align)`・`Layout.of[T]()`・`Layout.array[T](n)`。
- `trait Allocator`：`fn allocate(&self, layout) -> *mut u8`（失敗すると null）と `unsafe fn deallocate(&self, p, layout)` を実装する。`unsafe fn reallocate(&self, p, old, new_size) -> *mut u8` は既定で「新しく確保して写し、古い領域を解放する」。`&self` を取るので、状態は `Cell` やアトミック型で持つ。
- `System`：C の `malloc`・`realloc`・`free` を使う。整列が 16 を超える領域は余分に確保して揃える。
- `Global`：プログラム全体のアロケータ（下の `@global_allocator`、なければ `System`）。`alloc_raw(size, align)`・`unsafe dealloc_raw(p, size, align)`・`unsafe realloc_raw(p, old_size, align, new_size)` も同じものを使う。
- `Arena`：先頭から詰めて確保し、個々には解放しないバンプアロケータ。`Arena.new(cap)`（領域はグローバルアロケータから）または `unsafe Arena.from_buffer(p, len)`（呼出し側の領域。ヒープなしで使える）。`reset(&mut self)` で全体を捨てる（`&mut` を取るので、確保した領域への参照が残っていれば借用検査で拒否される）。最後に確保した領域の `deallocate`・`reallocate` はその場で縮める・伸ばす。`used`・`peak`・`capacity`。
- `Counting[A]`：内側のアロケータに転送しながら、確保・解放の回数（`allocations`・`deallocations`）と使用中のバイト数（`live_bytes`・`peak_bytes`）をアトミックに数える。

**条項 13.8.1（グローバルアロケータ）**：`@global_allocator` を付けた `static` を1つ置くと、標準ライブラリのヒープ確保（`Vec`・`String`・`Box`・`Rc`・`Arc`・`HashMap`・`VecDeque`・整列の作業領域・非同期関数のフレーム）はすべてその値の `Allocator` の実装を通る。

1. 付けられるのは `static` だけで、プログラム（依存パッケージを含む）全体で1つだけ。型は `Allocator` と `Share` を実装しなければならない。違反は E2075。
2. 解放（`deallocate`）には確保したときと同じ `Layout` が渡される。
3. コンパイル時の評価（§10）は static を読めないので、`comptime` の中のヒープ確保は常に `System` を使う。
4. アロケータの中で標準ライブラリのヒープ（`Vec` など）を使うと、同じアロケータを再帰的に呼ぶ。
5. ランタイム（C）が確保して渡す領域（ファイルの内容・子プロセスの出力など）は `std.sys.free` で解放し、グローバルアロケータを通らない。

```tsurugi
use std.alloc.{Allocator, Layout, System}
use std.atomic.{AtomicU64, Ordering}

struct Tracking { bytes: AtomicU64 }

impl Allocator for Tracking {
    fn allocate(&self, layout: Layout) -> *mut u8 {
        self.bytes.fetch_add(layout.size() as u64, Ordering.Relaxed)
        System {}.allocate(layout)
    }
    unsafe fn deallocate(&self, p: *mut u8, layout: Layout) {
        self.bytes.fetch_sub(layout.size() as u64, Ordering.Relaxed)
        // SAFETY: p は allocate が System で確保した領域
        unsafe { System {}.deallocate(p, layout) }
    }
}

@global_allocator
static TRACK: Tracking = Tracking { bytes: AtomicU64.new(0) }

fn main() {
    let v = Vec.from_slice(&[1u64, 2, 3])
    println("{} bytes in use", TRACK.bytes.load(Ordering.Relaxed))   // 32 bytes in use
}
```

> **[v1.0 実装]** コンパイラは借用検査の後に、`std.alloc` の3つの入口（lang 項目 `global_alloc`・`global_dealloc`・`global_realloc`）の MIR の中の既定のアロケータ（static `SYSTEM`・型 `System`）を利用者の static とその型に置き換える（`alloc_hook.rs`）。入口の本体は総称関数 `allocate_with[A: Allocator](&A, …)` を呼ぶだけなので、トレイトのメソッドは単相化のときに利用者の実装へ解決され、間接呼出しは残らない。コレクションの型引数としてのアロケータ（`Vec[T, A]` のような確保先の指定）は持たない。

## 13.8a アトミック型（std.atomic、core 層）

アトミック型は `&self` のメソッドで値を変えられる型で、各操作に `Ordering`（`Relaxed`・`Release`・`Acquire`・`AcqRel`・`SeqCst`）を渡す。`static` に置いて共有でき、どれも `Send`・`Share` である。参照実装は `&T` に readonly・noalias を付けないため、アトミック型の内部はアトミック命令でのみ読み書きする。

**条項 13.8a**：
1. 整数のアトミック型：`AtomicU8`・`AtomicU16`・`AtomicU32`・`AtomicU64`・`AtomicUsize`・`AtomicI8`・`AtomicI16`・`AtomicI32`・`AtomicI64`・`AtomicIsize`。`new`・`load`・`store`・`swap`・`compare_exchange`・`compare_exchange_weak`・`fetch_add`・`fetch_sub`（桁あふれは折り返す）・`fetch_and`・`fetch_or`・`fetch_xor`・`fetch_nand`・`fetch_max`・`fetch_min`（符号付きの型は符号付きで比べる）・`fetch_update`・`get_mut`・`into_inner`・`as_ptr` を持ち、`Default`（0）・`From[T]`・`Debug` を実装する。`fetch_*` は直前の値を返す。
2. `AtomicBool` は `load`・`store`・`swap`・`compare_exchange`（`_weak`）・`fetch_and`・`fetch_or`・`fetch_xor`・`fetch_nand`・`fetch_not`・`fetch_update`・`get_mut`・`into_inner`・`as_ptr` を持つ。
3. `AtomicPtr[T]` は生ポインタ `*mut T` を持つ。`load`・`store`・`swap`・`compare_exchange`（`_weak`）・`fetch_update`・`get_mut`・`into_inner`・`as_ptr` を持ち、`Default` は null である。指す先へのアクセスは利用者が `unsafe` で行う。`*mut T` と違い `Send`・`Share` である。
4. `compare_exchange(current, new, success, failure)` は値が `current` なら `new` に置き換えて `Ok(直前の値)`、違えば `Err(今の値)` を返す。`success` は置き換えたとき、`failure` は置き換えなかったとき（読み出し）のオーダーである。`compare_exchange_weak` も、この処理系では見かけの失敗をしない。`fetch_update(set, fetch, f)` は `f` が `Some(新しい値)` を返す間置き換えを試み、`f` が `None` を返せば `Err(今の値)` である。
5. 読み出し（`load`、`compare_exchange` の `failure`）に `Release`・`AcqRel` を、書込み（`store`）に `Acquire`・`AcqRel` を渡すとパニックする（呼出し元の位置を報告する）。
6. `fence(o)`・`compiler_fence(o)`、`read_volatile(p)`・`write_volatile(p, v)`（unsafe）も持つ。

## 13.8b 数値の補助型（std.num）

```tsurugi
use std.num.{Wrapping, Saturating, NonZeroU32}
fn main() {
    let w = Wrapping(250u8) + Wrapping(10u8)
    let s = Saturating(250u8) + Saturating(10u8)
    assert(w.0 == 4 && s.0 == 255)
    let id = NonZeroU32.new(7).unwrap()
    assert(id.get() == 7 && NonZeroU32.new(0).is_none())
    assert(std.mem.size_of[Option[NonZeroU32]]() == 4)
}
```

**条項 13.8b**：
1. `Wrapping[T]`（`T` は各整数型）は、`+`・`-`・`*`・`/`・`%`・単項の `-` があふれると折り返す（オーバーフロー検査の設定によらない）。`<<`・`>>` は `usize` のシフト量をビット数で割った余りだけずらす。ビット演算・複合代入、`Copy`・`Eq`・`Ord`・`Hash`・`Default`・`Display`・`Debug`・`Sum`、`MIN`・`MAX`・`BITS`・`pow`・`abs`（符号付き）を持つ。中身は `.0` で読み書きする。
2. `Saturating[T]` は `+`・`-`・`*`・`/`・単項の `-`（符号付き）があふれると最大値・最小値に張り付く。そのほかは `Wrapping` と同じ（`%`・シフトを除く）。0 で割ると、どちらもパニックする。
3. `NonZero[T]`（別名 `NonZeroU8`〜`NonZeroU128`・`NonZeroUsize`・`NonZeroI8`〜`NonZeroI128`・`NonZeroIsize`）は 0 でない整数である。`new(v)` は v が 0 なら `None`、`unsafe fn new_unchecked(v)` は検査しない（0 を渡すのは未定義動作）。`get()`・`leading_zeros`・`trailing_zeros`・`count_ones`・`checked_mul`・`saturating_mul`・`checked_pow`、符号なしは `checked_add`・`saturating_add`・`is_power_of_two`・`ilog2`・`ilog10`、符号付きは `is_negative`・`is_positive`・`checked_abs`・`checked_neg`・`unsigned_abs` を持つ。`Copy`・`Eq`・`Ord`・`Hash`・`Display`・`Debug`、`From[NonZero[T]] for T`、`|`（0 でない値とのビット和）、`FromStr`（0 なら `ParseIntError.Zero`）を実装する。中のフィールドは非公開で、直接は作れない（E1020）。
4. `Option[NonZero[T]]` は 0 を `None` に使い、`T` と同じ大きさになる（§15.1.4。128 ビットの型を除く）。
5. 整数型には `saturating_mul`・`saturating_neg` と、符号付きの `checked_abs`・`wrapping_abs`・`saturating_abs` もある。
6. 数値の変換の誤りの型 `ParseIntError`・`ParseFloatError`（定義は `std.str`）と `TryFromIntError`（定義は `std.convert`）は `std.num` からも使える（`use std.num.ParseIntError`。v1.143）。どちらの名前も同じ型を指す。

## 13.8c 最適化のヒント（std.hint、core 層）

```tsurugi
use std.hint.{black_box, spin_loop}
fn main() {
    let n = black_box(40) + 2              // コンパイラには 40 が見えない
    let ready = std.atomic.AtomicBool.new(true)
    while !ready.load(std.atomic.Ordering.Acquire) { spin_loop() }
    println("{}", n)
}
```

1. `black_box(v)` は v をそのまま返す。LLVM バックエンドでは値の置き場所を中身の見えない asm に渡すので、最適化は値を定数とみなせず、計算を消せない（ベンチマーク用）。最適化を妨げるだけで、正しさの保証（定数時間など）には使えない。
2. `spin_loop()` はスピン待ちの繰り返しの中で呼ぶヒントで、x86_64 では `pause`、AArch64 では `yield` 命令になる（ほかの対象と Cranelift では何もしない）。インタプリタ（`--interp`）はスレッドを協調的に動かすので、`spin_loop` でほかのスレッドに順番を譲る。これでほかのスレッドが立てる旗を待つスピン待ちも終わる（`spin_loop` を呼ばない空のスピン待ちはインタプリタでは終わらない）。
3. `unsafe fn unreachable_unchecked() -> !` は到達しないことを、`unsafe fn assert_unchecked(c: bool)` は c が真であることを約束する。約束が破られると未定義動作であり、v0.1 ではどちらも確かめてパニックする（最適化には使わない）。`unsafe` ブロックの外で呼ぶと E5001。

## 13.9 OS とのやり取り

| モジュール | 主な機能 |
|---|---|
| `std.env` | `args()`（コマンドライン引数の `Vec[String]`）、`var(name)`（環境変数、`Option[String]`）、`vars()`（すべての環境変数の `(名前, 値)` の反復子。呼んだ時点の写しで、UTF-8 でない部分は置き換え文字にする）、`set_var`・`remove_var`（unsafe）、`current_dir()`・`set_current_dir(path)`（§13.9.4） |
| `std.fs` | パスは `AsRef[Path]` を実装する値（`&str`・`String`・`&Path`・`PathBuf` とその参照、§13.9.3）で渡す。`read_to_string(path)`、`write(path, data)`、`read(path)`（バイト列）、`write_bytes`、`write_private`（所有者のみ読み書き可）、`exists`・`is_dir`・`create_dir`・`create_dir_all`・`remove_file`・`remove_dir`・`remove_dir_all`・`rename`・`copy`・`metadata`・`symlink_metadata`・`read_dir`・`current_dir`（§13.9.4）、位置を指定して読み書きする `File`（`open`・`open_rw`・`create`（あれば空にする）・`len`・`read_at`・`write_at`・`sync`、drop で閉じる）。`File` は `io.Read`・`io.Write` も実装し、`stream_position()` の位置から順に読み書きする（`seek_to` で変える）。失敗は `Result[_, IoError]` |
| `std.io` | 標準入力の読込み（`read_line()`・`lines()`・`read_to_string()`・`stdin()`）、標準出力・標準エラー出力への書込み（`stdout()`・`stderr()`）、読み書きのトレイト `Read`・`Write`・`BufRead`、`BufReader`・`BufWriter`（§13.9.1）。失敗は `Result[_, std.io.Error]` |
| `std.path` | 借用したパス `Path`・所有するパス `PathBuf`・構成要素 `Component`（§13.9.3） |
| `std.net` | IP アドレス（`Ipv4Addr`・`Ipv6Addr`・`IpAddr`）とソケットアドレス（`SocketAddr`）、名前の解決（`ToSocketAddrs`）、TCP（`TcpStream`・`TcpListener`・`Incoming`・`Shutdown`）と UDP（`UdpSocket`）（§13.9.6） |
| `std.process` | `exit(code)`、`abort()`、`id()`、`Command`（`new`/`arg`/`stdin`/`stdout`/`stderr`/`spawn`/`output`/`start`）、`Stdio`（`inherit`/`null`/`piped`）、`Child`（`stdin`/`stdout`/`stderr`/`try_wait`/`wait`/`wait_with_output`/`kill`/`id`）、`ChildStdin`・`ChildStdout`・`ChildStderr`（§13.9.5）、`ExitStatus`、`Supervisor`（`new`/`start`/`poll`/`stop`/`pid`/`gave_up`）、`SupervisorEvent` |
| `std.target` | 出力の対象の性質の定数（§3.12）：`OS`（`"linux"`・`"windows"`・`"none"`・`"uefi"`）、`FAMILY`（`"unix"`・`"windows"`・`"none"`）、`ARCH`（`"x86_64"`・`"aarch64"`・`"riscv64"`）、`EXE_SUFFIX`（Windows は `".exe"`） |
| `std.time` | `Duration`（時間の長さ）、`Instant.now()`・`elapsed()`・`duration_since`（単調時計）、`SystemTime.now()`・`duration_since(UNIX_EPOCH)`・`unix_secs()`（実時間）（§13.9.2） |
| `std.panic` | `set_hook`、`PanicInfo`（§9.5） |

### 13.9.1 標準入出力（std.io）

```tsurugi
use std.io.Write

fn main() {
    // 1 行ずつ読んで、数の合計を出す（入力が空なら 0）
    let mut total = 0i64
    for line in std.io.lines() {
        for w in line.unwrap().split_whitespace() {
            total += w.parse[i64]().unwrap_or(0)
        }
    }
    let mut out = std.io.stdout()
    out.write_str(format("{}\n", total).as_str()).unwrap()
}
```

1. 標準入力の先読みのバッファはプロセスで1つで、すべての `Stdin` の値とスレッドが共有する。読込みは行の単位でも、バイトの単位でも、互いに混ぜて行える。
2. `std.io.read_line()` は 1 行を読み、末尾の改行（`\n` と `\r\n`）を除いた `Option[String]` を返す。入力の終わりに達しているとき、読めないとき、正しい UTF-8 でないときは `None`。
3. `std.io.lines()`（`stdin().lines()`）は、改行を除いた各行を `Result[String, Error]` で返す反復子である。読めないとき・正しい UTF-8 でないときはその誤りを返して終わる。最後の行が改行で終わらなくても、その行を返す。
4. `stdin().read_line(&mut s)` は改行を含む 1 行を s の後ろに足し、読んだバイト数を返す（終わりなら 0）。`std.io.read_to_string()` は残りをすべて読む。
5. トレイト `Read`（`read`。既定のメソッド `read_to_end`・`read_to_string`・`read_exact`）を `Stdin` と `&[]u8` が、`Write`（`write`。既定のメソッド `flush`・`write_all`・`write_str`）を `Stdout`・`Stderr`・`Vec[u8]` が実装する。
6. 標準出力・標準エラー出力は、`print`・`println` と同じく出力をためずにすぐ書く。`flush` は何もしない。
7. 誤りは `std.io.Error`（`kind()` が `ErrorKind`：`Other`・`InvalidData`・`UnexpectedEof`・`WriteZero`、ネットワーク（§13.9.6）では `NotFound`・`PermissionDenied`・`ConnectionRefused`・`ConnectionReset`・`ConnectionAborted`・`NotConnected`・`AddrInUse`・`AddrNotAvailable`・`BrokenPipe`・`TimedOut`・`InvalidInput`）で表す。
7a. ファイル・ディレクトリの操作（`std.fs` の関数と `File` のメソッド、`std.env.current_dir`・`set_current_dir`、`std.process.Command.output`）も失敗を `std.io.Error` で返す。`std.fs.IoError` は `std.io.Error` の別名である。したがって `io.Error` を返す関数の中で、ファイルの操作にも読み書きにも `?` をそのまま使える。
    - 種類は OS の誤りから決める：`NotFound`（ない）・`PermissionDenied`（許可がない・読込み専用）・`AlreadyExists`（すでにある）・`IsADirectory`（ファイルを求めたがディレクトリ）・`NotADirectory`（途中がディレクトリでない）・`DirectoryNotEmpty`（空でないディレクトリを消そうとした）・`InvalidInput`（名前が正しくない・長すぎる）、それ以外は `Other`。
    - メッセージは `"<パス>: <種類の説明> (os error <番号>)"`（`"a.txt: entity not found (os error 2)"`）。`raw_os_error()` は OS の番号（POSIX の errno・Windows の GetLastError）を `Some` で返し、OS から得た誤りでなければ `None`。
    - `Error.last_os_error()` は直前に失敗した OS の呼出しの誤り、`Error.last_os_error_at(what)` はそれに対象を添えたもの。`Error.other(msg)` は種類 `Other` の誤り、`ErrorKind` からは `From` で変換でき（メッセージは種類の説明）、`ErrorKind` は `Display`（`as_str()`）で説明を書く。
    - `std.error.Error` は `From[std.io.Error]` を実装し、メッセージを保つ。
8. 標準入力を読むことは入出力なので、コンパイル時評価の中では行えない。`comptime` の中で読もうとすると評価が失敗する（E4004・§10）。
9. `BufRead`（`Read` を前提とする）は内部のバッファを見せる読み手で、`fill_buf`・`consume` を実装すれば、既定のメソッド `read_until(byte, &mut Vec[u8])`・`read_line(&mut String)`（正しい UTF-8 でなければ `InvalidData`）・`lines()`（`BufLines`、末尾の `\n`・`\r\n` を除く）・`split(byte)`（区切りを除いた `Vec[u8]`）・`has_data_left` を使える。`&[]u8`・`BufReader[R]`・`&mut B` が実装する。
10. `BufReader.new(r)`（`with_capacity(n, r)`、既定は 8 KiB）は読み手 `r: Read` の前にバッファを置く。バッファが空で、求める量がバッファ以上なら、バッファを通さず直接読む。`get_ref`・`get_mut`・`into_inner`（残りのデータは捨てる）・`buffer`・`capacity` を持つ。
11. `BufWriter.new(w)`（`with_capacity(n, w)`）は書き手 `w: Write` の前にバッファを置き、バッファがあふれるとき・`flush`・`into_inner` のときにまとめて書く。バッファ以上の大きさの書込みは直接書く。drop のときも残りを書くが、その誤りは無視される（確かめるには `flush` を呼ぶ）。
12. `&mut R`（`R: Read`）・`&mut W`（`W: Write`）も読み手・書き手なので、所有権を渡さずに包める（`BufReader.new(&mut file)`）。包んでいる間、包まれた値は使えない（E3016）。
13. メモリ上の読み手・書き手：`&[]u8` は `Read`・`BufRead`（読んだ分だけ前に進む）、`Vec[u8]` は `Write`（後ろに足す）を実装する。
14. 読み手のアダプタ（`Read` の既定のメソッド）：`bytes()` は 1 バイトずつの反復子（要素は `Result[u8, Error]`）、`take(n)` は最大 `n` バイトで終わる読み手 `Take`（`limit()`・`set_limit`・`into_inner`。中が `BufRead` なら `Take` も `BufRead`）、`chain(r)` は終わりまで読んだら `r` を読む読み手 `Chain`（両方が `BufRead` なら `BufRead`）。`by_ref()`（`Read`・`Write`）は所有権を渡さずにアダプタで包むための `&mut Self` を返す。
    - `Stdin.lock()` は `BufRead` を実装する読み手 `StdinLock` を返す。`fill_buf` はランタイムの先読みのバッファを読み進めずに写し、`consume` で読み進める。そのため読み残した分は失われず、`StdinLock` を手放した後の `Stdin.read_line` などが続けて読む。`Stdout.lock()`・`Stderr.lock()` は `Stdout`・`Stderr` と同じく、ためずにすぐ書く書き手を返す。
15. `Cursor[T]` はメモリ上のバッファを、位置（`position()`・`set_position`）を持つ読み手・書き手にする。`T: AsRef[[]u8]`（`Vec[u8]`・`&[]u8`・`[N]u8`・`String` など）なら `Read`・`BufRead`・`Seek` を実装し、`remaining_slice()`・`is_empty()` で残りを見る。
    - 書けるのは `Cursor[Vec[u8]]`・`Cursor[&mut Vec[u8]]`（位置に上書きし、はみ出す分は伸ばし、終わりより先なら間を 0 で埋める）と `Cursor[&mut []u8]`・`Cursor[[N]u8]`（入りきる分だけ書き、満杯なら `write` は 0、`write_all` は `WriteZero`）である。
16. `std.io.copy(r, w)` は `r` を終わりまで読んで `w` に書き、写したバイト数（`u64`）を返す。`sink()` は書いたものを捨てる書き手、`empty()` はいつも終わりの読み手（`BufRead`。書いたものは捨てる）、`repeat(b)` は同じバイトを限りなく返す読み手（`take` と組み合わせる）を返す。

> **[v0.1 実装]** ランタイムの関数 `tsr_stdin_read(buf, len, line)` が先読みのバッファ（64 KiB）を持ち、ロックで守る。MIR インタプリタ（`tsr run --interp`）は処理系自身の標準入力を同じ約束で読む。Kura では、シリアルの入力と、子プロセスに親から渡された入力を読む。 `StdinLock` はランタイムの関数 `tsr_stdin_peek(buf, len)`（先読みを読み進めずに写す。空なら読み足す）と `tsr_stdin_consume(n)` で先読みのバッファを共有する（MIR インタプリタはホストの標準入力の `fill_buf`・`consume`、Kura はシリアルの先読み・子プロセスに渡された入力で実装する）。

### 13.9.2 時間の長さと時刻（std.time）

**条項 13.9.2**：
1. `Duration` は負にならない時間の長さで、秒（`u64`）と 1 秒未満のナノ秒（`u32`）を持つ。`Copy`・`Eq`・`Ord`・`Hash`・`Default`（0）を実装する。
2. 作る：`new(secs, nanos)`（nanos が 1 秒以上なら繰り上げる）、`from_secs`・`from_millis`・`from_micros`・`from_nanos`、`from_secs_f64`・`from_secs_f32`（負・NaN・大きすぎればパニック）、`try_from_secs_f64`（その場合 `None`）。定数 `ZERO`・`MAX`・`SECOND`・`MILLISECOND`・`MICROSECOND`・`NANOSECOND`。
3. 読む：`as_secs`・`subsec_millis`・`subsec_micros`・`subsec_nanos`、`as_millis`・`as_micros`・`as_nanos`（`u128`、端数は切り捨て）、`as_secs_f64`・`as_secs_f32`・`as_millis_f64`、`is_zero`。
4. 演算：`+`・`-`（`Duration` どうし）、`*`・`/`（`u32`。`u32 * Duration` も）と複合代入。あふれる・負になる・0 で割るとパニックする（オーバーフロー検査の設定によらない）。`checked_add`・`checked_sub`・`checked_mul`・`checked_div` はその場合 `None`、`saturating_add`・`saturating_sub`・`saturating_mul` は `MAX`・`ZERO` にする。ほかに `abs_diff`・`mul_f64`・`div_f64`・`div_duration_f64`。反復子の `sum()` で合計できる。
5. 書式：`{:?}` と `{}` は `1.5s`・`2.25ms`・`7µs`・`12ns` の形（1 秒以上は秒、1 ミリ秒以上はミリ秒…）で、末尾の 0 を書かない。精度 `{:.3?}` は小数部の桁数（四捨五入）、幅・揃えも使える。
6. `Instant`（単調時計）：`now()`、`elapsed()`（今までの `Duration`）、`duration_since(earlier)`（earlier の方が後なら `ZERO`）、`checked_duration_since`・`saturating_duration_since`、`checked_add`・`checked_sub`。`Instant ± Duration`・`Instant - Instant`（`Duration`）・`+=`・`-=`。`Eq`・`Ord`・`Hash` を実装する。
7. `SystemTime`（実時間）：`now()`、`duration_since(earlier)` と `elapsed()` は `Result[Duration, SystemTimeError]`（時刻合わせで戻っていれば `Err`。`duration()` がその差）、`checked_add`・`checked_sub`、`SystemTime ± Duration`。起点は `std.time.UNIX_EPOCH`（`SystemTime.UNIX_EPOCH` も同じ）。`SystemTimeError` は `std.error.Error` に `?` で変換できる。
8. `std.thread.sleep(d)` は現在のスレッドを少なくとも `d` だけ止める。`std.thread.sleep_until(t)`（`t: time.Instant`）は時刻 t まで止める（過ぎていればすぐ戻る）。`CancelToken.sleep(d)`・`Command.timeout(d)` も `Duration` を受け取る（ミリ秒に切り上げる）。ミリ秒・ナノ秒を受け取る従来の関数（`sleep_ms`・`elapsed_ms` など）も使える。

```tsurugi
use std.time.{Duration, Instant, SystemTime, UNIX_EPOCH}
fn main() {
    let d = Duration.from_millis(1500)
    assert(d.as_secs() == 1 && d.subsec_millis() == 500 && d * 2 == Duration.from_secs(3))
    assert(format("{:?} {:.2?} {:?}", d, Duration.from_micros(1234), Duration.from_nanos(7)) == "1.5s 1.23ms 7ns")
    let start = Instant.now()
    std.thread.sleep(Duration.from_millis(5))
    assert(start.elapsed() >= Duration.from_millis(5))
    let since = SystemTime.now().duration_since(UNIX_EPOCH).unwrap()
    assert(since.as_secs() > 0)
}
```

> **[v0.1 実装]** インタプリタ（`tsr run --interp`）の `sleep` は実際には待たず、単調時計（`Instant`）だけを眠った時間だけ進める。`sleep` の後の `elapsed()` は眠った時間以上になる。

### 13.9.3 パス（std.path）

**条項 13.9.3**：
1. `Path` は借用したパスで、`str` だけを包む unsized の構造体（§4.9）である。`&Path` は `&str` と同じ形をしている。`Path.new(s)` は文字列を複製せずにパスとして見る（返す `&Path` は `s` を借用する）。`PathBuf` は所有するパスで、`Deref[Target = Path]` により `Path` のメソッドが使える。区切りは `/`（`MAIN_SEPARATOR`）で、パスは UTF-8 の文字列として扱う。
2. 構成要素（`components()`、`Component` の `RootDir`・`CurDir`・`ParentDir`・`Normal(&str)`）への分け方：先頭の `/` はルート、空の要素（`a//b`・末尾の `/`）と途中・末尾の `.` は捨てる、相対パスの先頭の `.` だけを `CurDir` として残す。`..` は畳まない（`a/../b` のまま）。`iter()` は構成要素を文字列で返す（ルートは `"/"`）。どちらも末尾から取り出せる。
3. 比較（`Eq`・`Ord`）とハッシュは構成要素の並びで行う：`a//b/` と `a/b` と `a/./b` は等しい。`HashMap[PathBuf, V]` は `&Path` で引ける（`Borrow[Path]`）。
4. `parent()` は最後の構成要素を除いたパス（ルートだけ・空なら `None`、`"rel"` なら `Some("")`）。`file_name()` は最後の構成要素が名前ならそれ。`file_stem()`・`extension()` はファイル名を最後の `.` で分ける（`.bashrc` は全体が語幹で拡張子なし）。`ancestors()` は自分・親・親の親…を返す。
5. `join(p)`・`push(p)` は `p` が絶対パスなら置き換え、そうでなければ必要なら `/` を挟んで後ろに足す。`pop()` は親に縮め、親がなければ `false`。`set_file_name`・`set_extension`（空なら拡張子を除く）・`with_file_name`・`with_extension`。
6. `starts_with(base)`・`ends_with(child)` は構成要素の単位で比べる（`/a/bc` は `/a/b` で始まらない）。`strip_prefix(base)` は残りを `Ok(&Path)`、始まらなければ `Err(StripPrefixError)` で返す。
7. `display()` は `{}` で表示できる値を返す。`Debug` は引用符つきの文字列。`exists()`・`is_file()`・`is_dir()` はファイルシステムを調べる。
8. `AsRef[Path]` を実装するのは `Path`・`PathBuf`・`str`・`String` で、参照 `&T`・`&mut T` も `T` が実装すれば実装する（§13.10b）。`std.fs` の関数と `join`・`push` はこれを受け取る。

```tsurugi
use std.path.{Path, PathBuf}
fn main() {
    let p = Path.new("/usr/lib/libz.so.1")
    assert(p.extension() == Some("1") && p.parent().unwrap() == Path.new("/usr/lib"))
    let mut b = PathBuf.from("src")
    b.push("main.tsr")
    b.set_extension("txt")
    assert(b.as_path() == Path.new("src/main.txt") && b.starts_with("src"))
    assert(Path.new("a//b/") == Path.new("a/b"))
}
```

### 13.9.4 ファイルシステムと環境（std.fs・std.env）

**条項 13.9.4**：
1. `std.fs.metadata(path)` はパスの情報 `Metadata` を返す。シンボリックリンクはたどった先を調べ、`symlink_metadata(path)` はリンクそのものを調べる。パスがなければ `Err(IoError)`。`Metadata` は `Copy` で、呼んだ時点の値を持つ：`is_file()`・`is_dir()`・`is_symlink()`・`file_type()`（`FileType`。`is_file`・`is_dir`・`is_symlink`）・`len()`（バイト数、`u64`）・`modified()`（`SystemTime`、§13.9.2）・`readonly()`（Unix では書込みの許可の bit がどれも立っていない、Windows では読み取り専用の属性）。フィールドは公開しない（E1020）。
2. `create_dir(path)` はディレクトリを1つだけ作る。親がない・すでにあるときは `Err`（途中も作るのは `create_dir_all`）。`remove_dir(path)` は空のディレクトリだけを消し、中身があれば `Err`（中身ごと消すのは `remove_dir_all`）。
3. `copy(from, to)` はファイルの内容と許可を写し、写したバイト数を `Result[u64, io.Error]` で返す。`to` があれば上書きする。`from` がディレクトリ・存在しないときは `Err`。
4. `std.env.set_current_dir(path)` は作業ディレクトリを変える。以後の相対パスはそこから解釈する。プロセス全体に効く（すべてのスレッドに見える）。ディレクトリでなければ `Err`。`std.env.current_dir()` は `std.fs.current_dir()` と同じ。
5. `std.env.set_var(name, value)` は環境変数を設定し（あれば置き換える）、`remove_var(name)` は消す（なければ何もしない）。以後の `var`・`vars` と、以後に起動する子プロセスに見える。環境はプロセスで1つの共有された値で、C のライブラリも同時に読むことがあるため、どちらも `unsafe fn` である（`unsafe` の外で呼ぶと E5001）。呼び手は、他のスレッドが同時に環境変数を読み書きしていないことを保証する（スレッドを起動する前に呼ぶのが安全）。名前が空・`=` を含む、または名前・値が NUL を含むとパニックする。
5a. `std.env.var(name)` は値が正しい UTF-8 でなければ `None` を返す。`var_os(name)` は正しくない部分を置き換え文字（U+FFFD）にした `String` を返す（`OsString` は持たない）。
6. `OpenOptions` はファイルの開き方を指定する。`OpenOptions.new()`（`File.options()`）は何も許さず、メソッドで `read`・`write`・`append`・`truncate`・`create`・`create_new` を指定してから `open(path)` で開く。メソッドは `&mut OpenOptions` を返し、続けて書ける。
    - `append(true)` は書けるようにし、`io.Write` の書込みをいつもファイルの終わりに足す（`write_at` は指定した位置に書く）。`truncate(true)` は開くときに中身を空にする。`create(true)` はなければ作り、`create_new(true)` は必ず新しく作る（すでにあれば `AlreadyExists`。`create`・`truncate` より優先する）。新しく作るファイルの許可は POSIX で `0644`。
    - 組合せが正しくなければ `InvalidInput`：`read`・`write`・`append` のどれもない、`write`・`append` なしの `create`・`create_new`・`truncate`、`append` と `truncate` の併用。
    - `File.create_new(path)` は `create_new` で読み書き用に開く。`File.set_len(n)` は長さを変える（短くすれば切り詰め、長くすれば 0 で埋める。位置は変えない）。
7. `std.io.Seek` は読み書きする位置を動かすトレイトで、`seek(SeekFrom) -> Result[u64, io.Error]` は新しい位置（先頭からのバイト数）を返す。`SeekFrom.Start(u64)` は先頭から、`End(i64)`・`Current(i64)` は終わり・今の位置から数える。負の位置・溢れになるなら `InvalidInput`。終わりより先に動かしてもよく、そこに書けば間は 0 で埋まる。
    - 既定のメソッドは `rewind()`・`stream_position()`・`stream_len()`（位置を元に戻す）・`seek_relative(n)`。`File`・`BufReader[R]`（`R: Read + Seek`。バッファを捨て、`Current` はバッファに残っていた分を差し引いた位置を基準にする）・`BufWriter[W]`（`W: Write + Seek`。残りを書いてから動かす）・`&mut S` が実装する。
    - `File` には固有のメソッド `stream_position(&self) -> u64`（失敗しない）もあり、メソッドの探索では固有のものが先に選ばれる（§5.7.2）。`Result` を返す `Seek` のものは `Seek.stream_position(&mut f)` で呼ぶ。総称の関数の中では `Seek` のものになる。
8. `std.fs.canonicalize(path)` は正規の絶対パスを `PathBuf` で返す：作業ディレクトリを基準にし、`.`・`..`・シンボリックリンクを解く。パスがなければ `NotFound`。Windows では `\\?\` の接頭辞を外し、区切りを `/` にする（`current_dir` と揃える）。
9. **許可**：`Metadata.permissions()` は `Permissions`（`Copy`・`Eq`・`Debug`）を返す。`Permissions` は Unix の許可の bit を持ち、`mode()`・`set_mode(m)`・`Permissions.from_mode(m)`（`0o7777` の範囲に切り詰める）、`readonly()`（書込みの bit がどれも立っていない）・`set_readonly(b)`（true なら書込みの bit をすべて落とし、false ならすべて立てる。Rust と同じく、その他の利用者も書けるようになる）を持つ。`std.fs.set_permissions(path, perm)` は許可を設定する（`chmod`。シンボリックリンクはたどる）。パスがなければ `NotFound`。Windows では属性から作り（読み取り専用なら `0o444`、そうでなければ `0o666`、ディレクトリは実行の bit も立てる）、設定するときは書込みの bit だけを読み取り専用の属性に写す。
10. **リンク**：`symlink(original, link)` はシンボリックリンク link を作り、original を書いたまま記録する（相対パスなら link のあるディレクトリから見た位置。original がなくてもよい）。`hard_link(original, link)` はハードリンクを作る（ディレクトリには作れない）。どちらも link がすでにあれば `AlreadyExists`、original・親がなければ `NotFound`。`read_link(path)` はシンボリックリンクが記録している行き先を、たどらずに `PathBuf` で返す。リンクでなければ `InvalidInput`、なければ `NotFound`。Windows では `symlink` は original がディレクトリならディレクトリへのリンクにし（開発者モードでなければ管理者の権限が要る）、`read_link` は v0.1 では対応しない（誤りを返す）。


```tsurugi
use std.fs
fn main() {
    let _ = fs.remove_dir_all("spec_meta.d")
    fs.create_dir("spec_meta.d").unwrap()
    fs.write("spec_meta.d/a.txt", "hello").unwrap()
    assert(fs.copy("spec_meta.d/a.txt", "spec_meta.d/b.txt").unwrap() == 5)
    let m = fs.metadata("spec_meta.d/b.txt").unwrap()
    assert(m.is_file() && m.len() == 5)
    assert(fs.remove_dir("spec_meta.d").is_err())
    fs.remove_dir_all("spec_meta.d").unwrap()
    unsafe { std.env.set_var("SPEC_META", "1") }
    assert(std.env.var("SPEC_META") == Some(String.from("1")))
}
```

> **[v0.1 実装]** ランタイムの関数 `tsr_path_meta`・`tsr_create_dir`・`tsr_remove_dir`・`tsr_copy_file`・`tsr_chdir`・`tsr_setenv`・`tsr_unsetenv` が POSIX（`stat`・`lstat`・`mkdir`・`rmdir`・`chdir`・`setenv`）と Windows（`GetFileAttributesExW`・`CopyFileW`・`SetCurrentDirectoryW`・`SetEnvironmentVariableW`）で実装する。MIR インタプリタはファイルの関数を扱わない（環境変数の設定・削除は扱う）。誤りの種類はランタイムの関数 `tsr_last_os_error()`（`(OS の番号 << 8) | 種類`）で得る。POSIX は `errno`、Windows は `GetLastError()` を対応づける。Kura のファイルの層は誤りの種類を持たないので `Other` を返し、std はパスがなければ `NotFound` に読み替える（OS の番号は `None`）。Kura のメモリ上のファイルシステムは時刻と許可を持たないので、`modified()` は `UNIX_EPOCH`、`readonly()` は `false` になる。 `OpenOptions` はランタイムの関数 `tsr_file_open_ex(path, flags)`（POSIX の `open` のフラグ・Windows の `CreateFileW` の作成方法に対応づける）、`set_len` は `tsr_file_set_len`（`ftruncate`・`SetFileInformationByHandle`）、`canonicalize` は `tsr_realpath`（`realpath`・`GetFinalPathNameByHandleW`）で実装する。追記は std が書くたびに位置を長さに合わせて行う（`O_APPEND` は使わない）。Kura のファイルの層にはシンボリックリンクがないので、`canonicalize` は `.`・`..` を解いて、あるものだけを返す。

### 13.9.5 子プロセスの標準入出力（std.process）

**条項 13.9.5**：
1. `Command.stdin(s)`・`stdout(s)`・`stderr(s)` は子の標準入力・標準出力・標準エラー出力を指定する。`Stdio.inherit()`（親と同じもの。`spawn` の既定）、`Stdio.null()`（入力は空、出力は捨てる）、`Stdio.piped()`（親とのパイプ）を渡す。`stdin` は `S: Into[Stdio]` を受け取り、バイト列（`b"text"`・`&[]u8`・`Vec[u8]`）を渡すとそれを入力にする。ほかの子の `ChildStdout`・`ChildStderr` を渡すと、その出力をこの子の入力につなぐ（パイプライン）。`stdout`・`stderr` は `Stdio` だけを受け取る（バイト列は E2001）。`&str` は `Into[Stdio]` を実装しない（E2020。`as_bytes()` で渡す）。
2. `spawn()` は作業ディレクトリ・環境変数・標準入出力の指定を使って起動し、待たずに `Child` を返す。プログラムが見つからない・実行できない・作業ディレクトリに移れないときは `Err(io.Error)`（種類は OS の誤りから決まる。見つからなければ `NotFound`。引数・環境変数に NUL があれば `InvalidInput`）。`piped()` にしたものは `Child` の公開フィールド `stdin: Option[ChildStdin]`・`stdout: Option[ChildStdout]`・`stderr: Option[ChildStderr]` に入り、ほかは `None`。バイト列の入力は std が書いて閉じる（4 KiB を超えれば別のスレッドで書き、`wait` がそのスレッドを待つ。`Child.stdin` は `None`）。
3. `ChildStdin` は `io.Write`、`ChildStdout`・`ChildStderr` は `io.Read` を実装し（§13.9.1。`BufReader` で包んで行ごとに読める）、`Send` なのでほかのスレッドへ渡せる。drop で閉じる。子が終わった後の書込みは `Err` になる（プロセスはシグナルで終わらない）。
4. `wait()` は標準入力のパイプを先に閉じてから終了を待つ。`wait_with_output(self)` は標準入力のパイプを閉じ、標準出力・標準エラー出力のパイプを終わりまで読んでから終了を待ち、`Result[Output, io.Error]` を返す（両方がパイプなら、標準エラー出力は別のスレッドで並行して読むので、どちらかが詰まって止まることはない）。パイプにしなかった出力は空。`Child` は移動する（その後は使えない、E3001）。
5. `output()`・`start()` は今までどおり、標準出力・標準エラー出力を常に集め、標準入力はバイト列を指定したときだけ渡す（`Stdio` の指定は空の入力として扱う）。時間の上限・資源の上限（§13.9 の表）はこの2つだけが使う。
6. `status()` は標準入出力を受け継いで（`Stdio` の指定があればそれを使って）起動し、終わるまで待って `Result[ExitStatus, io.Error]` を返す。`ExitStatus` は `Code(i32)`・`Signal(i32)` で、`success()`、`code()`（シグナルで終わったなら `None`）、`signal()`、`Display`（`exit status: 3`・`signal: 9`）を持つ。

```tsurugi
use std.process.{Command, Stdio}
use std.io.{Read, Write}
fn main() {
    let mut c = Command.new("cat").stdin(Stdio.piped()).stdout(Stdio.piped()).spawn().unwrap()
    let mut w = c.stdin.take().unwrap()
    w.write_all(b"ping").unwrap()
    std.mem.drop(w)
    let o = c.wait_with_output().unwrap()
    assert(o.status == 0 && o.stdout.as_slice() == b"ping".as_slice())
}
```

> **[v1.97 実装]** ランタイムの関数 `tsr_spawn_stdio` が、POSIX では fork・dup2・execvp（exec の失敗は CLOEXEC のパイプで親に伝える）、Windows では `CreatePipe`・`CreateProcessW`（`STARTF_USESTDHANDLES`）で起動し、パイプは `tsr_pipe_read`・`tsr_pipe_write`・`tsr_pipe_close` で読み書きする。MIR インタプリタは処理系の `std::process` で同じことを行う（スレッドは協調的なので、パイプを読んで待つ間にほかのスレッドは動かない）。Kura では子プロセスを起動できない（`spawn` は `Err`）。

### 13.9.6 ネットワーク（std.net）

**条項 13.9.6**：
1. `Ipv4Addr`・`Ipv6Addr`・`IpAddr`（`V4`・`V6`）・`SocketAddr` は `Copy`・`Eq`・`Ord`・`Hash` の値で、`parse`（`FromStr`、誤りは `AddrParseError`）と `Display` を持つ。IPv4 は "a.b.c.d"（各部分は 0〜255 の 10 進で、先頭の 0 は許さない）、IPv6 は ":" で区切った 16 進（"::" で 0 の並びを省いてよく、末尾を IPv4 の形で書いてよい）。IPv6 の表示は RFC 5952 の形（小文字、最も長い 2 つ以上の 0 の並びを "::"、`::ffff:a.b.c.d` は IPv4 の形）。`SocketAddr` は "a.b.c.d:port" か "[IPv6]:port"（"[IPv6%scope]:port" も可）。`Ipv4Addr` と `Ipv6Addr` は別の型で、混ぜれば E2001（`IpAddr` にするには `into()` か `IpAddr.V4`・`V6`）。
2. アドレスを受け取る関数（`TcpStream.connect`・`TcpListener.bind`・`UdpSocket.bind`・`send_to`・`connect`）は `A: ToSocketAddrs` を受け取る。`ToSocketAddrs` は `SocketAddr`、`(IpAddr, u16)`・`(Ipv4Addr, u16)`・`(Ipv6Addr, u16)`、`(&str, u16)`・`(String, u16)`（名前を引く）、`&str`・`String`（"名前:port" か "IP:port"）、`&[]SocketAddr`、それらへの参照が実装する（整数などは E2020）。名前が見つからなければ `ErrorKind.NotFound`、":port" がなければ `InvalidInput`。名前が複数のアドレスになれば順に試し、最初に成功したものを使う（すべて失敗すれば最後の誤り）。
3. `TcpStream` は接続で、`io.Read`・`io.Write` を実装し（§13.9.1）、`Send` なのでほかのスレッドへ移せる（移した後は使えない、E3001）。`peer_addr`・`local_addr`・`shutdown(Shutdown.Read/Write/Both)`（`Write` を閉じると、相手は入力の終わりを読む）・`try_clone`（同じ接続を指す別の値。ほかのスレッドで読み、こちらで書く）・`peek`・`set_nodelay`・`set_ttl` を持ち、drop で閉じる。`connect_timeout(&addr, d)` は d までに接続できなければ `TimedOut`。
4. `TcpListener.bind(addr)` は待ち始める（ポート 0 なら OS が空いているポートを選び、`local_addr` で分かる。使われているアドレスは `AddrInUse`）。`accept()` は次の接続を待って `(TcpStream, SocketAddr)` を返す。`incoming()` は接続を順に返す終わらない反復子で、リスナーを借りる（使う間はリスナーを動かせない、E3006）。
5. `UdpSocket` はデータグラムのソケットで、`io.Read`・`io.Write` は実装しない（E2036）。`send_to(buf, addr)`・`recv_from(buf)`（`(バイト数, 送り手)`。buf に入らない部分は捨てられる）・`peek_from`、`connect(addr)` で相手を決めた後の `send`・`recv`・`peek`、`set_broadcast`・`set_ttl` を持つ。
6. ソケットはブロックする。`set_read_timeout`・`set_write_timeout`（`TcpStream`・`UdpSocket`）に `Some(d)` を渡すと、d を過ぎた読み書きは `TimedOut`（`None` は上限なし、0 の時間は `InvalidInput`。上限はミリ秒に切り上げ、読み返す値は OS が丸めたもの）。相手が閉じた接続への書込みは `BrokenPipe` か `ConnectionReset` で、プロセスはシグナルで終わらない。接続を拒まれれば `ConnectionRefused`。
7. ソケットは子プロセスに受け継がれない。

```tsurugi
use std.net.{TcpListener, TcpStream, Shutdown}
use std.io.{Read, Write}
fn main() {
    let l = TcpListener.bind("127.0.0.1:0").unwrap()
    let mut c = TcpStream.connect(l.local_addr().unwrap()).unwrap()
    let (mut s, _) = l.accept().unwrap()
    c.write_all(b"ping").unwrap()
    c.shutdown(Shutdown.Write).unwrap()
    let mut got = String.new()
    s.read_to_string(&mut got).unwrap()
    assert(got == "ping")
}
```

> **[v1.98 実装]** ランタイムの関数 `tsr_net_*` が、POSIX では BSD ソケット（`SOCK_CLOEXEC`、`MSG_NOSIGNAL`、接続の時間切れは非ブロックの connect と poll、名前は getaddrinfo）、Windows では Winsock（`ws2_32` をリンクする。`WSA_FLAG_NO_HANDLE_INHERIT`、時間切れは select）で動く。アドレスは 32 バイトの形で std とやり取りする。MIR インタプリタは処理系の `std::net` で同じことを行う（スレッドは協調的なので、別のスレッドのサーバーと通信する使い方は止まる。1 つのスレッドでの接続と受付・UDP は動く）。Kura では Kura のソケット層（`kura_rt` の `socket`・`connect` など）の上で動き、誤りの種類は `Other` だけ、時間の上限・`set_nodelay` などの設定は受け付けるが使わず（読むと 0）、`try_clone`・`peek` は `Err`。

## 13.10 エラー型

`std.error.Error` はメッセージを持つ汎用のエラー型で、`&str`・`String`・`ParseIntError`・`io.Error`（`fs.IoError`）などから `From` で変換できる。`Result.context` の結果の型である（§9.4）。`Error.from_display(e)` は `Display` を実装する任意の値を、その表示をメッセージとする `Error` にする（`r.map_err(Error.from_display)`）。`?` は `From` の実装がなければこれで変換する（§9.2）。

## 13.10a 実行時の型の識別（std.any）

`std.any` は、具体的な型を忘れた値（トレイトオブジェクト）から元の型を取り出す手段を与える（core 層）。

```tsurugi
use std.any.{Any, TypeId}

struct Point { x: i32, y: i32 }

fn describe(v: &dyn Any) -> String {
    if let Some(n) = v.downcast_ref[i32]() {
        format("i32 {}", n)
    } else if let Some(p) = v.downcast_ref[Point]() {
        format("Point {} {}", p.x, p.y)
    } else {
        String.from("unknown")
    }
}

fn main() {
    let mut items: Vec[Box[dyn Any]] = Vec.new()
    items.push(Box.new(5i32))
    items.push(Box.new(Point { x: 1, y: 2 }))
    items.push(Box.new("text"))
    for it in items.iter() {
        println("{}", describe(&**it))
    }
    let b: Box[dyn Any] = Box.new(String.from("s"))
    match b.downcast[String]() {
        Ok(s) => println("{}", *s)
        Err(_) => println("not a String")
    }
    assert(TypeId.of[i32]() != TypeId.of[u32]())
}
```

**条項 13.10a.1（TypeId）**：`TypeId.of[T]()` は型 `T` の識別子を返す。同じプログラムの中では、型が同じなら等しく、違えば等しくない。比較・順序・ハッシュ（`Eq`・`Ord`・`Hash`）を持ち、`HashMap` のキーにできる。値は単相化した型（ライフタイムを消去したもの）から決まり、ビルドをまたいで同じとは限らない。名前が同じでも別の項目として定義された型は別の識別子を持つ。組込み関数 `std.intrinsics.type_id[T]()` が 128 ビットの値を返し、コンパイル時評価（第10章）でも使える。

**条項 13.10a.2（Any）**：`trait Any { fn type_id(&self) -> TypeId }` は `impl[T: 'static] Any for T` によって、参照を含まない（または `'static` の参照だけを含む）すべての型が実装する。`'static` を要求するのは、`&'a i32` と `&'static i32` がライフタイムの消去後に同じ識別子になり、ダウンキャストで短い参照を長い参照として取り出せてしまうためである。

1. `&'a i32` などの短い参照を `&dyn Any`・`Box[dyn Any]` に型強制する、または `T: Any` を要求する関数に渡すと誤りとする（§7.12.3）。局所変数への参照なら E3003、引数から借りた参照なら E3020、呼出し元の型引数に `'static` の境界がなければ E3022。
2. `dyn Any` の固有メソッド `is[T]()`・`downcast_ref[T]()`・`downcast_mut[T]()` は、中身の型が `T` のときだけ `true`・`Some(&T)`・`Some(&mut T)` を返す。`Box[dyn Any]` の `downcast[T]()` は、中身が `T` なら `Ok(Box[T])`、そうでなければ元の箱を `Err` で返す。`dyn Any + Send` にも同じメソッドがあり、スレッドから値を受け渡すときに使える。
3. `Box[dyn Any]` 自身も `Any` を実装するので、`b.type_id()` は箱の型の識別子になる。中身の識別子は `(*b).type_id()` で得る（`is`・`downcast_ref` は自動参照外しで中身に対して呼ばれる）。
4. `type_name[T]()`・`type_name_of_val(&x)` は診断用の型の名前を返す。書式は規範ではない。

## 13.10b 変換（std.convert）

```tsurugi
trait From[T] { fn from(value: T) -> Self }
trait Into[T] { fn into(self) -> T }
trait TryFrom[T] { type Error; fn try_from(value: T) -> Result[Self, Self.Error] }
trait TryInto[T] { type Error; fn try_into(self) -> Result[T, Self.Error] }
```

**条項 13.10b**：
1. `From` を実装すれば `Into` も使える（`impl[T, U: From[T]] Into[U] for T`）。ふつうは `From` を実装する。`Into` を直接実装してもよいが、同じ組の `From` も実装すると実装が重なりエラー（E2052）。`x.into()` の変換先は期待される型から決める（`let m: M = 5.into()`）。
2. どの型も自分自身から変換できる（`impl[T] From[T] for T`）。`T: Into[U]` を境界にした関数に `U` そのものも渡せる。
3. 値を包む変換：`Box[T]`・`Option[T]` は `From[T]`（`Box.new(v)`・`Some(v)`）。
3a. コレクション・文字列の変換（v1.170）：`Vec[T]` は `From[&[]T]`・`From[&mut []T]`・`From[&[N]T]`（`T: Clone`、要素を複製する）、`From[VecDeque[T]]`（先頭から順に）、`From[BinaryHeap[T]]`（ヒープの中の並びのまま。整列はしない）。`Vec[u8]` は `From[&str]`・`From[String]`（UTF-8 のバイト列）。`String` は `From[char]`（1文字の文字列）・`From[&String]`（複製）・`From[&mut str]`。
4. 数値・文字の変換は、情報を失わないものだけを `From` で与える（失いうるものは `as`、§5.9）。
   - 整数の拡大：符号なし `uN` → `uM`・`iM`（M > N）、符号付き `iN` → `iM`（M > N）。`usize` は `u8`・`u16` から、`isize` は `u8`・`i8`・`i16` から。
   - 浮動小数点数へ：`i8`・`i16`・`u8`・`u16` → `f32`、それに `i32`・`u32`・`f32` を加えたもの → `f64`。
   - `bool` → 各整数型（`true` は 1）。`char` → `u32`・`u64`・`u128`（スカラー値）。`u8` → `char`。
5. ほかに標準ライブラリが与える `From`：`&str` → `String`、`[N]T` → `Vec[T]`、`Vec` → 各コレクション（§13.6）、エラー型（§13.10）。
6. **失敗しうる変換** `TryFrom`・`TryInto`（プレリュードにある）。`T: TryFrom[U]` なら `U: TryInto[T]`（`impl[T, U: TryFrom[T]] TryInto[U] for T`、誤りの型は `U.Error`）。`From` があれば `TryFrom` も使え、誤りの型は値を持たない `std.convert.Infallible`（決して失敗しない。`match e {}` で場合分けを終えられる）。そのため `From` を実装した組に `TryFrom` も実装すると重なりエラー（E2052）。標準の実装：
   - 整数どうしで `From` のない組（縮小・符号の変わる変換。`usize`・`isize` は 64 ビットとして扱う）：値が変換先の範囲に入らなければ `TryFromIntError`。
   - `u32` → `char`（サロゲート・範囲外は `CharTryFromError`）、`char` → `u8`・`u16`（`TryFromCharError`）。
   - `&[]T` → `[N]T`（`T: Copy`）・`&[N]T`、`&mut []T` → `&mut [N]T`（長さが違えば `TryFromSliceError`）、`Vec[T]` → `[N]T`（長さが違えば元の `Vec` を `Err` で返す）。
   - 誤りの型はどれも `Debug`・`Display`・`Clone`・`Copy`・`Eq` を実装し、`?` で `std.error.Error` に変換できる（§9.2）。
7. `AsRef[T]`（`fn as_ref(&self) -> &T`、プレリュードにある）は安価な参照の変換である。標準の実装：`str`・`String` → `str`・`[]u8`、`[]T`・`Vec[T]` → `[]T`、`Path`・`PathBuf`・`str`・`String` → `Path`（§13.9.3）、`Path`・`PathBuf` → `str`、`Box[T]`・`Rc[T]`・`Arc[T]` → `T`（v1.161。`Box[dyn Trait]` から `&dyn Trait` を得られる）。`T: AsRef[U]` なら `&T`・`&mut T` も `AsRef[U]` を実装する。
7a. `AsMut[T]`（`fn as_mut(&mut self) -> &mut T`、プレリュードにある。v1.166）は `AsRef` の可変版である。標準の実装：`str`・`String` → `str`、`[]T`・`[N]T`・`Vec[T]` → `[]T`、`Vec[T]` → `Vec[T]`、`Box[T]` → `T`。`T: AsMut[U]` なら `&mut T` も `AsMut[U]` を実装する。`Rc`・`Arc` は中身を共有するので実装しない。型が同じ名前のメソッドを持てばそちらが先に選ばれる（`Option.as_mut` は `Option[&mut T]` を返す。§5.7）。

```tsurugi
struct Meters { v: f64 }
impl From[f64] for Meters { fn from(v: f64) -> Meters { Meters { v } } }
fn total[T: Into[f64]](a: T, b: T) -> f64 { a.into() + b.into() }
fn main() {
    let m: Meters = 2.5.into()
    let w: i64 = 7i32.into()
    assert(m.v == 2.5 && w == 7 && total(1u8, 2u8) == 3.0)
    let b: Box[i32] = 3.into()
    let o: Option[String] = String.from("x").into()
    assert(*b == 3 && o.is_some())
    let small: Result[u8, std.convert.TryFromIntError] = 300i32.try_into()
    let c = char.try_from(0x41u32).unwrap()
    let pair: [2]i32 = (&[7, 8][..]).try_into().unwrap()
    assert(small.is_err() && c == 'A' && pair[1] == 8)
}
```

## 13.10c 借用か所有か（std.borrow.Cow・ToOwned）

```tsurugi
use std.borrow.Cow
fn escape['a](s: &'a str) -> Cow['a, str] {
    if !s.contains("<") { return Cow.Borrowed(s) }
    Cow.Owned(s.replace("<", "&lt;"))
}
fn main() {
    assert(escape("plain").is_borrowed())
    let e = escape("a<b")
    assert(e.is_owned() && e.len() == 6)
}
```

**条項 13.10c**：
1. トレイト `ToOwned`（関連型 `Owned: Borrow[Self]`、`fn to_owned(&self) -> Self.Owned`）は借用した形から所有する値を作る。`str` → `String`、`[]T` → `Vec[T]`（`T: Clone`）、`Clone` を実装するすべての型 `T` → `T`。
2. `Cow['a, B: ToOwned]` は `Borrowed(&'a B)` か `Owned(B.Owned)` である。`Deref[Target = B]` で中身を読め、`is_borrowed`・`is_owned`・`into_owned`（借用していれば写しを作る）・`to_mut`（借用していれば先に写しを作って `Owned` に切り替え、所有する値への `&mut` を返す）を持つ。`Clone`・`Eq`・`Debug`・`Display` は中身に従う。
3. `From` の実装：`&'a str`・`String` → `Cow['a, str]`、`&'a []T`・`Vec[T]` → `Cow['a, []T]`、`Cow[str]` → `String`。`Borrowed` の参照は借用元より長く生きられない（E3003）。

## 13.11 互換性

標準ライブラリの公開 API は edition の中で後方互換を保つ。項目の追加は互換な変更、既存の項目のシグネチャの変更と削除は非互換な変更である。
