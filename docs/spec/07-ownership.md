# 第7章　所有権・借用・ライフタイム

この章の規則は Tsurugi のメモリ安全性の中核である。

## 7.1 安全性の保証

**条項 7.1**：`unsafe` を含まないプログラム（標準ライブラリの監査済みの `unsafe` は除く）は、次のいずれも起こさない。

1. 解放済みのメモリの使用（use-after-free）・二重解放
2. ぶら下がった参照の参照外し
3. 初期化されていないメモリの読み出し
4. 配列・スライスの範囲外アクセス（実行時に検査してパニックする）
5. 同じ値への可変参照と他の参照の同時存在（エイリアスのある変更）
6. null の参照外し（null は存在しない）
7. データ競合（並行性は v0.1 では未実装、L-C 系）

これらの性質は、本章の静的検査（ムーブ検査・借用検査・初期化検査）と、§7.10 の実行時検査によって保証される。参照実装では、拒否されるべきプログラムの反例集（`tests/borrowck-reject/`）がこれを検証する。

## 7.2 所有権とムーブ

1. すべての値は、それを保持する変数・フィールド・要素（**所有者**）をちょうど1つ持つ。
2. `Copy` でない型の値を、代入・`let` の初期化・引数渡し・戻り値・構造体への格納・値で束縛するパターンで使うと、所有権が移る（**ムーブ**）。移動元の場所はムーブ済みになり、再び代入するまで使えない（E3001）。
3. `Copy` 型の値は、同じ操作でビットごとに複製され、元の場所は引き続き使える。
4. 部分的なムーブ：構造体・タプルのフィールド、およびパターンで束縛した列挙型のバリアントのフィールドを個別にムーブできる。ムーブされたフィールドは使えないが、残りのフィールドは使える。全体を使うとエラー（E3001）。ムーブされたフィールドに再び代入すれば、全体を再び使える。部分的にムーブされた値の残りのフィールドは、スコープの終わりにフィールドごとに（宣言順に）drop される。`let` のパターンで場所（変数・フィールド・参照の参照外し）を分割するときも、値を一時値に移さずその場所から束縛する。Copy の部分を取り出すだけなら元の値はそのまま使え、ムーブされるのは束縛した Copy でない部分だけである（`let R { a, .. } = r` のあとも `r` を使える）。
5. 次の場所からはムーブできない：参照の先（E3013）、添字の先（E3014、`v[i]` ではなく `v.remove(i)` や `mem.replace` を使う）、`Drop` を実装する型のフィールド（E3015）。
6. 借用されている値はムーブできない（E3006）。
7. ループの中でムーブすると、次の反復ではムーブ済みになる（E3001）。

```tsurugi
// error: E3001
fn consume(s: String) -> usize { s.len() }
fn main() {
    let s = String.from("abc")
    let n = consume(s)
    println("{} {}", n, s)
}
```

`clone()` で値を複製すれば、両方を使い続けられる。

### 7.2a Box の中身のムーブ

`Box[T]` の中身は `*b` で値としてムーブできる（v1.128）。中身が `Copy` でない値として使われる（変数の初期化・代入・引数・戻り値など）とき、`Box` そのものをムーブして中身を取り出す（`Box.into_inner(b)` と同じ）。以後 `b` は使えない（E3001。代入し直せば再び使える）。

```tsurugi
enum List { Nil, Cons(String, Box[List]) }
fn last(l: List) -> Option[String] {
    match l {
        List.Nil => None
        List.Cons(s, rest) => match *rest {     // 中身を移して照合する
            List.Nil => Some(s)
            more => last(more)
        }
    }
}
fn main() {
    let b = Box.new(String.from("x"))
    let s = *b                                  // b はムーブされた
    let l = List.Cons(String.from("a"), Box.new(List.Cons(String.from("b"), Box.new(List.Nil))))
    assert(s == "x" && last(l) == Some(String.from("b")))
}
```

1. 中身をムーブするのは、`*b` のほか、`Box` を自動で参照外しする式が値として使われるときである。`self` を値で取るメソッドの受け手（`b.consume()`）、`Box` の中の構造体のフィールド（`b.f`・`(*b).f`）、`Box[Box[T]]` の `**b` がこれに当たる。
2. `match`・`if let`・`let` の対象が `Box` の中身で、パターンに値でムーブする束縛があれば、`Box` ごとムーブして中身を照合する。値でムーブする束縛がなければ（`ref` の束縛や `Copy` の値だけなら）、中身を借りて照合し、`Box` は残る。
3. 中身が `Copy` なら複製するだけで、`Box` はムーブしない。参照の先の `Box`（`&Box[T]`）から中身をムーブすることはできない（E3013）。借用されている `Box` の中身はムーブできない（E3006）。
4. クロージャの本体が `Box` の中身をムーブすれば、そのクロージャは `Box` を値で捕捉し、`FnOnce` になる。
5. `Box[T]` の変数（値で束縛した変数・引数・クロージャの引数。`T` は大きさが決まり型引数を含まない）が、中身へのアクセス（`b.f`・`b.m()`・`*b`）としてだけ使われ、`Box` として丸ごと使われず（渡す・ムーブする・代入する・借りる）、クロージャに捕捉されず、ガードのある腕で束縛されないなら、中身のフィールドを Rust と同じく個別にムーブできる（v1.144）。ムーブしたフィールドは使えず（E3001）、残りのフィールドは読み書きでき、`*b = v` やフィールドへの代入で入れ直せる。残りのフィールドはスコープの終わりにフィールドごとに drop される。処理系はこのような変数を束縛するときに中身を取り出して普通の局所変数として持つ（`Box` の領域はそのとき解放する。drop の順序は変わらない）。
5a. 5 に当たらない `Box`（丸ごとも使う変数、式の途中の `Box` など）では、中身の一部（フィールド）だけをムーブしても `Box` 全体をムーブする。残りのフィールドは、取り出した式を含む文の終わりで drop され、同じ `Box` から別のフィールドをもう一度ムーブすることはできない（E3001）。複数のフィールドを取り出すには `let S { a, b, .. } = *bx` のように分解する。

```tsurugi
struct Node { v: i32, next: Option[Box[Node]] }
struct List { head: Option[Box[Node]] }
impl List {
    fn pop(&mut self) -> Option[i32] {
        self.head.take().map(|n| {
            self.head = n.next      // n.next だけをムーブ
            n.v                     // 残りのフィールドは使える
        })
    }
}
fn main() {
    let mut l = List { head: Some(Box.new(Node { v: 1, next: Some(Box.new(Node { v: 2, next: None })) })) }
    assert(l.pop() == Some(1) && l.pop() == Some(2) && l.pop().is_none())
}
```
6. `Box[dyn Trait]` などの大きさの決まらない中身はムーブできない（`Box[dyn FnOnce…]` の呼出しは §8.10.6）。

## 7.3 drop（後始末）

1. 所有者の寿命が終わるとき、その値が `Drop` を実装していれば `Drop.drop(&mut 値)` を呼び、その後でフィールド・要素を再帰的に drop する。`Drop` を実装しない型でも、drop が必要なフィールドを持てば、それらを drop する。
2. **順序**：
   - 1つのスコープの局所変数は、**宣言の逆順**に drop する（シャドーイングで隠れた変数も含む）。
   - 構造体・タプルのフィールドは宣言順、配列の要素は添字の昇順に drop する。
   - 関数の引数は、関数の終わりに局所変数の後で drop する。
   - 一時的な値（式の途中で作られて名前を持たない値）は、その値を含む**文の終わり**で drop する。ただし `let` の初期化式で参照を取られた一時的な値（`let x = &式`、`let s: &[]i32 = &[1, 2]`。入れ子の構造体式・タプル式・配列式の中の `&式` も含む）は、その変数のスコープの終わりまで延長される。関数の引数の中の一時値（`let r = id(&S { … })`）は延長されないので、その借用を文の後で使うと E3003（`temporary value dropped while borrowed`）となる。
3. ムーブされた値は、移動元では drop しない。部分的にムーブされた値（§7.2）は、ムーブされていないフィールドだけを宣言順に drop する。条件によってムーブされたかどうかが変わる変数は、実行時の **drop フラグ** で管理し、二重解放も解放漏れも起こさない。
4. `return`・`break`・`continue`・`?` でスコープを抜けるときも、抜けるスコープの値を上の順で drop する。
5. パニックしたときは drop を実行しない（プロセスを停止する、§9.5）。
6. `std.mem.forget(v)` は `v` を drop せずに所有権を放棄する（メモリリークは安全性を損なわない）。
7. `let _ = e` の `e` の値は、名前のない変数として保持され、スコープの終わりで drop される。

