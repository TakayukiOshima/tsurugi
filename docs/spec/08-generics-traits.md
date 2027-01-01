# 第8章　ジェネリクスとトレイト

## 8.1 ジェネリクスの引数

関数・構造体・列挙型・トレイト・impl・型別名は、角括弧 `[ ]` でジェネリクスの引数を宣言できる。

| 種類 | 宣言 | 使用 |
|---|---|---|
| 型引数 | `T`、`T: Ord`、`T: Ord + Debug` | `Vec[T]`、`max[i32](a, b)` |
| ライフタイム引数 | `'a` | `&'a str`、`Parser['a]` |
| 値引数（コンパイル時定数） | `comptime N: usize`、`comptime B: bool`、`comptime C: char` | `[N]T`、`Matrix[3, 3]`、`Flag[true]`、`Sep[':']` |

1. 宣言の順序は自由だが、慣例としてライフタイム、型、値の順に書く。
2. 型引数の境界（`T: Ord + Debug`）は、宣言の位置か where 節（§8.1.1）に書く。
3. 値引数の型は整数型・`bool`・`char` である。実引数はコンパイル時に評価できる式でなければならない（§10.5）。値引数は関数本体の中で、その型の値として使える。リテラルの種類が値引数の型と合わない（`bool` の値引数に整数や文字を書く、整数の値引数に `true` を書く）と E2001。
3a. 式の中で値引数を明示するとき（`zeros[3]()`・`v.array_windows[2]()`・`Matrix[3, 3].identity()`）、実引数にはリテラル・`const` のほか、囲む定義の値引数とそれを使う式を書ける（`zeros[N]()`、`zeros[N * 2]()`、`impl[comptime K: usize] S[K]` の中の `zeros[K]()`）。囲む定義の値引数の型が受け取る値引数の型と違えば E2001。式がコンパイル時に決まらない（局所変数を使う `zeros[x + 1]()`）とき、`[ ]` は添字の式として扱われ、関数を添字アクセスする誤り E2017 になる（注記でコンパイル時の値を書くよう案内する）。
4. 型の表示（エラーメッセージ・`std.intrinsics.type_name`）では、値引数をその型のリテラルとして書く（`Flag[true]`、`Sep[':']`、`Sep['\n']`）。
5. トレイト・構造体・列挙型・型別名の型引数には既定値を `T = 型` と書ける（`trait Add[Rhs = Self]`）。既定値のある型引数は、既定値のないものの後に並べる（E2085）。関数・impl の型引数には書けない（E2085）。型の位置（境界・impl の見出し・型注釈）で既定値のある引数を省くと、既定値を前の引数（トレイトの `Self` を含む）で置き換えたものになる。式の中のパスで型引数をすべて省いたときは、従来どおり推論する。

### 8.1.1 where 節

**条項 8.1.1**：関数・構造体・列挙型・トレイト・impl は、`where` 節に境界を書ける。`where` 節は関数では戻り値の型の後（本体の前）、構造体・列挙型ではジェネリクスの引数の後、トレイトでは上位トレイトの後、impl では実装する型の後に置く。

1. 述語は `型: 境界 + 境界` の形で、`,` で区切る。末尾の `,` は書いてよい。
2. 述語の主語は型引数に限らない。`I.Item: Debug` のような関連型のパスや、`Vec[T]: Clone` のような任意の型を書ける。
3. `where` の前、述語の前、`,` の後、`{` の前の改行は無視する。したがって次の形で書ける。
4. where 節の述語は、宣言の位置に書いた境界と同じ意味を持つ。呼出し側（関数の呼出し・構造体の構築・impl の選択）で充足を検査し（E2020）、本体の中では成り立つものとして使える。
4a. 構造体・列挙型の構築（構造体のリテラル・タプル構造体とバリアントのコンストラクタ・単位バリアント）では、型の境界（宣言の位置と where 節）を型引数に課す（v1.151）。満たさなければ E2020。境界は、フィールドに置いたクロージャの引数の型の推論にも使う（`struct Cache[F: Fn(u64) -> u64] { f: F }` の `Cache { f: |x| x * x }` では x: u64）。境界の型引数が最後まで決まらない（`Op.Keep` だけを渡す）と E2005。v1.151 より前は、構築のときに境界を検査せず、クロージャの引数の型も推論しなかった。
5. トレイトの where 節の `Self: Trait` は上位トレイト（`trait T: Trait`）と同じ意味である。それ以外の述語はトレイトの中の項目でだけ成り立つ。
6. `where` は文脈依存の語であり、予約語ではない。

```tsurugi
use std.fmt.Debug
fn collect_all[I, T](it: I) -> Vec[T]
where
    I: Iterator[Item = T],
    T: Clone + Debug,
{
    let mut it = it
    let mut v = Vec.new()
    while let Some(x) = it.next() {
        v.push(x.clone())
    }
    v
}
fn show_first[I: Iterator](it: I) -> String where I.Item: Debug {
    let mut it = it
    format("{:?}", it.next())
}
fn main() {
    let v: Vec[i32] = collect_all(Vec.from_slice(&[1, 2]).into_iter())
    assert(v.len() == 2)
    assert(show_first(v.into_iter()).as_str() == "Some(1)")
}
```

```tsurugi
struct Scaled[F: Fn(u64) -> u64] {
    f: F,
    k: u64,
}
fn main() {
    let s = Scaled { f: |x| x.pow(2), k: 3 }
    assert((s.f)(s.k) == 9)
}
```

```tsurugi
// error: E2020
struct Labeled[T: std.fmt.Display] {
    value: T,
}
struct Opaque {}
fn main() {
    let _l = Labeled { value: Opaque {} }
}
```

### 8.1.2 関連型を束縛する境界

**条項 8.1.2**：境界のトレイトの引数に `名前 = 型` と書くと、そのトレイトの関連型を束縛する。`I: Iterator[Item = T]` は「`I` は `Iterator` を実装し、かつ `I.Item` が `T` である」ことを表す。

1. 束縛は、宣言の位置の境界・where 節の境界のどちらにも書ける。トレイト自身の引数と併せて書くときは、位置による引数を先に書く。
2. 名前は、そのトレイトか上位トレイトの関連型でなければならない（E2013）。同じ関連型を2回束縛できない（E2064）。
3. 境界の外（型 `Vec[Item = i32]`、式の型引数、impl のトレイト、`dyn` の境界、上位トレイト）には書けない（E2063）。
4. 本体の中では、束縛した関連型は束縛した型そのものとして扱う。`I: Iterator[Item = i32]` のとき、`I.Item` と `i32` は同じ型である。
5. 呼出し側では、関連型を正規化（§8.4）した結果が束縛した型と一致しなければならない（E2065）。impl の where 節の束縛を満たさない型には、その impl は当てはまらない。

```tsurugi
fn sum_all[I: Iterator[Item = i32]](it: I) -> i32 {
    let mut it = it
    let mut t = 0
    while let Some(x) = it.next() {
        t += x
    }
    t
}
fn main() {
    let v = Vec.from_slice(&[1, 2, 3])
    assert(sum_all(v.into_iter()) == 6)
}
```

```tsurugi
// error: E2065
fn sum_all[I: Iterator[Item = i32]](it: I) -> i32 { 0 }
fn main() {
    let v: Vec[i64] = Vec.from_slice(&[1, 2])
    let _ = sum_all(v.into_iter())
}
```

## 8.2 単相化

**条項 8.2**：ジェネリクスは**単相化**によって実現する。ジェネリックな関数・型は、使われた具体的な引数の組合せごとに専用のコードとして生成される。実行時の型情報・ボックス化・間接呼出しはなく、ジェネリクスに実行時のコストはない。

1. ジェネリックな関数の本体は、宣言された境界だけを使って型検査する（C++ のテンプレートと異なり、具体化の時点でエラーにならない）。
2. 境界にないトレイトのメソッドを型引数に使うとエラー（E2036・E2020）。
3. 呼出し側の型引数は推論されるか、`f[T](…)`・`Type[T].f(…)` で明示する。推論できなければ E2005。
4. 境界には `?Sized` を書ける（`fn show[T: ?Sized + Display](x: &T)`、`where T: ?Sized`）。型引数はもともと大きさの決まらない型でも置き換えられる（§4.14 条項 3）ので、`?Sized` は境界を加えも外しもしない。Rust のコードを書き換えずに使うためにある。`?` の後に書けるのは `Sized` だけ（`?Clone` は E0018）。

```tsurugi
fn largest[T: Ord + Copy](xs: &[]T) -> T {
    let mut m = xs[0]
    for x in xs { if *x > m { m = *x } }
    m
}
fn main() {
    assert(largest(&[3, 9, 2]) == 9)
    assert(largest(&['a', 'z', 'q']) == 'z')
}
```

## 8.3 トレイト

```tsurugi
pub trait Shape {
    fn area(&self) -> f64                       // 必須メソッド
    fn describe(&self) -> String {              // 既定メソッド
        format("area = {}", self.area())
    }
}
```
1. トレイトは、型が持つべきメソッド・関連型・関連定数の集合を宣言する。トレイトの中には関数・関連型・関連定数だけを書ける（E1003）。
2. 本体のあるメソッドは**既定メソッド**で、実装側で上書きしなくてよい。
3. トレイトの中では `Self` が実装する型を表す。
4. **上位トレイト**：`trait Ord: Eq` は「`Ord` を実装する型は `Eq` も実装しなければならない」ことを表す。`T: Ord` の境界があれば `Eq` のメソッドも使える。
5. トレイトはジェネリクスの引数を持てる（`trait From[T]`）。`Self` は暗黙の最初の引数である。

## 8.4 関連型

