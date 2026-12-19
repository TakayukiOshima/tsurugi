# 第11章　unsafe と FFI

## 11.1 unsafe の役割

コンパイラが安全性を検査できない操作（ハードウェア・OS・C のライブラリとのやり取り、データ構造の内部実装など）は `unsafe` の中に閉じ込める（L-M-07）。`unsafe` は「この中の操作が安全であることをプログラマが保証する」という宣言であり、借用検査・型検査を無効にするものではない。

**条項 11.1**：次の操作（unsafe 操作）は、`unsafe` ブロックの中か `unsafe fn` の本体の中でのみ行える。

| 操作 | 外で行ったとき |
|---|---|
| 生ポインタ `*const T`・`*mut T` の参照外し（読み書き・借用） | E5002 |
| `unsafe fn` の呼出し | E5001 |
| `extern` ブロックで宣言した外部関数の呼出し | E5001 |
| unsafe な組込み関数（`transmute`・`ptr_read`・`ptr_write`・`copy`・`drop_in_place`・`slice_from_raw_parts` など）の呼出し | E5001 |

`unsafe` の中でも、借用規則・型規則・初期化の規則はそのまま適用される。参照（`&T`・`&mut T`）は `unsafe` の中でも借用検査を受ける。

## 11.2 unsafe ブロック

```tsurugi
fn main() {
    let x = 10
    let p = &x as *const i32
    let y = unsafe { *p }         // 生ポインタの参照外し
    assert(y == 10)
}
```
`unsafe` ブロックは式であり、通常のブロックと同じく値を持つ。`unsafe` ブロックは必要な最小の範囲に限り、直前に `// SAFETY:` で始まるコメントで安全である理由を書く（`tsr audit` が有無を報告する、§15.6）。

## 11.3 unsafe fn

```tsurugi
/// `p` から `n` 個の要素の合計を返す。
///
/// # Safety
/// `p` は有効で整列した `i32` の並びの先頭を指し、少なくとも `n` 個の要素が初期化されていること。
pub unsafe fn sum_raw(p: *const i32, n: usize) -> i32 {
    let mut s = 0
    let mut i = 0
    while i < n {
        s += *p.add(i)
        i += 1
    }
    s
}
fn main() {
    let a = [1, 2, 3]
    // SAFETY: a は 3 個の初期化された i32
    let s = unsafe { sum_raw(&a as *const i32, 3) }
    assert(s == 6)
}
```
1. `unsafe fn` は、呼出し側が守るべき前提条件を持つ関数である。呼出しは `unsafe` の中で行う。
2. `unsafe fn` の本体全体は unsafe 操作を行える文脈である。
3. 公開の `unsafe fn` のドキュメントコメントには、前提条件を書いた `# Safety` 節を設ける。欠けていれば警告（W0010、`tsr lint`）。

## 11.4 未定義動作

`unsafe` の中で次のいずれかを行うと、プログラムの動作は未定義になる。処理系はこれらが起きないことを前提に最適化してよい。

1. null・ぶら下がり・未整列・範囲外の生ポインタの参照外し
2. 初期化されていないメモリを、型の値として読むこと
3. 型として不正な値を作ること（`bool` の 0・1 以外、`char` のスカラー値以外、列挙型の範囲外の判別値、null の参照、不正な UTF-8 の `str`）
4. 借用規則に反するエイリアス：`&mut T` が生きている間に、同じ場所を別の経路で読み書きすること。`&T` が生きている間に、その場所を書き換えること
5. 解放済みのメモリの使用、二重解放
6. `*const T` から得たポインタを通した書き込み（元が `&T` の場合）
7. 外部関数の呼出し規約・シグネチャの不一致

参照実装の `tsr run --interp` は、MIR インタプリタで実行して 1・2・5 と範囲外アクセスを検出する（§15.4）。

## 11.5 外部関数インターフェース（C FFI）

### 11.5.1 C の関数を呼ぶ
```tsurugi
extern "C" {
    fn strlen(s: *const u8) -> usize
    fn abs(x: i32) -> i32
}
fn main() {
    let s = b"hello\0"
    // SAFETY: s は NUL で終わるバイト列
    let n = unsafe { strlen(s as *const u8) }
    assert(n == 5 && unsafe { abs(-3) } == 3)
}
```
1. `extern "C" { … }` の中の関数宣言は外部関数である。本体を持たず、呼出しは常に unsafe である。ABI の文字列を省略すると `"C"` である。
2. 可変長引数の関数は最後の引数の後に `...` を書いて宣言する（`fn printf(fmt: *const u8, ...) -> i32`）。可変長部分の引数は C の既定の実引数昇格に従う（整数は `i32` 以上、浮動小数点は `f64` で渡す）。関数の名前（関数項目）を可変長部分に渡すと、関数ポインタに変換して渡す（C の関数から関数ポインタへの変換と同じ。`extern "C" fn` で定義した関数なら C の呼出し規約のポインタになる）。
3. 外部関数の記号名は宣言した名前そのもの（名前修飾なし）である。
4. リンクするライブラリはマニフェストの `[native] link = ["m"]`（`-lm`）と `search = ["/opt/lib"]`（`-L`）で指定する（§12.5）。