注：Rust では `let _ = e` の値は直ちに drop されるが、Tsurugi では名前を持つ変数と同じくスコープの終わりまで生存する。

```tsurugi
struct Noisy { name: &'static str }
impl Drop for Noisy { fn drop(&mut self) { println("drop {}", self.name) } }
fn main() {
    let _a = Noisy { name: "a" }
    let _b = Noisy { name: "b" }
    println("end")
}   // "end"、"drop b"、"drop a" の順に出力する
```

## 7.4 借用

参照を作ることを**借用**という。`&e` は共有借用、`&mut e` は可変借用である。借用は**ローン**（貸し出し）を作り、ローンはその参照（とそこから派生した参照）が使われうる間、生きている。

**条項 7.4（借用規則）**：プログラムのどの地点においても、場所 `p` について次が成り立たなければならない。

1. `p` の生きている可変ローンがある間、`p`（とその部分・それを含む場所）に、そのローンを経由しない読み出し・書き込み・借用・ムーブをしてはならない（E3016・E3017・E3002）。
2. `p` の生きている共有ローンがある間、`p` に書き込み・可変借用・ムーブをしてはならない（E3002・E3018・E3006）。読み出しと共有借用はできる。
   - drop の必要な値（`String`・`Vec` など）への代入 `s = v` は、古い値の drop と書込みからなるが、借用との衝突は代入の誤り E3018 として1つだけ報告する（v1.135。以前は E3003 も重ねて報告していた）。
3. 不変の変数（`mut` なし）は可変借用できない（E3011）。共有参照の先は変更・可変借用できない（E3012）。ただし `&mut` の参照外しを経由した場所（`*s.p`・`*r[0]`・`*t.0`、`s.p: &mut T`）の変更・可変借用では、その参照を持つ変数は `mut` でなくてよい（変更するのは参照の先で、参照そのものではない）。参照そのものの入れ替え（`s.p = &mut b`）には `mut` が要る（E3010）。経路の途中に共有参照があれば E3012 である。
4. 参照は参照先の値より長く生存できない（E3003・E3004）。

場所の重なりはパス単位で判定する。`a.x` の借用と `a.y` の変更は衝突しない。`v[i]` と `v[j]` は同じ場所の部分とみなす（添字は区別しない）。配列・スライスのパターンの要素（先頭からの位置・末尾からの位置）と残りは、照合で確かめた長さの下限から重ならないとわかるときだけ別の場所とみなす。
ムーブした値・一部をムーブした値は、添字（`v[i]`）や参照外しを通しても使えない（E3001）。

## 7.5 非字句的なライフタイム（NLL）

**条項 7.5**：ローンが生きている範囲は、字句的なスコープではなく、**制御フローの上で参照が最後に使われうる地点まで**である。

```tsurugi
fn main() {
    let mut v = Vec[i32].new()
    v.push(1)
    let first = &v[0]
    println("{}", first)   // first の最後の使用
    v.push(2)              // ここではローンは終わっているので可
}
```

**二段階借用**：メソッド呼出しの暗黙の `&mut self`（自動的な可変借用）は、引数の評価が終わるまでは共有借用として扱い、呼出しの直前に可変借用になる。そのため `v.push(v.len())` や `self.log(format("{}", self.name))` は正しい（引数の評価が複数の基本ブロックにまたがってもよい）。呼出しの時点で引数がまだ借用を保持していれば衝突する（`n.f(&n.x)` は E3002）。

**解放と借用の生存期間**：スコープの終わりの drop は、その値の解放処理が参照の先を読む可能性がある場合だけ、値に含まれる参照を生かす。標準ライブラリの入れ物（`Vec`・`Box`・`Rc`・`HashMap` など）の解放は中身を解放するだけなので、`Vec[&T]` の drop は `T` への借用を延ばさない（`let ks = m.keys()` の後で `m` を変更できる。`ks` を使い終えていれば）。

**暗黙の再借用**：`&mut T` 型の変数を `&mut T` が期待される位置（関数の引数など）に渡すと、ムーブではなく再借用 `&mut *r` として扱う。呼出しの後も `r` を使える。

```tsurugi
fn add_one(x: &mut i32) { *x += 1 }
fn main() {
    let mut n = 0
    let r = &mut n
    add_one(r)
    add_one(r)          // r はムーブされていない
    let mut v = Vec[usize].new()
    v.push(v.len())     // 二段階借用
    assert(n == 2 && v[0] == 0)
}
```

**反復子の無効化**：コレクションを反復している間（反復子がコレクションを借用している間）に、そのコレクションを変更することはできない。

```tsurugi
// error: E3002
fn main() {
    let mut v = Vec[i32].new()
    v.push(1)
    for x in &v {
        v.push(*x)
    }
}
```

## 7.6 ライフタイム

1. ライフタイムは参照が有効な区間（プログラムの地点の集合）を表す。名前を付けたライフタイムは `'a` のように書く。
2. ジェネリクスのライフタイム引数は `fn f['a](x: &'a str) -> &'a str`、`struct S['a]` のように宣言する。宣言していないライフタイムを使うとエラー（E3009）。
3. 関数本体の中ではライフタイムを書けない。すべて推論する。
4. 構造体・列挙型のフィールドに参照を置くときは、ライフタイム引数が必須である（E3008）。そのような型の値は、ライフタイム引数が表す区間より長く生存できない。

```tsurugi
struct Parser['a] { src: &'a str, pos: usize }
impl['a] Parser['a] {
    fn rest(&self) -> &'a str { self.src }
}
fn main() {
    let text = String.from("abc")
    let p = Parser { src: text.as_str(), pos: 0 }
    assert(p.rest().len() == 3 && p.pos == 0)
}
```

## 7.7 シグネチャのライフタイムの省略と推論

**条項 7.7**：関数のシグネチャで参照のライフタイムを省略した場合、次のように決める。

1. 引数の中の省略されたライフタイムは、それぞれ別の新しいライフタイム引数になる。
2. 戻り値の中の省略されたライフタイムは：
   - メソッドで `&self` または `&mut self` を取るなら、`self` のライフタイムとする。
   - そうでなく、引数の中の参照（ライフタイム）がちょうど1つなら、それとする。
   - そうでなく、引数に参照がなければ、エラー（E3007：借用元になる引数がない）。`'static` を明示するか、所有する型を返す。
   - それ以外（参照の引数が複数）は、**公開関数**ではエラー（E3007）。**非公開関数**では次項の推論を行う。
3. 非公開関数（`pub` でない関数）では、本体から戻り値の参照が実際にどの引数から来るかを調べ、その引数のライフタイムに紐づける（**最小の制約の推論**）。推論は呼出し元の検査に使われるが、シグネチャの意味として公開されない。
4. 再帰する非公開関数では、戻り値をすべての参照引数に紐づける（保守的な推論）。
5. 推論で決められない場合は必ず注釈を求める。推論器の判断で安全性を緩めることはない。
6. **impl の見出し**（Self 型と実装するトレイト）で省略したライフタイム（`&T` のライフタイム、`'_`、ライフタイム引数を持つ型の引数そのものの省略）は、それぞれ別の新しい impl のライフタイム引数になる。`impl Add[&str] for Text` は `impl['a] Add[&'a str] for Text`、`impl Display for View['_]` と `impl View` は `impl['a] Display for View['a]`・`impl['a] View['a]` と同じ。impl の中のメソッドのシグネチャの省略は 1〜5 に従う（`&self` を取るメソッドが返す参照は `self` のライフタイム）。

```tsurugi
// error: E3007
pub fn longest(a: &str, b: &str) -> &str {
    if a.len() > b.len() { a } else { b }
}
fn main() {}
```

注釈すれば受け入れられる：`pub fn longest['a](a: &'a str, b: &'a str) -> &'a str`。

```tsurugi
use std.ops.Add
use std.fmt.{Display, Formatter}
struct Text { s: String }
impl Add[&str] for Text {
    type Output = Text
    fn add(self, o: &str) -> Text { Text { s: format("{}{}", self.s, o) } }
}
struct View['a] { s: &'a str }
impl View {
    fn first(&self) -> &str { &self.s[0..1] }
}
impl Display for View['_] {
    fn fmt(&self, f: &mut Formatter) -> std.fmt.Result { write(f, "<{}>", self.s) }
}
fn main() {
    let t = Text { s: String.from("a") } + "b"
    let v = View { s: t.s.as_str() }
    assert(format("{}{}", v, v.first()) == "<ab>a")
}
```