```tsurugi
pub trait Container {
    type Item
    fn get(&self, i: usize) -> Option[&Self.Item]
}
struct Bag { items: Vec[i32] }
impl Container for Bag {
    type Item = i32
    fn get(&self, i: usize) -> Option[&i32] { self.items.as_slice().get(i) }
}
fn first[C: Container](c: &C) -> Option[&C.Item] { c.get(0) }
fn main() {
    let mut v = Vec.new()
    v.push(7)
    let b = Bag { items: v }
    assert(first(&b) == Some(&7))
}
```
1. 関連型は `type 名前` で宣言し、実装で `type 名前 = 型` と定める。実装で定めなければエラー（E2033）。
2. 関連型は `Self.Item`・`T.Item`（`T` は境界にそのトレイトを持つ型引数）で参照する。具体的な型について参照すると、実装から求めた型に置き換えられる（正規化）。
3. 曖昧な場合（`T` が同名の関連型を持つ複数のトレイトを境界に持つ）は、どちらを指すかを決められずエラーになる。

4. 関連型の宣言には境界を書ける（`type IntoIter: Iterator[Item = Self.Item]`）。
   - 実装の関連型は境界を満たさなければならない（E2088）。関連型の束縛（`Item = Self.Item`）は、実装の型で置き換えて比べる。
   - 正規化できない射影（型引数 `C` についての `C.IntoIter` など）は境界を満たすものとして扱う。メソッドの呼出し・トレイトの選択・関連型の正規化（`C.IntoIter` の `Item` は `C.Item`）に使える。

```tsurugi
fn first_two[C: IntoIterator](c: C) -> (Option[C.Item], Option[C.Item]) {
    let mut it = c.into_iter()
    let a = it.next()
    (a, it.next())
}
fn main() {
    assert(first_two(Vec.from([7, 8, 9])) == (Some(7), Some(8)))
}
```

5. 正規化できない射影（`J.Item`・`C.IntoIter.Item`）は、それ以上置き換えられない型としてクロージャの引数・戻り値の型にも使える。`J: Iterator`・`C: IntoIterator` の境界だけを持つ関数の中で、`j.map(|x| …)`・`c.into_iter().for_each(|x| …)` のクロージャの引数 `x` の型は `J.Item`・`C.Item` になり、`where C.Item: Display` などの境界のメソッドを呼べる（v1.145）。単相化では、クロージャの引数の型も具体的な型に置き換えてから正規化する。

```tsurugi
use std.fmt.Display
fn strs[C: IntoIterator](c: C) -> Vec[String] where C.Item: Display {
    c.into_iter().map(|x| x.to_string()).collect()
}
fn main() {
    assert(strs(Vec.from([1, 2])) == Vec.from([String.from("1"), String.from("2")]))
}
```

### 8.4.1 関連定数

```tsurugi
trait Shape {
    const SIDES: u32
    const NAME: &str = "shape"
    fn describe(&self) -> String { format("{} with {} sides", Self.NAME, Self.SIDES) }
}
struct Tri {}
impl Shape for Tri { const SIDES: u32 = 3 }
fn sides[T: Shape]() -> u32 { T.SIDES }
fn main() {
    assert(Tri.SIDES == 3 && sides[Tri]() == 3)
    assert(Tri {}.describe() == "shape with 3 sides")
}
```
1. トレイトの中に `const 名前: 型` と書くと関連定数を宣言する。`= 式` を付けるとそれが既定値になる。値を省けるのはトレイトの中の宣言だけ（ほかは E2084）。
2. 実装は `const 名前: 型 = 式` で値を定める。型はトレイトの宣言の型（`Self` などを実装の型で置き換えたもの）と同じでなければならない（E2035）。実装では型を省いてもよく、そのときは宣言の型になる。既定値のない関連定数を実装が定めなければ E2033、トレイトにない定数を書けば E2034。
3. 関連定数は `Tri.SIDES`（具体的な型）・`T.SIDES`（境界にそのトレイトを持つ型引数）・`Self.SIDES`（トレイトの既定のメソッド・既定値の中）で参照する。値はコンパイル時に計算し（§10）、型引数を通した参照は単相化の後に実装の値（なければ既定値）に決まる。ジェネリックな実装（`impl[T] Size for W[T] { const BYTES: usize = … }`）の値は型引数ごとに計算する。
4. 関連定数を持つトレイトはトレイトオブジェクトにできない（E2066）。特殊化する実装は関連定数を上書きできない（E2079、§8.6.1）。
5. **配列の長さの関連定数**：整数型の関連定数は配列の長さ・`[v; n]` の個数に書ける（`[T.N]u8`・`[Self.N + 1]T`・`[A.N]u8`）。

```tsurugi
trait Block {
    const N: usize
    fn fill(&self) -> [Self.N]u8
}
struct A
impl Block for A {
    const N: usize = 4
    fn fill(&self) -> [Self.N]u8 { [1; Self.N] }
}
struct Buf[T: Block] {
    data: [T.N]u8,
}
fn doubled[T: Block](b: &Buf[T]) -> [T.N * 2]u8 {
    let mut out = [0u8; T.N * 2]
    for i in 0..T.N {
        out[i] = b.data[i]
        out[i + T.N] = b.data[i]
    }
    out
}
fn main() {
    let a = A
    let b: Buf[A] = Buf { data: a.fill() }
    let d: [8]u8 = doubled(&b)
    let x: [A.N]u8 = [0; 4]
    assert(d.len() == 8 && x.len() == 4)
}
```
   - 書ける位置は、`T.N`（境界にそのトレイトを持つ型引数）・`Self.N`（トレイトの中、実装の中）・`A.N`（具体的な型。トレイトの実装の定数、または固有の関連定数）。ほかの長さの式（§4.7）の中にも書ける。名前が見つからなければ E4005。
   - 型が具体的なら、長さは実装の定数（なければトレイトの既定値）の値になる。初期化式が長さの式（整数・`const`・四則演算・ほかの関連定数）なら型検査の時点で値に置き換えるので、`[A.N]u8` と `[4]u8` は同じ型である。
   - 初期化式が関数の呼出しなど長さの式でないときは、単相化の後にコンパイル時評価（§10）で値を決める。型検査では `A.N` と同じ関連定数とだけ一致する。
   - 長さの値から型引数は決まらない（`Buf { data: [0; 4] }` の `T` は推論できないので `Buf[A]` と書く）。
   - 型引数を通した長さ（`[T.N]u8`）は、同じ型引数の同じ関連定数とだけ一致する（`[T.N]u8` と `[U.N]u8` は違う型。E2001）。トレイトの宣言 `-> [Self.N]u8` と実装 `-> [4]u8` は、実装の値が 4 なら一致する（違えば E2035）。

### 8.4.2 ジェネリックな関連型

関連型は自身のジェネリクスの引数（ライフタイム・型・定数）を持てる。

1. 宣言：`type Item['a] where Self: 'a`、`type Member[T]`、`type Ref['a]: Debug where Self: 'a`。
   - 境界（`: Debug`）と where 節は、宣言の引数を使ってよい。
2. 実装：`type Item['a] = &'a mut []i32 where Self: 'a`。
   - 引数の数と種類（ライフタイムか、型・定数か）はトレイトの宣言と同じでなければならない（E2090）。
   - 名前は違ってもよい。
3. 参照：`Self.Item['a]`・`L.Item['a]`・`F.Member[T]`。
   - 型と定数の引数はすべて書く（E2089）。
   - ライフタイムの引数は省略でき、省略した場合はほかの省略したライフタイムと同じに扱う。
4. 正規化：実装の関連型の引数を、射影に与えた引数で置き換える。たとえば `VecFamily` の `F.Member[String]` は `Vec[String]` になる。
   - 引数の違う射影は別の型である（`F.Member[i32]` と `F.Member[bool]` は一致しない）。
5. 借用検査：ライフタイムの引数を持つ射影（`Self.Item['a]`）は、その引数のライフタイムの借用を含みうる型として扱う。
   - 貸し出し反復子（返す要素が反復子自身を借用する）では、前の要素を使い終わるまで次を取り出せない。
6. 関連型を持つトレイトと同じく、ジェネリックな関連型を持つトレイトもトレイトオブジェクトにできない（§8.10）。

```tsurugi
trait Lending {
    type Item['a] where Self: 'a
    fn next['a](&'a mut self) -> Option[Self.Item['a]]
}
struct Pairs { v: Vec[i32], pos: usize }
impl Lending for Pairs {
    type Item['a] = &'a mut []i32 where Self: 'a
    fn next['a](&'a mut self) -> Option[&'a mut []i32] {
        if self.pos + 2 > self.v.len() { return None }
        self.pos += 1
        Some(&mut self.v[self.pos - 1..self.pos + 1])
    }
}
fn main() {
    let mut p = Pairs { v: Vec.from([1, 2, 3]), pos: 0 }
    while let Some(s) = p.next() { s[1] += s[0] }
    assert(p.v == Vec.from([1, 3, 6]))
}
```

```tsurugi
// error: E3016
trait Lending {
    type Item['a] where Self: 'a
    fn next['a](&'a mut self) -> Option[Self.Item['a]]
}
fn two[L: Lending](l: &mut L) {
    let a = l.next()
    let b = l.next()
    let _ = (a, b)
}
fn main() {}
```

## 8.5 実装（impl）