### 11.5.2 C から呼べる関数を定義する
```tsurugi
@export
extern "C" fn tsr_add(a: i32, b: i32) -> i32 { a + b }
fn main() { assert(tsr_add(1, 2) == 3) }
```
1. `extern "C" fn` は C の呼出し規約に従う関数を定義する。Tsurugi のコードからも普通に（安全に）呼べる。
2. `@export` を付けると、名前修飾をしない記号名（関数名そのもの）で公開し、C のコードからリンクできる。
3. `extern "C" fn` の中でパニックすると、プロセスはその場で停止する（C のコードに巻き戻しが及ぶことはない）。

### 11.5.3 FFI で使える型

| Tsurugi | C |
|---|---|
| `i8`〜`i64`、`u8`〜`u64`、`isize`、`usize` | `int8_t`〜`int64_t`、`uint8_t`〜`uint64_t`、`intptr_t`、`size_t` |
| `f32`、`f64` | `float`、`double` |
| `bool` | `_Bool` |
| `*const T`、`*mut T` | `const T *`、`T *` |
| `extern "C" fn(…) -> R`、`Option[extern "C" fn(…)]` | 関数ポインタ（`Option` は null を許すもの） |
| `@repr(C)` の構造体（値） | 同じ配置の構造体（値） |
| `@repr(C)` の構造体へのポインタ | 同じ配置の構造体へのポインタ |
| `()`（戻り値） | `void` |

`&T`・`&mut T` も、C の側でそれが有効な間に限りポインタとして渡せる。

構造体・タプル・配列は、C の関数に値で渡し、値で受け取れる。`extern "C" fn` で定義した Tsurugi の関数（C から呼ばれる関数、`extern "C" fn` 型の関数ポインタ）も同じ規約で受け取り・返す。渡し方は対象の C の呼出し規約に従う。

- x86-64 System V（Linux、Kura）：16 バイト以下のものは 8 バイトごとに分け、浮動小数点数だけを含む 8 バイトは XMM レジスタ、それ以外は汎用レジスタで渡す（戻り値は RAX・RDX・XMM0・XMM1）。16 バイトを超えるものはスタックに値で置き、戻り値は呼出し側の領域へのポインタを隠れた第1引数で渡す。残りのレジスタに収まらない構造体は丸ごとスタックに置く。
- AArch64 AAPCS64（Linux）：同じ浮動小数点型 1〜4 個だけからなるもの（HFA。`f64` 4 個の 32 バイトでもよい）は浮動小数点レジスタ（v0〜v7）で、それ以外の 16 バイト以下のものは汎用レジスタ（x0〜x7。16 バイト境界のものは偶数番から）で渡す。16 バイトを超えるものは呼出し側の複製へのポインタで渡す。戻り値も同じ分け方で、16 バイトを超えるものは x8 で渡された領域に書く。レジスタが足りなければ、構造体を分けずに丸ごとスタックに置く。
- Windows x64（UEFI アプリ）：1・2・4・8 バイトのものは汎用レジスタ 1 本、それ以外は呼出し側の複製へのポインタで渡す。

C と同じ配置にするため、受け渡す構造体には `@repr(C)` を付ける（§11.5.4）。

```tsurugi
@repr(C)
struct DivT { quot: i32, rem: i32 }

extern "C" {
    fn div(a: i32, b: i32) -> DivT
}

fn main() {
    // SAFETY: div は引数を値で受け取り、結果を値で返すだけ
    let d = unsafe { div(17, 5) }
    assert(d.quot == 3 && d.rem == 2, "div")
}
```

### 11.5.4 データの配置
- `@repr(C)` を付けた構造体は、C と同じ規則（宣言順、各フィールドを自身の整列に合わせて配置）で並べる。
- `@repr(C)` を付けた列挙型は、`int` 相当（4 バイト）の判別値を持つ。
- `@repr(C)` のない型の配置はコンパイラが決める（§15.1）。Tsurugi 独自の ABI は安定化しない（版ごとに変わりうる）。

### 11.5.5 bindgen
`tsr bindgen header.h` は C のヘッダファイルの関数宣言・構造体を読み、対応する `extern "C"` ブロックと `@repr(C)` 構造体を出力する（§15.5）。

## 11.6 組込み関数

`std.intrinsics` の関数はコンパイラが直接実装する。主なものを示す（全体は[付録D](appendix-d-std-api.md)）。