## 7.8 ライフタイムの関係の検査

1. 参照の型 `&'a T` は、`T` に含まれる参照が `'a` より長く生存することを要求する。借用 `&x`（`x: T`）を作るとき、この関係を検査する。
2. 関数の本体は、シグネチャから分かるライフタイムの関係だけを仮定して検査する。たとえば `'a` のデータを `'b` の参照として返すには、`'a` が `'b` より長く生存することが必要で、それが示せなければエラー（E3020）。
3. シグネチャから分かる関係には、引数の型から導かれるもの（implied bounds）を含む：引数の型に `&'s X` があれば、`X` に含まれるライフタイムはすべて `'s` より長く生存する（1 により、呼出し側がそのような値を作れた時点で成り立っている）。たとえば `fn f['a, 's](x: &'s &'a i32) -> &'s i32 { *x }`、`impl['a] Ref['a, T] { fn deref(&self) -> &T { self.value } }` は受け入れられる。
4. **変性**：値を別の型の位置に置くとき（代入・引数・戻り値）、参照のライフタイムを短くできる（共変）。ただし次の位置では、ライフタイムが完全に一致しなければならない（不変、invariant）：
   - `&'a mut T` の `T`
   - 内部可変性の型（`UnsafeCell[T]`、それを含む `Cell[T]`・`RefCell[T]` など、§7.11）の引数
   - 構造体・列挙型のフィールドで、上の位置に現れる型引数・ライフタイム引数（たとえば `struct S['a] { c: Cell[&'a i32] }` の `'a`）

   生ポインタ `*const T`・`*mut T` の先は、変性の計算では共変とみなす（`Vec[T]`・`Box[T]`・`Rc[T]` は `T` について共変）。

```tsurugi
// error: E3020
use std.cell.Cell
fn shorten['a](c: &'a Cell[&'static i32]) -> &'a Cell[&'a i32] { c }
fn main() {}
```

5. **ライフタイムどうしの境界** `'b: 'a` は「`'b` は `'a` より長く生存する」ことを宣言する。型引数の並び（`fn f['a, 'b: 'a]`、`'b: 'a + 'c` で複数）か where 節（`where 'b: 'a`）に書く。`'a: 'static` も書ける。
   - 関数・メソッド・impl に書ける。本体はこの関係を仮定して検査する（2 のシグネチャから分かる関係に加わる）。
   - 呼出し側では、渡したライフタイムの間にこの関係が成り立たなければならない。成り立たなければ E3003（局所変数の借用が足りない）などになる。
   - 構造体・列挙型・トレイト・型の別名の定義には書けない（E3023）。型のライフタイムどうしの関係はフィールドの型から導かれる（`&'a &'b T` は `'b: 'a` を要求する。1）。
6. **トレイトのメソッドの呼出しと実装の見出し**：トレイトのメソッドを呼ぶとき（`Wrap.from(x)`・`x.into()` など）、トレイトのシグネチャ（`fn from(value: T) -> Self`）に加えて、選ばれる実装の見出しが結び付けるライフタイムの関係も呼出し側に課す。`impl['a] From[&'a []i32] for Wrap['a]` なら、`Wrap.from(x)` の結果は `x` の借用と同じライフタイムを持ち、借用元より長く使えば E3003 である。実装の境界（`impl[T, U: From[T]] Into[U] for T` の `U: From[T]`）を満たす実装の見出しもたどる。見出しの `'static` は、対応する呼出し側のライフタイムに `'static` を要求する。
   - トレイトの実装のメソッドにも書けない（E3023）。トレイトを通した呼出しでは、トレイトの宣言にない境界は検査されないため。トレイトの宣言のメソッドには書け、呼出し側がそれを満たす。

```tsurugi
fn longer['a, 'b: 'a](x: &'a i32, y: &'b i32) -> &'a i32 { if *x > *y { x } else { y } }
fn keep['a](x: &'a i32) -> &'static i32 where 'a: 'static { x }
static K: i32 = 7
fn main() {
    let a = 1
    let b = 2
    assert(*longer(&a, &b) == 2 && *keep(&K) == 7)
}
```

```tsurugi
// error: E3003
fn longer['a, 'b: 'a](x: &'a i32, y: &'b i32) -> &'a i32 { if *x > *y { x } else { y } }
fn main() {
    let a = 1
    let r: &i32
    {
        let b = 2
        r = longer(&a, &b)
    }
    assert(*r == 2)
}
```

## 7.9 初期化

**条項 7.9（L-M-05）**：
1. 変数は、制御フローのすべての経路で値が代入された後でなければ、読み出し・借用・ムーブできない（E3005）。
2. ムーブされた後の変数は、再び代入するまで初期化されていないものとして扱う。
3. 不変の変数への代入は、初期化されていない状態からの1回だけ許す（E3010）。
4. 構造体は、すべてのフィールドを一度に初期化する（構造体リテラル）。フィールドごとに初期化することはできない。

## 7.10 実行時検査

静的に保証できない次の性質は、実行時に検査する。検査に失敗するとパニックする（§9.5）。

| 検査 | 条件 | パニックのメッセージ |
|---|---|---|
| 範囲検査 | 配列・スライス・`Vec` などの添字が長さ以上 | `index out of bounds: the len is N but the index is I` |
| 整数オーバーフロー | `+ - *`・単項 `-`・`/ %`（`MIN / -1`）の結果が型の範囲外 | `attempt to add with overflow` など |
| シフト量 | シフト量がビット幅以上 | `attempt to shift left with overflow` など |
| ゼロ除算 | 整数の `/` `%` の除数が 0 | `attempt to divide by zero` |
| `unwrap`・`expect` | `None`・`Err` に対して呼んだ | ``called `Option.unwrap()` on a `None` value`` など |
| `RefCell` の借用 | `borrow()` を可変の借用中に、`borrow_mut()` を他の借用中に呼んだ（§7.11） | ``already mutably borrowed: …``・``already borrowed: …`` |

1. 整数オーバーフローの検査はデバッグ・リリースのどちらでも既定で有効である。マニフェストの `[profile.debug]`・`[profile.release]` の `overflow = "wrap"`（または環境変数 `TSR_OVERFLOW=wrap`）で無効にでき、その場合は2の補数で折り返す。範囲検査とゼロ除算の検査は無効にできない。
2. 最適化により、検査が失敗しえないと証明できる箇所の検査は取り除かれる（例：`for i in 0..v.len() { v[i] }`）。
3. 折り返し・飽和・検査付きの演算が必要なときは、`wrapping_add`・`saturating_add`・`checked_add`（`Option` を返す）などのメソッドを使う。

```tsurugi
fn main() {
    let a: u8 = 200
    assert(a.checked_add(100) == None)
    assert(a.wrapping_add(100) == 44)
    assert(a.saturating_add(100) == 255)
}
```

## 7.11 内部可変性と共有所有

借用規則（§7.4）は、共有参照 `&T` を通した変更を禁じる。**内部可変性**の型は、この規則を型の中に閉じ込めた形で緩め、`&` を通した変更を安全に行えるようにする。どれも標準ライブラリの通常の型で、`use std.cell.{Cell, RefCell}` で使う。

**条項 7.11.1（UnsafeCell）**：`std.cell.UnsafeCell[T]` は内部可変性の土台である。`get(&self) -> *mut T` は中身への生ポインタを返し、その参照外しは `unsafe`（§11.1）である。処理系は `&UnsafeCell[T]` の先が変わらないとは仮定しない。`UnsafeCell[T]` は `T` について不変である（§7.8）。

**条項 7.11.2（Cell）**：`Cell[T]` は値を丸ごと出し入れする入れ物で、中身への参照を外に出さない。そのため実行時の検査なしに、常に安全に変更できる。

| メソッド | 条件 | 意味 |
|---|---|---|
| `Cell.new(v)` | | 作る |
| `c.get()` | `T: Copy` | 中身の複製 |
| `c.set(v)` | | 置き換える（元の値は drop） |
| `c.replace(v)` | | 置き換えて元の値を返す |
| `c.take()` | `T: Default` | 既定値と置き換えて元の値を返す |
| `c.update(f)` | `T: Copy` | `f(中身)` を書き込み、新しい値を返す |
| `c.swap(&d)` | | 2つの中身を入れ替える |
| `c.get_mut()`・`c.into_inner()` | `&mut self`・`self` | 検査なしに中身を得る |