```
impl[ジェネリクス] 型 { … }                 // 固有実装
impl[ジェネリクス] トレイト for 型 { … }      // トレイト実装
```
1. **固有実装**は型にメソッド・関連関数・関連定数を加える。型を定義したパッケージでのみ書ける（E2031）。`impl dyn Trait` はトレイトを定義したパッケージで書ける（§8.10.4）。基本型（`i32`、`[]T`、`str` など）の固有実装は標準ライブラリだけが書ける。
2. **トレイト実装**は、トレイトの必須の項目をすべて定義しなければならない（E2033）。トレイトにない項目を書くとエラー（E2034）。
3. 実装のメソッドのシグネチャは、トレイトの宣言と一致しなければならない（引数の数・型・受け手の形・戻り値、E2035）。
4. ジェネリックな実装（`impl[T: Display] Show for T`、`impl[T] Clone for Vec[T]`）を書ける。
5. 長さの式を含む型を対象にできる（`impl[comptime N: usize] Head for [N + 1]T`、`impl[comptime N: usize] Even for [2 * N]T`）。実装を選ぶとき、対象の長さと式の等式をその候補の中で解き（§4.7）、矛盾すれば当てはまらない。長さが値なら逆算した値が comptime 引数になる（長さ 3 の配列は `[N + 1]T` に N = 2 で当てはまり、`[2 * N]T` には当てはまらない）。長さが型引数の式なら記号的に解く（`[2 * K + 2]T` は `[N + 1]T` に N = 2 × K + 1 で当てはまる）。等式が決まらないまま残る場合、呼び出し側の長さがまだ推論中なら保留し、そうでなければ当てはまらないとする（`[K]T` は K = 0 かもしれないので `[N + 1]T` に当てはまらない）。
6. 実装の comptime 引数は、対象の型（とトレイトの引数）から決まらなければならない（E2074）：型の中にそのまま（`[N]T`）現れるか、ほかの引数が決まったあとに解ける長さの式に現れること。解ける式とは、その引数を含む項がすべてその引数だけの単項式（係数は定数）であるもの：線形な式（`[N + 1]T`・`[2 * N + 1]T`）は記号的に、その引数だけの多項式（`[N * N]T`）は長さが値のときに解ける。`[N * M]T` の N・M は長さが分かっても決まらず、`([C]T, [R * C]T)` の R も C = 0 なら決まらないので E2074 とする。

## 8.6 一貫性規則

**条項 8.6**：任意の型とトレイトの組について、適用される実装は高々1つでなければならない。

1. **孤児規則**：`impl Trait for Type` は、`Trait` か `Type`（`&Type` を含む）か、トレイトの型引数の型（`impl Mul[Vec2] for f64` の `Vec2`。§8.7）の少なくとも一つを定義したパッケージでのみ書ける（E2032）。これにより、別々のパッケージが同じ組の実装を書いて衝突することを防ぐ。
2. **重なりの禁止**：同じトレイトの2つの実装が、同じ型に当てはまりうるならエラー（E2052）。2つの実装の型の形を単一化でき、かつどちらの境界も満たされないと証明できない場合に「重なる」と判定する。 実装の型・トレイトの引数に解決できない名前（E1007 など）があれば、その実装は重なりを調べない（誤りの型はどの型とも一致しうるため、E2052 を余分に報告しない。v1.125）。
   - 長さの式どうしは、等式を解き直して矛盾すれば重ならない：`[0]T` と `[N + 1]T`、`[2 * N]T` と `[2 * N + 1]T` は重ならない。`[N + 1]T` と `[N + 2]T`（長さ 2 以上で両方に当てはまる）や、`[3]T` と `[N + 1]T` は重なる。決まらない等式が残る場合は重なりうるとみなす。

```tsurugi
// error: E2052
trait Describe { fn describe(&self) -> i32 }
impl[T: Clone] Describe for T { fn describe(&self) -> i32 { 1 } }
impl Describe for i32 { fn describe(&self) -> i32 { 2 } }
fn main() {}
```

### 8.6.1 特殊化

重なる2つの実装の一方が他方より**具体的**なら、重なりを許し、より具体的な実装を使う（特殊化）。

1. 実装 B が実装 A を**特殊化する**とは、B の対象（`Trait[…] for 型`）が A の対象の具体化で（A の型引数に型を代入すると B の対象になる）、B の境界の下で A の境界が満たされ、かつ逆は成り立たないことをいう。`impl[T: Copy] … for T` は `impl[T: Clone] … for T` を特殊化する（`Copy` は `Clone` を上位トレイトに持つ）。
2. 上書きできるのは、親の実装（B が特殊化する実装のうち最も具体的なもの）で `default fn` と書いたメソッドだけである（E2078）。親が定義していなければ、さらにその親をたどる。`default` の項目を1つも持たない実装は特殊化の親にならず、重なりは E2052 になる。
3. 特殊化する実装が定義しない項目は、親の実装から継承する。関連型・関連定数は上書きできない（E2079）。これにより、ジェネリックな文脈で一般的な実装から決めた関連型が、単相化の後も変わらない。
4. 呼出しは単相化のときに、具体的な型について最も具体的な実装へ解決する。ジェネリックな文脈（`fn g[T](t: &T)`）の型検査は一般的な実装で行うが、`g(&1i32)` の中の呼出しは `i32` の実装に解決される。推論変数を含むときは決めない。
5. 単相化ではライフタイムを消すため、特殊化する実装の対象に `'static`・同じライフタイムの繰返しを書いたり、ライフタイムの境界を付けたりしてはならない（E2080）。
6. 重なる実装はすべて、特殊化の関係で一列に並ばなければならない。どちらも他方より具体的でない重なりは、`default` があっても E2052 である。
7. `Copy`・`Send`・`Share`・`Drop`・`Sized` の実装は特殊化できない。`default fn` はトレイトの実装の中にだけ書ける（E2081）。

```tsurugi
trait Describe {
    fn describe(&self) -> String
    fn kind(&self) -> i32
}
impl[T: Clone] Describe for T {
    default fn describe(&self) -> String { "generic".to_string() }
    fn kind(&self) -> i32 { 1 }
}
impl Describe for i32 {
    fn describe(&self) -> String { format("i32 {}", *self) }   // kind は継承する
}
fn show[T: Describe](t: &T) -> String { t.describe() }
fn main() {
    assert(show(&5i32).as_str() == "i32 5" && show(&true).as_str() == "generic" && 5i32.kind() == 1)
}
```

```tsurugi
// error: E2078
trait D {
    fn d(&self) -> i32
    fn e(&self) -> i32
}
impl[T: Clone] D for T {
    fn d(&self) -> i32 { 1 }          // default ではない
    default fn e(&self) -> i32 { 2 }
}
impl D for i32 { fn d(&self) -> i32 { 3 } }
fn main() {}
```

## 8.7 演算子とトレイト

> 演算子の実装が返した値は普通の式の値と同じに扱う。`(a + b).len()` や `println("{}", a + b)` のように借用して使っても、文の終わりで drop する（v1.94 で、この一時値を drop していなかった誤りを直した）。

演算子・言語構文は、標準ライブラリの**言語項目**（`@lang` の付いたトレイト）に対応する。

| 構文 | トレイト | メソッド |
|---|---|---|
| `a + b` `a - b` `a * b` `a / b` `a % b` | `std.ops.Add[Rhs = Self]` `Sub` `Mul` `Div` `Rem` | `add(self, rhs: Rhs) -> Self.Output` など |
| `a & b` `a \| b` `a ^ b` `a << b` `a >> b` | `std.ops.BitAnd[Rhs = Self]` `BitOr` `BitXor` `Shl` `Shr` | `bitand(self, rhs: Rhs) -> Self.Output` など |
| `a += b` など（`+=` `-=` `*=` `/=` `%=` `&=` `\|=` `^=` `<<=` `>>=`） | `std.ops.AddAssign[Rhs = Self]` など | `add_assign(&mut self, rhs: Rhs)` など |
| `-a` | `std.ops.Neg` | `neg(self) -> Self.Output` |
| `!a` | `std.ops.Not` | `not(self) -> Self.Output` |
| `a == b` `a != b` | `std.cmp.Eq` | `eq(&self, other: &Self) -> bool` |
| `a < b` `a <= b` `a > b` `a >= b` | `std.cmp.Ord` | `cmp`（`lt`・`le`・`gt`・`ge` は既定メソッド） |
| `a[i]` | `std.ops.Index[Idx]`、`IndexMut[Idx]` | `index(&self, i: Idx) -> &Self.Output` |
| `*a`（参照・ポインタ以外） | `std.ops.Deref`、`DerefMut` | `deref(&self) -> &Self.Target`、可変な場所では `deref_mut(&mut self) -> &mut Self.Target`（§5.4.5） |
| `for x in e` | `std.iter.Iterator`、`IntoIterator` | `next`、`into_iter` |
| スコープの終わり | `std.ops.Drop` | `drop(&mut self)` |
| `{}` / `{:?}` の書式 | `std.fmt.Display` / `Debug` | `fmt(&self, f: &mut Formatter) -> fmt.Result` |
| `?` のエラー変換 | `std.convert.From[E]` | `from(e: E) -> Self` |
| `x.clone()`・`Copy` の判定 | `std.clone.Clone`、`std.marker.Copy` | |

1. 二項演算子のトレイトは右辺の型 `Rhs`（既定は `Self`。§8.1）を型引数に持つ。`impl Mul[f64] for Vec2`（`v * 2.0`）や、左辺がプリミティブ型の `impl Mul[Vec2] for f64`（`2.0 * v`）のように、異なる型の組を定められる。結果の型は `Output` で、両辺と違ってよい（`impl Mul for Vec2 { type Output = f64 … }` で内積）。
2. `a op b` は、左辺がユーザー定義の型・型引数などなら `Op[右辺の型]` を左辺の型について選ぶ。左辺がプリミティブ型で右辺がユーザー定義の型・型引数などなら、左辺の型の `Op[右辺の型]` の実装を選ぶ。どちらもプリミティブ型なら組込みの演算である。実装がなければ E2025 で、右辺の型が違えばそれを `Rhs` とする実装を案内する。
3. 複合代入 `a op= b`（左辺がプリミティブ型でないとき）は、`OpAssign[右辺の型]` の実装があれば `op_assign(&mut a, b)` を呼ぶ。なければ `Op[右辺の型]` を使って `a = a op b` とする（`Output` は左辺の型でなければならない。E2001）。
3a. **右辺の参照外し**：2・3 で右辺の型 `&T`（`&mut T` を含む）について実装が見つからないとき、`T` を参照外ししていった先（組込みの `*`、`Deref`、配列 → スライス。メソッドの受け手と同じ順）の型 `U` ごとに `&U` で探し直し、最初に見つかったものを使う。右辺は `&U` に変換して渡す。したがって `String + &String`・`s += &&t`・`s + &boxed_string` は `Add[&str]`・`AddAssign[&str]` を使う（Rust の参照外しの型強制に当たる）。左辺は変換しない。どれでも見つからなければ E2025。
3b. **参照型への実装**：左辺（単項演算子 `-`・`!` では被演算子）の型が、ユーザー定義の型・型引数などへの参照 `&V`（`&mut V`・`&&V` を含む）なら、2 と同じく `Op[右辺の型]` を `&V` について選ぶ（`impl['a] Add for &'a V` で `&a + &b`、`impl['a] Neg for &'a V` で `-&a`）。左辺を参照外しして `V` の実装を探すことはしない（Rust と同じ。`impl Add for V` だけなら `&a + &b` は E2025）。数値・`bool`・`char` への参照は従来どおり参照外しして組込みの演算にする（v1.146）。