| 関数 | 安全 | 内容 |
|---|---|---|
| `size_of[T]()`・`align_of[T]()` | 安全 | 型の大きさ・整列（コンパイル時定数） |
| `type_name[T]()`・`type_info[T]()` | 安全 | 型の名前・情報（§10.6） |
| `needs_drop[T]()` | 安全 | `T` の drop に処理が要るか |
| `forget(v)` | 安全 | drop せずに所有権を放棄する |
| `black_box(v)` | 安全 | 最適化を妨げる（ベンチマーク用） |
| `wrapping_add` など、`add_with_overflow` など | 安全 | 折り返し演算・オーバーフロー検出付き演算 |
| `abort()` | 安全 | プロセスを直ちに停止する |
| `is_comptime()` | 安全 | コンパイル時の評価中か（§10.2） |
| `ptr_read`・`ptr_write`・`copy`・`copy_nonoverlapping` | unsafe | 生ポインタを通した読み書き・複製 |
| `drop_in_place(p)` | unsafe | `*p` を drop する |
| `transmute[T, U](v)` | unsafe | ビット列の再解釈（大きさが同じであること） |
| `uninit[T]()` | unsafe | 中身を書いていない `T` の値（配列を要素ごとに作るため）。読む前にすべてを書き、書く前に drop してはならない。コンパイル時の評価では 0 で埋めた値になる |
| `slice_from_raw_parts(p, len)` | unsafe | 生ポインタと長さからスライスを作る |
| `str_from_utf8_unchecked(b)` | unsafe | 検査なしに `&[]u8` を `&str` にする |

## 11.6a インラインアセンブリ

```tsurugi
fn rdtsc() -> u64 {
    // SAFETY: rdtsc は副作用のない命令
    unsafe { asm("rdtsc\n shlq $$32, %rdx\n orq %rdx, %rax", "={rax},~{rdx}") }
}
```
**条項 11.6a**（LR-03）：
1. `asm(命令, 制約, 入力…)` は組込みの式で、`unsafe` の中でのみ使える（E5005）。命令と制約は文字列リテラルで、制約は LLVM のインラインアセンブリの形式（出力 `=r`・`={rax}`、入力 `r`・`{rcx}`、破壊 `~{memory}`）に従う。命令の中の `$$` は `$` を、`$0` などはオペランドを表す（AT&T 形式）。
2. 入力は整数・bool・生ポインタに限る（E5006）。式の値は u64 で、制約が出力（`=`）で始まればその値、そうでなければ 0 である。
3. インラインアセンブリは LLVM バックエンド（`--release`、ベアメタル向けのビルド）で実行される。Cranelift で実行すると停止（trap）し、MIR インタプリタとコンパイル時評価では使えない。
4. アセンブリのファイル（割込みの入口など）はマニフェストの `[target] asm` で指定する（§12.2a）。

## 11.6b volatile とアトミック操作

`std.intrinsics` は MMIO と SMP の同期のために次の組込み関数を持つ（LR-04）。`ORD` はメモリオーダリング（0 Relaxed、1 Release、2 Acquire、3 AcqRel、4 SeqCst）を値引数で渡す。通常は §13.8a の `std.atomic` を使う。

| 関数 | 内容 |
|---|---|
| `volatile_load[T](p)`・`volatile_store[T](p, v)` | 省略・統合・並べ替えをしない読み書き（MMIO） |
| `atomic_load[T, ORD](p)`・`atomic_store[T, ORD](p, v)` | アトミックな読み書き |
| `atomic_swap`・`atomic_cas`・`atomic_fetch_add/sub/and/or/xor[T, ORD]` | 読み出しと書込みを1つの操作で行う。`atomic_cas` は直前の値を返す |
| `fence[ORD]()` | メモリフェンス |

## 11.6c フリースタンディング（std = "core"）

1. マニフェストで `std = "core"` としたパッケージは OS とヒープを使わない。alloc・std 層（`Vec`・`String`・`Box`・`Rc`・`HashMap`・書式化・ファイルなど）を呼ぶとコンパイル時に E5010 で拒否する（LR-07）。ライブラリのパッケージも本体とシグネチャを検査し、実行ファイルでは呼出しを単相化の後に推移的に調べる（§12.2.1）。`std = "alloc"` のパッケージは、同じように std 層（OS）を使うと E5012 になる。
2. 実行ファイルは `@panic_handler` を付けた `fn(msg: &str, loc: &str) -> !` を1つ持つ（E5011）。パニック（範囲外の添字・あふれ・`assert` を含む）はこの関数を呼び、巻き戻しはしない（LR-06）。書式付きの `panic("…{}…", x)` は書式文字列だけを渡す。
3. 入口は `@export` を付けた関数で、C のランタイムと `main` を持たない。LLVM が暗黙に呼ぶ `memcpy`・`memset`・`memmove`・`memcmp` はコンパイラが出力する。
4. テスト（`tsr test`）はホスト上で通常どおり実行する（カーネルの論理をホストで単体テストするため）。

## 11.7 監査

標準ライブラリの `unsafe` ブロックには、すべて `// SAFETY:` の根拠が付いている（N-S-03）。`tsr audit` は、パッケージと依存パッケージの unsafe の使用箇所、`SAFETY` コメントの有無、依存パッケージの署名の検証状態を一覧にする。