**条項 7.11.3（RefCell）**：`RefCell[T]` は借用規則を**実行時に**検査する入れ物である。

1. `r.borrow()` は共有の借用 `Ref['a, T]`、`r.borrow_mut()` は可変の借用 `RefMut['a, T]` を返す。`Ref` は `Deref`、`RefMut` は `Deref`・`DerefMut` を実装し、drop されると借用が終わる。
2. 共有の借用はいくつでも同時に持てるが、可変の借用は他の借用と同時に持てない。違反すると呼出し元の位置でパニックする（§7.10）。パニックの代わりに `Result` で受け取るには `try_borrow()`・`try_borrow_mut()`（失敗は `BorrowError`）を使う。
3. `Ref`・`RefMut` は借用元の `RefCell` より長く生存できず、それらを通した参照も `Ref`・`RefMut` より長く生存できない（静的に検査する、E3003）。
4. このほか `replace`・`take`・`swap`・`get_mut`・`into_inner`・`is_borrowed`、`Ref.clone(&r)` を持つ。

```tsurugi
use std.cell.{Cell, RefCell}
struct Counter { hits: Cell[i32], log: RefCell[Vec[String]] }
impl Counter {
    // &self のまま記録できる
    fn hit(&self, s: &str) {
        self.hits.set(self.hits.get() + 1)
        self.log.borrow_mut().push(s.to_string())
    }
}
fn main() {
    let c = Counter { hits: Cell.new(0), log: RefCell.new(Vec.new()) }
    c.hit("a")
    c.hit("b")
    assert(c.hits.get() == 2 && c.log.borrow().len() == 2)
    let r = c.log.borrow()
    assert(c.log.try_borrow_mut().is_err())
    assert(r[0].as_str() == "a")
}
```

**条項 7.11.4（Rc）**：`Rc[T]` は参照カウントによる共有所有のポインタである。

1. `clone()` で強参照の数を増やし、最後の強参照が drop されたときに中身を drop する。
2. 中身へは共有参照でのみアクセスできる（`DerefMut` を実装しないため、`*r = v` や `r.push(…)` は E2059、§5.4.5）。共有したまま変更するには `Rc[RefCell[T]]`・`Rc[Cell[T]]` とする。
3. `Rc.strong_count(&r)`・`Rc.weak_count(&r)`・`Rc.ptr_eq(&a, &b)`、他に参照がなければ中身を可変で得る `Rc.get_mut(&mut r)`（`Option`）、強参照が1つなら中身を取り出す `Rc.try_unwrap(r)`（`Result`）を持つ。
3a. **書込み時の複製**（`T: Clone`、v1.122）：`Rc.make_mut(&mut r)` は中身への可変参照 `&mut T` を返す。ほかに強参照があれば中身を複製した新しい領域に `r` を付け替え（ほかの `Rc` は元の値のまま）、強参照が `r` だけで弱参照があれば中身を（複製せずに）新しい領域へ移して、その弱参照を切り離す（以後 `upgrade()` は `None`）。どちらもなければ複製も移動もしない。`Rc.unwrap_or_clone(r)` は、強参照が `r` だけなら中身を取り出し、そうでなければ中身を複製して返す（`r` は drop する）。`Arc`（§7.12.5）も同じ2つを持つ。
4. `Rc[T]` は `Rc[dyn Trait]` に型強制できる（§8.10.2）。`Rc[dyn Fn…]` は呼べる（§8.10.6）。表現は中身へのポインタ1つ（`dyn` なら vtable との組）で、参照の数は同じ領域の中身の直前に置く。
5. **スライス・str を指す Rc**：`Rc[[N]T]` は `Rc[[]T]` に型強制できる（`Box`・`Arc` も同じ。要素の型は変わらない、E2001）。`Rc[[]T]` は `From[Vec[T]]`・`From[&[]T]`（`T: Clone`）・`From[Box[[]T]]`・`FromIterator[T]`（`collect()`）で、`Rc[str]` は `From[&str]`・`From[String]` で作る。中身は参照の数と同じ領域に1回の確保で置き（`Vec` の要素は移し、`&[]T` は複製する）、表現は（中身の先頭, 長さ）の組である。最後の強参照が drop されると要素をすべて drop する。`Rc[str]` は `Borrow[str]` を実装するので、`HashMap[Rc[str], V]` を `&str` で引ける（文字列のインターン）。`Rc[str]` は `Send` でない（E2020）。`Arc[[]T]`・`Arc[str]` も同じ From・`FromIterator` を持ち、`T: Send + Share` なら別のスレッドへ送れる。

**条項 7.11.5（Weak）**：`std.rc.Weak[T]` は中身を生かさない弱参照である。

1. `Rc.downgrade(&r)` で作り、`w.upgrade()` で、中身がまだ生きていれば `Some(Rc)` を、drop 済みなら `None` を得る。`Weak.new()` はどの値も指さない弱参照を作る。
2. 強参照が0になると中身を drop し、強参照・弱参照がともに0になると領域を解放する。中身の drop の中で最後の弱参照が drop されても、領域は二重に解放されない。
3. 循環参照（親子の相互参照など）は、片方向を `Weak` にすることでリークを防げる。`Rc` だけで循環を作るとメモリリークを起こしうる（安全性は損なわない）。

```tsurugi
use std.cell.RefCell
use std.rc.Weak
struct Node { parent: RefCell[Weak[Node]], children: RefCell[Vec[Rc[Node]]] }
fn main() {
    let leaf = Rc.new(Node { parent: RefCell.new(Weak.new()), children: RefCell.new(Vec.new()) })
    {
        let root = Rc.new(Node { parent: RefCell.new(Weak.new()), children: RefCell.new(Vec.new()) })
        *leaf.parent.borrow_mut() = Rc.downgrade(&root)
        root.children.borrow_mut().push(leaf.clone())
        assert(leaf.parent.borrow().upgrade().is_some())
    }
    // root は drop された（leaf からは弱参照だけ）
    assert(leaf.parent.borrow().upgrade().is_none())
}
```

**条項 7.11.6（OnceCell・LazyCell）**：
1. `std.cell.OnceCell[T]` は1回だけ書き込める入れ物である。`get(&self) -> Option[&T]`、`set(&self, v) -> Result[(), T]`（既に書き込まれていれば `Err(v)`）、`get_or_init(&self, f) -> &T`、`get_or_try_init(&self, f) -> Result[&T, E]`（`f` が `Err` を返せば空のまま）、`get_mut`・`take`・`into_inner` を持つ。書き込んだ後の中身は変わらないので、`&self` から得た `&T` はセルが生きている間有効である（セルより長くは生きられない、E3003）。
2. `get_or_init` の `f` の中で同じセルを初期化すると、パニックする。
3. `std.cell.LazyCell[T, F = fn() -> T]` は、初めて参照外しされたとき（`Deref`、または `LazyCell.force(&c)`）に `f` を1回だけ呼んで値を作る。`LazyCell.into_inner(c)` は作った値を `Ok` で、まだ作っていなければ `f` を `Err` で返す。
4. どちらも `Share` でない（スレッド間では `std.sync.OnceLock`・`LazyLock` を使う、§7.12.10）。

`Cell`・`RefCell`・`Rc` はスレッドをまたいで使えない（`Share`・`Send` でない、§7.12）。スレッド間で共有するには `std.sync` の `Arc`・`Mutex` などを使う。

## 7.12 スレッドと共有

所有権と借用の規則は、スレッドをまたぐ場合にもそのまま働く。2つの**自動トレイト** `Send`・`Share` が、ある型の値をスレッド間で受け渡してよいか、共有してよいかを表し、データ競合をコンパイル時に排除する。

**条項 7.12.1（Send・Share）**：`std.marker.Send` は「値の所有権を別のスレッドへ移してよい」、`std.marker.Share` は「共有参照 `&T` を複数のスレッドから同時に使ってよい」ことを表す。どちらもプレリュードにある `unsafe trait`（§11.1）である。明示的な実装がない型については、処理系が次の規則で構造的に判定する。