4. プリミティブ型は、整数型が算術・ビット・シフト（右辺は同じ型）・`Not`・（符号付きなら）`Neg`、浮動小数点型が算術・`Neg`、`bool` がビット演算と `Not` の各トレイトと複合代入のトレイトを実装する。プリミティブ型どうしの演算子は組込みのままで、これらの実装は `fn sum[T: Add[Output = T]](…)` のようなジェネリックなコードで使う。
5. 孤児規則（§8.5）では、`Self` かトレイトの型引数のどれかが同じパッケージの型であればよい（`impl Mul[Vec2] for f64` は `Vec2` のパッケージで書ける）。
6. `std.cmp.Ord` は既定メソッド `max(other)`（大きいほう。等しければ `other`）・`min(other)`（小さいほう。等しければ `self`）・`clamp(lo, hi)`（`lo > hi` ならパニック）を持ち、どれも値を消費する。`@derive(Ord)` した型や境界 `T: Ord` の型引数にも使える。`char`・`String` などの標準の型もこれで持つ（整数型は同じ結果の固有メソッド `min`・`max` を持ち、探索順 §5.7 でそちらが選ばれる）。浮動小数点型は `Ord` を実装しないので、同名の固有メソッド（NaN を考慮する、§4.3）を使う。Ord を実装しない型には E2036。

```tsurugi
use std.ops.{Add, Mul, AddAssign}

@derive(Debug, Clone, Copy, Eq)
struct V2 { x: f64, y: f64 }
impl Add for V2 { type Output = V2; fn add(self, o: V2) -> V2 { V2 { x: self.x + o.x, y: self.y + o.y } } }
impl Mul[f64] for V2 { type Output = V2; fn mul(self, k: f64) -> V2 { V2 { x: self.x * k, y: self.y * k } } }
impl Mul[V2] for f64 { type Output = V2; fn mul(self, v: V2) -> V2 { v * self } }
impl AddAssign for V2 { fn add_assign(&mut self, o: V2) { self.x += o.x; self.y += o.y } }

fn sum_all[T: Add[Output = T] + Copy](xs: &[]T, zero: T) -> T {
    let mut acc = zero
    for x in xs { acc = acc + *x }
    acc
}
fn main() {
    let a = V2 { x: 1.0, y: 2.0 }
    let mut b = a * 2.0 + 0.5 * a
    b += a
    assert(b == V2 { x: 3.5, y: 7.0 })
    assert(sum_all(&[1, 2, 3], 0) == 6 && sum_all(&[a, a], V2 { x: 0.0, y: 0.0 }) == a * 2.0)
}
```

impl の見出しで省略したライフタイムは §7.7 条項 6 に従う（`impl Add[&str] for Text` は `impl['a] Add[&'a str] for Text` と同じ）。

> **[v0.1 実装]** `Eq` と `Ord` は Rust の `PartialEq`/`Eq`・`PartialOrd`/`Ord` を区別せず、それぞれ1つのトレイトである。異なる型どうしの比較（`String == &str` など）は、トレイトの型引数ではなく、両辺の参照外しでそろえて行う（§5.4.3）。そろわない型の組（`Option[String] == Option[&str]` など）は比較できない。

## 8.8 @derive

`@derive(T, …)` は「トレイト `T` を実装する」ことを宣言し、実装の本体をコンパイラが生成する。

| トレイト | 生成される実装 | 条件 |
|---|---|---|
| `Debug` | `Name { a: 1, b: "x" }`・`Name(1, 2)`・`Variant` の形の書式（フィールドのない `Name {}` は `Name`） | すべてのフィールドが `Debug` |
| `Clone` | 各フィールドを `clone()` する | すべてのフィールドが `Clone` |
| `Copy` | マーカー（ビットごとの複製） | すべてのフィールドが `Copy`、`Clone` も実装、`Drop` を実装しない |
| `Eq` | フィールドごと・バリアントと各フィールドの比較 | すべてのフィールドが `Eq` |
| `Ord` | 宣言順の辞書式比較（列挙型はバリアントの宣言順。判別値を明示した列挙型は判別値の順、§3.4.1） | すべてのフィールドが `Ord`、`Eq` も実装 |
| `Default` | 構造体：各フィールドの `Default.default()`。列挙型：`@default` を付けたバリアント | 構造体はすべてのフィールドが `Default`。列挙型は条項 4 |
| `Hash` | 各フィールド（列挙型は判別値も）を順に `hash` に渡す | すべてのフィールドが `Hash` |

1. `@derive` は構造体と列挙型にのみ付けられる（E2050）。上記以外のトレイトは derive できない（E2051）。
2. ジェネリックな型の derive は、各型引数に同じトレイトの境界を付けた実装を生成する（`@derive(Clone) struct W[T]` → `impl[T: Clone] Clone for W[T]`）。
3. 生成されたコードは通常のコードと同じく型検査・借用検査を受ける。フィールドが条件を満たさなければ、そのフィールドを指すエラーになる。
4. **列挙型の `Default`**（v1.154）：既定値にするバリアントの前に `@default` を書く。`@default` はデータのないバリアントに1つだけ付ける。
   - `@default` を付けたバリアントがない（E2051）、2つ以上ある（E2051）、データを持つバリアントに付けた（E2051）ときは導出しない。
   - `Default` を導出しない列挙型のバリアントに `@default` を書くと E2051。バリアントに書けるほかの属性はない（警告 W0006 を出して無視する）。
   - ジェネリックな列挙型でも、構造体と同じく各型引数に `Default` の境界を付ける（条項 2）。
   - v1.154 より前は、`@default` を書けず、最初のバリアントを既定値としていた（データを持つバリアントでは正しい実装を生成しなかった）。

```tsurugi
@derive(Debug, Default, Eq)
enum Level {
    Quiet,
    @default
    Normal,
    Verbose(u8),
}
@derive(Default)
struct Config {
    level: Level,
    retries: u32,
}
fn main() {
    let c = Config.default()
    assert(c.level == Level.Normal && c.retries == 0)
}
```

```tsurugi
// error: E2051
@derive(Default)
enum Level {
    Quiet,
    Normal,
}
fn main() {}
```

> **[v0.1 実装]** 生成は、コンパイラが Tsurugi のソースを組み立てて通常の項目として追加する方式で行う（基本設計書 8.3 の「トレイトの既定実装から comptime で展開する」方式ではない）。

## 8.9 トレイトのメソッドの呼出し

1. トレイトのメソッドは、型がそのトレイトを実装していれば `x.method()` で呼べる（§5.7）。トレイトを `use` で取り込む必要はない。
2. 名前が衝突する場合（固有メソッドとトレイトのメソッド、または複数のトレイト）は、§5.7 の探索順（固有 → 境界 → 実装。実装の中では具体的な型への実装 → 包括実装）で最初に見つかったものになる。明示するには `Trait.method(&x)` と書く。
3. 関連関数（`self` を取らない関数）は `Type.f()`・`T.f()`（`T` は境界を持つ型引数）・`Trait.f()`（型が推論できる場合）で呼ぶ。

## 8.10 動的ディスパッチ（dyn Trait）

`dyn Trait` は、`Trait` を実装する任意の型の値を表す unsized の型（トレイトオブジェクト）である。ジェネリクス（§8.2）が型ごとに関数を複製する静的ディスパッチであるのに対し、トレイトオブジェクトは実行時に vtable（メソッドの表）を引く動的ディスパッチで、型の異なる値を1つのコレクションに入れられる。

```tsurugi
trait Shape {
    fn area(&self) -> f64
    fn name(&self) -> String { "shape".to_string() }
}
struct Circle { r: f64 }
struct Rect { w: f64, h: f64 }
impl Shape for Circle { fn area(&self) -> f64 { 3.0 * self.r * self.r } }
impl Shape for Rect {
    fn area(&self) -> f64 { self.w * self.h }
    fn name(&self) -> String { "rect".to_string() }
}
fn main() {
    let mut v: Vec[Box[dyn Shape]] = Vec.new()
    v.push(Box.new(Circle { r: 1.0 }))
    v.push(Box.new(Rect { w: 2.0, h: 3.0 }))
    for s in &v {
        println("{} {}", s.name(), s.area())
    }
}
```

**条項 8.10.1（型と表現）**

