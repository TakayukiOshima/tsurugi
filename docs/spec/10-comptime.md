# 第10章　コンパイル時評価

Tsurugi はマクロを持たない（L-S-05）。コンパイル時の計算とコードの汎用化は、通常の Tsurugi のコードをコンパイル時に実行する **comptime** と、ジェネリクス・`@derive` で行う（L-T-07）。

## 10.1 コンパイル時に評価される場所

| 構文 | 意味 |
|---|---|
| `const X: T = 式` | 定数。右辺を常にコンパイル時に評価する |
| `comptime { … }` | 式の位置に書けるブロック。コンパイル時に実行し、結果を定数として埋め込む |
| `fn f[comptime N: usize](…)` | 値引数。呼出し側の実引数をコンパイル時に評価する |
| `[式]T` の長さ・`[v; 式]` の個数 | 配列の長さはコンパイル時定数（E4005）。関連定数 `T.N` も書ける（§8.4.1） |
| `std.meta.type_info[T]()`・`size_of[T]()` など | 型の情報。コンパイル時に確定する |

```tsurugi
const N: usize = 6
const FACTS: [6]u64 = comptime { facts() }

fn facts() -> [6]u64 {
    let mut a = [1u64; 6]
    let mut i = 1usize
    while i < N {
        a[i] = a[i - 1] * (i as u64 + 1)
        i += 1
    }
    a
}
fn fib(n: u32) -> u32 { if n < 2 { n } else { fib(n - 1) + fib(n - 2) } }

fn main() {
    assert(FACTS[5] == 720)
    assert(comptime { fib(20) } == 6765)
}
```

## 10.2 評価の意味

**条項 10.2**：
1. コンパイル時の評価は、同じコードを実行時に実行した場合と同じ結果になる（整数のオーバーフロー・範囲検査・浮動小数点の演算を含む）。ただし §10.3 の制限に違反する操作はできない。
2. 評価はコンパイラに組み込まれた MIR インタプリタで行う。普通の関数（`comptime` 用に特別に書いたものでない関数）をそのまま呼べる。標準ライブラリの `Vec`・`String`・`HashMap` なども使える。
3. 評価の結果は決定的である。同じプログラムは常に同じ定数を生成する。
4. パニック・制限の超過・未定義動作の検出は、コンパイルエラー（E4004）になる。メッセージには評価中の位置と内容が含まれる。
5. 定数は使われる位置ごとに値として埋め込まれる。同じ `const` を2か所で使っても、2つの値は別のものである。
6. `std.intrinsics.is_comptime()` は、コンパイル時の評価中なら `true`、実行時なら `false` を返す。

## 10.3 サンドボックス

**条項 10.3**：コンパイル時の評価には次の制限がある。

| 制限 | 違反したとき |
|---|---|
| 入出力（標準入出力・ファイル・ネットワーク・環境変数・時刻・プロセス）を行えない | E4002 |
| 利用者のコードの `unsafe` ブロック・`unsafe fn` を実行できない | E4003 |
| 実行時の局所変数（`comptime` ブロックの外の `let`）を参照できない | E4001 |
| `comptime` ブロックの中で `return` を使えない | E4006 |
| 命令数の上限：評価1回あたり 1億（既定） | E4004 |
| メモリの上限：評価1回あたり 512 MiB（既定） | E4004 |
| 呼出しの深さの上限：1024（既定） | E4004 |

1. 上限はマニフェストの `[comptime]` 節の `max_steps`・`max_memory`（バイト）・`max_depth` で変更できる。環境変数 `TSR_COMPTIME_MAX_STEPS` は `max_steps` より優先する。
2. 命令数の上限を超えたときは、無限ループの可能性を示し、`max_steps` の変更方法を案内する。

> **[v0.1 実装]** 標準ライブラリの中の監査済みの `unsafe`（`Vec` のメモリ管理など）は実行できる。これにより `Vec`・`String` をコンパイル時に使える。外部関数は、メモリ確保（`malloc`・`realloc`・`free`）と浮動小数点の書式化だけを実行できる。

```tsurugi
// error: E4001
fn main() {
    let a = 5
    let b = comptime { a + 1 }
}
```

## 10.4 定数にできる値

コンパイル時の評価の結果は、実行時のプログラムに埋め込める値でなければならない。

1. 埋め込めるのは、整数・浮動小数点・`bool`・`char`・`()`、それらからなる配列・タプル・構造体・列挙型、`&'static str`、静的なデータを指す `&'static` 参照（`type_info` の結果など）である。
2. ヒープ（`Vec`・`String`・`Box`）や評価中の局所変数を指す値は、評価の外に持ち出せない。そのような値はコンパイル時の計算の途中でだけ使い、結果は配列などに変換して返す。

## 10.5 値引数（comptime 引数）

```tsurugi
fn sum[comptime N: usize](a: [N]i32) -> i32 {
    let mut s = 0
    for i in 0..N { s += a[i] }
    s
}
fn main() {
    assert(sum([1, 2, 3]) == 6)       // N = 3 は配列の型から推論する
    assert(sum[2]([5, 6]) == 11)      // 明示もできる
}
```
1. 値引数は、ジェネリクスの型引数と同じく単相化される。異なる値ごとに別のコードが生成される。
2. 実引数はリテラル・`const`・他の値引数、およびそれらの式（`{ N + 1 }` のようにブロックで囲む）である。

## 10.6 型の情報（リフレクション）

`std.meta.type_info[T]()` は、型 `T` の情報を `std.meta.TypeInfo` として返す。結果はコンパイル時に確定し、実行時のコストはない。

| フィールド | 内容 |
|---|---|
| `name: &'static str` | 型の名前（`std.intrinsics.type_name[T]()` と同じ） |
| `kind: TypeKind` | `Int` `Float` `Bool` `Char` `Str` `Struct` `Enum` `Tuple` `Array` `Slice` `Ref` `Ptr` `Fn` `Unit` `Never` `Other` |
| `size`、`align` | 大きさと整列（バイト） |
| `fields: &'static []FieldInfo` | 構造体・タプルのフィールド（`name`・`type_name`・`offset`・`size`） |
| `variants: &'static []&'static str` | 列挙型のバリアント名 |

メソッド：`field_count()`、`has_field(name)`。

```tsurugi
struct Config { port: u16, host: String, debug: bool }
fn main() {
    let ti = std.meta.type_info[Config]()
    assert(ti.field_count() == 3)
    assert(ti.has_field("port") && !ti.has_field("x"))
}
```

これと `comptime` を組み合わせて、型の構造に基づくコード（直列化・検証など）を、マクロなしで書く。

## 10.7 コンパイル時に実行できないもの（まとめ）

- 入出力、プロセス・環境・時刻へのアクセス
- 利用者コードの `unsafe`、`extern` 関数の呼出し（上記の例外を除く）
- 実行時の値への参照
- 構文を生成・書き換えること（マクロはない）