| 型 | `Send` | `Share` |
|---|---|---|
| 基本型・`str`・関数・関数ポインタ | 満たす | 満たす |
| 生ポインタ `*const T`・`*mut T` | 満たさない | 満たさない |
| `&T` | `T: Share` のとき | `T: Share` のとき |
| `&mut T` | `T: Send` のとき | `T: Share` のとき |
| 配列・スライス・タプル | すべての要素が満たすとき | 同左 |
| 構造体・列挙型 | そのトレイトの明示的な実装があればそれに従い、なければすべてのフィールドが満たすとき（再帰する型は、判定中の型に戻ったら満たすとみなす） | 同左。ただし `UnsafeCell[T]` は満たさない |
| クロージャ | 捕捉したすべての値（参照で捕捉したものはその参照）が満たすとき | 同左 |
| `dyn Tr` | `dyn Tr + Send` と書いたとき、または `Tr` の上位トレイトに `Send` があるとき | `dyn Tr + Share` と書いたとき、または `Tr` の上位トレイトに `Share` があるとき |
| 型引数・関連型 | 境界（§8.1）にあるとき | 同左 |

この規則により、`Rc[T]`（生ポインタを持つ）は `Send` でも `Share` でもなく、`Cell[T]`・`RefCell[T]`（`UnsafeCell` を持つ）は `Share` でない。`Vec[T]`・`Box[T]`・`String`・`HashMap[K, V]` は要素が満たせば満たす（標準ライブラリが `unsafe impl` で宣言する）。境界を満たさなければ E2020 とし、クロージャならどの捕捉が原因かを注記に示す。

**条項 7.12.2（unsafe impl）**：`unsafe trait` を実装するには `unsafe impl` と書く。`unsafe trait` でないトレイトを `unsafe impl` で実装すること、`unsafe trait` を `impl` で実装すること、固有の impl を `unsafe` にすることは E2067 である。生ポインタで領域を所有する型は、それが健全であるときに限り、`// SAFETY:` コメントとともに `unsafe impl[T: Send] Send for MyBox[T] {}` のように宣言する。

**条項 7.12.3（型のライフタイムの境界）**：境界にはライフタイムを書ける（`T: 'static`、`F: FnOnce() + Send + 'static`）。`T: 'a` は「`T` に含まれるすべての参照が `'a` より長く生存する」ことを要求する。呼出し元で、型引数に含まれる参照が足りなければ E3003（引数から借りた参照が `'static` に足りなければ E3020）、呼出し元の型引数 `U` に `U: 'static` の境界がなければ E3022 とする。境界は推移的に効く：`T: Tr` を要求したとき、`Tr` を満たす実装が `impl[T: 'static] Tr for T` のように型引数に `'static` を課していれば、渡した型にも同じ要求が及ぶ。具体型を `dyn Tr` に型強制するときも同じである（`std.any.Any`、§13.10a）。

**条項 7.12.4（スレッド）**：`std.thread.spawn(f)` は `f` を新しいスレッドで実行し、`JoinHandle[T]` を返す。`f: FnOnce() -> T + Send + 'static`、`T: Send + 'static` である。すなわちスレッドへは値を**ムーブ**して渡し、局所変数への参照は渡せない（局所変数を借用するにはスコープ付きスレッドを使う、§7.12.9）。

1. `h.join()` はスレッドの終了を待ち、`f` の戻り値を返す。`join` せずに `JoinHandle` を drop すると、スレッドは切り離されて動き続ける。`main` が戻るとプロセスが終わり、残ったスレッドも終わる。
2. スレッドの中でパニックすると、プロセス全体がパニックの終了コード（101）で終わる。
3. このほか `sleep_ms(ms)`・`sleep_ns(ns)`・`yield_now()`・`available_parallelism()` を持つ。

**条項 7.12.5（Arc）**：`std.sync.Arc[T]` は参照数をアトミックに数える `Rc`（§7.11.4）で、`T: Send + Share` なら `Send`・`Share` である。`Rc` と同じ操作（`clone`・`Deref`・`strong_count`・`weak_count`・`downgrade`・`ptr_eq`・`get_mut`・`try_unwrap`・`make_mut`・`unwrap_or_clone`）と、弱参照 `std.sync.Weak[T]`（`upgrade`）を持つ。中身へは共有参照でのみアクセスでき、変更するには `Mutex`・アトミック型（`std.atomic`）と組み合わせる。`Rc` と同じく `Arc[dyn Trait + Send + Share]` に型強制でき（§8.10.2）、スレッド間で共有するトレイトオブジェクトに使える。自動トレイトを書かない `Arc[dyn Trait]` は `Send` でない（E2020）。

**条項 7.12.6（Mutex・Condvar）**：`std.sync.Mutex[T]` は中身への排他的なアクセスを与えるロックで、`T: Send` なら `Send`・`Share` である。

1. `m.lock()` はロックを取り（他のスレッドが持っていれば待ち）、`MutexGuard['a, T]` を返す。ガードは `Deref`・`DerefMut` を実装し、drop されるとロックが外れる。ガードは `Mutex` より長く生存できない（E3003）。`try_lock()` は待たずに `Option` を返す。
2. 同じスレッドで2回ロックするとデッドロックする。ロック中のパニックはプロセスを終えるため、ロックの「毒」状態はない。
3. `std.sync.Condvar` は、条件が成り立つまでロックを手放して待つ。`cv.wait(guard)` はロックを外して通知を待ち、取り直したガードを返す（通知がなくても戻りうる）。`cv.wait_while(guard, f)` は `f(&mut 中身)` が true の間待つ。`notify_one()`・`notify_all()` で起こす。`cv.wait_timeout(guard, dur)` は通知か時間切れ（`std.time.Duration`）まで待ち、取り直したガードと `WaitTimeoutResult` の組を返す。戻ったときに `dur` が過ぎていれば `timed_out()` が true である。`cv.wait_timeout_while(guard, dur, f)` は `f` が true の間、時間切れまで待ち、時間切れのときにまだ `f` が true なら `timed_out()` が true である。
4. `std.sync.RwLock[T]` は、複数の読み手か1つの書き手にアクセスを与えるロックで、`T: Send` なら `Send`、`T: Send + Share` なら `Share` である。`l.read()` は `RwLockReadGuard`（`Deref`）を、`l.write()` は `RwLockWriteGuard`（`Deref`・`DerefMut`）を返し、`try_read()`・`try_write()` は待たずに `Option` を返す。書き手が待っている間は新しい読み手を入れない（書き手は飢えない）。読みロックを持ったまま同じスレッドで書きロックを取るとデッドロックする。`get_mut()`・`into_inner()` はロックせずに中身を返す。
5. `std.sync.Barrier.new(n)` は n 個のスレッドの待ち合わせである。`b.wait()` は n 個のスレッドが `wait` にそろうまで待ち、そろうと全員が進む。各回でちょうど1つのスレッド（最後に来たもの）の `BarrierWaitResult.is_leader()` が true になる。同じ `Barrier` は次の回にもそのまま使える。n が 0 か 1 なら待たない。

**条項 7.12.7（チャネル）**：`std.sync.channel[T]()` は送り手 `Sender[T]` と受け手 `Receiver[T]` の組を返す。`Sender` は複製でき、複数のスレッドから送れる。

1. `tx.send(v)` は値を送る（待たない）。受け手が drop されていれば `Err(SendError { value })` で値を返す。
2. `rx.recv()` は値が来るまで待って受け取る。すべての送り手が drop され、残りの値もなければ `Err(RecvError)` を返す。`try_recv()` は待たずに `Result[T, TryRecvError]` を返す。`recv_timeout(dur)` は最長 `dur` 待ち、`recv_deadline(t)` は時刻 `t`（`std.time.Instant`）まで待つ。値が来なければ `Err(RecvTimeoutError.Timeout)`、すべての送り手が drop されて残りの値もなければ `Err(RecvTimeoutError.Disconnected)` を返す。容量 0 のチャネルでも、待っている間は送り手に受け手がいるものとして扱う。
3. 1つの送り手が送った値は送った順に受け取られる。`for v in rx`・`rx.iter()` は、すべての送り手が drop されるまで値を順に返す。
4. 仕事（クロージャ）を別のスレッドへ送るには `Box[dyn FnOnce() + Send]`（§8.10.6）を値として送る。`+ Send` がなければ Box は `Send` でなく、チャネルを別のスレッドへ渡せない（E2020）。
5. 容量に上限のあるチャネル：`std.sync.sync_channel[T](n)` は `SyncSender[T]` と `Receiver[T]` の組を返す。受け取られていない値が n 個あると、`tx.send(v)` は受け手が取り出すまで待つ。`tx.try_send(v)` は待たずに、いっぱいなら `Err(TrySendError.Full(v))`、受け手がいなければ `Err(TrySendError.Disconnected(v))` を返す。n が 0 なら、受け手が `recv` で待っているときにだけ値を渡す（待ち合わせ）。受け手が drop されると、待っている送り手は `Err(SendError { value })` で戻る。