1. `dyn Trait` は unsized（§4.14）であり、ポインタの後ろにのみ置ける：`&dyn Trait`・`&mut dyn Trait`・`Box[dyn Trait]`・`Rc[dyn Trait]`・`Arc[dyn Trait]`・`std.rc.Weak[dyn Trait]`・`std.sync.Weak[dyn Trait]`・`*const dyn Trait`・`*mut dyn Trait`。総称型の引数にもなる（`Vec[Box[dyn Trait]]`、`Option[&dyn Trait]`）。
2. `Trait` は型引数を持ってよい（`dyn Visitor[i64]`）。
2a. 主トレイトは `+` でつないで複数書ける（`dyn Display + Debug`、`dyn Iterator[Item = u8] + Debug + Send`）。`dyn A + B` は、`A` と `B` を上位トレイトに持ちメソッドを持たないトレイト `A + B` と、`A` と `B` の両方を実装するすべての型についての実装があるものとして扱う。
   - したがって両方のメソッドを呼べ、`A` と `B` の両方を実装する型だけが変換でき（そうでなければ E2020）、`dyn A`・`dyn B` へ変換できる（条項 8.10.2 の upcasting）。
   - 主トレイトの順序は意味を持たない（`dyn A + B` と `dyn B + A` は、どのモジュールで書いても同じ型）。型を表示するときは、主トレイトを宣言の順に並べる。
   - 主トレイトはどれもオブジェクト安全でなければならず（E2066）、どの主トレイトの関連型の値もすべて書く（§8.10.3、E2099）。
   - 同じトレイトを2回書くと E2019。`Fn`・`FnMut`・`FnOnce` はほかの主トレイトと組み合わせられない（E2019）。
   - 2つの主トレイトが同じ名前のメソッドを持つとき、メソッド呼出し `x.f()` は宣言が先の主トレイトのものを呼ぶ（ジェネリックな境界 `T: A + B` と同じ）。どちらかを選ぶには `A.f(x)` と書く。
3. 主トレイトに加えて、自動トレイト `Send`・`Share`（§7.12）と、ライフタイム境界を1つ `+` でつないで書ける：`dyn Trait + Send`、`dyn Fn() + Send + Share`、`dyn Trait + 'static`、`dyn Trait + 'a`、`dyn Trait + '_`。ライフタイム境界は、具体型に含まれる参照の生存期間の下限である（条項 8.10.5）。ライフタイム境界を2つ以上書くと E2019。自動トレイトだけの `dyn Send` も書け、このとき主トレイトは `Send` である。
4. `dyn Trait + Send` は `Trait` と `Send` を実装する型として扱う（`Share` も同様）。自動トレイトの順序は意味を持たない（`dyn T + Send + Share` と `dyn T + Share + Send` は同じ型）。自動トレイトの集合が異なる `dyn` は異なる型である。
5. `dyn Trait` へのポインタは（データへのポインタ, vtable へのポインタ）の組（16 バイト）で表す。vtable は具体型とトレイトの組ごとに1つ、静的に作られ、次の 8 バイトの項目を持つ：具体型の解放処理、大きさ、整列、メソッド（トレイトと上位トレイトのメソッドを宣言順に並べたもの）、上位トレイトごとの同じ具体型の vtable へのポインタ（upcasting に使う）。

> **[v0.1 実装]** `dyn A + B` は、名前解決の後に主トレイトの組（宣言の順）ごとに合成のトレイトとその包括実装を1つ作り、その `dyn` として表す（vtable も上位トレイトを持つトレイトと同じ）。主トレイトは型を書いた場所の有効範囲で解決する：関数本体の中で書いた `dyn A + B` は、その場所を囲むいちばん内側のブロックから名前を探すので、関数の中で宣言・`use` したトレイトも使える（v1.118。それより前は E2019）。合成のトレイトは主トレイトの組で決まるので、別の関数で宣言した同じ名前のトレイトの組は別の型になる。

**条項 8.10.2（型強制）**：具体型 `T`（`T: Trait`、`T` は `dyn` でない）について、期待される型が明らかな位置（§5.8）で次の型強制を行う。`T: Trait` を満たさなければ E2020。

| 元の型 | 期待される型 |
|---|---|
| `&T`・`&mut T` | `&dyn Trait` |
| `&mut T` | `&mut dyn Trait` |
| `Box[T]` | `Box[dyn Trait]` |
| `Rc[T]`・`Arc[T]` | `Rc[dyn Trait]`・`Arc[dyn Trait]` |
| `std.rc.Weak[T]`・`std.sync.Weak[T]` | `std.rc.Weak[dyn Trait]`・`std.sync.Weak[dyn Trait]` |

期待される型が `dyn Trait + Send` のように自動トレイトを持つなら、`T` はそれらも実装しなければならない（E2020）。

主トレイトとその引数が同じ `dyn` どうしでは、自動トレイトを減らす変換だけを行う（`&(dyn Trait + Send)` → `&dyn Trait`、`Box[dyn Fn() + Send]` → `Box[dyn Fn()]`）。表現は変わらない。自動トレイトを加える変換はない（E2001）。

`&T` から `&mut dyn Trait` には変換できない（E2001）。

**上位トレイトへの変換（upcasting）**：`B` が `A` の上位トレイト（推移的に。引数も一致する）なら、`&dyn A` → `&dyn B`、`&mut dyn A` → `&mut dyn B`、`Box[dyn A]` → `Box[dyn B]`、`Rc`・`Arc`・`Weak`・生ポインタの同様の変換を期待される型が明らかな位置で行う。自動トレイトは減らすことだけができる（`Box[dyn A + Send]` → `Box[dyn B + Send]`・`Box[dyn B]`）。データへのポインタはそのままで、vtable を上位トレイトのものに替える。関数のトレイト（`dyn Fn…`）どうしの変換はない。

```tsurugi
trait Named { fn name(&self) -> String }
trait Greeter: Named { fn greet(&self) -> String { format("hi {}", self.name()) } }
struct Cat {}
impl Named for Cat { fn name(&self) -> String { String.from("cat") } }
impl Greeter for Cat {}
fn show(n: &dyn Named) -> String { n.name() }
fn main() {
    let g: Box[dyn Greeter] = Box.new(Cat {})
    assert(show(&*g).as_str() == "cat")
    let n: Box[dyn Named] = g
    assert(n.name().as_str() == "cat")
}
```

**条項 8.10.3（オブジェクト安全性）**：次をすべて満たすトレイトだけが `dyn` にできる。満たさなければ、`dyn` を書いた位置で E2066 とし、理由を注記に示す。上位トレイトも同じ条件を満たさなければならない。

1. 関連定数とジェネリックな関連型（§8.4.2）を持たない。ふつうの関連型はよい（6.）。
2. すべてのメソッドが `&self` か `&mut self` を受け取る（`self` を取らない関連関数、`self` を値で受け取るメソッドは不可）。
3. メソッドが型引数を持たない（ライフタイム引数はよい）。
4. メソッドの引数（`self` 以外）と戻り値の型に `Self` を使わない。関連型 `Self.Item` の中の `Self` はよい。
5. メソッドの戻り値の型に `impl Trait` を使わない（中身の型が実装ごとに違うので、vtable で呼べない。§8.13.1）。

2.〜5. は既定の本体を持たないメソッドについての条件である。既定の本体を持つメソッドは満たさなくてもよく、vtable に載せない（**dyn から除くメソッド**）。

5a. `where Self: Sized` を付けたメソッドは、既定の本体がなくても dyn から除くメソッドになり、2.〜5. を満たさなくてよい（`fn dup(&self) -> Self where Self: Sized`）。dyn から呼ぶと E2100。具体的な型の実装では、ほかのメソッドと同じく本体を書く。
5b. 上位トレイトに `Sized` を持つトレイト（`trait Big: Sized`）は dyn にできない（E2066）。

6. **関連型の値**：関連型を持つトレイトの `dyn` には、主トレイトと上位トレイトのすべての関連型の値を `dyn Iterator[Item = i32]`・`dyn Tr[A, Out = u8]` の形で書く（トレイトの引数の後ろに書く）。書き忘れは E2099、トレイトにない名前は E2013、同じ名前を2回書くと E2064。値が違えば別の型である。
7. 具体型 `T` から `dyn Tr[A = X]` への型強制では、`T: Tr` に加えて `T.A` が `X` と等しくなければならない（違えば E2065）。`dyn Tr[A = X]` の関連型 `A` は `X` である（`Box[dyn Iterator[Item = i32]]` の `next()` は `Option[i32]` を返す）。上位トレイトへの変換（§8.10.2）では関連型の値を引き継ぐ。
8. dyn から除くメソッドのうち、型引数を持つもの・`impl Trait` を返すものは、dyn から呼ぶと既定の本体を `Self = dyn Tr` として単相化して呼ぶ（本体の中の `self.m()` は vtable から呼ぶ）。`self` を値で受け取るもの・`self` を取らないもの・`Self` を使うものは dyn からは呼べない（E2100）。
9. 標準ライブラリは `Box[I]` と `&mut I`（`I: Iterator`）に `Iterator` を実装するので、`Box[dyn Iterator[Item = T]]`・`&mut dyn Iterator[Item = T]` に `map`・`filter`・`collect` など値で受け取る適合子を使える。`DoubleEndedIterator` も同様。

```tsurugi
fn evens(n: i32) -> Box[dyn Iterator[Item = i32]] {
    Box.new((0..n).filter(|x| x % 2 == 0))
}
fn pick(rev: bool) -> Box[dyn Iterator[Item = i32]] {
    if rev { Box.new((0..3).rev()) } else { Box.new(Vec.from([7, 8]).into_iter()) }
}
fn main() {
    let v: Vec[i32] = evens(7).map(|x| x * 10).collect()
    assert(v == Vec.from([0, 20, 40, 60]))
    assert(pick(true).sum[i32]() == 3 && pick(false).count() == 2)
    let mut r = 0..5
    let d: &mut dyn Iterator[Item = i32] = &mut r
    assert(d.next() == Some(0) && r.next() == Some(1))
}
```

> **[v0.1 実装]** dyn 型の引数は、トレイトの引数の後ろに関連型の値を上位トレイトの展開順・宣言順に並べて持つ。総称関数の中で `Self = dyn Tr` として既定の本体を単相化したとき、本体から呼ぶ `self` を取らない既定メソッドは、具体型の実装が上書きしていても既定の本体を使う。

**条項 8.10.4（メソッドの呼出しと drop）**

1. `x: &dyn Trait`（`&mut dyn Trait`・`Box[dyn Trait]` も同様）に対する `x.m(…)` は、`Trait` とその上位トレイトのメソッド `m` を vtable から引いて呼ぶ。既定メソッドを上書きしていない型では既定メソッドが呼ばれる。探索順（§5.7）では、`dyn` のメソッドは固有メソッドの次に探す。
2. `dyn Trait` は `Trait` と上位トレイトを実装する型として扱われるので、`T: Trait` を要求する総称関数の `&T` の引数に `&dyn Trait` を渡せる（`T = dyn Trait`）。
3. `Box[dyn Trait]` を drop すると、vtable の解放処理で具体型を drop（§7.3）してから領域を解放する。`Rc[dyn Trait]`・`Arc[dyn Trait]` は最後の強参照の drop で具体型を drop し、弱参照もなくなったときに領域を解放する。領域の大きさ・整列は vtable から得る。
4. トレイトを定義したパッケージは、`impl dyn Trait { … }` で `dyn Trait` に固有メソッドを加えられる（`std.any` の `downcast_ref` など、§13.10a）。ほかのパッケージでは E2031。`dyn Trait + Send` は `dyn Trait` とは別の型として固有メソッドを持てる。

**条項 8.10.5（ライフタイム）**：トレイトオブジェクトは具体型を忘れるため、具体型に含まれる参照の生存期間の下限をライフタイム境界として型に持つ。満たさなければ E3003・E3004 などの借用検査のエラーになる。

1. `T` → `dyn Trait + 'a` の型強制（`&`・`&mut`・`Box`・生ポインタのどれを通しても）では、`T` に含まれるライフタイムはすべて `'a` より長く生きなければならない。
2. ライフタイム境界を省略したときの既定：`&'a dyn Trait`・`&'a mut dyn Trait` では `'a`、それ以外（`Box[dyn Trait]`・生ポインタ・`Vec[Box[dyn Trait]]` の中など）では `'static`。したがって `Box[dyn Trait]` は `'static` のトレイトオブジェクトであり、局所変数を借用する値は入れられない。借用する値を入れるには `Box[dyn Trait + 'a]` と書く。
3. 関数本体の中の型注釈（`let b: Box[dyn Trait] = …`）で省略したライフタイム境界は、参照のライフタイムと同じく推論する。関数のシグネチャ・構造体のフィールドでは 2. の既定を使う。
4. `dyn Trait + 'a` は `'a` について共変である：`Box[dyn Trait + 'static]` を `Box[dyn Trait + 'a]` の場所に置ける。逆はできない（E3003）。`&mut` の直下でも縮められる（`&'r mut (dyn Trait + 'a)` を `&'r mut (dyn Trait + 'b)`、`'a: 'b` として渡せる。大きさの決まらない値は `&mut` を通して置き換えられないため）が、`&mut Box[dyn Trait + 'a]` の中では不変である。
5. クロージャが捕捉した値の型の中のトレイトオブジェクトのライフタイム境界への要求（`'static` の場所へ渡すなど）は、クロージャを作る場所で、捕捉した値の型に課す。
6. `impl` の対象の型に書いた `dyn Trait`（`impl Fn(A) for Box[dyn Fn(A)]` など）は、どのライフタイム境界のトレイトオブジェクトにも当てはまる。

```tsurugi
trait Named { fn name(&self) -> String }
struct Holder['a] { s: &'a str }
impl['a] Named for Holder['a] { fn name(&self) -> String { self.s.to_string() } }
// 引数の借用を持ったトレイトオブジェクトを返す
fn make['a](s: &'a str) -> Box[dyn Named + 'a] { Box.new(Holder { s: s }) }
fn main() {
    let a = "alpha".to_string()
    let mut v: Vec[Box[dyn Named + '_]] = Vec.new()
    v.push(make(a.as_str()))
    assert(v[0].name().as_str() == "alpha", "name")
}
```

```tsurugi
// error: E3003
trait Named { fn name(&self) -> String }
struct Holder['a] { s: &'a str }
impl['a] Named for Holder['a] { fn name(&self) -> String { self.s.to_string() } }
fn make() -> Box[dyn Named] {
    let local = "abc".to_string()
    Box.new(Holder { s: local.as_str() })
}
```

**条項 8.10.6（関数のトレイトオブジェクト）**：関数のトレイト `Fn`・`FnMut`・`FnOnce`（§8.12）も `dyn` にでき、糖衣構文で `dyn Fn(A, B) -> R` と書く。捕捉する変数の異なるクロージャ、関数、関数ポインタを1つの型で扱える。

```tsurugi
fn apply(f: &dyn Fn(i64) -> i64, x: i64) -> i64 { f(x) }
fn make_adder(n: i64) -> Box[dyn Fn(i64) -> i64] { Box.new(move |x| x + n) }
fn double(x: i64) -> i64 { x * 2 }
fn main() {
    let k = 10
    println("{}", apply(&|x| x + k, 1))
    let mut v: Vec[Box[dyn Fn(i64) -> i64]] = Vec.new()
    v.push(make_adder(1))
    v.push(Box.new(double))
    for f in &v {
        println("{}", f(5))
    }
    let mut jobs: Vec[Box[dyn FnOnce() + Send]] = Vec.new()
    let s = "done".to_string()
    jobs.push(Box.new(move || println("{}", s)))
    for j in jobs {
        j()
    }
}
```

1. 変換：具体型 `T` が `Fn(A…) -> R`（`FnMut`・`FnOnce` も同様、§8.12 の組込みの実装による）を実装すれば、条項 8.10.2 の型強制で `&dyn Fn(A…) -> R`・`&mut dyn FnMut(A…) -> R`・`Box[dyn FnOnce(A…) -> R]` などにできる。`T` はクロージャ・関数項目・関数ポインタ、それらへの参照のどれでもよい。引数・戻り値の型が合わない、または呼出し方が足りない（`FnOnce` にしかならないクロージャを `dyn Fn` にする）ときは E2020。
2. 呼出し：`f(a…)` で呼ぶ。呼出し方の規則は §5.11.2 と同じで、`dyn Fn` は `&`・`&mut`・`Box`・`Rc`・`Arc` を通して、`dyn FnMut` は `&mut`・`Box` を通して呼べる（`&dyn FnMut` を通すと E2055。中身を共有する `Rc[dyn FnMut…]`・`Arc[dyn FnMut…]`・`Rc[dyn FnOnce…]` は呼べず E2021）。`dyn FnOnce` は `Box[dyn FnOnce…]` を値で渡して呼ぶ（参照を通すと E2056）。呼出しで Box の中の値は取り出されて呼ばれ、Box の領域は解放される。
3. `Box[dyn Fn…]` は中身と同じ関数のトレイトを実装する。したがって `F: Fn(i64) -> i64` を要求する総称関数に `&dyn Fn(i64) -> i64` や `Box[dyn Fn(i64) -> i64]` を渡せる。`Box[dyn Fn…]`・`Box[dyn FnMut…]` を値で呼ぶ（`FnOnce` として使う）と、呼出しの後で Box を解放する。
4. 推論：クロージャの引数・戻り値の型を書かないとき、期待される型が `dyn Fn(A…) -> R` を含めば（`&dyn Fn…`、`Box.new(…)` の結果が `Box[dyn Fn…]` として期待される場合など）、そこから推論する（§5.11）。
5. 引数・戻り値の型の中で省略した参照（`dyn Fn(&str) -> usize`）は、関数ポインタ型（§4.11）と同じく、呼出しごとに決まる生存期間を表す。構造体のフィールドにもライフタイム引数なしで書ける。
6. ライフタイム：条項 8.10.5 がそのまま適用される。`Box[dyn Fn…]` は `'static` なので、局所変数を参照で捕捉したクロージャは入れられない（E3003。`move` で値として捕捉するか、`Box[dyn Fn… + 'a]` と書く）。`&'a dyn Fn…` には、捕捉した参照が `'a` より長く生きるクロージャを入れられる。
7. 表現：vtable のメソッドの位置（条項 8.10.1）には、メソッドの代わりに呼出し口を1つ置く。呼出し口は（データへのポインタ, 引数…）を受け取り、具体型の値を呼ぶ。`dyn FnOnce` の呼出し口は、値を取り出して Box の領域を解放してから呼ぶ。


## 8.11 型推論とトレイトの解決