```tsurugi
use std.sync.{Arc, Mutex, channel}
fn main() {
    let (tx, rx) = channel[Box[dyn FnOnce() + Send]]()
    let total = Arc.new(Mutex.new(0))
    let worker = std.thread.spawn(move || {
        for job in rx {
            job()
        }
    })
    for i in 1..=4 {
        let total = total.clone()
        tx.send(Box.new(move || { *total.lock() += i })).unwrap()
    }
    std.mem.drop(tx)
    worker.join()
    println("{}", *total.lock())
}
```

**条項 7.12.8（static）**：可変でない `static`（§3.5）は複数のスレッドから同時に参照されうるので、その型は `Share` でなければならない（E2068）。`static mut` は `unsafe` でしか使えないので、この制限を受けない。

**条項 7.12.9（スコープ付きスレッド）**：`std.thread.scope(f)` は、局所変数を借用するスレッドを作る区間である。`f` には `&Scope['env]` が渡され、`s.spawn(g)` で起動したスレッドの `g` と戻り値は `'env` の間有効なデータ（`scope` の外の局所変数への参照など）を借用できる（`g: FnOnce() -> T + Send + 'env`、`T: Send + 'env`）。

1. `scope` は、`f` が戻った後、`f` の中で起動されたすべてのスレッドの終了を待ってから `f` の戻り値を返す。`s.spawn` が返す `ScopedJoinHandle[T]` の `join()` で個別に待って戻り値を受け取ることもできる（`is_finished()` で終了を確かめられる）。
2. スレッドが借用している変数は、`f` の中では借用規則に従って使えない（スレッドは `f` が戻った後も動きうるため、`'env` は `f` の本体全体にわたる）。`scope` が戻った後は再び使える。
3. `f` の中の局所変数、および `f` が値で捕捉した変数（`move |s| …`）は、スレッドより先に解放されるので、スレッドから借用できない（E3003・E3021）。
4. 捕捉した参照を `'env` の間スレッドへ渡せるのは、`scope` に直接渡したクロージャと、`s.spawn` に直接渡したクロージャ（起動したスレッドの本体）だけである。どちらも一度だけ呼ばれ、`scope` はすべてのスレッドを待ってから戻る。`&Scope` を受け取る別のクロージャや、スレッドの中で作った別のクロージャを通すと、捕捉した参照を渡せない（E3020。2回呼べば同じ変数を2つのスレッドが可変借用できてしまうため）。
5. **入れ子**：起動したスレッドの中から、同じ `Scope` で `s.spawn` できる（`s` は `&Scope` なのでコピーして捕捉される、§5.11.1）。スレッドが捕捉した参照は孫のスレッドへ渡せる。ただし `s.spawn(f)` の `f` の中で別の `Scope`（外側の `scope` の `s1` など）に `spawn` するときは、`f` が捕捉した参照を渡せない（E3020。`f` は内側の `scope` の間しか有効でない参照を捕捉しうるため）。スレッドの局所変数・値で捕捉した変数を孫のスレッドが借用することはできない（E3003・E3021）。
6. `Scope['env]` は `'env` について不変である（§7.8）。

```tsurugi
use std.atomic.{AtomicU64, Ordering}
fn sum_into['env](s: &'env std.thread.Scope['env], xs: &'env []u64, total: &'env AtomicU64) {
    if xs.len() <= 2 {
        total.fetch_add(xs.iter().fold(0, |a, b| a + *b), Ordering.SeqCst)
        return
    }
    let (a, b) = xs.split_at(xs.len() / 2)
    // 再帰的に分割し、片方を別のスレッドで処理する（入れ子のスコープ付きスレッド）
    s.spawn(move || sum_into(s, a, total))
    sum_into(s, b, total)
}
fn main() {
    let xs = [1u64, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    let total = AtomicU64.new(0)
    let mut out: Vec[u64] = Vec.new()
    std.thread.scope(|s| {
        sum_into(s, &xs, &total)
        s.spawn(|| {
            // スレッドが借用した out を、孫のスレッドへ渡す
            s.spawn(|| out.push(1))
        })
    })
    assert(total.load(Ordering.SeqCst) == 55 && out.len() == 1)
}
```

```tsurugi
use std.sync.{Arc, Mutex, channel}
use std.thread
fn main() {
    let total = Arc.new(Mutex.new(0))
    let (tx, rx) = channel()
    let mut hs = Vec.new()
    for id in 0..4 {
        let total = total.clone()
        let tx = tx.clone()
        hs.push(thread.spawn(move || {
            *total.lock() += id
            tx.send(id * 10).unwrap()
            id
        }))
    }
    std.mem.drop(tx)
    let mut sum = 0
    for h in hs { sum += h.join() }
    let mut got = rx.iter().to_vec()
    got.sort()
    assert(sum == 6 && *total.lock() == 6)
    assert(got.len() == 4 && got[3] == 30)
}
```

```tsurugi
fn main() {
    let data = [1, 2, 3, 4, 5, 6]
    let mut log: Vec[String] = Vec.new()
    let (a, b) = std.thread.scope(|s| {
        let h1 = s.spawn(|| data[0..3].iter().fold(0, |x, y| x + *y))
        let h2 = s.spawn(|| data[3..6].iter().fold(0, |x, y| x + *y))
        s.spawn(|| log.push(String.from("done")))
        (h1.join(), h2.join())
    })
    log.push(String.from("after"))
    assert(a + b == 21 && log.len() == 2)
}
```

**条項 7.12.10（OnceLock・LazyLock・Once）**：
1. `std.sync.OnceLock[T]` は、スレッド間で共有できる、1回だけ書き込める入れ物である。`T: Send + Share` なら `Share`、`T: Send` なら `Send` で、`static` に置ける（`static CONFIG: OnceLock[String] = OnceLock.new()`）。操作は `OnceCell`（§7.11.6）と同じ（`get`・`set`・`get_or_init`・`get_or_try_init`・`get_mut`・`take`・`into_inner`）に加え、初期化が終わるまで待つ `wait(&self) -> &T` を持つ。
2. 初期化は1つのスレッドだけが行う。ほかのスレッドが初期化中なら、`get_or_init`・`set`・`get_or_try_init` は終わるまで待つ。`get_or_try_init` の `f` が `Err` を返せば空に戻り、待っていたスレッドのどれかがもう一度初期化を試みる。初期化の書込みは、その後に `get` で中身を見たスレッドから見える（Release・Acquire、§13.8a）。`f` の中で同じ `OnceLock` を初期化しようとするとデッドロックする。
3. `std.sync.LazyLock[T, F = fn() -> T]` は、初めて参照外しされたとき（`Deref`、または `LazyLock.force(&x)`）に `f` を1回だけ呼んで値を作る。何スレッドが同時に触っても `f` は1回だけ呼ばれ、ほかのスレッドは値ができるまで待つ。`T: Send + Share` かつ `F: Send` なら `Share` で、`static` に置ける。`static TABLE: LazyLock[Vec[u32]] = LazyLock.new(|| …)` のように、実行時でないと作れない値（ヒープを使う値など、§3.5a）を `static` に置くのに使う。`LazyLock[Rc[T]]` のように `Share` でない型は `static` に置けない（E2068）。
4. `std.sync.Once` は処理を1回だけ実行する：`call_once(&self, f)` は、まだ実行していなければ `f` を実行し、ほかのスレッドが実行中なら終わるまで待つ。`is_completed()` は実行が終わったかを返す。

```tsurugi
use std.sync.{OnceLock, LazyLock}
use std.thread
static SQUARES: LazyLock[Vec[u64]] = LazyLock.new(|| {
    let mut v = Vec.new()
    for i in 0..10u64 { v.push(i * i) }
    v
})
static NAME: OnceLock[String] = OnceLock.new()
fn main() {
    let h = thread.spawn(|| SQUARES[3])
    assert(h.join() == 9 && SQUARES.len() == 10)
    assert(NAME.set(String.from("a")).is_ok())
    assert(NAME.set(String.from("b")).is_err())
    assert(NAME.get().unwrap() == "a")
}
```

**条項 7.12.11（スレッドごとの値）**：`std.thread.LocalKey[T]` はスレッドごとに別の値を持つ大域変数で、`static K: LocalKey[T] = LocalKey.new(init)` と宣言する（`init: fn() -> T`。関数か、捕捉のないクロージャ。捕捉するクロージャは E2054）。