1. トレイトの境界の充足は、関数本体の推論の中で集めた義務（obligation）を、型が決まり次第解決していく。
2. 関連型の束縛（`I: IntoIterator[Item = i64]` など）を満たすべき型に推論変数が残り、実装が1つに決まらないときは、関連型が束縛した型と一致しうる実装がただ1つならその実装に決め、推論変数を埋める。例：`HashSet[i64].from_iter(5..15)` の範囲 `5..15` は、`Item = i64` を満たす `Iterator for Range[i64]` から `Range[i64]` に決まる。
2a. 推論変数のために決まらない関連型をトレイトの引数に含む義務（`let v: Vec[i64] = (0..5).collect()` の `Vec[i64]: FromIterator[Range[{integer}].Item]`）は、関連型を新しい推論変数に置き換えて型の形だけで実装がただ1つに決まれば、その実装のトレイト引数（`FromIterator[T] for Vec[T]` の `T = i64`）を関連型の値とし、2. と同じく推論変数を導く（範囲は `Range[i64]`）。
2b. 実装が1つに決まらなくても、当てはまりうるどの実装でも関連型が引数の中の同じ推論変数の値になるなら、関連型をその推論変数とする。整数型ごとに `Iterator for Range[i32]` などの実装がある `Range[{integer}].Item` は `{integer}` になるので、`(0..3).map(|x| x * x)` の `x` は整数として検査でき、後から求められた整数型（`let v: Vec[u8] = (1..3).map(|x| x + 250).collect()`）に決まる。
2c. 整数・浮動小数点の推論変数を引数に含む義務は、型の形だけで当てはまる実装がただ1つならそれに合わせて推論変数を埋める。2a の関連型を含む義務で実装の候補が複数あるときは、候補ごとに関連型の値を当てはめて実装の境界（クロージャの `FnMut(…) -> B` など）を調べ、成り立ちうる候補がただ1つならそれに決める。例：`let t: i128 = (1..=20).map(|x| x * 1000000000000).sum()` の `i128: Sum[…]` は、`Sum[i128]` と `Sum[&i128]` のうちクロージャの戻り値（整数）と合う前者に決まり、範囲は `RangeInclusive[i128]` になる。
2d. impl の境界（where 句）の中の関連型（`where U.IntoIter: Iterator[Item = U.Item]`）は、impl を選ぶときに具体化してから調べる。推論変数のためにまだ具体化できなければ、その impl を保留の候補とする。
2e. 2b に当てはまらなくても、型の形だけで当てはまる実装がただ1つで、その関連型が引数の中の推論変数だけで書ける（実装の型引数が残らない）なら、関連型をその型とする。例：`(1..10).into_iter()` の `Range[{integer}].IntoIter` は、当てはまる実装が `impl[I: Iterator] IntoIterator for I` だけなので `Range[{integer}]` になり、整数の型が決まる前でも `it.next()` などを検査できる。関連型が実装の型引数のまま残るときは、その実装の `Fn`・`FnMut`・`FnOnce` の境界と関連型の束縛を当てはめて型引数を決める（v1.129）。例：`Map[Range[{integer}], F].Item` は `impl[I: Iterator, B, F: FnMut(I.Item) -> B] Iterator for Map[I, F]` の `B` で、境界からクロージャの戻り値の型に決まるので、`let v: Vec[_] = (0..3).map(|i| i * 2).collect()` の `v[0]` は整数として `v[0].pow(2)` を検査できる（整数の型は後で i32 に決まる）。
3. 整数リテラルの型が未確定のまま義務を解決できない場合は、既定型（§4.13）を適用した後に解決する。`*p`・メソッド呼出しの自動参照外しで、`Deref` の実装の型の形が1つに決まり、その境界だけが未確定な型で決まらない場合（`PeekMut[{integer}]` の `T: Ord`）は、実装から `Target` を求め、境界の義務を保留して進める。
3a. メソッド呼出しの受け手の型に推論変数が残っていれば（`collect[Vec[_]]()` の `Vec[?T]`）、メソッドを探す前に保留中の義務を解き、決まる型を決めてから探す。要素型によって選ぶ実装が変わるメソッド（`[]String.join` と `[]Vec[T].join`）を、型が決まる前に誤って選ばないためである（`v.iter().map(f).collect[Vec[_]]().join(",")`）。
4. 解決できない義務はエラー（E2020：`` `T` does not implement `Trait` ``）。


## 8.12 関数のトレイト

`Fn`・`FnMut`・`FnOnce`（§5.11.2）はコンパイラが特別に扱う標準トレイトである。

1. 実装はコンパイラが与える：クロージャ型は捕捉の仕方に応じたもの、関数項目型・関数ポインタ型はすべて。`F: Fn…` のとき `&F`、`F: FnMut…` のとき `&mut F` も対応するトレイトを実装する。
2. 利用者が `impl` を書くことはできない（E2057）。`dyn Fn`・`dyn FnMut`・`dyn FnOnce` と `Box[dyn Fn…]` も、これらのトレイトを実装する（§8.10.6）。
3. 境界の糖衣構文 `Fn(A, B) -> R` は `Fn[(A, B), R]` を表す。引数の型に関連型を含めてよい（`F: FnMut(I.Item) -> B`）。
4. ジェネリクスの関数の引数としてクロージャを渡したとき、クロージャの引数の型は境界から推論される（§5.11）。

### 8.12.1 高階トレイト境界

`for['a, 'b]` は、それに続く境界・関数ポインタ型の中だけで使うライフタイムを導入する。こうしたライフタイムは、関数の引数のライフタイムと違って呼出しのたびに選ばれる（高階）。

1. 書ける場所：
   - 境界：`F: for['a] Fn(&'a str) -> &'a str`（型引数の境界・where 節の境界・`dyn for['a] Fn(…)`）。
   - where 節の述語全体：`where for['a] F: Fn(&'a T) -> &'a U`。
   - 関数ポインタ型：`for['a] fn(&'a []i32) -> Option[&'a i32]`。
2. 呼び出す側は、呼出しのたびにライフタイムを選べる。関数の中の局所変数を借用した参照も渡せる。
3. 省略したライフタイム（`Fn(&str) -> &str`・`fn(&str) -> &str`）も呼出しのたびに選ばれる。Fn 境界の引数の中の省略した参照は、1つずつ別の高階のライフタイムになる（`Fn(&Vec[&str])` は `for['a, 'b] Fn(&'a Vec[&'b str])`）。
   - 戻り値の型に省略した参照があれば、戻り値はどの引数から作られてもよいとみなす。
   - 戻り値の型に参照がなく、型引数だけのとき（`F: FnOnce(&T) -> R`）、`R` は呼び出す側が束縛の外で決めるので、高階のライフタイムを含められない。したがって、高階のライフタイムだけを持つ引数から戻り値を作る値は渡せない（`call(|v| v)` は E3024）。引数の型は呼出しの型引数を代入して調べ、束縛の外のライフタイムを含む部分（`T = Vec[&str]` の `&str`）からは作ってよい。v1.96 より前は、この場合を検査せず、局所変数への参照が漏れていた。
   - `for` で名前を付けると、戻り値は、戻り値の型に現れるライフタイムを持つ引数からだけ作られるとみなす。
   - ほかの引数の借用は、呼出しの後すぐに終わる。
4. 渡す側では、渡す値がこの約束を守るかを調べる。渡す値とは、クロージャ・関数・関数ポインタ・Fn 境界を持つ型引数である。
   - 許されていない引数から戻り値を作りうるならエラー（E3024）。
   - クロージャは本体を、関数はシグネチャのライフタイム（`'a: 'b` の関係を含む）を見て判断する。
   - 省略したライフタイムを持つ関数ポインタ・型引数は、どの引数からも作りうるとみなす。
5. Fn 境界を持つ値・クロージャ・関数ポインタの呼出しの戻り値は、呼び出す値への一時的な借用（`&self` に当たるもの）には紐づかない。`f(s)` の結果は、f の借用が終わった後も s が有効な間は使える。

```tsurugi
fn keep_first[F](f: F) -> String where F: for['a, 'b] Fn(&'a str, &'b str) -> &'a str {
    let a = String.from("kept")
    let r
    {
        let b = String.from("temporary")
        r = f(a.as_str(), b.as_str())
    }
    r.to_string()
}
fn main() {
    assert(keep_first(|a, _b| a) == "kept")
}
```

```tsurugi
// error: E3024
fn keep_first[F](f: F) -> usize where F: for['a, 'b] Fn(&'a str, &'b str) -> &'a str {
    f("a", "b").len()
}
fn main() {
    let n = keep_first(|_a, b| b)
}
```

### 8.12.2 クロージャの引数の参照をしまう

**条項 8.12.2**（v1.150）：クロージャの本体が、引数の参照を捕捉した値の中にしまう（`|x| out.push(x)`）とき、あるいは捕捉した参照を引数の中にしまう（`|o| o.push(&c)`）とき、その関係はクロージャを呼ぶ側で確かめる。

1. 呼ぶ側の参照で呼ばれる場所では、渡す参照が、しまう先の参照より長く生きることを求める。
   - ジェネリクスの関数に渡したとき：その型引数の Fn 境界の引数の型（呼出しの型引数を代入したもの。`for_each` の `F: FnMut(Self.Item)` では `&'a T`）で呼ばれるとみなす。
   - クロージャを直接呼んだとき：渡した引数で呼ばれるとみなす。
   - 満たさなければ、ふつうの借用検査のエラー（E3003 など）になる。
2. 呼出しの間だけ有効な参照（高階のライフタイム。§8.12.1）で呼ばれる場所に置いたクロージャは、引数の参照をしまえない（E3020）。
   - 高階の Fn 境界（`F: Fn(&T)`・`impl FnMut(&T)`）の型引数に渡したとき。
   - `dyn Fn…` に変換したとき。
3. 引数の参照をしまうクロージャを、呼ばれる場所が分からない形で使ったとき（戻り値の位置の `impl Fn…` で返す、Fn 境界のない場所に置くなど）も E3020。
4. 戻り値が参照を含みえない（参照・型引数・トレイトオブジェクトなどを含まない）クロージャを型引数に持つ呼出しの戻り値は、そのクロージャが捕捉した参照を借用しない（`text.split(" ").filter(|w| seen.insert(*w)).collect()` の結果は `seen` を借用しない）。
5. v1.150 より前は、引数の参照をしまうクロージャは呼ばれ方によらず E3020 だった。

```tsurugi
use std.collections.HashSet
fn main() {
    let text = "a b a c"
    let mut seen = HashSet.new()
    let firsts: Vec[&str] = text.split(" ").filter(|w| seen.insert(*w)).collect()
    assert(firsts.len() == 3 && seen.len() == 3)
    let mut refs = Vec.new()
    firsts.iter().for_each(|w| refs.push(w))
    assert(refs.len() == 3)
}
```

```tsurugi
// error: E3020
fn each(mut f: impl FnMut(&i32)) {
    let k = 3
    f(&k)
}
fn main() {
    let mut v = Vec.new()
    each(|x| v.push(x))
}
```