1. `K.with(f)` は今のスレッドの値への共有参照を `f: FnOnce(&T) -> R` に渡し、`f` の結果を返す。値は各スレッドで最初に使うときに `init()` で作る。`with` は `&'static self` を取るので、局所変数の `LocalKey` には使えない（E3003）。
2. 参照は `f` の中でしか使えない：`f` の引数の生存期間は高階で（§8.12.1）、`K.with(|c| c)` のように参照を戻り値として持ち出すと E3024。値を変えるには `Cell`・`RefCell`（§7.11.5）で包む。
3. `T` は `Send`・`Share` でなくてよい（値はそのスレッドからしか見えない）。`LocalKey` 自身は関数ポインタしか持たないので `Share` で、`static` に置ける（§7.12.8）。取り出した `Rc` などをほかのスレッドへ送れないことは、ふつうどおり `Send` で検査する（E2020）。
4. 便利なメソッド：`LocalKey[Cell[T]]`（`T: Copy`）は `get`・`set`・`replace`、`LocalKey[RefCell[T]]` は `with_borrow`・`with_borrow_mut`・`set`・`replace`・`take`（`T: Default`）を持つ。
5. 後始末：スレッドが終わるとき、そのスレッドで作った値を、作った順と逆の順に drop する。`std.thread.spawn`・`scope` のスレッドでは `f` が戻った後、`join` に戻り値が見える前。最初のスレッドでは `main` が戻った後（`std.process.exit` やパニックでは drop しない）。drop の中では、まだ drop していない値は使えるが、drop 済み・まだ作っていない値は使えない。
6. `K.try_with(f)` は `with` と同じだが、5 の使えない場合に `Err(AccessError)` を返す（`f` は呼ばない）。`with` はその場合パニックする。`init` の中で同じ `K` を使うとパニックする。

```tsurugi
use std.cell.Cell
use std.thread.LocalKey
static CALLS: LocalKey[Cell[u32]] = LocalKey.new(|| Cell.new(0))
fn count() -> u32 { CALLS.with(|c| { c.set(c.get() + 1); c.get() }) }
fn main() {
    count()
    count()
    let other = std.thread.spawn(|| count()).join()
    assert(CALLS.get() == 2 && other == 1)
}
```

**条項 7.12.12（スレッドの取っ手・一時停止）**：`std.thread.Thread` はスレッドへの共有の取っ手で（複製は参照数を増やすだけ。`Send`・`Share`）、`id()`・`name()`・`unpark()` を持つ（v1.172）。

1. `std.thread.current()` は今のスレッドの `Thread` を返す。`spawn`・`Scope.spawn`・`Builder` で作ったスレッドでは作るときに決めたもの（`JoinHandle.thread()`・`ScopedJoinHandle.thread()` と同じもの）、最初のスレッドでは識別子 1・名前 `"main"` のもの。スレッドごとの値（条項 7.12.11）の後始末の最中に呼ぶと、名前のない新しい取っ手を返す。
2. `ThreadId` はプロセスの中で一意で再利用しない（`Debug`・`Clone`・`Copy`・`Eq`・`Hash`・`Ord`）。最初のスレッドは `ThreadId(1)` で、作ったスレッドは 2 から順に振る。
3. `name()` は `Option[&str]` で、`Builder.name(s)` で付けた名前（付けなければ None）。`Thread` から借りるので、`let n = current().name()` は一時値の借用で E3003。
4. `std.thread.Builder.new()` に `name(String)`・`stack_size(usize)`（希望。今の処理系は記録するだけ）を付け、`spawn(f)` は `Result[JoinHandle[T], io.Error]`、`spawn_scoped(s, f)` は `Result[ScopedJoinHandle[T], io.Error]` を返す（スレッドを作れなければ `Err`。`std.thread.spawn` はパニックする）。
5. 一時停止：各スレッドは許可を高々1つ持つ。`park()` は許可があればそれを使ってすぐ戻り、なければ `unpark()` されるまで止まる。`t.unpark()` は t に許可を与え、止まっていれば起こす（重ねても許可は1つ）。`park_timeout(d)` は d が過ぎれば許可がなくても戻る。理由なく戻ることもあるので、条件を確かめながら繰り返し呼ぶ（`while !ready { park() }`）。
6. MIR インタプリタはスレッドを協調的に動かすので、`park` で止まったスレッドを起こせるのは、その時点でまだ動いていないスレッド（`park` した側が後から起動を待つスレッド）だけである。起こせるものがなければ行き詰まりとして停止する（`Mutex`・`Condvar` と同じ）。

```tsurugi
use std.thread
fn main() {
    let h = thread.Builder.new().name(String.from("worker")).spawn(|| thread.current().name().unwrap().len()).unwrap()
    let me = thread.current()
    assert(h.thread().id() != me.id() && me.name() == Some("main"))
    assert(h.join() == 6)
}
```

> **[v1.96 実装]** ランタイムはスレッドごとにポインタ1つと後始末の関数を持ち（`tsr_tls_get`・`tsr_tls_set`。C の `_Thread_local`、Kura はワーカーごとの欄、MIR インタプリタは実行中のスレッドの入れ子ごと）、std がその先に (キー, 値, drop の関数) の表を作る。キーは `static` の番地である。

> **[v1.0 実装]** スレッドは OS のスレッド（pthread）で、`Mutex`・`Condvar` は Linux の futex で待つ（他の OS では譲りながら待つ）。MIR インタプリタ（`tsr run --interp`、コンパイル時実行）はスレッドを**協調的に**動かす：`spawn` したスレッドは、`join`・待機・`sleep`・`yield_now` のときに1つずつ最後まで実行される。そのため、2つのスレッドが互いを待ち合う処理（ランデブー）はインタプリタではデッドロックとして報告される。同じスレッドが `Barrier` で何回も待ち合わせる処理も同じである（1回だけの待ち合わせは動く）。`OnceLock`・`LazyLock` の初期化の途中で `sleep` などによりほかのスレッドへ切り替わり、そのスレッドが同じ値を待つ場合も同じである。時間切れつきの待機（`wait_timeout`・`recv_timeout`）で起こせるスレッドがなければ、待つ時間だけ単調時計を進めて時間切れにする。コンパイル時実行（§10）ではスレッドを作れない。容量に上限のあるチャネルで、送り手がいっぱいのチャネルを待つ処理もインタプリタではデッドロックとして報告される。

## 7.13 非同期処理と構造化並行性

`async fn`・`async { … }`・`.await` は、まだ実行していない計算 `std.task.Future[T]` を作り、待つための構文である。標準ライブラリの `std.task` は、Future を並行に実行する `spawn`・`join`・`join_all`、協調的な取消し `CancelToken`、構造化並行性の `TaskGroup`、スレッド単位の監督 `Supervisor`（要件 L-E-06）を提供する。

**条項 7.13.1（async fn）**：`async fn f(引数) -> R { 本体 }` は、`fn f(引数) -> std.task.Future[R]` と同じ型を持つ。`f(…)` を呼んでも本体は実行されず、本体を実行する Future が返る。本体は引数を値で捕捉する（`move`）。本体の中の `return`・`?` は Future の値を決める（`R` が `Result` なら `?` が使える）。

1. 引数が借用を含まなければ、Future は `'static` で `Send` である（§7.12）。そのため引数は `Send` である。
1. 引数が借用を含む（引数の型に参照を書く、`&self`・`&mut self` を取る）とき、戻り値の型は `std.task.Borrowed['a, R]` になる。`'a` は引数の借用の寿命で、省略した参照はすべて `'a` とみなす（名前付きのライフタイムを書くなら1つまで。2つ以上は E2019）。この Future は借用した値より長く生きられず（E3003）、`'static` を求める `spawn`・`join`・`Executor` には渡せない。`.await`・`block_on`・`wait()` で待つ。捕捉する借用は `Send` でなければならない（`&T` なら `T: Share`）。

```tsurugi
async fn count(s: &str, c: char) -> usize {
    let mut n = 0usize
    for ch in s.chars() {
        std.task.yield_now().await
        if ch == c { n += 1 }
    }
    n
}

async fn both(text: String) -> usize {
    count(&text, 'a').await + count(&text, 'n').await
}

fn main() {
    let s = String.from("banana")
    assert(std.task.block_on(count(&s, 'a')) == 3)
    assert(std.task.block_on(both(s)) == 5)
}
```

2. `async fn main()` は本体をその場で待って実行する（`main` の戻り値の型は変わらない）。
3. トレイトのメソッドにも `async` を付けられ、戻り値の型が `Future[R]` になる。

**条項 7.13.2（async ブロック）**：`async { … }`・`async move { … }` は、ブロックを実行する `Future[T]`（`T` はブロックの型）を作る式である。ブロックは捕捉する変数を常に値で捕捉する（`move` は書いても書かなくても同じ）。

**条項 7.13.3（.await）**：`e.await` は、`e` が `std.task.Awaitable` を実装するとき（`Future[T]`・`Task[T]`）、その値（`Awaitable.Output`）が得られるまで待つ。待つ Future がまだ終わっていなければ、`async` の本体は中断して呼出し元に制御を返し、次に poll されたときに続きから再開する（スレッドを止めない）。中断点をまたいで生きている局所変数の型は `Send` でなければならない（E2019）。中断している Future を drop すると、中断点で生きていた局所変数（待っていた Future を含む）は、その場で `return` したときと同じ順に drop される（待っていた Future も同じく中断点から片付けられる）。`.await` は `async fn` の本体と `async` ブロックの中にだけ書ける。それ以外の場所、および `async` の中に書いたクロージャの本体に書くことは E2019 である。同期的な関数から Future を待つには `std.task.block_on(f)` または `f.wait()` を使う。

**条項 7.13.4（並行な実行）**：

1. `std.task.spawn(f)` は Future を新しいスレッドで今すぐ実行し始め、`Task[T]` を返す（`T: Send + 'static`）。`.await`・`join()` で終了を待ち、`is_finished()` で待たずに確かめる。待たずに drop したタスクは切り離されて動き続ける。
2. `join(a, b)` は2つの Future を並行に実行して `(A, B)` を返す Future、`join_all(fs)` は Vec の Future をすべて並行に実行して値を元の順に並べた Vec を返す Future である。
3. `Future.ready(v)` は値が決まっている Future、`f.map(g)` は値を変換する Future を作る。`Future.poll_fn(f)` は poll のたびに `f(cx)` を呼び、`None` なら未完了とする Future を作る。`f.poll(cx)` は1歩進め、終わっていれば `Some(値)` を返す。
4. 起こす仕組み：poll の中で `std.task.waker(cx)` を呼ぶと、そのタスクを起こす `Waker` が得られる（そのとき待っているものが進んだら `wake()` を呼ぶと約束したことになる。`Waker` は複製して他のスレッドへ送れる）。`block_on`・`wait()`・`Executor.run` は、未完了のものがすべて `Waker` を受け取ったか期限（`sleep`）を持つなら、起こされるか期限が来るまで眠る。そうでないもの（`yield_now`、`waker` を呼ばない `poll_fn`）があれば、短く眠って poll し直す。`Task[T]` を待つと、タスクが終わったときに起こされる。
5. 1つのスレッドの上での並行実行：`join_local(a, b)`・`join_all_local(fs)` は Future を待つ側のスレッドの上で交互に poll する。`run_all(fs)` はそれを最後まで実行する。`Executor` は `spawn` で加えた多数のタスクを `run` で1つのスレッドの上で切り替えて実行する。`sleep(ms)`・`yield_now()` はスレッドを止めずに待つ Future である。

**条項 7.13.5（取消し）**：`std.task.CancelToken` は協調的な取消しの合図である。複製は同じ合図を共有する。`t.child()` で作った子は、親が取り消されると取り消された状態になるが、子を取り消しても親は取り消されない。タスクは `is_cancelled()`・`check()`（取り消されていれば `Err(Cancelled)`）を見て自分で止まる。`sleep_ms(ms)` は取り消されると早めに戻って false を返す。動いているタスクを外から強制的に止める手段はない。

**条項 7.13.6（TaskGroup）**：`std.task.TaskGroup[T, E]` は構造化並行性のためのタスクの集まりで、起動したタスクはグループより長く生き残らない。

1. `g.spawn(f)` は `f(合図)` を新しいスレッドで実行する（`f: FnOnce(CancelToken) -> Result[T, E] + Send + 'static`）。`spawn_future(fut)` は Future を実行する。
2. `g.wait()` はすべてのタスクの終了を待つ。すべて `Ok` なら値を**起動した順**に並べて `Ok(Vec[T])` を返す。どれかが `Err` を返すと、その時点でグループの合図を取り消して残りのタスクに止まるよう知らせ、すべての終了を待ってから、最初に届いた `Err` を返す。
3. `wait` せずにグループを drop すると、合図を取り消してすべてのタスクの終了を待つ。
4. `TaskGroup.with_token(親)` は親の合図の子を使うので、親を取り消すとグループのタスクも取り消される（入れ子の構造化並行性）。

**条項 7.13.7（Supervisor）**：`std.task.Supervisor[E]` はスレッド単位の監督である（L-E-06。プロセス単位の監督は `std.process.Supervisor`、§9.7）。

1. `Supervisor.new(strategy, max_restarts, window_ms)` で作り、`s.child(名前, f)` で子を加える（`f: Fn(CancelToken) -> Result[(), E] + Send + Share + 'static`）。`s.run(on_event)` は子をそれぞれのスレッドで起動して監督し、出来事（`SupervisorEvent.Restarted { child, error }`・`Exited { child }`）ごとに `on_event` を呼ぶ。
2. 子が `Ok(())` で戻ると、その子は終わる（再起動しない）。`Err(e)` で戻ると再起動する。`Strategy.OneForOne` はその子だけを、`Strategy.OneForAll` はほかの子に取消しを合図して終了を待ってから、すべての子を起動し直す。
3. 直近 `window_ms` ミリ秒の失敗が `max_restarts` 回を超えたら、すべての子に取消しを合図して終了を待ち、`Err(GaveUp { child, error, restarts })` を返す。
4. すべての子が終わると `Ok(())` を返す。`s.token()` を取り消すと子に止まるよう合図し、子がすべて戻った時点で `Ok(())` を返す（合図の後の失敗は再起動しない）。
5. パニックはプロセス全体を終える（§9.5）ので、監督の対象は `Err` で戻った子だけである。

```tsurugi
use std.task.{TaskGroup, join}

async fn fetch(id: u64) -> Result[u64, String] {
    if id == 0 { return Err(String.from("no such id")) }
    Ok(id * 10)
}

async fn both(a: u64, b: u64) -> Result[u64, String] {
    let (x, y) = join(fetch(a), fetch(b)).await
    Ok(x? + y?)
}

fn main() {
    assert(std.task.block_on(both(1, 2)) == Ok(30))
    let mut g: TaskGroup[u64, String] = TaskGroup.new()
    for i in 1..4u64 {
        g.spawn(move |tok| {
            tok.check().map_err(|_| String.from("cancelled"))?
            Ok(i * i)
        })
    }
    let v = g.wait().unwrap()
    assert(v.len() == 3 && v[2] == 9)
}
```

> **[v1.0 実装]** `async` の本体は状態機械に変換する。構文解析は本体を、`*mut std.task.Context` を引数に取る `move` クロージャとして持つ `std.task.Future.coroutine(…)`（借用を引数に取る `async fn` では `coroutine_borrowed`）に置き換え、`e.await` を「`std.task.poll_into` で1歩進め、まだなら `std.task.suspend` を呼び、再開したのが取消しのためなら `return` で抜けるループ」に置き換える。借用検査の後、`suspend` を呼ぶクロージャ本体を再開可能な関数に書き換える（`crates/tsr_compiler/src/coroutine.rs`）：Context 以外の局所変数をヒープ上のフレーム（`(状態, 局所変数…)`）に置き、`suspend` を「状態を保存して pending を立てて戻る」に、入口を「状態で分岐して続きへ飛ぶ」にする。これにより、1つのスレッドの上で多数のタスクを切り替えて実行できる（`join_local`・`join_all_local`・`run_all`・`Executor`、スレッドを止めない `sleep`・`yield_now`）。中断中の Future の drop は、Context に取消しの印を付けて本体を1回呼ぶ：本体は中断点から再開して `return` するので、生きている値の drop は変換前の本体の drop の展開（drop フラグを含む）がそのまま行う。`Borrowed['a, R]` は `'static` でない本体を持つ Future を寿命 `'a` で包んだもので、借用検査が寿命を確かめる。`Waker` は待ち手（`block_on` の1回、または `Executor`）ごとの番号付きの印で、`wake()` は起こすタスクの番号を記録して futex で待ち手を起こす。`Executor` はタスクごとに `Waker` を渡し、起こされたタスク・期限の来たタスク・起こす手段を持たないタスクだけを poll し直す。待ち手は期限まで futex で眠る（`tsr_futex_wait_ns`。Kura では Notification の時間切れ付きの待ち）。