### 8.12.3 呼出し先の境界を通じた借用

**条項 8.12.3**（v1.156）：ジェネリックな関数を呼ぶとき、呼出し先の型引数の境界がもたらす参照の関係を、戻り値の借用に反映する。

1. 境界 `B: Trait[A]` を満たす実装が、B と A の中で同じ型引数に当たるなら、その2つの型の領域は等しい。たとえば `collect` の `B: FromIterator[Self.Item]` を `impl FromIterator[T] for Vec[T]` が満たすので、`v.iter().collect()` で作った `Vec[&i32]` は v を借用する。
2. 関連型の束縛 `I: IntoIterator[Item = T]` では、正規化した `I.Item` と T の領域が等しい（`Vec.from_iter(v.iter())` の結果は v を借用する）。
3. 境界 `F: FnMut(A) -> B` では、渡した値が引数から戻り値を作りうるなら（§8.12.1）、A の参照は B より長く生きる。
4. 型引数が、参照を含む型を返すクロージャ・関数・構築子・関数ポインタを含むなら、戻り値はほかの型引数の参照から作られうる（`v.iter().map(Some).collect()`・`v.iter().map(|x| x).collect()` の結果は v を借用する）。参照を含まない型を返すもの（`|x| *x + 1`）は含めない。
5. クロージャは本体を調べ、戻り値が引数から作られうるときだけ 4 に数える（v1.158）。引数と関係のない参照を返すクロージャ（`|_| "lit"`・`|i| NAMES[*i]`）の結果は借用しない。捕捉した参照を返すものは捕捉した値の借用として扱う。戻り値がクロージャ・`dyn`・不透明な型・型引数を含むとき（`|x| move || *x`）は本体から流れを追い切れないので、保守的に 4 に数える。v1.156・v1.157 では、すべてのクロージャを保守的に数えていた。
5a. 結果の型がクロージャを含むとき（`Vec` に集めたクロージャ）、クロージャが捕捉した値の参照も結果の参照として扱う（v1.158。それまでは `v.iter().map(|x| move || *x).collect()` の後で v を解放できた）。
6. v1.156 より前は 1〜4 を課さず、`let o: Vec[&i32] = v.iter().collect()` の後で v をムーブ・解放できた（結果が解放された領域を指した）。

```tsurugi
// error: E3006
fn main() {
    let v = Vec.from([1, 2])
    let firsts: Vec[Option[&i32]] = v.iter().map(Some).collect()
    std.mem.drop(v)
    println("{:?}", firsts)
}
```

## 8.13 impl Trait

型の位置に `impl Bounds` と書くと、境界だけを示した型を表す。書けるのは、自由関数と固有 impl のメソッドの引数と戻り値の型、トレイトのメソッド（宣言と実装）の戻り値の型（§8.13.1）だけで、それ以外（`let` の型注釈、構造体のフィールド、トレイトのメソッドの引数、外部関数、クロージャの引数、関数ポインタ型・`dyn` の中など）は E2082。境界には、トレイトを1つ以上と、`Send`・`Share`、ライフタイムを `+` でつないで書ける（トレイトがなければ E2082）。

```tsurugi
fn total(xs: impl Iterator[Item = i32]) -> i32 { xs.sum() }
fn evens(n: i32) -> impl Iterator[Item = i32] { (0..n).filter(|x| x % 2 == 0) }
fn adder(k: i32) -> impl Fn(i32) -> i32 { move |x| x + k }
fn main() {
    assert(total(evens(5)) == 6)
    let add = adder(10)
    assert(add(1) == 11)
}
```

**引数の位置**

1. 引数の型の `impl Bounds` は、その境界を持つ匿名の型引数を関数に1つ加えたものと同じ（`fn total[I: Iterator[Item = i32]](xs: I)`）。呼び出すたびに渡した値の型で単相化する。
2. 匿名の型引数は明示できない。明示する型引数（`f[i64](…)`）は名前のある型引数だけに対応する。

**戻り値の位置**

3. 戻り値の型の `impl Bounds` は**不透明な型**を表す。中身の型は関数の本体が返す値から推論する（すべての `return` と末尾の値が同じ型でなければ E2001）。中身の型は境界を満たさなければならない（E2020。関連型の束縛が違えば E2065）。本体から決まらなければ E2005、自分自身を呼んだ結果しか返さず決まらなければ E2083。
4. 呼び出す側からは、境界に書いたトレイト（と上位トレイト）のメソッド・関連型だけが使える（ほかのメソッドは E2036）。自動トレイト `Send`・`Share` と `Copy` も、境界に書いたときだけ実装する（中身の型からは漏らさない）。
5. 不透明な型は、定義した関数と、戻り値の型の中の位置（`(impl A, impl B)` は2つ）ごとに別の型である。同じ関数の結果どうしは、関数の型引数が同じなら同じ型なので、同じ変数に入れたり `Vec` に集めたりできる。別の関数の結果は境界が同じでも違う型（E2001）。
6. 不透明な型は関数のすべての型引数とライフタイム引数（省略したものを含む）を引数に持つ。呼び出す側では、返した値は引数に渡した借用が有効な間だけ使える（`fn firsts[T](v: &Vec[T]) -> impl Iterator[Item = &T]` の結果は `v` の借用を保つ）。
7. 関数の側では、中身の型に現れる生存期間は、関数のどのライフタイム引数よりも短くないこと（局所変数の借用を中身に含めれば E3003）と、境界に書いたライフタイム（`Item = &'static i32` の `'static` など）より長いことを求める（E3020）。
8. 単相化では不透明な型を中身の型に置き換えるので、実行時の表現と性能は中身の型を直接返したときと同じ（`Box[dyn Trait]` と違い、確保も間接呼出しもない）。

**入れ子の impl Trait**

9. 引数・戻り値の位置の `impl Bounds` の境界の中（関連型の束縛 `Item = impl Display`、`Fn(…) -> impl Trait` の戻り値）にも `impl Bounds` を書ける。それぞれが別の匿名の型引数（引数の位置）・不透明な型（戻り値の位置）になり、規則 1〜8 がそのまま当てはまる。トレイトのメソッドの戻り値（§8.13.1）でも同じ。
10. 戻り値の位置では、入れ子の不透明な型の中身も本体から推論する（`impl Iterator[Item = impl Display]` なら、反復子の要素の型が中身になり、`Display` を満たさなければ E2020）。呼び出す側では、要素は境界に書いたトレイトのメソッドだけが使える。
11. ほかの位置（型引数の境界・`where` 節・構造体のフィールドなど）の入れ子の `impl Trait` は、これまでどおりエラー（E2082）。

```tsurugi
use std.fmt.Display
fn labels(n: i32) -> impl Iterator[Item = impl Display] { (0..n).map(|i| format("#{}", i)) }
fn adder(n: i32) -> impl Fn(i32) -> impl Fn(i32) -> i32 { move |a: i32| move |b: i32| a + b + n }
fn join(it: impl Iterator[Item = impl Display]) -> String {
    let mut s = String.new()
    for x in it { s.push_str(x.to_string().as_str()) }
    s
}
fn main() {
    assert(join(labels(3)) == "#0#1#2")
    assert(adder(1)(2)(3) == 6)
}
```

### 8.13.1 トレイトのメソッドの戻り値

```tsurugi
trait Container {
    fn items(&self) -> impl Iterator[Item = i32]
    fn label(&self) -> impl Display { "container" }
}
struct Evens { n: i32 }
impl Container for Evens {
    fn items(&self) -> impl Iterator[Item = i32] { (0..self.n).filter(|x| x % 2 == 0) }
}
struct Fixed { v: Vec[i32] }
impl Container for Fixed {
    fn items(&self) -> std.vec.IntoIter[i32] { self.v.clone().into_iter() }
}
fn total[C: Container](c: &C) -> i32 { c.items().sum() }
fn main() {
    assert(total(&Evens { n: 7 }) == 12 && total(&Fixed { v: Vec.from([1, 2]) }) == 3)
    assert(format("{}", Fixed { v: Vec.new() }.label()) == "container")
}
```
1. トレイトのメソッドの宣言の戻り値の型に `impl Bounds` を書ける。不透明な型（§8.13 の 3〜8）で、そのメソッドとトレイトのすべての型引数（`Self` を含む）を引数に持つ。呼び出す側では、`Self` が型引数でも具体的な型でも、境界に書いたトレイトのメソッド・関連型だけが使える。
2. 実装のメソッドは、トレイト側の `impl Bounds` の位置に、境界を満たす任意の型を書ける：実装自身の `impl Bounds`（中身の型は実装の本体から推論する）か、具体的な型（`std.vec.IntoIter[i32]` など）。その型がトレイト側の境界（関連型の束縛を含む）を満たさなければ E2098。`impl Bounds` 以外の部分はトレイト側と同じ形でなければならない（E2035）。
3. 既定の本体を持つメソッドも `impl Bounds` を返せる。中身の型は既定の本体から推論し、上書きしない実装ではそれを使う。
4. 単相化では、`Self` の実装（特殊化を含む）のメソッドの戻り値の型の同じ位置の型に置き換え、それが実装自身の不透明な型ならさらに中身の型にする。実行時の表現は中身の型を直接返したときと同じ。
5. 戻り値の型に `impl Bounds` を持つメソッドがあるトレイトは `dyn` にできない（E2066、§8.10.3）。メソッドの引数の `impl Bounds` は書けない（E2082。型引数を使う）。

6. 戻り値の `impl Bounds` の中に、さらに `impl Trait` を入れ子に書ける：関連型の束縛（`impl Iterator[Item = impl Display]`）と `Fn` の戻り値（`impl Fn(i32) -> impl Display`）。実装のメソッドの型は、入れ子の位置も含めてトレイト側の境界を満たさなければならない（E2098）。

