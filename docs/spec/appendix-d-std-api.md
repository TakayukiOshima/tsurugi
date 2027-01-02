# 付録D　標準ライブラリ API

> この付録は `scripts/gen_spec_appendix.py` が `library/std` から生成する。直接編集しないこと。

標準ライブラリの構成と規範的な要件は [第13章](13-stdlib.md) を参照。ここでは各モジュールの公開項目のシグネチャと説明を列挙する。`impl` ブロックの中の項目は、その `impl` の見出しの下に示す。`prim` モジュールは基本型の実装を一括生成したもので、`i32` の節で代表させる。

## `std.prelude`

すべてのモジュールで自動的に使える名前

```tsurugi
pub use std.option.Option
pub use std.option.Option.{Some, None}
pub use std.result.Result
pub use std.result.Result.{Ok, Err}
pub use std.vec.Vec
pub use std.string.String
pub use std.boxed.Box
pub use std.rc.Rc
pub use std.clone.Clone
pub use std.marker.{Copy, Send, Share, Sized}
pub use std.default.Default
pub use std.cmp.{Eq, Ord, Ordering}
pub use std.ops.{Drop, Fn, FnMut, FnOnce}
pub use std.iter.{Iterator, IntoIterator, DoubleEndedIterator, ExactSizeIterator, FromIterator, Extend}
pub use std.fmt.{Display, Debug, ToString}
pub use std.convert.{From, Into, AsRef, AsMut, TryFrom, TryInto}
pub use std.str.FromStr
pub use std.collections.HashMap
pub use std.hash.Hash
pub use std.mem.drop
```

## `std.option`

値の欠如を表す型（null の代わり、L-T-02）

```tsurugi
@derive(Debug, Clone, Eq)
pub enum Option[T]
```

**`impl[T] Option[T]`**

- `pub fn is_some(&self) -> bool`
- `pub fn is_none(&self) -> bool`
- `@track_caller pub fn unwrap(self) -> T`
- `@track_caller pub fn expect(self, msg: &str) -> T`
- `pub fn unwrap_or(self, default: T) -> T`
- `pub fn ok_or[E](self, err: E) -> Result[T, E]`
- `pub fn as_ref(&self) -> Option[&T]`
- `pub fn as_mut(&mut self) -> Option[&mut T]`
- `pub fn as_deref(&self) -> Option[&T.Target] where T: std.ops.Deref` — Some(v) なら Some(&*v)（`Option[String]` → `Option[&str]` など）
- `pub fn as_deref_mut(&mut self) -> Option[&mut T.Target] where T: std.ops.DerefMut` — Some(v) なら Some(&mut *v)
- `pub fn take(&mut self) -> Option[T]`
- `pub fn map[U, F: FnOnce(T) -> U](self, f: F) -> Option[U]`
- `pub fn and_then[U, F: FnOnce(T) -> Option[U]](self, f: F) -> Option[U]`
- `pub fn unwrap_or_else[F: FnOnce() -> T](self, f: F) -> T` — None なら f の結果を返す（f は必要なときだけ呼ばれる）
- `pub fn filter[P: FnOnce(&T) -> bool](self, p: P) -> Option[T]` — p が true を返す Some だけを残す

**`impl[T] Option[T]`**

- `pub fn map_or[U, F: FnOnce(T) -> U](self, default: U, f: F) -> U` — Some(v) なら f(v)、None なら default
- `pub fn map_or_else[U, D: FnOnce() -> U, F: FnOnce(T) -> U](self, d: D, f: F) -> U` — Some(v) なら f(v)、None なら d()（d は必要なときだけ呼ばれる）
- `pub fn ok_or_else[E, F: FnOnce() -> E](self, f: F) -> Result[T, E]` — None なら f() の値で Err にする
- `pub fn and[U](self, other: Option[U]) -> Option[U]` — 両方 Some なら other、どちらかが None なら None
- `pub fn or(self, other: Option[T]) -> Option[T]` — Some ならそのまま、None なら other
- `pub fn or_else[F: FnOnce() -> Option[T]](self, f: F) -> Option[T]` — Some ならそのまま、None なら f() の値（f は必要なときだけ呼ばれる）
- `pub fn xor(self, other: Option[T]) -> Option[T]` — ちょうど一方だけが Some ならそれを、そうでなければ None
- `pub fn is_some_and[F: FnOnce(T) -> bool](self, f: F) -> bool` — Some で、中身について f が true を返すか
- `pub fn is_none_or[F: FnOnce(T) -> bool](self, f: F) -> bool` — None か、中身について f が true を返すか
- `pub fn zip[U](self, other: Option[U]) -> Option[(T, U)]` — 両方 Some なら組にする
- `pub fn inspect[F: FnOnce(&T)](self, f: F) -> Option[T]` — Some なら中身を f に参照で渡し、そのまま返す
- `pub fn insert(&mut self, value: T) -> &mut T` — value を入れ、それへの可変参照を返す（前の値は drop する）
- `pub fn get_or_insert(&mut self, value: T) -> &mut T` — None なら value を入れ、中身への可変参照を返す
- `pub fn get_or_insert_with[F: FnOnce() -> T](&mut self, f: F) -> &mut T` — None なら f() の値を入れ、中身への可変参照を返す（f は必要なときだけ呼ばれる）
- `pub fn replace(&mut self, value: T) -> Option[T]` — value を入れ、前の値を返す
- `pub fn take_if[F: FnOnce(&mut T) -> bool](&mut self, f: F) -> Option[T]` — Some で中身について f が true を返すときだけ取り出し、self を None にする
- `pub fn iter(&self) -> Iter[T]` — 中身への参照を0個か1個返す反復子
- `pub fn iter_mut['a](&'a mut self) -> IterMut['a, T]` — 中身への可変参照を0個か1個返す反復子

**`impl['a, T: std.marker.Copy] Option[&'a T]`**

- `pub fn copied(self) -> Option[T]` — Option[&T] を、中身をコピーした Option[T] にする

**`impl['a, T: std.clone.Clone] Option[&'a T]`**

- `pub fn cloned(self) -> Option[T]` — Option[&T] を、中身を複製した Option[T] にする

**`impl['a, T: std.clone.Clone] Option[&'a mut T]`**

- `pub fn cloned(self) -> Option[T]` — Option[&mut T] を、中身を複製した Option[T] にする

**`impl[T] Option[Option[T]]`**

- `pub fn flatten(self) -> Option[T]` — 入れ子の Option を1段にする

**`impl[T, E] Option[Result[T, E]]`**

- `pub fn transpose(self) -> Result[Option[T], E]` — Option[Result[T, E]] を Result[Option[T], E] にする（None は Ok(None)）

**`impl[T, U] Option[(T, U)]`**

- `pub fn unzip(self) -> (Option[T], Option[U])` — Option[(T, U)] を (Option[T], Option[U]) に分ける

```tsurugi
pub struct Iter['a, T]
```
Option.iter の反復子

**`impl['a, T] std.iter.Iterator for Iter['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

**`impl['a, T] std.iter.DoubleEndedIterator for Iter['a, T]`**

- `fn next_back(&mut self) -> Option[&'a T]`

```tsurugi
pub struct IterMut['a, T]
```
Option.iter_mut の反復子

**`impl['a, T] std.iter.Iterator for IterMut['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a mut T`
- `fn next(&mut self) -> Option[&'a mut T]`

**`impl['a, T] std.iter.DoubleEndedIterator for IterMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut T]`

```tsurugi
pub struct IntoIter[T]
```
Option の中身を0個か1個、値で返す反復子

**`impl[T] std.iter.Iterator for IntoIter[T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.DoubleEndedIterator for IntoIter[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] std.iter.IntoIterator for Option[T]`**

- `type Item = T`
- `type IntoIter = IntoIter[T]`
- `fn into_iter(self) -> IntoIter[T]`

**`impl['a, T] std.iter.IntoIterator for &'a Option[T]`**

- `type Item = &'a T`
- `type IntoIter = Iter['a, T]`
- `fn into_iter(self) -> Iter['a, T]`

**`impl['a, T] std.iter.IntoIterator for &'a mut Option[T]`**

- `type Item = &'a mut T`
- `type IntoIter = IterMut['a, T]`
- `fn into_iter(self) -> IterMut['a, T]`

**`impl[T: std.default.Default] Option[T]`**

- `pub fn unwrap_or_default(self) -> T`

**`impl[T] std.default.Default for Option[T]`**

- `fn default() -> Option[T]`

- `impl[T: std.marker.Copy] std.marker.Copy for Option[T] {}`
**`impl['a, T] std.iter.ExactSizeIterator for Iter['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for IterMut['a, T]`**

- `fn len(&self) -> usize`

**`impl[T] std.iter.ExactSizeIterator for IntoIter[T]`**

- `fn len(&self) -> usize`

**`impl[T] std.convert.From[T] for Option[T]`**

- `fn from(value: T) -> Option[T]`

## `std.result`

回復可能なエラー（L-E-01）。戻り値の Result を捨てるとコンパイルエラーになる（L-E-02）。

```tsurugi
@derive(Debug, Clone, Eq)
pub enum Result[T, E]
```

**`impl[T, E] Result[T, E]`**

- `pub fn is_ok(&self) -> bool`
- `pub fn is_err(&self) -> bool`
- `pub fn ok(self) -> Option[T]`
- `pub fn err(self) -> Option[E]`
- `pub fn unwrap_or(self, default: T) -> T`
- `pub fn as_ref(&self) -> Result[&T, &E]`
- `pub fn map[U, F: FnOnce(T) -> U](self, f: F) -> Result[U, E]`
- `pub fn map_err[G, F: FnOnce(E) -> G](self, f: F) -> Result[T, G]`
- `pub fn and_then[U, F: FnOnce(T) -> Result[U, E]](self, f: F) -> Result[U, E]`
- `pub fn unwrap_or_else[F: FnOnce(E) -> T](self, f: F) -> T` — Err なら f(e) の結果を返す

**`impl[T, E] Result[T, E]`**

- `pub fn as_deref(&self) -> Result[&T.Target, &E] where T: std.ops.Deref` — Ok(v) なら Ok(&*v)（`Result[String, E]` → `Result[&str, &E]` など）
- `pub fn as_mut(&mut self) -> Result[&mut T, &mut E]`
- `pub fn map_or[U, F: FnOnce(T) -> U](self, default: U, f: F) -> U` — Ok(v) なら f(v)、Err なら default
- `pub fn map_or_else[U, D: FnOnce(E) -> U, F: FnOnce(T) -> U](self, d: D, f: F) -> U` — Ok(v) なら f(v)、Err(e) なら d(e)
- `pub fn and[U](self, other: Result[U, E]) -> Result[U, E]` — Ok なら other、Err ならその Err
- `pub fn or[G](self, other: Result[T, G]) -> Result[T, G]` — Ok ならそのまま、Err なら other
- `pub fn or_else[G, F: FnOnce(E) -> Result[T, G]](self, f: F) -> Result[T, G]` — Ok ならそのまま、Err(e) なら f(e) の値（f は必要なときだけ呼ばれる）
- `pub fn is_ok_and[F: FnOnce(T) -> bool](self, f: F) -> bool` — Ok で、中身について f が true を返すか
- `pub fn is_err_and[F: FnOnce(E) -> bool](self, f: F) -> bool` — Err で、中身について f が true を返すか
- `pub fn inspect[F: FnOnce(&T)](self, f: F) -> Result[T, E]` — Ok なら中身を f に参照で渡し、そのまま返す
- `pub fn inspect_err[F: FnOnce(&E)](self, f: F) -> Result[T, E]` — Err なら中身を f に参照で渡し、そのまま返す
- `pub fn iter(&self) -> Iter[T]` — Ok の中身への参照を0個か1個返す反復子
- `pub fn iter_mut['a](&'a mut self) -> IterMut['a, T]` — Ok の中身への可変参照を0個か1個返す反復子

**`impl[T: std.default.Default, E] Result[T, E]`**

- `pub fn unwrap_or_default(self) -> T` — Ok なら中身、Err なら T の既定値

**`impl[T: std.fmt.Debug, E] Result[T, E]`**

- `@track_caller pub fn expect_err(self, msg: &str) -> E` — Err の中身を取り出す。Ok なら msg と中身を示してパニックする

**`impl['a, T: std.marker.Copy, E] Result[&'a T, E]`**

- `pub fn copied(self) -> Result[T, E]` — Result[&T, E] を、中身をコピーした Result[T, E] にする

**`impl['a, T: std.clone.Clone, E] Result[&'a T, E]`**

- `pub fn cloned(self) -> Result[T, E]` — Result[&T, E] を、中身を複製した Result[T, E] にする

**`impl[T, E] Result[Result[T, E], E]`**

- `pub fn flatten(self) -> Result[T, E]` — 入れ子の Result を1段にする

**`impl[T, E] Result[Option[T], E]`**

- `pub fn transpose(self) -> Option[Result[T, E]]` — Result[Option[T], E] を Option[Result[T, E]] にする（Ok(None) は None）

```tsurugi
pub struct Iter['a, T]
```
Result.iter の反復子

**`impl['a, T] std.iter.Iterator for Iter['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

**`impl['a, T] std.iter.DoubleEndedIterator for Iter['a, T]`**

- `fn next_back(&mut self) -> Option[&'a T]`

```tsurugi
pub struct IterMut['a, T]
```
Result.iter_mut の反復子

**`impl['a, T] std.iter.Iterator for IterMut['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a mut T`
- `fn next(&mut self) -> Option[&'a mut T]`

**`impl['a, T] std.iter.DoubleEndedIterator for IterMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut T]`

```tsurugi
pub struct IntoIter[T]
```
Result の Ok の中身を0個か1個、値で返す反復子（Err の中身は drop する）

**`impl[T] std.iter.Iterator for IntoIter[T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.DoubleEndedIterator for IntoIter[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T, E] std.iter.IntoIterator for Result[T, E]`**

- `type Item = T`
- `type IntoIter = IntoIter[T]`
- `fn into_iter(self) -> IntoIter[T]`

**`impl['a, T, E] std.iter.IntoIterator for &'a Result[T, E]`**

- `type Item = &'a T`
- `type IntoIter = Iter['a, T]`
- `fn into_iter(self) -> Iter['a, T]`

**`impl['a, T, E] std.iter.IntoIterator for &'a mut Result[T, E]`**

- `type Item = &'a mut T`
- `type IntoIter = IterMut['a, T]`
- `fn into_iter(self) -> IterMut['a, T]`

**`impl[T: std.fmt.Debug, E] Result[T, E]`**

- `@track_caller pub fn unwrap_err(self) -> E` — Err の中身を取り出す。Ok ならパニックする（主に試験で使う）

**`impl[T, E: std.fmt.Debug] Result[T, E]`**

- `@track_caller pub fn unwrap(self) -> T`
- `@track_caller pub fn expect(self, msg: &str) -> T`

**`impl[T, E: std.fmt.Display] Result[T, E]`**

- `pub fn context(self, msg: &str) -> Result[T, std.error.Error]` — 元のエラーを保持したまま説明を追加する（L-E-04）

- `impl[T: std.marker.Copy, E: std.marker.Copy] std.marker.Copy for Result[T, E] {}`
**`impl['a, T] std.iter.ExactSizeIterator for Iter['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for IterMut['a, T]`**

- `fn len(&self) -> usize`

**`impl[T] std.iter.ExactSizeIterator for IntoIter[T]`**

- `fn len(&self) -> usize`

## `std.cmp`

比較トレイト。== は Eq.eq、< などは Ord の lt/le/gt/ge になる。

```tsurugi
pub trait Eq
```

- `fn eq(&self, other: &Self) -> bool`
- `fn ne(&self, other: &Self) -> bool`

```tsurugi
@derive(Debug, Clone, Copy)
pub enum Ordering
```

**`impl Eq for Ordering`**

- `fn eq(&self, other: &Ordering) -> bool`

**`impl Ordering`**

- `pub fn then(self, other: Ordering) -> Ordering` — 自分が Equal なら other、そうでなければ自分（辞書式の比較をつなぐ：`a.x.cmp(&b.x).then(a.y.cmp(&b.y))`）
- `pub fn then_with[F: FnOnce() -> Ordering](self, f: F) -> Ordering` — 自分が Equal のときだけ f を呼んでその結果を返す
- `pub fn reverse(self) -> Ordering`
- `pub fn is_lt(self) -> bool`
- `pub fn is_le(self) -> bool`
- `pub fn is_ge(self) -> bool`
- `pub fn is_ne(self) -> bool`
- `pub fn is_eq(self) -> bool`
- `pub fn is_gt(self) -> bool`

```tsurugi
pub trait Ord: Eq
```

- `fn cmp(&self, other: &Self) -> Ordering`
- `fn lt(&self, other: &Self) -> bool`
- `fn le(&self, other: &Self) -> bool`
- `fn gt(&self, other: &Self) -> bool`
- `fn ge(&self, other: &Self) -> bool`
- `fn max(self, other: Self) -> Self` — 大きいほう（等しければ other）
- `fn min(self, other: Self) -> Self` — 小さいほう（等しければ self）
- `fn clamp(self, lo: Self, hi: Self) -> Self` — lo..=hi に収める。lo > hi ならパニック

```tsurugi
pub fn max[T: Ord](a: T, b: T) -> T
```

```tsurugi
pub fn min[T: Ord](a: T, b: T) -> T
```

**`impl['a, T: Eq] Eq for &'a T`**

- `fn eq(&self, other: &Self) -> bool`

**`impl['a, T: Ord] Ord for &'a T`**

- `fn cmp(&self, other: &Self) -> Ordering`

**`impl Eq for ()`**

- `fn eq(&self, other: &()) -> bool`

**`impl[A: Eq, B: Eq] Eq for (A, B)`**

- `fn eq(&self, other: &(A, B)) -> bool`

**`impl[T: Eq, comptime N: usize] Eq for [N]T`**

- `fn eq(&self, other: &[N]T) -> bool`

**`impl[T: Ord, comptime N: usize] Ord for [N]T`**

- `fn cmp(&self, other: &[N]T) -> Ordering`

**`impl[A: Eq, B: Eq, C: Eq] Eq for (A, B, C)`**

- `fn eq(&self, other: &(A, B, C)) -> bool`

**`impl[A: Ord, B: Ord] Ord for (A, B)`**

- `fn cmp(&self, other: &(A, B)) -> Ordering`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Reverse[T](pub T)
```
順序を逆にする包み。`BinaryHeap[Reverse[T]]` は最小値から取り出すヒープになる

**`impl[T: Ord] Ord for Reverse[T]`**

- `fn cmp(&self, other: &Reverse[T]) -> Ordering`

## `std.clone`

```tsurugi
pub trait Clone
```

- `fn clone(&self) -> Self`

**`impl['a, T] Clone for &'a T`**

- `fn clone(&self) -> Self`

**`impl[T] Clone for *const T`**

- `fn clone(&self) -> Self`

**`impl[T] Clone for *mut T`**

- `fn clone(&self) -> Self`

- `impl['a, T] std.marker.Copy for &'a T {}`
**`impl[T: Clone, comptime N: usize] Clone for [N]T`**

- `fn clone(&self) -> [N]T`

**`impl[A: Clone, B: Clone] Clone for (A, B)`**

- `fn clone(&self) -> (A, B)`

**`impl[A: Clone, B: Clone, C: Clone] Clone for (A, B, C)`**

- `fn clone(&self) -> (A, B, C)`

**`impl[A: Clone, B: Clone, C: Clone, D: Clone] Clone for (A, B, C, D)`**

- `fn clone(&self) -> (A, B, C, D)`

## `std.marker`

マーカートレイト

```tsurugi
pub trait Sized
```
大きさがコンパイル時に決まる型（§4.14）。`str`・`[]T`・`dyn Trait`（とそれをただ1つのフィールドとする構造体）以外のすべての型が 組込みで実装し、利用者は実装できない（E2102）。トレイトのメソッドの `where Self: Sized` は、そのメソッドを dyn から除く（§8.10.3）。型引数の `?Sized` は書けるが、境界を加えない（§8.2）

```tsurugi
pub trait Copy: std.clone.Clone
```

```tsurugi
pub unsafe trait Send
```
値の所有権を別のスレッドへ移してよい型（§7.12）。 明示的な実装がなければ構造的に判定される：すべてのフィールドが Send なら Send。 生ポインタは Send でない。`&T` は T: Share のとき Send

```tsurugi
pub unsafe trait Share
```
共有参照 `&T` を複数のスレッドから同時に使ってよい型（§7.12）。 明示的な実装がなければ構造的に判定される：すべてのフィールドが Share なら Share。 生ポインタと `UnsafeCell` は Share でない

```tsurugi
pub struct PhantomData[T]
```
型引数 T を（値を持たずに）持つものとして扱う、大きさ 0 の型（§13.1）。 生ポインタで値を指す型や、型だけで区別する ID などに、使わない型引数・ライフタイム引数の印として持たせる。 値は `PhantomData`（型を明示するなら `PhantomData[T]`）。T によらず Clone・Copy・Default・Debug・Eq・Ord・Hash を実装し、 Send・Share は T がそれを実装するときに限る（T の値を持つのと同じ）

- `impl[T] std.clone.Clone for PhantomData[T] { fn clone(&self) -> PhantomData[T] { PhantomData } }`
- `impl[T] Copy for PhantomData[T] {}`
- `impl[T] std.default.Default for PhantomData[T] { fn default() -> PhantomData[T] { PhantomData } }`
**`impl[T] std.fmt.Debug for PhantomData[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

- `impl[T] std.cmp.Eq for PhantomData[T] { fn eq(&self, _other: &PhantomData[T]) -> bool { true } }`
- `impl[T] std.cmp.Ord for PhantomData[T] { fn cmp(&self, _other: &PhantomData[T]) -> std.cmp.Ordering { std.cmp.Ordering.Equal } }`
- `impl[T] std.hash.Hash for PhantomData[T] { fn hash(&self, _h: &mut std.hash.Hasher) {} }`

## `std.default`

```tsurugi
pub trait Default
```

- `fn default() -> Self`

## `std.convert`

```tsurugi
pub trait From[T]
```

- `fn from(value: T) -> Self`

```tsurugi
pub trait Into[T]
```

- `fn into(self) -> T`

**`impl[T, U: From[T]] Into[U] for T`**

- `fn into(self) -> U`

```tsurugi
pub trait TryFrom[T]
```
失敗しうる変換。失敗すれば `Err(Self.Error)`

- `type Error`
- `fn try_from(value: T) -> Result[Self, Self.Error]`

```tsurugi
pub trait TryInto[T]
```
TryFrom を変換元の側から呼ぶ形（`let b: u8 = x.try_into()?`）

- `type Error`
- `fn try_into(self) -> Result[T, Self.Error]`

**`impl[T, U: TryFrom[T]] TryInto[U] for T`**

- `type Error = U.Error`
- `fn try_into(self) -> Result[U, U.Error]`

**`impl[T, U: Into[T]] TryFrom[U] for T`**

- `type Error = Infallible`
- `fn try_from(value: U) -> Result[T, Infallible]`

```tsurugi
pub enum Infallible
```
値を1つも持たない型。決して起こらない誤りを表す（`Result[T, Infallible]` は常に Ok）

**`impl Clone for Infallible`**

- `fn clone(&self) -> Infallible`

- `impl Copy for Infallible {}`
**`impl Eq for Infallible`**

- `fn eq(&self, _other: &Infallible) -> bool`

**`impl Debug for Infallible`**

- `fn fmt(&self, _f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl Display for Infallible`**

- `fn fmt(&self, _f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct TryFromIntError
```
整数の変換で、値が変換先の範囲に入らなかった（`u8.try_from(300)`）

**`impl Display for TryFromIntError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct CharTryFromError
```
u32 から char への変換で、値が Unicode スカラー値でなかった（サロゲート・0x10FFFF より大きい）

**`impl Display for CharTryFromError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct TryFromCharError
```
char から u8・u16 への変換で、文字が範囲に入らなかった

**`impl Display for TryFromCharError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct TryFromSliceError
```
スライスから配列への変換で、長さが違った

**`impl Display for TryFromSliceError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl TryFrom[u32] for char`**

- `type Error = CharTryFromError`
- `fn try_from(v: u32) -> Result[char, CharTryFromError]`

**`impl TryFrom[char] for u8`**

- `type Error = TryFromCharError`
- `fn try_from(c: char) -> Result[u8, TryFromCharError]`

**`impl TryFrom[char] for u16`**

- `type Error = TryFromCharError`
- `fn try_from(c: char) -> Result[u16, TryFromCharError]`

**`impl['a, T: Copy, comptime N: usize] TryFrom[&'a []T] for [N]T`**

- `type Error = TryFromSliceError`
- `fn try_from(s: &'a []T) -> Result[[N]T, TryFromSliceError]`

**`impl['a, T, comptime N: usize] TryFrom[&'a []T] for &'a [N]T`**

- `type Error = TryFromSliceError`
- `fn try_from(s: &'a []T) -> Result[&'a [N]T, TryFromSliceError]`

**`impl['a, T, comptime N: usize] TryFrom[&'a mut []T] for &'a mut [N]T`**

- `type Error = TryFromSliceError`
- `fn try_from(s: &'a mut []T) -> Result[&'a mut [N]T, TryFromSliceError]`

**`impl[T, comptime N: usize] TryFrom[Vec[T]] for [N]T`**

- `type Error = Vec[T]`
- `fn try_from(mut v: Vec[T]) -> Result[[N]T, Vec[T]]`

```tsurugi
pub trait AsRef[T]
```

- `fn as_ref(&self) -> &T`

**`impl['a, T: AsRef[U], U] AsRef[U] for &'a T`**

- `fn as_ref(&self) -> &U`

**`impl['a, T: AsRef[U], U] AsRef[U] for &'a mut T`**

- `fn as_ref(&self) -> &U`

**`impl AsRef[str] for str`**

- `fn as_ref(&self) -> &str`

**`impl AsRef[str] for String`**

- `fn as_ref(&self) -> &str`

**`impl AsRef[[]u8] for str`**

- `fn as_ref(&self) -> &[]u8`

**`impl AsRef[[]u8] for String`**

- `fn as_ref(&self) -> &[]u8`

**`impl[T] AsRef[[]T] for []T`**

- `fn as_ref(&self) -> &[]T`

**`impl[T, comptime N: usize] AsRef[[]T] for [N]T`**

- `fn as_ref(&self) -> &[]T`

**`impl[T] AsRef[[]T] for Vec[T]`**

- `fn as_ref(&self) -> &[]T`

```tsurugi
pub trait AsMut[T]
```
安価な可変参照の変換（§13.10b 項目 7a）。`AsRef` の可変版

- `fn as_mut(&mut self) -> &mut T`

**`impl['a, T: AsMut[U], U] AsMut[U] for &'a mut T`**

- `fn as_mut(&mut self) -> &mut U`

**`impl AsMut[str] for str`**

- `fn as_mut(&mut self) -> &mut str`

**`impl AsMut[str] for String`**

- `fn as_mut(&mut self) -> &mut str`

**`impl[T] AsMut[[]T] for []T`**

- `fn as_mut(&mut self) -> &mut []T`

**`impl[T, comptime N: usize] AsMut[[]T] for [N]T`**

- `fn as_mut(&mut self) -> &mut []T`

**`impl[T] AsMut[[]T] for Vec[T]`**

- `fn as_mut(&mut self) -> &mut []T`

**`impl[T] AsMut[Vec[T]] for Vec[T]`**

- `fn as_mut(&mut self) -> &mut Vec[T]`

**`impl[T] From[T] for T`**

- `fn from(value: T) -> T`

## `std.ops`

演算子トレイトと範囲型

```tsurugi
pub trait Drop
```

- `fn drop(&mut self)`

```tsurugi
pub trait FnOnce[Args, R]
```
値で1回だけ呼び出せる（捕捉した値を消費してよい）。`FnOnce(A, B) -> R` は `FnOnce[(A, B), R]` の糖衣構文 実装はコンパイラが与える：クロージャ・関数・関数ポインタと、それらへの参照

```tsurugi
pub trait FnMut[Args, R]: FnOnce[Args, R]
```
可変参照を通して何度でも呼び出せる（捕捉した値を書き換えてよい）

```tsurugi
pub trait Fn[Args, R]: FnMut[Args, R]
```
共有参照を通して何度でも呼び出せる

```tsurugi
pub trait Deref
```
参照外し `*x` と、メソッド呼出し・フィールドアクセス・型強制での自動的な参照外し

- `type Target`
- `fn deref(&self) -> &Self.Target`

```tsurugi
pub trait DerefMut: Deref
```
可変な場所としての参照外し（`*x = v`、`x.push(…)` など）。 実装しない型（`Rc` など）の中身は、参照外しを通して変更できない（E2059）

- `fn deref_mut(&mut self) -> &mut Self.Target`

```tsurugi
pub trait Index[Idx]
```

- `type Output`
- `@track_caller fn index(&self, idx: Idx) -> &Self.Output`

```tsurugi
pub trait IndexMut[Idx]: Index[Idx]
```

- `@track_caller fn index_mut(&mut self, idx: Idx) -> &mut Self.Output`

```tsurugi
pub trait Add[Rhs = Self]
```
二項演算子 `+`

- `type Output`
- `fn add(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait Sub[Rhs = Self]
```
二項演算子 `-`

- `type Output`
- `fn sub(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait Mul[Rhs = Self]
```
二項演算子 `*`

- `type Output`
- `fn mul(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait Div[Rhs = Self]
```
二項演算子 `/`

- `type Output`
- `fn div(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait Rem[Rhs = Self]
```
二項演算子 `%`

- `type Output`
- `fn rem(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait BitAnd[Rhs = Self]
```
二項演算子 `&`

- `type Output`
- `fn bitand(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait BitOr[Rhs = Self]
```
二項演算子 `|`

- `type Output`
- `fn bitor(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait BitXor[Rhs = Self]
```
二項演算子 `^`

- `type Output`
- `fn bitxor(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait Shl[Rhs = Self]
```
二項演算子 `<<`

- `type Output`
- `fn shl(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait Shr[Rhs = Self]
```
二項演算子 `>>`

- `type Output`
- `fn shr(self, rhs: Rhs) -> Self.Output`

```tsurugi
pub trait AddAssign[Rhs = Self]
```
複合代入 `+=`

- `fn add_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait SubAssign[Rhs = Self]
```
複合代入 `-=`

- `fn sub_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait MulAssign[Rhs = Self]
```
複合代入 `*=`

- `fn mul_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait DivAssign[Rhs = Self]
```
複合代入 `/=`

- `fn div_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait RemAssign[Rhs = Self]
```
複合代入 `%=`

- `fn rem_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait BitAndAssign[Rhs = Self]
```
複合代入 `&=`

- `fn bitand_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait BitOrAssign[Rhs = Self]
```
複合代入 `|=`

- `fn bitor_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait BitXorAssign[Rhs = Self]
```
複合代入 `^=`

- `fn bitxor_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait ShlAssign[Rhs = Self]
```
複合代入 `<<=`

- `fn shl_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait ShrAssign[Rhs = Self]
```
複合代入 `>>=`

- `fn shr_assign(&mut self, rhs: Rhs)`

```tsurugi
pub trait Neg
```
単項演算子 `-`

- `type Output`
- `fn neg(self) -> Self.Output`

```tsurugi
pub trait Not
```
単項演算子 `!`

- `type Output`
- `fn not(self) -> Self.Output`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Range[T]
```

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct RangeInclusive[T]
```

```tsurugi
@derive(Debug, Clone, Copy)
pub struct RangeFrom[T]
```

```tsurugi
@derive(Debug, Clone, Copy)
pub struct RangeTo[T]
```

```tsurugi
@derive(Debug, Clone, Copy)
pub struct RangeToInclusive[T]
```

```tsurugi
@derive(Debug, Clone, Copy)
pub struct RangeFull
```

**`impl[T: std.cmp.Ord] Range[T]`**

- `pub fn contains(&self, v: &T) -> bool`
- `pub fn is_empty(&self) -> bool` — 値を1つも含まない（`start >= end`）

**`impl[T: std.cmp.Ord] RangeInclusive[T]`**

- `pub fn contains(&self, v: &T) -> bool`
- `pub fn is_empty(&self) -> bool` — 値を1つも含まない（`start > end`。反復し終えた範囲も空）

**`impl[T] RangeInclusive[T]`**

- `pub fn new(start: T, end: T) -> RangeInclusive[T]`
- `pub fn start(&self) -> &T` — 始まりの値（反復した後は次に返す値）
- `pub fn end(&self) -> &T` — 終わりの値
- `pub fn into_inner(self) -> (T, T)` — (始まり, 終わり) に分ける

**`impl Range[f64]`**

- `pub fn contains(&self, v: &f64) -> bool`
- `pub fn is_empty(&self) -> bool` — 端が NaN なら空

**`impl RangeInclusive[f64]`**

- `pub fn contains(&self, v: &f64) -> bool`
- `pub fn is_empty(&self) -> bool`

**`impl Range[f32]`**

- `pub fn contains(&self, v: &f32) -> bool`
- `pub fn is_empty(&self) -> bool` — 端が NaN なら空

**`impl RangeInclusive[f32]`**

- `pub fn contains(&self, v: &f32) -> bool`
- `pub fn is_empty(&self) -> bool`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum Bound[T]
```
範囲の端（BTreeMap.range などで使う）

```tsurugi
pub trait RangeBounds[T]
```
範囲の両端を返す。`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..` が実装する

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for Range[T]`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for RangeInclusive[T]`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for RangeFrom[T]`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for RangeTo[T]`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for RangeToInclusive[T]`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for RangeFull`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

**`impl[T] RangeBounds[T] for (Bound[T], Bound[T])`**

- `fn start_bound(&self) -> Bound[&T]`
- `fn end_bound(&self) -> Bound[&T]`

```tsurugi
pub trait Try
```
成功の値を取り出せるか、途中で止めるべき失敗かを表す型（`Option`・`Result`）。`Iterator.try_fold`・`try_for_each` が使う

- `type Output`
- `fn from_output(v: Self.Output) -> Self` — 成功の値から作る（Some(v)・Ok(v)）
- `fn branch(self) -> Result[Self.Output, Self]` — 成功なら Ok(値)、失敗なら Err(そのまま返す値)

**`impl[T] Try for Option[T]`**

- `type Output = T`
- `fn from_output(v: T) -> Option[T]`
- `fn branch(self) -> Result[T, Option[T]]`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum ControlFlow[B, C = ()]
```
反復や探索を続けるか、値を持って途中でやめるかを表す（§13.7 項目 8b）。`try_for_each`・`try_fold` の f が返せ、 `?` は `Continue(c)` から c を取り出し、`Break(b)` ならそのまま返す（戻り値も同じ B の ControlFlow であること）

**`impl[B, C] ControlFlow[B, C]`**

- `pub fn is_break(&self) -> bool`
- `pub fn is_continue(&self) -> bool`
- `pub fn break_value(self) -> Option[B]` — `Break(b)` なら Some(b)
- `pub fn continue_value(self) -> Option[C]` — `Continue(c)` なら Some(c)
- `pub fn map_break[T, F: FnOnce(B) -> T](self, f: F) -> ControlFlow[T, C]`
- `pub fn map_continue[T, F: FnOnce(C) -> T](self, f: F) -> ControlFlow[B, T]`

**`impl[B, C] Try for ControlFlow[B, C]`**

- `type Output = C`
- `fn from_output(v: C) -> ControlFlow[B, C]`
- `fn branch(self) -> Result[C, ControlFlow[B, C]]`

**`impl[T, E] Try for Result[T, E]`**

- `type Output = T`
- `fn from_output(v: T) -> Result[T, E]`
- `fn branch(self) -> Result[T, Result[T, E]]`

## `std.iter`

反復子

```tsurugi
pub trait Iterator
```

- `type Item`
- `fn next(&mut self) -> Option[Self.Item]`
- `fn size_hint(&self) -> (usize, Option[usize])` — 残りの要素数の (下限, 上限)。上限が分からなければ None。 既定は (0, None)。正しい値を返すのは実装の責任だが、誤っていても安全性は損なわれない（§13.7）
- `fn count(mut self) -> usize`
- `fn last(mut self) -> Option[Self.Item]`
- `fn nth(&mut self, n: usize) -> Option[Self.Item]`
- `fn enumerate(self) -> Enumerate[Self]`
- `fn take(self, n: usize) -> Take[Self]`
- `fn skip(self, n: usize) -> Skip[Self]`
- `fn step_by(self, step: usize) -> StepBy[Self]`
- `fn zip[U: IntoIterator](self, other: U) -> Zip[Self, U.IntoIter]` — other は反復できるもの（`IntoIterator`）。反復子のほか `&v`・`&a`・`Vec` を渡せる
- `fn to_vec(mut self) -> Vec[Self.Item]`
- `fn map[B, F: FnMut(Self.Item) -> B](self, f: F) -> Map[Self, F]` — 各要素に f を適用する反復子
- `fn filter[P: FnMut(&Self.Item) -> bool](self, p: P) -> Filter[Self, P]` — p が true を返す要素だけを返す反復子
- `fn fold[B, F: FnMut(B, Self.Item) -> B](mut self, init: B, mut f: F) -> B`
- `fn for_each[F: FnMut(Self.Item)](mut self, mut f: F)`
- `fn any[F: FnMut(Self.Item) -> bool](&mut self, mut f: F) -> bool`
- `fn all[F: FnMut(Self.Item) -> bool](&mut self, mut f: F) -> bool`
- `fn find[P: FnMut(&Self.Item) -> bool](&mut self, mut p: P) -> Option[Self.Item]` — p が true を返す最初の要素
- `fn collect[B: FromIterator[Self.Item]](self) -> B` — 要素を集めて B（`Vec`・`String`・`HashMap` などの `FromIterator[Self.Item]` を実装する型）を作る。 B は受け取る側の型か `collect[B]()` で決める
- `fn sum[S: Sum[Self.Item]](self) -> S` — 要素の合計（`Sum[Self.Item]` を実装する型。整数・浮動小数点数とその参照）。空なら 0。 整数のオーバーフローは `+` と同じく検査する
- `fn product[P: Product[Self.Item]](self) -> P` — 要素の積（`Product[Self.Item]` を実装する型）。空なら 1
- `fn chain[U: IntoIterator[Item = Self.Item]](self, other: U) -> Chain[Self, U.IntoIter]` — 自分の要素を返し終えたら other の要素を返す反復子
- `fn filter_map[B, F: FnMut(Self.Item) -> Option[B]](self, f: F) -> FilterMap[Self, F]` — f が Some(y) を返した要素の y だけを返す反復子（filter と map を1度に行う）
- `fn flat_map[U: IntoIterator, F: FnMut(Self.Item) -> U](self, f: F) -> FlatMap[Self, U, F]` — 各要素に f を適用し、返された反復子（`IntoIterator`）の要素を順に返す反復子
- `fn flatten(self) -> Flatten[Self, Self.Item] where Self.Item: IntoIterator` — 要素がそれぞれ反復子（`IntoIterator`）のとき、その要素を順に返す反復子
- `fn take_while[P: FnMut(&Self.Item) -> bool](self, p: P) -> TakeWhile[Self, P]` — p が true を返す間だけ要素を返し、最初に false になった要素で終わる反復子（その要素は捨てる）
- `fn skip_while[P: FnMut(&Self.Item) -> bool](self, p: P) -> SkipWhile[Self, P]` — p が true を返す先頭の要素を飛ばし、最初に false になった要素から後をすべて返す反復子
- `fn peekable(self) -> Peekable[Self]` — 次の要素を取り出さずに覗ける反復子（`peek`・`peek_mut`・`next_if`・`next_if_eq`）
- `fn max(mut self) -> Option[Self.Item] where Self.Item: std.cmp.Ord` — 最大の要素。等しい最大が複数あれば最後のもの。空なら None
- `fn min(mut self) -> Option[Self.Item] where Self.Item: std.cmp.Ord` — 最小の要素。等しい最小が複数あれば最初のもの。空なら None
- `fn max_by[F: FnMut(&Self.Item, &Self.Item) -> std.cmp.Ordering](mut self, mut cmp: F) -> Option[Self.Item]` — 比較関数で最大の要素（等しければ最後のもの）
- `fn min_by[F: FnMut(&Self.Item, &Self.Item) -> std.cmp.Ordering](mut self, mut cmp: F) -> Option[Self.Item]` — 比較関数で最小の要素（等しければ最初のもの）
- `fn max_by_key[K: std.cmp.Ord, F: FnMut(&Self.Item) -> K](mut self, mut f: F) -> Option[Self.Item]` — f の値が最大の要素（等しければ最後のもの）
- `fn min_by_key[K: std.cmp.Ord, F: FnMut(&Self.Item) -> K](mut self, mut f: F) -> Option[Self.Item]` — f の値が最小の要素（等しければ最初のもの）
- `fn position[P: FnMut(Self.Item) -> bool](&mut self, mut p: P) -> Option[usize]` — p が true を返す最初の要素の位置
- `fn reduce[F: FnMut(Self.Item, Self.Item) -> Self.Item](mut self, mut f: F) -> Option[Self.Item]` — 最初の要素を初期値として f で畳み込む。空なら None
- `fn find_map[B, F: FnMut(Self.Item) -> Option[B]](&mut self, mut f: F) -> Option[B]` — f が Some を返す最初の値
- `fn partition[B: std.default.Default + Extend[Self.Item], F: FnMut(&Self.Item) -> bool](mut self, mut f: F) -> (B, B)` — f が true を返す要素と false を返す要素に分ける（順序は保つ）
- `fn unzip[A, Z, FA: std.default.Default + Extend[A], FZ: std.default.Default + Extend[Z]](mut self) -> (FA, FZ) where Self: Iterator[Item = (A, Z)]` — 組の反復子を、1つ目の並びと2つ目の並びに分ける
- `fn scan[St, B, F: FnMut(&mut St, Self.Item) -> Option[B]](self, init: St, f: F) -> Scan[Self, St, F]` — 状態 st を持ち回りながら要素を写す。f が None を返すと終わる
- `fn inspect[F: FnMut(&Self.Item)](self, f: F) -> Inspect[Self, F]` — 各要素を f に参照で渡してから、そのまま返す
- `fn map_while[B, F: FnMut(Self.Item) -> Option[B]](self, f: F) -> MapWhile[Self, F]` — f が Some を返す間だけ、その値を返す（最初の None で終わる）
- `fn fuse(self) -> Fuse[Self]` — 一度 None を返したら、その後も None だけを返す
- `fn cycle(self) -> Cycle[Self] where Self: std.clone.Clone` — 終わったら最初からくり返す（反復子を複製して使う）。空なら何も返さない
- `fn try_fold[B, R: std.ops.Try[Output = B], F: FnMut(B, Self.Item) -> R](&mut self, init: B, mut f: F) -> R` — f が失敗（None・Err）を返したらそこで止めてそれを返す fold
- `fn try_for_each[R: std.ops.Try[Output = ()], F: FnMut(Self.Item) -> R](&mut self, mut f: F) -> R` — f が失敗（None・Err）を返したらそこで止めてそれを返す for_each
- `fn by_ref(&mut self) -> &mut Self` — 反復子を可変で借りる。借りた側で進めた分は元の反復子でも進んでいる
- `fn copied['a, T: 'a + std.marker.Copy](self) -> Copied['a, Self, T] where Self: Iterator[Item = &'a T]` — 参照の要素をコピーした値にする
- `fn cloned['a, T: 'a + std.clone.Clone](self) -> Cloned['a, Self, T] where Self: Iterator[Item = &'a T]` — 参照の要素を複製した値にする
- `fn eq[J: IntoIterator[Item = Self.Item]](mut self, other: J) -> bool where Self.Item: std.cmp.Eq, J.IntoIter: Iterator[Item = Self.Item]` — 2つの並びが同じ長さで、要素がすべて等しいか
- `fn ne[J: IntoIterator[Item = Self.Item]](self, other: J) -> bool where Self.Item: std.cmp.Eq, J.IntoIter: Iterator[Item = Self.Item]` — eq の否定
- `fn cmp[J: IntoIterator[Item = Self.Item]](mut self, other: J) -> std.cmp.Ordering where Self.Item: std.cmp.Ord, J.IntoIter: Iterator[Item = Self.Item]` — 2つの並びを辞書式に比べる（短い方が先に尽きたら小さい）
- `fn lt[J: IntoIterator[Item = Self.Item]](self, other: J) -> bool where Self.Item: std.cmp.Ord, J.IntoIter: Iterator[Item = Self.Item]`
- `fn le[J: IntoIterator[Item = Self.Item]](self, other: J) -> bool where Self.Item: std.cmp.Ord, J.IntoIter: Iterator[Item = Self.Item]`
- `fn gt[J: IntoIterator[Item = Self.Item]](self, other: J) -> bool where Self.Item: std.cmp.Ord, J.IntoIter: Iterator[Item = Self.Item]`
- `fn ge[J: IntoIterator[Item = Self.Item]](self, other: J) -> bool where Self.Item: std.cmp.Ord, J.IntoIter: Iterator[Item = Self.Item]`
- `fn is_sorted(mut self) -> bool where Self.Item: std.cmp.Ord` — 要素が昇順（隣どうしが a <= b）に並んでいるか
- `fn is_sorted_by[F: FnMut(&Self.Item, &Self.Item) -> bool](mut self, mut f: F) -> bool` — 隣どうしの組すべてについて f(前, 後) が true か
- `fn is_sorted_by_key[K: std.cmp.Ord, F: FnMut(Self.Item) -> K](self, f: F) -> bool` — key の値が昇順に並んでいるか

**`impl['a, I: Iterator] Iterator for &'a mut I`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl['a, I: DoubleEndedIterator] DoubleEndedIterator for &'a mut I`**

- `fn next_back(&mut self) -> Option[I.Item]`

**`impl[I: Iterator] Iterator for Box[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl[I: DoubleEndedIterator] DoubleEndedIterator for Box[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

```tsurugi
pub trait Extend[A]
```
反復子の要素を足して集まりを広げる（プレリュードにある。`partition`・`unzip` も使う）。 `extend` と `extend_one` は既定の実装で互いを呼ぶので、少なくとも一方を実装する（§13.7）

- `fn extend_one(&mut self, item: A)` — 要素を1つ加える
- `fn extend[I: IntoIterator[Item = A]](&mut self, items: I)` — 反復子の要素をすべて加える

```tsurugi
pub trait DoubleEndedIterator: Iterator
```
末尾からも要素を取り出せる反復子。`next` と `next_back` は同じ並びの両端から取り、出会ったら終わる

- `fn next_back(&mut self) -> Option[Self.Item]` — 末尾の要素を取り出す
- `fn rev(self) -> Rev[Self]` — 逆順に返す反復子
- `fn rposition[P: FnMut(Self.Item) -> bool](&mut self, mut f: P) -> Option[usize] where Self: ExactSizeIterator` — 末尾から探して、最初に f が真になる要素の（先頭からの）位置
- `fn nth_back(&mut self, n: usize) -> Option[Self.Item]` — 末尾から n 個飛ばした要素
- `fn rfind[P: FnMut(&Self.Item) -> bool](&mut self, mut p: P) -> Option[Self.Item]` — 末尾から探して、p が true を返す最初の要素
- `fn rfold[B, F: FnMut(B, Self.Item) -> B](mut self, init: B, mut f: F) -> B` — 末尾から畳み込む

```tsurugi
pub trait ExactSizeIterator: Iterator
```
残りの要素の数がちょうど分かる反復子

- `fn len(&self) -> usize` — 残りの要素の数
- `fn is_empty(&self) -> bool` — 残りの要素がないか

```tsurugi
pub trait FromIterator[A]
```
反復子の要素から値を作る（`Iterator.collect` が使う）

- `fn from_iter[I: IntoIterator[Item = A]](items: I) -> Self`

```tsurugi
pub trait Sum[A = Self]
```
反復子の要素の合計を作る（`Iterator.sum` が使う）

- `fn sum[I: Iterator[Item = A]](it: I) -> Self`

```tsurugi
pub trait Product[A = Self]
```
反復子の要素の積を作る（`Iterator.product` が使う）

- `fn product[I: Iterator[Item = A]](it: I) -> Self`

```tsurugi
pub trait IntoIterator
```

- `type Item`
- `type IntoIter: Iterator[Item = Self.Item]` — 反復子。要素の型は Item（§8.4）
- `fn into_iter(self) -> Self.IntoIter`

**`impl[I: Iterator] IntoIterator for I`**

- `type Item = I.Item`
- `type IntoIter = I`
- `fn into_iter(self) -> I`

```tsurugi
@derive(Clone)
pub struct Enumerate[I]
```

**`impl[I: Iterator] Iterator for Enumerate[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = (usize, I.Item)`
- `fn next(&mut self) -> Option[(usize, I.Item)]`

```tsurugi
@derive(Clone)
pub struct Take[I]
```

**`impl[I: Iterator] Iterator for Take[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct Skip[I]
```

**`impl[I: Iterator] Iterator for Skip[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct StepBy[I]
```

**`impl[I: Iterator] Iterator for StepBy[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct Zip[A, B]
```

**`impl[A: Iterator, B: Iterator] Iterator for Zip[A, B]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = (A.Item, B.Item)`
- `fn next(&mut self) -> Option[(A.Item, B.Item)]`

```tsurugi
@derive(Clone)
pub struct Map[I, F]
```

**`impl[I: Iterator, B, F: FnMut(I.Item) -> B] Iterator for Map[I, F]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = B`
- `fn next(&mut self) -> Option[B]`

```tsurugi
@derive(Clone)
pub struct Filter[I, P]
```

**`impl[I: Iterator, P: FnMut(&I.Item) -> bool] Iterator for Filter[I, P]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl[I: DoubleEndedIterator, B, F: FnMut(I.Item) -> B] DoubleEndedIterator for Map[I, F]`**

- `fn next_back(&mut self) -> Option[B]`

**`impl[I: DoubleEndedIterator, P: FnMut(&I.Item) -> bool] DoubleEndedIterator for Filter[I, P]`**

- `fn next_back(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct Rev[I]
```
`Iterator.rev` の反復子

**`impl[I: DoubleEndedIterator] Iterator for Rev[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl[I: DoubleEndedIterator] DoubleEndedIterator for Rev[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct Chain[A, B]
```
`Iterator.chain` の反復子。返し終えた側は None にして、二度と next を呼ばない

**`impl[A: Iterator, B: Iterator[Item = A.Item]] Iterator for Chain[A, B]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = A.Item`
- `fn next(&mut self) -> Option[A.Item]`

**`impl[A: DoubleEndedIterator, B: DoubleEndedIterator[Item = A.Item]] DoubleEndedIterator for Chain[A, B]`**

- `fn next_back(&mut self) -> Option[A.Item]`

**`impl[T] FromIterator[T] for Vec[T]`**

- `fn from_iter[I: IntoIterator[Item = T]](items: I) -> Vec[T]`

**`impl[A, V: FromIterator[A]] FromIterator[Option[A]] for Option[V]`**

- `fn from_iter[I: IntoIterator[Item = Option[A]]](items: I) -> Option[V]`

**`impl[A, E, V: FromIterator[A]] FromIterator[Result[A, E]] for Result[V, E]`**

- `fn from_iter[I: IntoIterator[Item = Result[A, E]]](items: I) -> Result[V, E]`

**`impl[A, I: Iterator[Item = Option[A]]] Iterator for OptionShunt[I]`**

- `type Item = A`
- `fn next(&mut self) -> Option[A]`

**`impl[A, E, I: Iterator[Item = Result[A, E]]] Iterator for ResultShunt[I, E]`**

- `type Item = A`
- `fn next(&mut self) -> Option[A]`

**`impl[A, T: Sum[A]] Sum[Option[A]] for Option[T]`**

- `fn sum[I: Iterator[Item = Option[A]]](it: I) -> Option[T]`

**`impl[A, T: Product[A]] Product[Option[A]] for Option[T]`**

- `fn product[I: Iterator[Item = Option[A]]](it: I) -> Option[T]`

**`impl[A, E, T: Sum[A]] Sum[Result[A, E]] for Result[T, E]`**

- `fn sum[I: Iterator[Item = Result[A, E]]](it: I) -> Result[T, E]`

**`impl[A, E, T: Product[A]] Product[Result[A, E]] for Result[T, E]`**

- `fn product[I: Iterator[Item = Result[A, E]]](it: I) -> Result[T, E]`

```tsurugi
@derive(Clone)
pub struct FilterMap[I, F]
```
`Iterator.filter_map` の反復子

**`impl[I: Iterator, B, F: FnMut(I.Item) -> Option[B]] Iterator for FilterMap[I, F]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = B`
- `fn next(&mut self) -> Option[B]`

**`impl[I: DoubleEndedIterator, B, F: FnMut(I.Item) -> Option[B]] DoubleEndedIterator for FilterMap[I, F]`**

- `fn next_back(&mut self) -> Option[B]`

```tsurugi
pub struct FlatMap[I, U: IntoIterator, F]
```
`Iterator.flat_map` の反復子。front は前から、back は後ろから展開中の内側の反復子。 外側を使い切ったら it を None にする

**`impl[I: Iterator, U: IntoIterator, F: FnMut(I.Item) -> U] Iterator for FlatMap[I, U, F] where U.IntoIter: Iterator[Item = U.Item]`**

- `type Item = U.Item`
- `fn next(&mut self) -> Option[U.Item]`

**`impl[I: DoubleEndedIterator, U: IntoIterator, F: FnMut(I.Item) -> U] DoubleEndedIterator for FlatMap[I, U, F] where U.IntoIter: DoubleEndedIterator[Item = U.Item]`**

- `fn next_back(&mut self) -> Option[U.Item]`

```tsurugi
pub struct Flatten[I, U: IntoIterator]
```
`Iterator.flatten` の反復子 （U は外側の要素の型）

**`impl[I: Iterator[Item = U], U: IntoIterator] Iterator for Flatten[I, U] where U.IntoIter: Iterator[Item = U.Item]`**

- `type Item = U.Item`
- `fn next(&mut self) -> Option[U.Item]`

**`impl[I: DoubleEndedIterator[Item = U], U: IntoIterator] DoubleEndedIterator for Flatten[I, U] where U.IntoIter: DoubleEndedIterator[Item = U.Item]`**

- `fn next_back(&mut self) -> Option[U.Item]`

```tsurugi
@derive(Clone)
pub struct TakeWhile[I, P]
```
`Iterator.take_while` の反復子。一度 false になったら、それ以降は元の反復子を進めない

**`impl[I: Iterator, P: FnMut(&I.Item) -> bool] Iterator for TakeWhile[I, P]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct SkipWhile[I, P]
```
`Iterator.skip_while` の反復子

**`impl[I: Iterator, P: FnMut(&I.Item) -> bool] Iterator for SkipWhile[I, P]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

```tsurugi
pub struct Peekable[I: Iterator]
```
`Iterator.peekable` の反復子。peeked は覗いた結果（Some(None) は「終わりを覗いた」）

**`impl[I: Iterator] Peekable[I]`**

- `pub fn peek(&mut self) -> Option[&I.Item]` — 次の要素の参照を、取り出さずに返す
- `pub fn peek_mut(&mut self) -> Option[&mut I.Item]` — 次の要素の可変参照を、取り出さずに返す（書き換えると、次の next はその値を返す）
- `pub fn next_if[F: FnOnce(&I.Item) -> bool](&mut self, f: F) -> Option[I.Item]` — 次の要素が f を満たせば取り出して返し、満たさなければ取り出さずに None を返す

**`impl[I: Iterator] Peekable[I] where I.Item: std.cmp.Eq`**

- `pub fn next_if_eq(&mut self, want: &I.Item) -> Option[I.Item]` — 次の要素が want と等しければ取り出して返す

**`impl[I: Iterator] Iterator for Peekable[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl[I: DoubleEndedIterator] DoubleEndedIterator for Peekable[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

**`impl[T] Extend[T] for Vec[T]`**

- `fn extend_one(&mut self, item: T)`

**`impl['a, T: 'a + std.marker.Copy] Extend[&'a T] for Vec[T]`**

- `fn extend_one(&mut self, item: &'a T)`

**`impl Extend[char] for String`**

- `fn extend_one(&mut self, item: char)`

**`impl['a] Extend[&'a char] for String`**

- `fn extend_one(&mut self, item: &'a char)`

**`impl['a] Extend[&'a str] for String`**

- `fn extend_one(&mut self, item: &'a str)`

**`impl Extend[String] for String`**

- `fn extend_one(&mut self, item: String)`

```tsurugi
@derive(Clone)
pub struct Scan[I, St, F]
```
`scan` の反復子

**`impl[I: Iterator, St, B, F: FnMut(&mut St, I.Item) -> Option[B]] Iterator for Scan[I, St, F]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = B`
- `fn next(&mut self) -> Option[B]`

```tsurugi
@derive(Clone)
pub struct Inspect[I, F]
```
`inspect` の反復子

**`impl[I: Iterator, F: FnMut(&I.Item)] Iterator for Inspect[I, F]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl[I: DoubleEndedIterator, F: FnMut(&I.Item)] DoubleEndedIterator for Inspect[I, F]`**

- `fn next_back(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct MapWhile[I, F]
```
`map_while` の反復子

**`impl[I: Iterator, B, F: FnMut(I.Item) -> Option[B]] Iterator for MapWhile[I, F]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = B`
- `fn next(&mut self) -> Option[B]`

```tsurugi
@derive(Clone)
pub struct Fuse[I]
```
`fuse` の反復子。元の反復子が None を返したら手放す

**`impl[I: Iterator] Iterator for Fuse[I]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

**`impl[I: DoubleEndedIterator] DoubleEndedIterator for Fuse[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct Cycle[I]
```
`cycle` の反復子。orig は最初の状態の複製

**`impl[I: Iterator + std.clone.Clone] Iterator for Cycle[I]`**

- `type Item = I.Item`
- `fn next(&mut self) -> Option[I.Item]`

```tsurugi
@derive(Clone)
pub struct Copied['a, I, T]
```
`copied` の反復子（_t は要素の型を表すだけの PhantomData）

**`impl['a, T: 'a + std.marker.Copy, I: Iterator[Item = &'a T]] Iterator for Copied['a, I, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T: 'a + std.marker.Copy, I: DoubleEndedIterator[Item = &'a T]] DoubleEndedIterator for Copied['a, I, T]`**

- `fn next_back(&mut self) -> Option[T]`

```tsurugi
@derive(Clone)
pub struct Cloned['a, I, T]
```
`cloned` の反復子（_t は要素の型を表すだけの PhantomData）

**`impl['a, T: 'a + std.clone.Clone, I: Iterator[Item = &'a T]] Iterator for Cloned['a, I, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T: 'a + std.clone.Clone, I: DoubleEndedIterator[Item = &'a T]] DoubleEndedIterator for Cloned['a, I, T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl['a, I: ExactSizeIterator] ExactSizeIterator for &'a mut I`**

- `fn len(&self) -> usize`

**`impl[I: DoubleEndedIterator + ExactSizeIterator] ExactSizeIterator for Rev[I]`**

- `fn len(&self) -> usize`

**`impl[I: ExactSizeIterator, B, F: FnMut(I.Item) -> B] ExactSizeIterator for Map[I, F]`**

- `fn len(&self) -> usize`

**`impl[I: ExactSizeIterator, F: FnMut(&I.Item)] ExactSizeIterator for Inspect[I, F]`**

- `fn len(&self) -> usize`

**`impl[I: ExactSizeIterator] ExactSizeIterator for Fuse[I]`**

- `fn len(&self) -> usize`

**`impl['a, T: 'a + std.marker.Copy, I: ExactSizeIterator[Item = &'a T]] ExactSizeIterator for Copied['a, I, T]`**

- `fn len(&self) -> usize`

**`impl['a, T: 'a + std.clone.Clone, I: ExactSizeIterator[Item = &'a T]] ExactSizeIterator for Cloned['a, I, T]`**

- `fn len(&self) -> usize`

**`impl[I: ExactSizeIterator] ExactSizeIterator for Peekable[I]`**

- `fn len(&self) -> usize`

**`impl[I: ExactSizeIterator] ExactSizeIterator for Enumerate[I]`**

- `fn len(&self) -> usize`

**`impl[I: DoubleEndedIterator + ExactSizeIterator] DoubleEndedIterator for Enumerate[I]`**

- `fn next_back(&mut self) -> Option[(usize, I.Item)]`

**`impl[I: ExactSizeIterator] ExactSizeIterator for Take[I]`**

- `fn len(&self) -> usize`

**`impl[I: DoubleEndedIterator + ExactSizeIterator] DoubleEndedIterator for Take[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

**`impl[I: ExactSizeIterator] ExactSizeIterator for Skip[I]`**

- `fn len(&self) -> usize`

**`impl[I: DoubleEndedIterator + ExactSizeIterator] DoubleEndedIterator for Skip[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

**`impl[I: ExactSizeIterator] ExactSizeIterator for StepBy[I]`**

- `fn len(&self) -> usize`

**`impl[I: DoubleEndedIterator + ExactSizeIterator] DoubleEndedIterator for StepBy[I]`**

- `fn next_back(&mut self) -> Option[I.Item]`

**`impl[A: ExactSizeIterator, B: ExactSizeIterator] ExactSizeIterator for Zip[A, B]`**

- `fn len(&self) -> usize`

**`impl[A: DoubleEndedIterator + ExactSizeIterator, B: DoubleEndedIterator + ExactSizeIterator] DoubleEndedIterator for Zip[A, B]`**

- `fn next_back(&mut self) -> Option[(A.Item, B.Item)]`

```tsurugi
pub fn empty[T]() -> Empty[T]
```
何も返さない反復子

```tsurugi
@derive(Clone)
pub struct Empty[T]
```

**`impl[T] Iterator for Empty[T]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

**`impl[T] DoubleEndedIterator for Empty[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] ExactSizeIterator for Empty[T]`**

- `fn len(&self) -> usize`

```tsurugi
pub fn once[T](x: T) -> Once[T]
```
x を 1 回だけ返す反復子

```tsurugi
@derive(Clone)
pub struct Once[T]
```

**`impl[T] Iterator for Once[T]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

**`impl[T] DoubleEndedIterator for Once[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] ExactSizeIterator for Once[T]`**

- `fn len(&self) -> usize`

```tsurugi
pub fn once_with[T, F: FnOnce() -> T](f: F) -> OnceWith[F]
```
f() の値を 1 回だけ返す反復子（f は最初に next を呼んだときに呼ぶ）

```tsurugi
@derive(Clone)
pub struct OnceWith[F]
```

**`impl[T, F: FnOnce() -> T] Iterator for OnceWith[F]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

```tsurugi
pub fn repeat[T: Clone](x: T) -> Repeat[T]
```
x の複製を限りなく返す反復子（`take(n)` などで止める）

```tsurugi
@derive(Clone)
pub struct Repeat[T]
```

**`impl[T: Clone] Iterator for Repeat[T]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

**`impl[T: Clone] DoubleEndedIterator for Repeat[T]`**

- `fn next_back(&mut self) -> Option[T]`

```tsurugi
pub fn repeat_n[T: Clone](x: T, n: usize) -> RepeatN[T]
```
x を n 回返す反復子。最後の 1 回は複製せずに x そのものを返す

```tsurugi
@derive(Clone)
pub struct RepeatN[T]
```

**`impl[T: Clone] Iterator for RepeatN[T]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

**`impl[T: Clone] DoubleEndedIterator for RepeatN[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T: Clone] ExactSizeIterator for RepeatN[T]`**

- `fn len(&self) -> usize`

```tsurugi
pub fn repeat_with[T, F: FnMut() -> T](f: F) -> RepeatWith[F]
```
f() の値を限りなく返す反復子

```tsurugi
@derive(Clone)
pub struct RepeatWith[F]
```

**`impl[T, F: FnMut() -> T] Iterator for RepeatWith[F]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

```tsurugi
pub fn from_fn[T, F: FnMut() -> Option[T]](f: F) -> FromFn[F]
```
f() が返す値を、f() が None を返すまで返す反復子（状態はクロージャが捕捉した変数に持つ）

```tsurugi
@derive(Clone)
pub struct FromFn[F]
```

**`impl[T, F: FnMut() -> Option[T]] Iterator for FromFn[F]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

```tsurugi
pub fn successors[T, F: FnMut(&T) -> Option[T]](first: Option[T], f: F) -> Successors[T, F]
```
first から始めて、直前の値 x に対する f(&x) を次の値として返す反復子。値が None になったら終わる

```tsurugi
@derive(Clone)
pub struct Successors[T, F]
```

**`impl[T, F: FnMut(&T) -> Option[T]] Iterator for Successors[T, F]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

## `std.mem`

メモリ操作

```tsurugi
pub fn size_of[T]() -> usize
```

```tsurugi
pub fn align_of[T]() -> usize
```

```tsurugi
pub fn size_of_val[T: ?Sized](v: &T) -> usize
```
参照先の値の大きさ（バイト）。スライス・`str` は要素数×要素の大きさ、`dyn Trait` は中身の具体型の大きさ（§13.8 条項 1）

```tsurugi
pub fn align_of_val[T: ?Sized](v: &T) -> usize
```
参照先の値の整列（バイト）。スライス・`str` は要素の整列、`dyn Trait` は中身の具体型の整列（§13.8 条項 1）

```tsurugi
pub fn forget[T](v: T)
```

```tsurugi
pub fn replace[T](dest: &mut T, v: T) -> T
```
dest の値を v に置き換え、元の値を返す

```tsurugi
pub fn swap[T](a: &mut T, b: &mut T)
```

```tsurugi
pub fn take[T: std.default.Default](dest: &mut T) -> T
```

```tsurugi
pub fn drop[T](v: T)
```

```tsurugi
pub struct ManuallyDrop[T]
```
中身を自動では drop しない包み（§13）。 `ManuallyDrop[T]` の値がスコープを抜けても、中身の `T` の解放処理は呼ばれない。 中身は `Deref`・`DerefMut` で使え、`into_inner` で取り出すか、`ManuallyDrop.drop` で明示的に解放する

**`impl[T] ManuallyDrop[T]`**

- `pub fn new(value: T) -> ManuallyDrop[T]`
- `pub fn into_inner(slot: ManuallyDrop[T]) -> T` — 包みを外して中身を返す（以後は普通に drop される）
- `pub unsafe fn take(slot: &mut ManuallyDrop[T]) -> T` — 中身を読み出して返す。包みの中身はそのまま残る。  # Safety この後、同じ包みの中身を再び使ったり、取り出したり、drop したりしないこと（二重解放になる）。
- `pub unsafe fn drop(slot: &mut ManuallyDrop[T])` — 中身をその場で drop する。  # Safety この後、同じ包みの中身を再び使ったり、取り出したり、drop したりしないこと（二重解放になる）。

**`impl[T] std.ops.Deref for ManuallyDrop[T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl[T] std.ops.DerefMut for ManuallyDrop[T]`**

- `fn deref_mut(&mut self) -> &mut T`

**`impl[T: std.clone.Clone] std.clone.Clone for ManuallyDrop[T]`**

- `fn clone(&self) -> ManuallyDrop[T]`

**`impl[T: std.default.Default] std.default.Default for ManuallyDrop[T]`**

- `fn default() -> ManuallyDrop[T]`

**`impl[T: std.cmp.Eq] std.cmp.Eq for ManuallyDrop[T]`**

- `fn eq(&self, other: &ManuallyDrop[T]) -> bool`

**`impl[T: std.fmt.Debug] std.fmt.Debug for ManuallyDrop[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

## `std.ptr`

生ポインタ

**`impl[T] *const T`**

- `pub fn add(self, n: usize) -> *const T`
- `pub fn is_null(self) -> bool`
- `pub unsafe fn read(self) -> T` — # Safety self は初期化済みの T を指す、整列した有効なポインタであること。

**`impl[T] *mut T`**

- `pub fn add(self, n: usize) -> *mut T`
- `pub fn is_null(self) -> bool`
- `pub unsafe fn read(self) -> T` — # Safety self は初期化済みの T を指す、整列した有効なポインタであること。
- `pub unsafe fn write(self, v: T)` — # Safety self は T を書き込める整列した有効な領域を指すこと。元の値は解放されない。

```tsurugi
pub fn null[T]() -> *const T
```

```tsurugi
pub fn null_mut[T]() -> *mut T
```

```tsurugi
pub fn slice_from_raw_parts_mut[T](p: *mut T, len: usize) -> *mut []T
```
確保していない、整列済みのダミーポインタ（長さ0の Vec 用） 先頭 p と要素数 len からスライスへの生ポインタを作る（`Box[[]T]`・`Rc[[]T]` を組み立てるのに使う）

```tsurugi
pub fn dangling[T]() -> *mut T
```

```tsurugi
pub unsafe fn drop_slice[T](p: *mut T, len: usize)
```
`drop_in_place` をスライス（`Box[[]T]`・`Rc[[]T]` の中身など）に使ったときに呼ばれる：要素を順に drop する。  # Safety p から len 個の T が初期化済みで、以後使われないこと

## `std.intrinsics`

コンパイラ組込み関数。本体はコード生成とコンパイル時評価インタプリタが実装する。

## `std.meta`

コンパイル時の型情報（基本設計書 8.2）。実行時リフレクションではなく、 type_info[T]() はコンパイル時に確定する定数データを返す。

```tsurugi
@derive(Debug, Eq, Clone, Copy)
pub enum TypeKind
```

```tsurugi
pub struct FieldInfo
```

```tsurugi
pub struct TypeInfo
```

```tsurugi
pub fn type_info[T]() -> TypeInfo
```

**`impl TypeInfo`**

- `pub fn field_count(&self) -> usize`
- `pub fn has_field(&self, name: &str) -> bool`

## `std.fmt`

書式化。print / println / format の書式文字列はコンパイル時に検査される（L-T-07）。

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Error
```

```tsurugi
pub type Result = std.result.Result[(), Error]
```

```tsurugi
pub struct Formatter
```

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum Alignment
```
揃え（`{:<}`・`{:^}`・`{:>}`）

**`impl Formatter`**

- `pub fn new() -> Formatter`
- `pub fn write_str(&mut self, s: &str) -> Result`
- `pub fn write_char(&mut self, c: char) -> Result`
- `pub fn as_str(&self) -> &str`
- `pub fn width(&self) -> Option[usize]` — 幅（`{:8}`）
- `pub fn precision(&self) -> Option[usize]` — 精度（`{:.2}`）
- `pub fn fill(&self) -> char` — 埋め文字（既定は空白）
- `pub fn align(&self) -> Option[Alignment]` — 揃え。指定がなければ None
- `pub fn sign_plus(&self) -> bool` — `+` フラグ：0 以上の数にも符号を付ける
- `pub fn alternate(&self) -> bool` — `#` フラグ：別の形式（`0x` などの接頭辞、整形した Debug）
- `pub fn sign_aware_zero_pad(&self) -> bool` — `0` フラグ：符号・接頭辞の後ろを 0 で埋める
- `pub fn sign_minus(&self) -> bool` — `-` フラグ。標準の実装は使わない（書式の実装が独自に使える）
- `pub fn debug_lower_hex(&self) -> bool` — `{:x?}`：Debug の中の整数を小文字の16進で書く
- `pub fn debug_upper_hex(&self) -> bool` — `{:X?}`：Debug の中の整数を大文字の16進で書く
- `pub fn pad(&mut self, s: &str) -> Result` — 文字列を書く。精度が指定されていれば、その文字数で切り詰める（幅は穴全体に対して処理系が埋める）
- `pub fn pad_integral(&mut self, is_nonnegative: bool, prefix: &str, digits: &str) -> Result` — 整数の数字の列 digits（符号なし）を書く。負なら `-`、`{:+}` で非負なら `+`、`{:#}` なら接頭辞 prefix（`0x` など）を前に付ける。 幅・`0` 埋めは穴全体に対して処理系が行う（符号と接頭辞の後ろを埋める）
- `pub fn debug_struct(&mut self, name: &str) -> DebugStruct` — `Name { a: 1, b: 2 }` の形
- `pub fn debug_tuple(&mut self, name: &str) -> DebugTuple` — `Name(1, 2)` の形（name が空なら `(1, 2)`）
- `pub fn debug_list(&mut self) -> DebugList` — `[1, 2]` の形
- `pub fn debug_set(&mut self) -> DebugSet` — `{1, 2}` の形
- `pub trait Display`
- `pub trait Debug`
- `pub trait ToString` — 値を文字列にする（§13.4）。`Display` を実装したすべての型が実装する（`format("{}", x)` と同じ）。 整数・浮動小数点数・真偽値・文字・`str` は同じ名前の固有のメソッドも持つ
- `pub fn print_formatter(f: Formatter, newline: bool, stderr: bool)`
- `pub trait Write` — 文字列を書き込める先（§13.3.1）。組込み関数 `write(dst, "…", 引数…)` の書込み先は `&mut W`（`W: Write`）
- `pub struct NestedState` — 入れ子の `write(f, …)` の間、外側の穴の指定を退避する
- `pub fn nested_begin(f: &mut Formatter) -> NestedState` — `write(f, …)`（f: &mut Formatter）の始まり：外側の穴の指定を退避して消す（f の出力にそのまま書き足す）
- `pub fn nested_end(f: &mut Formatter, st: NestedState) -> Result` — `write(f, …)` の終わり：外側の穴の指定を戻す
- `pub fn from_string(s: &mut String) -> Formatter` — `write(&mut s, …)`（s: String）の始まり：s の中身をそのまま書式化の出力先にする（複写しない）
- `pub fn into_string(s: &mut String, f: Formatter) -> Result` — `write(&mut s, …)` の終わり：出力を s に戻す
- `pub fn write_to[W: Write](w: &mut W, f: Formatter) -> Result` — そのほかの `W: Write` への `write`：書式化した結果を write_str で渡す
- `pub fn finish(f: Formatter) -> String`
- `fn write_u64_digits(v: u64, f: &mut Formatter) -> Result`
- `pub fn fmt_u64(v: u64, f: &mut Formatter) -> Result`
- `pub fn fmt_i64(v: i64, f: &mut Formatter) -> Result`
- `fn write_u128_digits(v: u128, f: &mut Formatter) -> Result`
- `pub fn fmt_u128(v: u128, f: &mut Formatter) -> Result`
- `pub fn fmt_i128(v: i128, f: &mut Formatter) -> Result`
- `pub fn fmt_hex(v: u64, f: &mut Formatter) -> Result`
- `fn write_radix(v: u128, radix: u128, upper: bool, f: &mut Formatter) -> Result`
- `pub fn fmt_radix(v: u128, radix: u32, upper: bool, f: &mut Formatter) -> Result` — 整数の16進・2進・8進表記（`{:x}`・`{:X}`・`{:b}`・`{:o}`）。負の数は2の補数のビット列で表す。 `#` フラグで接頭辞（0x・0b・0o）を付ける
- `pub fn fmt_f64(v: f64, f: &mut Formatter) -> Result` — 浮動小数点数を書く。精度が指定されていれば固定小数点でその桁数に丸める
- `pub fn fmt_f32(d: f64, f: &mut Formatter) -> Result` — f32 を書く（§13.3）。f64 の fmt_f64 と同じ形（整数値は整数で、それ以外は C の `%g` の形）で、 桁数は f32 として往復で同じ値に戻る最短のもの（`0.1f32` は `0.1`。f64 に広げた値の桁は出さない） d は f32 の値を f64 に広げたもの（f32 の値は f64 で正確に表せる）
- `fn fmt_float_spec(v: f64, mode: u64, prec: u64, f: &mut Formatter) -> Result` — mode：0 固定小数点、1 指数（e）、2 指数（E）、+4 で f32。prec が u64 の最大値なら最短表現
- `pub fn fmt_exp(v: f64, upper: bool, is_f32: bool, f: &mut Formatter) -> Result` — 指数表記（`{:e}`・`{:E}`）。精度がなければ最短表現
- `pub fn fmt_int_exp(is_nonnegative: bool, mag: u128, upper: bool, f: &mut Formatter) -> Result` — 整数の指数表記（`{:e}`・`{:E}`。§13.3）。末尾の 0 は指数に回し（1500 → `1.5e3`）、精度で桁を落とすときは 最も近い値に丸める（ちょうど中間なら偶数へ。落とす桁に 0 以外が続けば切り上げ）。Rust の整数の LowerExp と同じ
- `pub trait LowerHex` — `{:x}`：小文字の16進表記
- `pub trait UpperHex` — `{:X}`：大文字の16進表記
- `pub trait Binary` — `{:b}`：2進表記
- `pub trait Octal` — `{:o}`：8進表記
- `pub trait LowerExp` — `{:e}`：指数表記（小文字の e）
- `pub trait UpperExp` — `{:E}`：指数表記（大文字の E）
- `pub struct DebugStruct['a]` — `f.debug_struct("Name").field("a", &self.a).finish()`

```tsurugi
pub struct DebugTuple['a]
```
`f.debug_tuple("Name").field(&self.0).finish()`

**`impl['a] DebugTuple['a]`**

- `pub fn field(&mut self, value: &dyn Debug) -> &mut DebugTuple['a]`
- `pub fn finish(&mut self) -> Result` — 閉じる。フィールドがなければ名前だけ。名前のない1要素の組は `(x,)`
- `pub fn finish_non_exhaustive(&mut self) -> Result`

**`impl['a] DebugInner['a]`**

- `fn entry(&mut self, value: &dyn Debug)`
- `fn finish(&mut self, close: &str) -> Result`
- `fn finish_non_exhaustive(&mut self, close: &str) -> Result`

```tsurugi
pub struct DebugList['a]
```
`f.debug_list().entries(self.iter()).finish()`

**`impl['a] DebugList['a]`**

- `pub fn entry(&mut self, value: &dyn Debug) -> &mut DebugList['a]`
- `pub fn entries[D: Debug, I: IntoIterator[Item = D]](&mut self, it: I) -> &mut DebugList['a]`
- `pub fn finish(&mut self) -> Result`
- `pub fn finish_non_exhaustive(&mut self) -> Result`

```tsurugi
pub struct DebugSet['a]
```
`f.debug_set().entries(self.iter()).finish()`

**`impl['a] DebugSet['a]`**

- `pub fn entry(&mut self, value: &dyn Debug) -> &mut DebugSet['a]`
- `pub fn entries[D: Debug, I: IntoIterator[Item = D]](&mut self, it: I) -> &mut DebugSet['a]`
- `pub fn finish(&mut self) -> Result`

```tsurugi
pub fn finish_non_exhaustive(&mut self) -> Result
```

## `std.hash`

ハッシュ。既定のハッシュ関数は SipHash-1-3（ハッシュ衝突攻撃への耐性、詳細設計書 12.4）

```tsurugi
pub trait Hash
```

- `fn hash(&self, h: &mut Hasher)`

```tsurugi
pub type DefaultHasher = Hasher
```
既定のハッシュ関数（`Hasher` の別名）。`DefaultHasher.new()`・`Default.default()` で作り、`hash` で書き込んで `finish` で値を得る。 同じ入力には、同じプログラムの中で常に同じ値を返す（鍵は固定）

```tsurugi
pub struct Hasher
```
SipHash-1-3

**`impl Default for Hasher`**

- `fn default() -> Hasher`

**`impl Clone for Hasher`**

- `fn clone(&self) -> Hasher`

**`impl std.fmt.Debug for Hasher`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl Hasher`**

- `pub fn new_with_keys(k0: u64, k1: u64) -> Hasher`
- `pub fn new() -> Hasher`
- `fn round(&mut self)`
- `fn process(&mut self, m: u64)`
- `pub fn write_u8(&mut self, b: u8)`
- `pub fn write(&mut self, bytes: &[]u8)`
- `pub fn write_u64(&mut self, v: u64)` — 8 バイト（リトルエンディアン）を書く。端数があれば、それとつないだ 8 バイトを処理して残りを端数にする
- `pub fn write_u16(&mut self, v: u16)`
- `pub fn write_u32(&mut self, v: u32)`
- `pub fn write_usize(&mut self, v: usize)`
- `pub fn write_i8(&mut self, v: i8)`
- `pub fn write_i16(&mut self, v: i16)`
- `pub fn write_i32(&mut self, v: i32)`
- `pub fn write_i64(&mut self, v: i64)`
- `pub fn write_isize(&mut self, v: isize)`
- `pub fn write_str(&mut self, s: &str)`
- `pub fn finish(&self) -> u64`

```tsurugi
pub fn hash_of[T: Hash](v: &T) -> u64
```

**`impl Hash for str`**

- `fn hash(&self, h: &mut Hasher)`

**`impl Hash for String`**

- `fn hash(&self, h: &mut Hasher)`

**`impl Hash for bool`**

- `fn hash(&self, h: &mut Hasher)`

**`impl Hash for char`**

- `fn hash(&self, h: &mut Hasher)`

**`impl['a, T: Hash] Hash for &'a T`**

- `fn hash(&self, h: &mut Hasher)`

**`impl[T: Hash] Hash for []T`**

- `fn hash(&self, h: &mut Hasher)`

**`impl[T: Hash] Hash for Vec[T]`**

- `fn hash(&self, h: &mut Hasher)`

**`impl[A: Hash, B: Hash] Hash for (A, B)`**

- `fn hash(&self, h: &mut Hasher)`

**`impl[T: Hash, comptime N: usize] Hash for [N]T`**

- `fn hash(&self, h: &mut Hasher)`

## `std.slice`

スライス。添字アクセスは範囲検査され、範囲外はパニックする（L-M-04）

**`impl[T] []T`**

- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn as_ptr(&self) -> *const T`
- `pub fn as_mut_ptr(&mut self) -> *mut T`
- `pub fn get[I: SliceIndex[T]](&self, i: I) -> Option[&I.Output]` — 添字 i の要素（i が usize）または範囲 i の部分スライス（i が範囲）。範囲外なら None（§13.5d）
- `pub fn first(&self) -> Option[&T]`
- `pub fn last(&self) -> Option[&T]`
- `pub fn iter(&self) -> Iter[T]`
- `pub fn iter_mut['a](&'a mut self) -> IterMut['a, T]` — 要素を可変参照で順に返す反復子
- `pub fn swap(&mut self, a: usize, b: usize)`
- `pub fn reverse(&mut self)`
- `pub fn split_at(&self, mid: usize) -> (&[]T, &[]T)`
- `pub fn split_at_checked(&self, mid: usize) -> Option[(&[]T, &[]T)]` — mid で2つに分ける。mid が長さを超えれば None（§13.5）
- `pub fn split_at_mut_checked(&mut self, mid: usize) -> Option[(&mut []T, &mut []T)]` — mid で2つの可変のスライスに分ける。mid が長さを超えれば None
- `pub fn split_at_mut(&mut self, mid: usize) -> (&mut []T, &mut []T)`

**`impl[T] []T`**

- `pub fn sort_by_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&mut self, mut key: F)` — キーによる並べ替え（安定）

**`impl[T: std.cmp.Eq] []T`**

- `pub fn contains(&self, x: &T) -> bool`

**`impl[T] []T`**

- `pub fn sort_by[F: FnMut(&T, &T) -> std.cmp.Ordering](&mut self, mut cmp: F)` — 比較関数で並べ替える（安定）。要素数が少なければ挿入ソート、多ければ底上げ式のマージソート

**`impl[T: std.clone.Clone] []T`**

- `pub fn to_vec(&self) -> Vec[T]`

**`impl[T] []T`**

- `@track_caller pub fn windows['a](&'a self, n: usize) -> Windows['a, T]` — 長さ n の連続した部分スライスを、1つずつずらしながら先頭から返す反復子（重なりあり）。 長さが n 未満なら何も返さない。n が 0 ならパニック
- `@track_caller pub fn chunks['a](&'a self, n: usize) -> Chunks['a, T]` — 長さ n ずつに区切った部分スライスを先頭から返す反復子（重なりなし）。最後の1つは n より短いことがある。 n が 0 ならパニック

**`impl[T] []T`**

- `pub fn get_mut[I: SliceIndex[T]](&mut self, i: I) -> Option[&mut I.Output]` — 添字 i の要素の可変参照（範囲外なら None） get の可変版
- `pub fn first_mut(&mut self) -> Option[&mut T]`
- `pub fn last_mut(&mut self) -> Option[&mut T]`
- `pub fn split_first['a](&'a self) -> Option[(&'a T, &'a []T)]` — 先頭の要素と残り
- `pub fn split_last['a](&'a self) -> Option[(&'a T, &'a []T)]` — 末尾の要素と残り
- `pub fn split_first_mut['a](&'a mut self) -> Option[(&'a mut T, &'a mut []T)]` — 先頭の要素と残り（可変）
- `pub fn split_last_mut['a](&'a mut self) -> Option[(&'a mut T, &'a mut []T)]` — 末尾の要素と残り（可変）
- `@track_caller pub fn swap_with_slice(&mut self, other: &mut []T)` — 同じ長さの other と要素を入れ替える。長さが違えばパニック
- `pub fn binary_search_by[F: FnMut(&T) -> std.cmp.Ordering](&self, mut f: F) -> Result[usize, usize]` — 昇順に並んだスライスを、f（要素と探す値の比較）で2分探索する。見つかれば Ok(位置)、なければ Err(挿入位置)
- `pub fn binary_search_by_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&self, b: &K, mut key: F) -> Result[usize, usize]` — key の値が昇順に並んだスライスで、key の値が b の要素を2分探索する
- `pub fn partition_point[P: FnMut(&T) -> bool](&self, mut pred: P) -> usize` — pred が true の要素が前に、false の要素が後ろに並んだスライスで、最初の false の位置
- `@track_caller pub fn select_nth_unstable_by['a, F: FnMut(&T, &T) -> std.cmp.Ordering](&'a mut self, index: usize, mut cmp: F) -> (&'a mut []T, &'a mut T, &'a mut []T)` — 添字 index に、並べ替えたときにそこへ来る要素を置き、前に小さい（以下の）要素、後ろに大きい（以上の）要素を集める。 (前の部分, その要素, 後ろの部分) を返す。平均 O(n)。index が範囲外ならパニック
- `@track_caller pub fn select_nth_unstable_by_key['a, K: std.cmp.Ord, F: FnMut(&T) -> K](&'a mut self, index: usize, mut key: F) -> (&'a mut []T, &'a mut T, &'a mut []T)` — key の値で select_nth_unstable する
- `pub fn split['a, P: FnMut(&T) -> bool](&'a self, pred: P) -> SplitPred['a, T, P]` — pred が true を返す要素で区切った部分スライスを先頭から返す反復子（区切りの要素は含めない）
- `pub fn rsplit['a, P: FnMut(&T) -> bool](&'a self, pred: P) -> std.iter.Rev[SplitPred['a, T, P]]` — split と同じ区切りで、末尾から返す反復子
- `pub fn splitn['a, P: FnMut(&T) -> bool](&'a self, n: usize, pred: P) -> SplitNPred['a, T, P]` — split と同じ区切りで、最大 n 個に区切る（最後の部分には残りをすべて含める）
- `@track_caller pub fn chunks_exact['a](&'a self, n: usize) -> ChunksExact['a, T]` — 長さちょうど n の部分スライスを先頭から返す反復子。最後の n に満たない部分は remainder() で得る。n が 0 ならパニック
- `@track_caller pub fn rchunks['a](&'a self, n: usize) -> RChunks['a, T]` — 末尾から n ずつに区切った部分スライスを返す反復子。最後の1つ（先頭側）は n より短いことがある。n が 0 ならパニック
- `@track_caller pub fn chunks_mut['a](&'a mut self, n: usize) -> ChunksMut['a, T]` — chunks と同じ区切りの、可変な部分スライスを返す反復子。n が 0 ならパニック
- `@track_caller pub fn chunks_exact_mut['a](&'a mut self, n: usize) -> ChunksExactMut['a, T]` — chunks_exact と同じ区切りの、可変な部分スライスを返す反復子。余りは into_remainder() で得る。n が 0 ならパニック
- `@track_caller pub fn rchunks_mut['a](&'a mut self, n: usize) -> RChunksMut['a, T]` — rchunks と同じ区切りの、可変な部分スライスを返す反復子。n が 0 ならパニック
- `@track_caller pub fn rchunks_exact['a](&'a self, n: usize) -> RChunksExact['a, T]` — 末尾から長さちょうど n の部分スライスを返す反復子。先頭側の n に満たない部分は remainder() で得る。n が 0 ならパニック
- `@track_caller pub fn rchunks_exact_mut['a](&'a mut self, n: usize) -> RChunksExactMut['a, T]` — rchunks_exact と同じ区切りの、可変な部分スライスを返す反復子。余りは into_remainder() で得る。n が 0 ならパニック
- `pub fn split_mut['a, P: FnMut(&T) -> bool](&'a mut self, pred: P) -> SplitMut['a, T, P]` — split と同じ区切りの、可変な部分スライスを返す反復子
- `pub fn rsplit_mut['a, P: FnMut(&T) -> bool](&'a mut self, pred: P) -> std.iter.Rev[SplitMut['a, T, P]]` — split_mut と同じ区切りで、末尾から返す反復子
- `pub fn splitn_mut['a, P: FnMut(&T) -> bool](&'a mut self, n: usize, pred: P) -> SplitNMut['a, T, P]` — split_mut と同じ区切りで、最大 n 個に区切る（最後の部分には残りをすべて含める）
- `pub fn split_inclusive['a, P: FnMut(&T) -> bool](&'a self, pred: P) -> SplitInclusive['a, T, P]` — pred が true を返す要素を、その前の部分の末尾に含めて区切る反復子（空のスライスなら何も返さない）
- `pub fn split_inclusive_mut['a, P: FnMut(&T) -> bool](&'a mut self, pred: P) -> SplitInclusiveMut['a, T, P]` — split_inclusive と同じ区切りの、可変な部分スライスを返す反復子
- `pub fn chunk_by['a, P: FnMut(&T, &T) -> bool](&'a self, pred: P) -> ChunkBy['a, T, P]` — 隣どうしの組について pred(前, 後) が true の間を1つの部分にまとめて返す反復子（`[1, 1, 2, 3, 3]` を `==` で → `[1, 1]`・`[2]`・`[3, 3]`）
- `pub fn chunk_by_mut['a, P: FnMut(&T, &T) -> bool](&'a mut self, pred: P) -> ChunkByMut['a, T, P]` — chunk_by と同じ区切りの、可変な部分スライスを返す反復子

**`impl[T: std.cmp.Ord] []T`**

- `pub fn is_sorted(&self) -> bool` — 昇順（隣どうしが a <= b）に並んでいるか
- `@track_caller pub fn select_nth_unstable['a](&'a mut self, index: usize) -> (&'a mut []T, &'a mut T, &'a mut []T)` — select_nth_unstable_by の T: Ord の版

**`impl[T] []T`**

- `pub fn is_sorted_by[F: FnMut(&T, &T) -> bool](&self, mut f: F) -> bool` — 隣どうしの組すべてについて f(前, 後) が true か
- `pub fn is_sorted_by_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&self, mut key: F) -> bool` — key の値が昇順に並んでいるか

**`impl[T: std.cmp.Eq] []T`**

- `pub fn ends_with(&self, p: &[]T) -> bool` — 末尾が p と等しいか
- `pub fn strip_prefix['a](&'a self, p: &[]T) -> Option[&'a []T]` — 先頭が p と等しければ残り
- `pub fn strip_suffix['a](&'a self, p: &[]T) -> Option[&'a []T]` — 末尾が p と等しければ残り

**`impl[T: std.marker.Copy] []T`**

- `@track_caller pub fn copy_from_slice(&mut self, src: &[]T)` — 同じ長さの src の要素をコピーする。長さが違えばパニック

**`impl[T: std.clone.Clone] []T`**

- `@track_caller pub fn clone_from_slice(&mut self, src: &[]T)` — 同じ長さの src の要素を複製して置き換える（古い要素は drop する）。長さが違えばパニック
- `pub fn repeat(&self, n: usize) -> Vec[T]` — n 回くり返してつなげた Vec

```tsurugi
pub trait Separator[T]
```
join の区切り（§13.6）：要素1つ `&T`、または要素の並び `&[]T`・`&[N]T`・`&Vec[T]`

- `fn push_to(&self, out: &mut Vec[T])` — 区切りを out の末尾に足す

**`impl['a, T: std.clone.Clone] Separator[T] for &'a T`**

- `fn push_to(&self, out: &mut Vec[T])`

**`impl['a, T: std.clone.Clone] Separator[T] for &'a []T`**

- `fn push_to(&self, out: &mut Vec[T])`

**`impl['a, T: std.clone.Clone, comptime N: usize] Separator[T] for &'a [N]T`**

- `fn push_to(&self, out: &mut Vec[T])`

**`impl['a, T: std.clone.Clone] Separator[T] for &'a Vec[T]`**

- `fn push_to(&self, out: &mut Vec[T])`

**`impl[T: std.clone.Clone] []Vec[T]`**

- `pub fn concat(&self) -> Vec[T]`
- `pub fn join[S: Separator[T]](&self, sep: S) -> Vec[T]`

**`impl['b, T: std.clone.Clone] []&'b []T`**

- `pub fn concat(&self) -> Vec[T]`
- `pub fn join[S: Separator[T]](&self, sep: S) -> Vec[T]`

**`impl[T: std.clone.Clone, comptime M: usize] [][M]T`**

- `pub fn concat(&self) -> Vec[T]`
- `pub fn join[S: Separator[T]](&self, sep: S) -> Vec[T]`

**`impl['b] []&'b str`**

- `pub fn concat(&self) -> String`
- `pub fn join(&self, sep: &str) -> String`

**`impl[] []String`**

- `pub fn concat(&self) -> String`
- `pub fn join(&self, sep: &str) -> String`

**`impl[T: std.cmp.Eq] []T`**

- `pub fn starts_with(&self, p: &[]T) -> bool`

**`impl[T] []T`**

- `pub fn sort_unstable_by[F: FnMut(&T, &T) -> std.cmp.Ordering](&mut self, mut cmp: F)` — 比較関数で並べ替える（不安定）。作業領域を確保しない内省ソート（クイックソートの再帰が深くなればヒープソート、 短い区間は挿入ソート）で、最悪でも O(n log n)。要素は交換だけで動かすので、cmp がパニックしても要素は失われない
- `pub fn sort_by_cached_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&mut self, mut key: F)` — キーによる並べ替え（安定）。key は各要素について1回だけ呼ぶ（キーを作るのが高くつくとき、sort_by_key より速い）
- `pub fn sort_unstable_by_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&mut self, mut key: F)` — キーによる並べ替え（不安定）
- `@track_caller pub fn rotate_left(&mut self, mid: usize)` — 先頭の mid 個を末尾へ回す（`[a, b, c, d].rotate_left(1)` は `[b, c, d, a]`）。mid が長さを超えるとパニック
- `@track_caller pub fn rotate_right(&mut self, k: usize)` — 末尾の k 個を先頭へ回す（`[a, b, c, d].rotate_right(1)` は `[d, a, b, c]`）。k が長さを超えるとパニック
- `pub fn fill_with[F: FnMut() -> T](&mut self, mut f: F)` — すべての要素を f() の値で置き換える（古い要素は drop する）

**`impl[T: std.clone.Clone] []T`**

- `pub fn fill(&mut self, value: T)` — すべての要素を value の複製で置き換える（古い要素は drop する。最後の要素には value そのものを移す）

**`impl[T: std.cmp.Ord] []T`**

- `pub fn sort_unstable(&mut self)` — 並べ替え（不安定、作業領域を確保しない）

**`impl[T: std.cmp.Ord] std.cmp.Ord for []T`**

- `fn cmp(&self, other: &[]T) -> std.cmp.Ordering` — 辞書式順序

**`impl[T: std.cmp.Ord] []T`**

- `pub fn sort(&mut self)` — 安定な並べ替え
- `pub fn binary_search(&self, x: &T) -> Result[usize, usize]`

**`impl[T: std.cmp.Eq] std.cmp.Eq for []T`**

- `fn eq(&self, other: &[]T) -> bool`

**`impl[T] std.ops.Index[std.ops.Range[usize]] for []T`**

- `type Output = []T`
- `fn index(&self, r: std.ops.Range[usize]) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.Range[usize]] for []T`**

- `fn index_mut(&mut self, r: std.ops.Range[usize]) -> &mut []T`

**`impl[T] std.ops.Index[std.ops.RangeFrom[usize]] for []T`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeFrom[usize]) -> &[]T`

**`impl[T] std.ops.Index[std.ops.RangeTo[usize]] for []T`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeTo[usize]) -> &[]T`

**`impl[T] std.ops.Index[std.ops.RangeInclusive[usize]] for []T`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeInclusive[usize]) -> &[]T`

**`impl[T] std.ops.Index[std.ops.RangeToInclusive[usize]] for []T`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeToInclusive[usize]) -> &[]T`

**`impl[T] std.ops.Index[std.ops.RangeFull] for []T`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeFull) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.RangeFrom[usize]] for []T`**

- `fn index_mut(&mut self, r: std.ops.RangeFrom[usize]) -> &mut []T`

**`impl[T] std.ops.IndexMut[std.ops.RangeTo[usize]] for []T`**

- `fn index_mut(&mut self, r: std.ops.RangeTo[usize]) -> &mut []T`

**`impl[T] std.ops.IndexMut[std.ops.RangeInclusive[usize]] for []T`**

- `fn index_mut(&mut self, r: std.ops.RangeInclusive[usize]) -> &mut []T`

**`impl[T] std.ops.IndexMut[std.ops.RangeToInclusive[usize]] for []T`**

- `fn index_mut(&mut self, r: std.ops.RangeToInclusive[usize]) -> &mut []T`

**`impl[T] std.ops.IndexMut[std.ops.RangeFull] for []T`**

- `fn index_mut(&mut self, r: std.ops.RangeFull) -> &mut []T`

```tsurugi
@derive(Clone)
pub struct Iter['a, T]
```

**`impl['a, T] std.iter.Iterator for Iter['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct IterMut['a, T]
```
スライスの要素を可変参照で返す反復子。`IterMut['a, T]` が生きている間、元のスライスは可変借用されたままになる

**`impl['a, T] std.iter.Iterator for IterMut['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a mut T`
- `fn next(&mut self) -> Option[&'a mut T]`

**`impl['a, T] std.iter.DoubleEndedIterator for Iter['a, T]`**

- `fn next_back(&mut self) -> Option[&'a T]`

**`impl['a, T] std.iter.DoubleEndedIterator for IterMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut T]`

```tsurugi
@derive(Clone)
pub struct Windows['a, T]
```
`windows` の反復子。まだ返していない窓の開始位置は i..end

**`impl['a, T] std.iter.Iterator for Windows['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for Windows['a, T]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
@derive(Clone)
pub struct Chunks['a, T]
```
`chunks` の反復子。まだ返していない要素は i..end（区切りは先頭から n ごと）

**`impl['a, T] std.iter.Iterator for Chunks['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for Chunks['a, T]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
pub struct SplitPred['a, T, P]
```
`split`（条件で区切る）の反復子。まだ返していない範囲は pos..end

**`impl['a, T, P: FnMut(&T) -> bool] SplitPred['a, T, P]`**

- `fn remainder(&mut self) -> Option[&'a []T]`

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.Iterator for SplitPred['a, T, P]`**

- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.DoubleEndedIterator for SplitPred['a, T, P]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
pub struct SplitNPred['a, T, P]
```
スライスの `splitn` の反復子

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.Iterator for SplitNPred['a, T, P]`**

- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

```tsurugi
@derive(Clone)
pub struct ChunksExact['a, T]
```
`chunks_exact` の反復子。まだ返していない要素は i..end（end は n の倍数の位置）

**`impl['a, T] ChunksExact['a, T]`**

- `pub fn remainder(&self) -> &'a []T` — n に満たないため返さない末尾の部分

**`impl['a, T] std.iter.Iterator for ChunksExact['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for ChunksExact['a, T]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
@derive(Clone)
pub struct RChunks['a, T]
```
`rchunks` の反復子。まだ返していない要素は i..end（区切りは末尾から n ごと）

**`impl['a, T] std.iter.Iterator for RChunks['a, T]`**

- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for RChunks['a, T]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
pub struct ChunksMut['a, T]
```
`chunks_mut` の反復子。rest はまだ返していない部分

**`impl['a, T] std.iter.Iterator for ChunksMut['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for ChunksMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

```tsurugi
pub struct ChunksExactMut['a, T]
```
`chunks_exact_mut` の反復子。rest はまだ返していない部分（長さは n の倍数）、rem は余り

**`impl['a, T] ChunksExactMut['a, T]`**

- `pub fn into_remainder(self) -> &'a mut []T` — n に満たないため返さない末尾の部分

**`impl['a, T] std.iter.Iterator for ChunksExactMut['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for ChunksExactMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

```tsurugi
pub struct RChunksMut['a, T]
```
`rchunks_mut` の反復子。rest はまだ返していない部分

**`impl['a, T] std.iter.Iterator for RChunksMut['a, T]`**

- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for RChunksMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

```tsurugi
@derive(Clone)
pub struct RChunksExact['a, T]
```
`rchunks_exact` の反復子。まだ返していない要素は i..end（i は先頭の余りの後ろ）

**`impl['a, T] RChunksExact['a, T]`**

- `pub fn remainder(&self) -> &'a []T` — n に満たないため返さない先頭の部分

**`impl['a, T] std.iter.Iterator for RChunksExact['a, T]`**

- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for RChunksExact['a, T]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
pub struct RChunksExactMut['a, T]
```
`rchunks_exact_mut` の反復子。rest はまだ返していない部分（長さは n の倍数）、rem は先頭の余り

**`impl['a, T] RChunksExactMut['a, T]`**

- `pub fn into_remainder(self) -> &'a mut []T` — n に満たないため返さない先頭の部分

**`impl['a, T] std.iter.Iterator for RChunksExactMut['a, T]`**

- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T] std.iter.DoubleEndedIterator for RChunksExactMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

```tsurugi
pub struct SplitMut['a, T, P]
```
`split_mut` の反復子。rest はまだ返していない部分（None なら終わり）

**`impl['a, T, P: FnMut(&T) -> bool] SplitMut['a, T, P]`**

- `fn remainder(&mut self) -> Option[&'a mut []T]`

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.Iterator for SplitMut['a, T, P]`**

- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.DoubleEndedIterator for SplitMut['a, T, P]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

```tsurugi
pub struct SplitNMut['a, T, P]
```
スライスの `splitn_mut` の反復子

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.Iterator for SplitNMut['a, T, P]`**

- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

```tsurugi
pub struct SplitInclusive['a, T, P]
```
`split_inclusive` の反復子。まだ返していない範囲は pos..end

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.Iterator for SplitInclusive['a, T, P]`**

- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.DoubleEndedIterator for SplitInclusive['a, T, P]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
pub struct SplitInclusiveMut['a, T, P]
```
`split_inclusive_mut` の反復子。rest はまだ返していない部分

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.Iterator for SplitInclusiveMut['a, T, P]`**

- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T, P: FnMut(&T) -> bool] std.iter.DoubleEndedIterator for SplitInclusiveMut['a, T, P]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

```tsurugi
pub struct ChunkBy['a, T, P]
```
`chunk_by` の反復子。s はまだ返していない部分

**`impl['a, T, P: FnMut(&T, &T) -> bool] std.iter.Iterator for ChunkBy['a, T, P]`**

- `type Item = &'a []T`
- `fn next(&mut self) -> Option[&'a []T]`

**`impl['a, T, P: FnMut(&T, &T) -> bool] std.iter.DoubleEndedIterator for ChunkBy['a, T, P]`**

- `fn next_back(&mut self) -> Option[&'a []T]`

```tsurugi
pub struct ChunkByMut['a, T, P]
```
`chunk_by_mut` の反復子。rest はまだ返していない部分

**`impl['a, T, P: FnMut(&T, &T) -> bool] std.iter.Iterator for ChunkByMut['a, T, P]`**

- `type Item = &'a mut []T`
- `fn next(&mut self) -> Option[&'a mut []T]`

**`impl['a, T, P: FnMut(&T, &T) -> bool] std.iter.DoubleEndedIterator for ChunkByMut['a, T, P]`**

- `fn next_back(&mut self) -> Option[&'a mut []T]`

**`impl['a, T] std.iter.IntoIterator for &'a mut []T`**

- `type Item = &'a mut T`
- `type IntoIter = IterMut['a, T]`
- `fn into_iter(self) -> IterMut['a, T]`

**`impl['a, T] std.iter.IntoIterator for &'a []T`**

- `type Item = &'a T`
- `type IntoIter = Iter['a, T]`
- `fn into_iter(self) -> Iter['a, T]`

**`impl[T, comptime N: usize] [N]T`**

- `pub fn as_slice(&self) -> &[]T`
- `pub fn as_mut_slice(&mut self) -> &mut []T`
- `pub fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for Iter['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for IterMut['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for Windows['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for Chunks['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for ChunksExact['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for ChunksMut['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for ChunksExactMut['a, T]`**

- `fn len(&self) -> usize`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum GetDisjointMutError
```
`get_disjoint_mut` の誤り

**`impl std.fmt.Display for GetDisjointMutError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub trait SliceIndex[T]
```
`[]T.get`・`get_mut` の添字になる型（§13.5d）：usize は要素、範囲は部分スライスを返す

- `type Output`
- `fn get(self, s: &[]T) -> Option[&Self.Output]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut Self.Output]`

**`impl[T] SliceIndex[T] for usize`**

- `type Output = T`
- `fn get(self, s: &[]T) -> Option[&T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut T]`

**`impl[T] SliceIndex[T] for std.ops.Range[usize]`**

- `type Output = []T`
- `fn get(self, s: &[]T) -> Option[&[]T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut []T]`

**`impl[T] SliceIndex[T] for std.ops.RangeFrom[usize]`**

- `type Output = []T`
- `fn get(self, s: &[]T) -> Option[&[]T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut []T]`

**`impl[T] SliceIndex[T] for std.ops.RangeTo[usize]`**

- `type Output = []T`
- `fn get(self, s: &[]T) -> Option[&[]T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut []T]`

**`impl[T] SliceIndex[T] for std.ops.RangeInclusive[usize]`**

- `type Output = []T`
- `fn get(self, s: &[]T) -> Option[&[]T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut []T]`

**`impl[T] SliceIndex[T] for std.ops.RangeToInclusive[usize]`**

- `type Output = []T`
- `fn get(self, s: &[]T) -> Option[&[]T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut []T]`

**`impl[T] SliceIndex[T] for std.ops.RangeFull`**

- `type Output = []T`
- `fn get(self, s: &[]T) -> Option[&[]T]`
- `fn get_mut(self, s: &mut []T) -> Option[&mut []T]`

**`impl[] []u8`**

- `pub fn is_ascii(&self) -> bool` — すべてのバイトが ASCII か
- `pub fn eq_ignore_ascii_case(&self, other: &[]u8) -> bool` — ASCII の大文字・小文字を区別せずに等しいか（長さが違えば false）
- `pub fn to_ascii_uppercase(&self) -> Vec[u8]` — ASCII の小文字を大文字にした新しい Vec
- `pub fn to_ascii_lowercase(&self) -> Vec[u8]` — ASCII の大文字を小文字にした新しい Vec
- `pub fn make_ascii_uppercase(&mut self)`
- `pub fn make_ascii_lowercase(&mut self)`
- `pub fn trim_ascii(&self) -> &[]u8` — 前後の ASCII の空白を除いた部分
- `pub fn trim_ascii_start(&self) -> &[]u8`
- `pub fn trim_ascii_end(&self) -> &[]u8`

## `std.str`

文字列スライス（常に有効な UTF-8）

**`impl str`**

- `pub fn encode_utf16['a](&'a self) -> EncodeUtf16['a]` — UTF-16 の符号単位の反復子（基本多言語面の外の文字はサロゲートの組になる）
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn as_bytes(&self) -> &[]u8`
- `pub fn as_ptr(&self) -> *const u8`
- `pub unsafe fn as_bytes_mut(&mut self) -> &mut []u8` — 書き換えられるバイト列として見る。書いた後も有効な UTF-8 でなければならない（呼ぶ側の責任なので unsafe）
- `pub fn as_mut_ptr(&mut self) -> *mut u8`
- `pub fn make_ascii_uppercase(&mut self)` — ASCII の小文字をその場で大文字にする（ASCII 以外の文字はそのまま）
- `pub fn make_ascii_lowercase(&mut self)` — ASCII の大文字をその場で小文字にする（ASCII 以外の文字はそのまま）
- `pub fn to_string(&self) -> String`
- `pub fn chars(&self) -> Chars`
- `pub fn escape_debug['a](&'a self) -> EscapeDebug['a]` — 各文字を `char.escape_debug` の形にした文字の反復子（結合文字は先頭の 1 文字だけエスケープする。§13.5a）
- `pub fn escape_default['a](&'a self) -> EscapeDefault['a]` — 各文字を `char.escape_default` の形にした文字の反復子（§13.5a）
- `pub fn escape_unicode['a](&'a self) -> EscapeUnicode['a]` — 各文字を `char.escape_unicode` の形にした文字の反復子（§13.5a）
- `pub fn bytes['a](&'a self) -> Bytes['a]` — 各バイトを `u8` の値で返す反復子（§13.5）
- `pub fn starts_with[P: Pattern](&self, mut p: P) -> bool` — パターン p（`&str`・`char`・`FnMut(char) -> bool` など）で始まるか
- `pub fn ends_with[P: Pattern](&self, mut p: P) -> bool` — パターン p で終わるか
- `pub fn find[P: Pattern](&self, mut p: P) -> Option[usize]` — パターン p に最初に一致する位置（バイト）
- `pub fn rfind[P: Pattern](&self, mut p: P) -> Option[usize]` — パターン p に最後に一致する位置（バイト）
- `pub fn contains[P: Pattern](&self, p: P) -> bool`
- `pub fn replace[P: Pattern](&self, p: P, to: &str) -> String` — p に一致する部分をすべて to に置き換えた新しい文字列
- `pub fn replacen[P: Pattern](&self, p: P, to: &str, n: usize) -> String` — p に一致する部分を先頭から n 個まで to に置き換えた新しい文字列
- `pub fn strip_prefix['a, P: Pattern](&'a self, mut p: P) -> Option[&'a str]` — 先頭が p に一致すれば、それを取り除いた残り
- `pub fn strip_suffix['a, P: Pattern](&'a self, mut p: P) -> Option[&'a str]` — 末尾が p に一致すれば、それを取り除いた残り
- `pub fn trim_matches['a, P: Pattern](&'a self, mut p: P) -> &'a str` — 先頭と末尾から p に一致する部分をくり返し取り除く
- `pub fn trim_start_matches['a, P: Pattern](&'a self, mut p: P) -> &'a str` — 先頭から p に一致する部分をくり返し取り除く
- `pub fn trim_end_matches['a, P: Pattern](&'a self, mut p: P) -> &'a str` — 末尾から p に一致する部分をくり返し取り除く
- `pub fn split_once['a, P: Pattern](&'a self, mut p: P) -> Option[(&'a str, &'a str)]` — 最初に p に一致した位置で2つに分ける（一致した部分は含めない）
- `pub fn rsplit_once['a, P: Pattern](&'a self, mut p: P) -> Option[(&'a str, &'a str)]` — 最後に p に一致した位置で2つに分ける（一致した部分は含めない）
- `@track_caller pub fn split_at['a](&'a self, mid: usize) -> (&'a str, &'a str)` — バイト位置 mid で2つに分ける（§13.5）。mid が長さを超えるか、文字の境界でなければパニック
- `pub fn split_at_checked['a](&'a self, mid: usize) -> Option[(&'a str, &'a str)]` — バイト位置 mid で2つに分ける。mid が長さを超えるか、文字の境界でなければ None
- `pub fn is_char_boundary(&self, i: usize) -> bool` — 位置 i（バイト）が文字の境界か（0 と長さも境界）
- `pub fn is_ascii(&self) -> bool` — すべての文字が ASCII か
- `pub fn eq_ignore_ascii_case(&self, other: &str) -> bool` — ASCII の大文字・小文字を区別せずに等しいか
- `pub fn to_ascii_uppercase(&self) -> String` — ASCII の小文字を大文字にした新しい文字列（ASCII 以外はそのまま）
- `pub fn to_ascii_lowercase(&self) -> String` — ASCII の大文字を小文字にした新しい文字列（ASCII 以外はそのまま）
- `pub fn char_indices['a](&'a self) -> CharIndices['a]` — 文字とその位置（バイト）の組を先頭から返す反復子（末尾からも）
- `pub fn split_whitespace['a](&'a self) -> SplitWhitespace['a]` — 空白（Unicode の White_Space。全角空白を含む）で区切った空でない部分を返す反復子（末尾からも）
- `pub fn matches['a, P: Pattern](&'a self, p: P) -> Matches['a, P]` — p に一致する部分を先頭から返す反復子
- `pub fn match_indices['a, P: Pattern](&'a self, p: P) -> MatchIndices['a, P]` — p に一致する部分とその位置（バイト）を先頭から返す反復子
- `pub fn char_count(&self) -> usize` — 文字数
- `pub fn slice(&self, start: usize, end: usize) -> &str` — バイト位置で部分文字列を取り出す。文字の境界でなければパニック
- `pub fn trim(&self) -> &str` — 前後の空白（Unicode の White_Space）を取り除く
- `pub fn trim_start(&self) -> &str` — 先頭の空白（Unicode の White_Space）を取り除く
- `pub fn trim_end(&self) -> &str` — 末尾の空白（Unicode の White_Space）を取り除く
- `pub fn split['a, P: Pattern](&'a self, p: P) -> Split['a, P]` — p に一致する部分で区切った部分を先頭から返す反復子（区切りが続けば空の部分を返す）
- `pub fn split_inclusive['a, P: Pattern](&'a self, p: P) -> Split['a, P]` — split と同じだが、区切りを各部分の末尾に含める（末尾が空の部分は返さない）
- `pub fn get[R: std.ops.RangeBounds[usize]](&self, r: R) -> Option[&str]` — バイト位置の範囲 r の部分。範囲外か文字の境界でなければ None
- `pub fn split_terminator['a, P: Pattern](&'a self, p: P) -> Split['a, P]` — split と同じだが、末尾が空の部分なら返さない（区切りを終端記号として扱う）
- `pub fn rsplit['a, P: Pattern](&'a self, p: P) -> RSplit['a, P]` — p に一致する部分で区切った部分を末尾から返す反復子
- `pub fn splitn['a, P: Pattern](&'a self, n: usize, p: P) -> SplitN['a, P]` — 先頭から最大 n 個に区切る（最後の部分には残りをすべて含める）
- `pub fn rsplitn['a, P: Pattern](&'a self, n: usize, p: P) -> RSplitN['a, P]` — 末尾から最大 n 個に区切る（最後の部分には残りをすべて含める）
- `pub fn lines['a](&'a self) -> Lines['a]` — 行（`\n` で区切り、末尾の `\r` を取り除く）を返す反復子。最後が改行で終われば空の行は返さない
- `pub fn parse[F: FromStr](&self) -> Result[F, F.Err]`
- `pub fn repeat(&self, n: usize) -> String`
- `pub fn to_uppercase(&self) -> String` — 大文字にした新しい文字列（Unicode の対応。`ß` → `SS` のように長さが変わることがある）
- `pub fn to_lowercase(&self) -> String` — 小文字にした新しい文字列（Unicode の対応）。語末の `Σ` は `ς` にする

**`impl std.ops.Index[std.ops.Range[usize]] for str`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.Range[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeFrom[usize]] for str`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeFrom[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeTo[usize]] for str`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeTo[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeInclusive[usize]] for str`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeInclusive[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeToInclusive[usize]] for str`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeToInclusive[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeFull] for str`**

- `type Output = str`
- `fn index(&self, _r: std.ops.RangeFull) -> &str`

**`impl std.ops.IndexMut[std.ops.Range[usize]] for str`**

- `fn index_mut(&mut self, r: std.ops.Range[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeFrom[usize]] for str`**

- `fn index_mut(&mut self, r: std.ops.RangeFrom[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeTo[usize]] for str`**

- `fn index_mut(&mut self, r: std.ops.RangeTo[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeInclusive[usize]] for str`**

- `fn index_mut(&mut self, r: std.ops.RangeInclusive[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeToInclusive[usize]] for str`**

- `fn index_mut(&mut self, r: std.ops.RangeToInclusive[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeFull] for str`**

- `fn index_mut(&mut self, _r: std.ops.RangeFull) -> &mut str`

**`impl std.cmp.Eq for str`**

- `fn eq(&self, other: &str) -> bool`

**`impl std.cmp.Ord for str`**

- `fn cmp(&self, other: &str) -> std.cmp.Ordering`

```tsurugi
@derive(Clone)
pub struct Bytes['a]
```
`str.bytes` の反復子：各バイトを `u8` の値で返す（前後どちらからも取り出せ、残りの数がわかる）

**`impl['a] std.iter.Iterator for Bytes['a]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = u8`
- `fn next(&mut self) -> Option[u8]`

**`impl['a] std.iter.DoubleEndedIterator for Bytes['a]`**

- `fn next_back(&mut self) -> Option[u8]`

**`impl['a] std.iter.ExactSizeIterator for Bytes['a]`**

- `fn len(&self) -> usize`

```tsurugi
@derive(Clone)
pub struct Chars['a]
```

**`impl['a] Chars['a]`**

- `pub fn as_str(&self) -> &'a str` — まだ返していない文字の部分の文字列（元の文字列を借りる。§13.5）

**`impl['a] std.iter.Iterator for Chars['a]`**

- `type Item = char`
- `fn size_hint(&self) -> (usize, Option[usize])` — 1 文字は 1〜4 バイト
- `fn next(&mut self) -> Option[char]`

**`impl['a] std.iter.DoubleEndedIterator for Chars['a]`**

- `fn next_back(&mut self) -> Option[char]`

```tsurugi
pub trait Pattern
```
文字列の中を探すパターン。`&str`（部分文字列）・`char`（1文字）・`FnMut(char) -> bool`（条件を満たす1文字）・ `[N]char`・`&[N]char`・`&[]char`（どれかの文字）・`&String`・`&&str` が実装する。空の文字列は、すべての文字の境界に長さ 0 で一致する

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]` — s のバイト位置 from（文字の境界）以降で最初に一致する範囲 (始まり, 終わり)
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]` — s の中で、終わりがバイト位置 to（文字の境界）以下の、最後に一致する範囲
- `fn prefix_len(&mut self, s: &str) -> Option[usize]` — s の先頭が一致すれば、一致した長さ（バイト）
- `fn suffix_len(&mut self, s: &str) -> Option[usize]` — s の末尾が一致すれば、一致した長さ（バイト）

**`impl['b] Pattern for &'b str`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl['b] Pattern for &'b String`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl['b, 'c] Pattern for &'b &'c str`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl Pattern for char`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl[F: FnMut(char) -> bool] Pattern for F`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl[comptime N: usize] Pattern for [N]char`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl['b, comptime N: usize] Pattern for &'b [N]char`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

**`impl['b] Pattern for &'b []char`**

- `fn find_in(&mut self, s: &str, from: usize) -> Option[(usize, usize)]`
- `fn rfind_in(&mut self, s: &str, to: usize) -> Option[(usize, usize)]`
- `fn prefix_len(&mut self, s: &str) -> Option[usize]`
- `fn suffix_len(&mut self, s: &str) -> Option[usize]`

```tsurugi
pub struct Split['a, P]
```
`split`・`split_terminator` の反復子。pos は今の部分の始まり、search は次に探し始める位置

**`impl['a, P: Pattern] Split['a, P]`**

- `fn remainder(&mut self) -> Option[&'a str]` — まだ返していない残り全体を返して終わる

**`impl['a, P: Pattern] std.iter.Iterator for Split['a, P]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

```tsurugi
pub struct RSplit['a, P]
```
`rsplit` の反復子。end は今の部分の終わり、search は次に探す範囲の終わり（None なら探し終えた）

**`impl['a, P: Pattern] RSplit['a, P]`**

- `fn remainder(&mut self) -> Option[&'a str]`

**`impl['a, P: Pattern] std.iter.Iterator for RSplit['a, P]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

```tsurugi
pub struct SplitN['a, P]
```
`splitn` の反復子

**`impl['a, P: Pattern] std.iter.Iterator for SplitN['a, P]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

```tsurugi
pub struct RSplitN['a, P]
```
`rsplitn` の反復子

**`impl['a, P: Pattern] std.iter.Iterator for RSplitN['a, P]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

```tsurugi
pub struct Lines['a]
```
`lines` の反復子

**`impl['a] std.iter.Iterator for Lines['a]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

```tsurugi
@derive(Clone)
pub struct CharIndices['a]
```
`char_indices` の反復子

**`impl['a] CharIndices['a]`**

- `pub fn as_str(&self) -> &'a str` — まだ返していない文字の部分の文字列（§13.5）
- `pub fn offset(&self) -> usize` — 前から次に返す文字のバイト位置（前から使い切っていれば元の文字列の長さ）

**`impl['a] std.iter.Iterator for CharIndices['a]`**

- `type Item = (usize, char)`
- `fn next(&mut self) -> Option[(usize, char)]`

**`impl['a] std.iter.DoubleEndedIterator for CharIndices['a]`**

- `fn next_back(&mut self) -> Option[(usize, char)]`

```tsurugi
@derive(Clone)
pub struct SplitWhitespace['a]
```
`split_whitespace` の反復子。まだ調べていないバイトは i..end

**`impl['a] std.iter.Iterator for SplitWhitespace['a]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

**`impl['a] std.iter.DoubleEndedIterator for SplitWhitespace['a]`**

- `fn next_back(&mut self) -> Option[&'a str]`

```tsurugi
pub struct MatchIndices['a, P]
```
`match_indices` の反復子

**`impl['a, P: Pattern] std.iter.Iterator for MatchIndices['a, P]`**

- `type Item = (usize, &'a str)`
- `fn next(&mut self) -> Option[(usize, &'a str)]`

```tsurugi
pub struct Matches['a, P]
```
`matches` の反復子

**`impl['a, P: Pattern] std.iter.Iterator for Matches['a, P]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`

```tsurugi
pub trait FromStr
```
文字列からの変換（str.parse で使う）

- `type Err`
- `fn from_str(s: &str) -> Result[Self, Self.Err]`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum ParseIntError
```

**`impl std.fmt.Display for ParseIntError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum ParseFloatError
```
浮動小数点数の解析の誤り（§13.5）

**`impl std.fmt.Display for ParseFloatError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct ParseBoolError
```
`bool` の解析の誤り：`true`・`false` 以外の文字列

**`impl std.fmt.Display for ParseBoolError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum ParseCharError
```
`char` の解析の誤り

**`impl std.fmt.Display for ParseCharError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn check_float_syntax(s: &str) -> Result[(), ParseFloatError]
```
浮動小数点数の構文を検査する：[+-] 数字列 [. 数字列] [(e|E) [+-] 数字列]（小数点の前後のどちらかに数字が要る）、 または大文字・小文字を区別しない inf・infinity・nan（符号を付けてよい）

**`impl FromStr for f64`**

- `type Err = ParseFloatError`
- `fn from_str(s: &str) -> Result[f64, ParseFloatError]`

**`impl FromStr for f32`**

- `type Err = ParseFloatError`
- `fn from_str(s: &str) -> Result[f32, ParseFloatError]`

**`impl FromStr for bool`**

- `type Err = ParseBoolError`
- `fn from_str(s: &str) -> Result[bool, ParseBoolError]`

**`impl FromStr for char`**

- `type Err = ParseCharError`
- `fn from_str(s: &str) -> Result[char, ParseCharError]`

```tsurugi
pub fn parse_radix(s: &str, radix: u32, signed: bool, max_pos: u128, max_neg: u128) -> Result[(bool, u128), ParseIntError]
```
radix 進（2〜36）の整数を解析する。符号と絶対値を返す。絶対値の上限は正なら max_pos、負なら max_neg。 signed でなければ `-` は不正な数字

```tsurugi
pub fn parse_i128(s: &str, min: i128, max: i128) -> Result[i128, ParseIntError]
```
10進の整数を解析する。範囲は [min, max]（min が負でなければ `-` は不正な数字）

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Utf8Error
```
不正な UTF-8 のバイト列を検出した位置

**`impl std.fmt.Display for Utf8Error`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn utf8_error_pos(b: &[]u8) -> Option[usize]
```
バイト列が有効な UTF-8 なら最初の不正な位置を、有効なら None を返す

```tsurugi
pub fn from_utf8_mut(b: &mut []u8) -> Result[&mut str, Utf8Error]
```
書き換えられるバイト列を検査して &mut str にする

```tsurugi
pub fn from_utf8(b: &[]u8) -> Result[&str, Utf8Error]
```
バイト列を検査して &str にする

```tsurugi
@derive(Clone)
pub struct EscapeDebug['a]
```
`str.escape_debug()` の反復子（`Display` で書ける）

**`impl['a] Iterator for EscapeDebug['a]`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`

**`impl['a] std.fmt.Display for EscapeDebug['a]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Clone)
pub struct EscapeDefault['a]
```
`str.escape_default()` の反復子（`Display` で書ける）

**`impl['a] Iterator for EscapeDefault['a]`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`

**`impl['a] std.fmt.Display for EscapeDefault['a]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Clone)
pub struct EscapeUnicode['a]
```
`str.escape_unicode()` の反復子（`Display` で書ける）

**`impl['a] Iterator for EscapeUnicode['a]`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`

**`impl['a] std.fmt.Display for EscapeUnicode['a]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct EncodeUtf16['a]
```
`str.encode_utf16` の反復子

**`impl['a] Iterator for EncodeUtf16['a]`**

- `type Item = u16`
- `fn next(&mut self) -> Option[u16]`

## `std.string`

所有する文字列（UTF-8）

```tsurugi
pub struct String
```

**`impl String`**

- `pub fn new() -> String`
- `pub fn with_capacity(n: usize) -> String`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn as_str(&self) -> &str`
- `pub fn as_mut_str(&mut self) -> &mut str` — 書き換えられる &mut str として見る（`s.as_mut_str().make_ascii_uppercase()`）
- `pub fn as_bytes(&self) -> &[]u8`
- `pub fn push_str(&mut self, s: &str)`
- `pub fn push(&mut self, c: char)`
- `pub fn clear(&mut self)`
- `pub fn truncate(&mut self, n: usize)` — 長さを n バイトに縮める。n が文字の境界でなければパニック
- `pub fn split_off(&mut self, at: usize) -> String` — at バイト目以降を切り離して返す。at が文字の境界でなければパニック
- `@track_caller pub fn drain[R: std.ops.RangeBounds[usize]](&mut self, r: R) -> Drain` — 範囲 r（バイト位置）を取り除き、その文字の反復子を返す。範囲は反復子を使い切らなくても、ここで取り除かれる。 範囲が長さを超える・文字の境界でなければパニック
- `@track_caller pub fn replace_range[R: std.ops.RangeBounds[usize]](&mut self, r: R, s: &str)` — 範囲 r（バイト位置）を s で置き換える。範囲が長さを超える・文字の境界でなければパニック
- `@track_caller pub fn extend_from_within[R: std.ops.RangeBounds[usize]](&mut self, r: R)` — 範囲 r（バイト位置）の写しを後ろに足す。範囲が長さを超える・文字の境界でなければパニック
- `@track_caller fn byte_range[R: std.ops.RangeBounds[usize]](&self, r: &R, what: &str) -> (usize, usize)`
- `pub fn from_utf16(v: &[]u16) -> Result[String, FromUtf16Error]` — UTF-16 の符号単位の並びから作る。対になっていないサロゲートがあれば Err
- `pub fn from_utf16_lossy(v: &[]u16) -> String` — UTF-16 の符号単位の並びから作る。対になっていないサロゲートは置き換え文字（U+FFFD）にする
- `pub fn into_bytes(self) -> Vec[u8]`
- `pub unsafe fn from_utf8_unchecked(v: Vec[u8]) -> String` — UTF-8 の検査をせずにバイト列から作る。  # Safety v は正しい UTF-8 であること
- `pub fn shrink_to_fit(&mut self)` — 容量を長さまで縮める
- `pub fn into_boxed_str(self) -> Box[str]` — 容量を長さに縮めて `Box[str]` にする
- `pub fn leak['a](self) -> &'a mut str` — 領域を解放せずに手放し、文字列への可変参照を返す
- `pub fn capacity(&self) -> usize`
- `pub fn reserve(&mut self, additional: usize)`
- `pub fn pop(&mut self) -> Option[char]` — 末尾の文字を取り除いて返す
- `@track_caller pub fn remove(&mut self, idx: usize) -> char` — バイト位置 idx の文字を取り除いて返す。idx が文字の境界でないか範囲外ならパニック
- `@track_caller pub fn insert(&mut self, idx: usize, c: char)` — バイト位置 idx に文字 c を挿入する。idx が文字の境界でないか長さを超えるとパニック
- `@track_caller pub fn insert_str(&mut self, idx: usize, s: &str)` — バイト位置 idx に文字列 s を挿入する。idx が文字の境界でないか長さを超えるとパニック
- `pub fn retain[F: FnMut(char) -> bool](&mut self, mut f: F)` — f が true を返す文字だけを残す
- `pub fn make_ascii_uppercase(&mut self)` — ASCII の小文字をその場で大文字にする
- `pub fn make_ascii_lowercase(&mut self)` — ASCII の大文字をその場で小文字にする
- `pub fn from_utf8(v: Vec[u8]) -> Result[String, std.str.Utf8Error]` — バイト列を検査して String にする
- `pub fn from_utf8_lossy(b: &[]u8) -> String` — 不正な部分を U+FFFD に置き換えて String にする

**`impl std.ops.Deref for String`**

- `type Target = str`
- `fn deref(&self) -> &str`

**`impl std.ops.DerefMut for String`**

- `fn deref_mut(&mut self) -> &mut str`

**`impl std.convert.From[char] for String`**

- `fn from(c: char) -> String`

**`impl['a] std.convert.From[&'a String] for String`**

- `fn from(s: &String) -> String`

**`impl['a] std.convert.From[&'a mut str] for String`**

- `fn from(s: &mut str) -> String`

**`impl std.convert.From[String] for Vec[u8]`**

- `fn from(s: String) -> Vec[u8]`

**`impl['a] std.convert.From[&'a str] for Vec[u8]`**

- `fn from(s: &str) -> Vec[u8]`

**`impl['a] std.convert.From[&'a str] for String`**

- `fn from(s: &str) -> String`

**`impl std.iter.FromIterator[char] for String`**

- `fn from_iter[I: std.iter.IntoIterator[Item = char]](items: I) -> String`

**`impl['a] std.iter.FromIterator[&'a char] for String`**

- `fn from_iter[I: std.iter.IntoIterator[Item = &'a char]](items: I) -> String`

**`impl['a] std.iter.FromIterator[&'a str] for String`**

- `fn from_iter[I: std.iter.IntoIterator[Item = &'a str]](items: I) -> String`

**`impl std.iter.FromIterator[String] for String`**

- `fn from_iter[I: std.iter.IntoIterator[Item = String]](items: I) -> String`

**`impl['a] std.ops.Add[&'a str] for String`**

- `type Output = String`
- `fn add(mut self, rhs: &'a str) -> String`

**`impl['a] std.ops.AddAssign[&'a str] for String`**

- `fn add_assign(&mut self, rhs: &'a str)`

**`impl std.ops.Index[std.ops.Range[usize]] for String`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.Range[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeFrom[usize]] for String`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeFrom[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeTo[usize]] for String`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeTo[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeInclusive[usize]] for String`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeInclusive[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeToInclusive[usize]] for String`**

- `type Output = str`
- `@track_caller fn index(&self, r: std.ops.RangeToInclusive[usize]) -> &str`

**`impl std.ops.Index[std.ops.RangeFull] for String`**

- `type Output = str`
- `fn index(&self, r: std.ops.RangeFull) -> &str`

**`impl std.ops.IndexMut[std.ops.Range[usize]] for String`**

- `fn index_mut(&mut self, r: std.ops.Range[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeFrom[usize]] for String`**

- `fn index_mut(&mut self, r: std.ops.RangeFrom[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeTo[usize]] for String`**

- `fn index_mut(&mut self, r: std.ops.RangeTo[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeInclusive[usize]] for String`**

- `fn index_mut(&mut self, r: std.ops.RangeInclusive[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeToInclusive[usize]] for String`**

- `fn index_mut(&mut self, r: std.ops.RangeToInclusive[usize]) -> &mut str`

**`impl std.ops.IndexMut[std.ops.RangeFull] for String`**

- `fn index_mut(&mut self, r: std.ops.RangeFull) -> &mut str`

**`impl std.clone.Clone for String`**

- `fn clone(&self) -> String`

**`impl std.cmp.Eq for String`**

- `fn eq(&self, other: &String) -> bool`

**`impl std.cmp.Ord for String`**

- `fn cmp(&self, other: &String) -> std.cmp.Ordering`

**`impl std.fmt.Display for String`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for String`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.default.Default for String`**

- `fn default() -> String`

```tsurugi
@derive(Debug, Clone, Eq)
pub struct FromUtf16Error
```
`String.from_utf16` の誤り：対になっていないサロゲートがあった

**`impl std.fmt.Display for FromUtf16Error`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Drain
```
`String.drain` の反復子：取り除いた範囲の文字を前からも後ろからも返す

**`impl Drain`**

- `pub fn as_str(&self) -> &str` — まだ返していない部分

**`impl Iterator for Drain`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`

**`impl DoubleEndedIterator for Drain`**

- `fn next_back(&mut self) -> Option[char]`

## `std.vec`

可変長配列（ヒープ確保）

```tsurugi
pub struct Vec[T]
```

**`impl[T] Vec[T]`**

- `pub fn new() -> Vec[T]`
- `pub fn with_capacity(n: usize) -> Vec[T]`
- `pub fn len(&self) -> usize`
- `pub fn capacity(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn as_ptr(&self) -> *const T`
- `pub fn as_mut_ptr(&mut self) -> *mut T`
- `pub unsafe fn set_len(&mut self, n: usize)` — 長さを n にする（要素を drop も初期化もしない）。n は容量以下で、先頭の n 個は初期化済みでなければならない
- `pub unsafe fn from_raw_parts(p: *mut T, len: usize, cap: usize) -> Vec[T]` — 先頭・長さ・容量から Vec を作り直す。  # Safety p は（容量が 0 でなければ）Vec と同じ確保の仕方で cap 個分確保した領域で、先頭の len 個が初期化済みであること
- `pub fn shrink_to_fit(&mut self)` — 容量を長さまで縮める
- `pub fn into_boxed_slice(mut self) -> Box[[]T]` — 容量を長さに縮めて `Box[[]T]` にする（§13.6）
- `pub fn leak['a](self) -> &'a mut []T` — 領域を解放せずに手放し、要素への可変参照を返す（プログラムの終わりまで生きる値に使う）
- `pub fn reserve(&mut self, additional: usize)`
- `pub fn push(&mut self, value: T)`
- `pub fn pop(&mut self) -> Option[T]`
- `pub fn as_slice(&self) -> &[]T`
- `pub fn as_mut_slice(&mut self) -> &mut []T`
- `pub fn get[I: std.slice.SliceIndex[T]](&self, i: I) -> Option[&I.Output]` — 添字 i の要素（i が usize）または範囲 i の部分スライス（i が範囲）。範囲外なら None（§13.5d）
- `pub fn first(&self) -> Option[&T]`
- `pub fn last(&self) -> Option[&T]`
- `pub fn clear(&mut self)`
- `@track_caller pub fn insert(&mut self, index: usize, value: T)`
- `@track_caller pub fn remove(&mut self, index: usize) -> T`
- `pub fn swap(&mut self, a: usize, b: usize)`
- `pub fn reverse(&mut self)`
- `pub fn truncate(&mut self, n: usize)`
- `pub fn iter(&self) -> std.slice.Iter[T]`
- `pub fn iter_mut['a](&'a mut self) -> std.slice.IterMut['a, T]`
- `pub fn get_mut[I: std.slice.SliceIndex[T]](&mut self, i: I) -> Option[&mut I.Output]` — get の可変版
- `pub fn last_mut(&mut self) -> Option[&mut T]`
- `pub fn append(&mut self, other: &mut Vec[T])` — other の要素をすべて末尾へ移す（other は空になる）
- `@track_caller pub fn split_off(&mut self, at: usize) -> Vec[T]` — 添字 at 以降の要素を新しい Vec として切り離す
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where Vec[T]: std.iter.Extend[A]` — 反復子の要素をすべて末尾に追加する（`items: IntoIterator[Item = T]`。`Vec`・範囲・反復子など）。 `T: Copy` なら `&T` の反復子も渡せる（`v.extend(w.iter())`。§13.6）
- `@track_caller pub fn drain['a, R: std.ops.RangeBounds[usize]](&'a mut self, r: R) -> Drain['a, T]` — 範囲 r（`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..`）の要素を取り除き、それを先頭から値で返す反復子にする。 反復子を最後まで使わなくても、手放した時点で範囲の要素はすべて取り除かれ（残りは drop する）、後ろの要素が前へ詰まる。 範囲が長さを超えるとパニック
- `pub fn drain_front(&mut self, n: usize)` — 先頭の n 個の要素を取り除く

**`impl[T] Vec[T]`**

- `pub fn retain[F: FnMut(&T) -> bool](&mut self, mut f: F)` — f が true を返す要素だけを残す（順序は保つ）
- `@track_caller pub fn extract_if['a, R: std.ops.RangeBounds[usize], F: FnMut(&mut T) -> bool](&'a mut self, r: R, f: F) -> ExtractIf['a, T, F]` — 範囲 r（`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..`）の要素のうち f が true を返すものを取り除いて 先頭から返す反復子。残す要素は順序を保って前へ詰める。f は要素を `&mut` で受け取るので、残す要素を 書き換えられる。反復子が進んだ分だけ調べ、途中で手放すとまだ調べていない要素は残る。範囲が長さを超えるとパニック
- `pub fn retain_mut[F: FnMut(&mut T) -> bool](&mut self, mut f: F)` — f が true を返す要素だけを残す（順序は保つ）。f は要素を `&mut` で受け取るので、残す要素を書き換えられる
- `@track_caller pub fn swap_remove(&mut self, index: usize) -> T` — 添字 index の要素を取り除いて返し、空いた位置へ末尾の要素を移す（O(1)、順序は保たない）。範囲外ならパニック
- `pub fn dedup_by[F: FnMut(&mut T, &mut T) -> bool](&mut self, mut same: F)` — 連続する要素のうち、same(今の要素, 直前に残した要素) が true を返すものを取り除く（最初の1つを残す）。 same は両方を `&mut` で受け取る
- `pub fn dedup_by_key[K: std.cmp.Eq, F: FnMut(&mut T) -> K](&mut self, mut key: F)` — 連続する要素のうち、key の値が等しいものを取り除く（最初の1つを残す）
- `pub fn resize_with[F: FnMut() -> T](&mut self, n: usize, mut f: F)` — 長さを n にする。短くするときは末尾を drop し、長くするときは f() の値を末尾に足す
- `@track_caller pub fn splice[R: std.ops.RangeBounds[usize], I: std.iter.IntoIterator[Item = T]](&mut self, r: R, replace_with: I) -> Splice[T]` — 範囲 r の要素を取り除いて replace_with の要素に置き換え、取り除いた要素を先頭から値で返す反復子 `Splice` にする。 置き換えは呼んだ時点で終わり、反復子は元の Vec を借りない。範囲が長さを超えるとパニック
- `pub fn sort_by[F: FnMut(&T, &T) -> std.cmp.Ordering](&mut self, cmp: F)` — 比較関数で並べ替える（安定）
- `pub fn sort_by_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&mut self, key: F)`
- `pub fn sort_by_cached_key[K: std.cmp.Ord, F: FnMut(&T) -> K](&mut self, key: F)`

**`impl[T: std.clone.Clone] Vec[T]`**

- `pub fn extend_from_slice(&mut self, s: &[]T)`
- `pub fn from_slice(s: &[]T) -> Vec[T]`
- `pub fn resize(&mut self, n: usize, value: T)` — 長さを n にする。短くするときは末尾を drop し、長くするときは value の複製を末尾に足す（最後の1つには value そのものを移す）
- `pub fn repeat_value(value: T, n: usize) -> Vec[T]`
- `fn fill_to(&mut self, n: usize, value: T)` — 長さ len から n（len < n <= cap）までを value の複製で埋める（最後の1つには value そのものを移す）。 要素ごとの容量の確認をしないので、Copy の型は LLVM が memset・ループのベクトル化にまとめる

**`impl[T: std.cmp.Eq] Vec[T]`**

- `pub fn contains(&self, x: &T) -> bool`
- `pub fn dedup(&mut self)` — 連続する等しい要素を1つにまとめる（最初の1つを残す）

**`impl[T: std.cmp.Ord] Vec[T]`**

- `pub fn sort(&mut self)`

**`impl[T] std.ops.Drop for Vec[T]`**

- `fn drop(&mut self)`

**`impl[T] std.ops.Deref for Vec[T]`**

- `type Target = []T`
- `fn deref(&self) -> &[]T`

**`impl[T] std.ops.DerefMut for Vec[T]`**

- `fn deref_mut(&mut self) -> &mut []T`

**`impl[T] std.ops.Index[usize] for Vec[T]`**

- `type Output = T`
- `fn index(&self, i: usize) -> &T`

**`impl[T] std.ops.IndexMut[usize] for Vec[T]`**

- `fn index_mut(&mut self, i: usize) -> &mut T`

**`impl[T] std.ops.Index[std.ops.Range[usize]] for Vec[T]`**

- `type Output = []T`
- `fn index(&self, r: std.ops.Range[usize]) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.Range[usize]] for Vec[T]`**

- `fn index_mut(&mut self, r: std.ops.Range[usize]) -> &mut []T`

**`impl[T] std.ops.Index[std.ops.RangeInclusive[usize]] for Vec[T]`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeInclusive[usize]) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.RangeInclusive[usize]] for Vec[T]`**

- `fn index_mut(&mut self, r: std.ops.RangeInclusive[usize]) -> &mut []T`

**`impl[T] std.ops.Index[std.ops.RangeFrom[usize]] for Vec[T]`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeFrom[usize]) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.RangeFrom[usize]] for Vec[T]`**

- `fn index_mut(&mut self, r: std.ops.RangeFrom[usize]) -> &mut []T`

**`impl[T] std.ops.Index[std.ops.RangeTo[usize]] for Vec[T]`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeTo[usize]) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.RangeTo[usize]] for Vec[T]`**

- `fn index_mut(&mut self, r: std.ops.RangeTo[usize]) -> &mut []T`

**`impl[T] std.ops.Index[std.ops.RangeToInclusive[usize]] for Vec[T]`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeToInclusive[usize]) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.RangeToInclusive[usize]] for Vec[T]`**

- `fn index_mut(&mut self, r: std.ops.RangeToInclusive[usize]) -> &mut []T`

**`impl[T] std.ops.Index[std.ops.RangeFull] for Vec[T]`**

- `type Output = []T`
- `fn index(&self, r: std.ops.RangeFull) -> &[]T`

**`impl[T] std.ops.IndexMut[std.ops.RangeFull] for Vec[T]`**

- `fn index_mut(&mut self, r: std.ops.RangeFull) -> &mut []T`

**`impl[T: std.clone.Clone] std.clone.Clone for Vec[T]`**

- `fn clone(&self) -> Vec[T]`

**`impl[T: std.fmt.Debug] std.fmt.Debug for Vec[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.cmp.Ord] std.cmp.Ord for Vec[T]`**

- `fn cmp(&self, other: &Vec[T]) -> std.cmp.Ordering`

**`impl[T: std.cmp.Eq] std.cmp.Eq for Vec[T]`**

- `fn eq(&self, other: &Vec[T]) -> bool`

**`impl[T] std.default.Default for Vec[T]`**

- `fn default() -> Vec[T]`

```tsurugi
pub struct IntoIter[T]
```

**`impl[T] std.iter.IntoIterator for Vec[T]`**

- `type Item = T`
- `type IntoIter = IntoIter[T]`
- `fn into_iter(self) -> IntoIter[T]`

**`impl[T] std.iter.Iterator for IntoIter[T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.DoubleEndedIterator for IntoIter[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] std.ops.Drop for IntoIter[T]`**

- `fn drop(&mut self)`

**`impl['a, T] std.iter.IntoIterator for &'a mut Vec[T]`**

- `type Item = &'a mut T`
- `type IntoIter = std.slice.IterMut['a, T]`
- `fn into_iter(self) -> std.slice.IterMut['a, T]`

**`impl['a, T] std.iter.IntoIterator for &'a Vec[T]`**

- `type Item = &'a T`
- `type IntoIter = std.slice.Iter['a, T]`
- `fn into_iter(self) -> std.slice.Iter['a, T]`

```tsurugi
pub struct ExtractIf['a, T, F]
```
Vec.extract_if の反復子。idx が次に調べる添字、del がここまでに取り除いた個数で、 残す要素は del だけ前へ詰める。vec.len は手放すときに戻す

**`impl['a, T, F: FnMut(&mut T) -> bool] std.iter.Iterator for ExtractIf['a, T, F]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T, F] std.ops.Drop for ExtractIf['a, T, F]`**

- `fn drop(&mut self)`

```tsurugi
pub struct Drain['a, T]
```
Vec.drain の反復子。まだ返していない要素は idx..end、後ろに残す要素は tail..tail + tail_len。 手放すときに残りを drop し、後ろの要素を vec.len の位置へ詰める

**`impl['a, T] Drain['a, T]`**

- `pub fn len(&self) -> usize` — まだ返していない要素の数

**`impl['a, T] std.iter.Iterator for Drain['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T] std.iter.DoubleEndedIterator for Drain['a, T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl['a, T] std.ops.Drop for Drain['a, T]`**

- `fn drop(&mut self)`

```tsurugi
pub struct Splice[T]
```
Vec.splice が返す、取り除いた要素の反復子（先頭から値で返す。使い残しは手放すときに drop する）

**`impl[T] Splice[T]`**

- `pub fn len(&self) -> usize` — まだ返していない要素の数

**`impl[T] std.iter.Iterator for Splice[T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.DoubleEndedIterator for Splice[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] std.iter.ExactSizeIterator for IntoIter[T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for Drain['a, T]`**

- `fn len(&self) -> usize`

**`impl[T] std.iter.ExactSizeIterator for Splice[T]`**

- `fn len(&self) -> usize`

**`impl['a, T: Clone] std.convert.From[&'a []T] for Vec[T]`**

- `fn from(s: &[]T) -> Vec[T]`

**`impl['a, T: Clone] std.convert.From[&'a mut []T] for Vec[T]`**

- `fn from(s: &mut []T) -> Vec[T]`

**`impl['a, T: Clone, comptime N: usize] std.convert.From[&'a [N]T] for Vec[T]`**

- `fn from(s: &[N]T) -> Vec[T]`

## `std.boxed`

ヒープ上の単一の値

```tsurugi
pub struct Box[T]
```

**`impl[T] Box[T]`**

- `pub fn new(v: T) -> Box[T]`
- `pub fn into_raw(b: Box[T]) -> *mut T`
- `pub unsafe fn from_raw(p: *mut T) -> Box[T]` — Box.into_raw が返したポインタから Box を作り直す。  # Safety p は Box.into_raw の戻り値で、まだ Box に戻していないこと。
- `pub fn get(&self) -> &T`
- `pub fn get_mut(&mut self) -> &mut T`
- `pub fn set(&mut self, v: T)`
- `pub fn into_inner(self) -> T`

```tsurugi
pub unsafe fn box_free_moved[T](p: *mut T)
```
`Box[dyn FnOnce…]` の呼出し（§8.10.6）：値を取り出した後の領域だけを解放する。  # Safety p は Box.new が確保した領域で、値はすでに取り出してあること。

**`impl[T] std.ops.Deref for Box[T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl[T] std.ops.DerefMut for Box[T]`**

- `fn deref_mut(&mut self) -> &mut T`

**`impl[T] std.ops.Drop for Box[T]`**

- `fn drop(&mut self)`

**`impl[T: std.clone.Clone] std.clone.Clone for Box[T]`**

- `fn clone(&self) -> Box[T]`

**`impl[T: std.fmt.Debug] std.fmt.Debug for Box[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.fmt.Display] std.fmt.Display for Box[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.cmp.Eq] std.cmp.Eq for Box[T]`**

- `fn eq(&self, other: &Box[T]) -> bool`

**`impl[T] std.convert.From[T] for Box[T]`**

- `fn from(value: T) -> Box[T]`

**`impl[T: std.cmp.Ord] std.cmp.Ord for Box[T]`**

- `fn cmp(&self, other: &Box[T]) -> std.cmp.Ordering`

**`impl[T: std.hash.Hash] std.hash.Hash for Box[T]`**

- `fn hash(&self, h: &mut std.hash.Hasher)`

**`impl[T] Box[[]T]`**

- `pub fn into_vec(self) -> Vec[T]` — 領域をそのまま使って Vec にする（複写しない）

**`impl Box[str]`**

- `pub fn into_string(self) -> String` — 領域をそのまま使って String にする（複写しない）

**`impl[T] std.convert.From[Vec[T]] for Box[[]T]`**

- `fn from(v: Vec[T]) -> Box[[]T]`

**`impl['a, T: std.clone.Clone] std.convert.From[&'a []T] for Box[[]T]`**

- `fn from(s: &'a []T) -> Box[[]T]`

**`impl['a] std.convert.From[&'a str] for Box[str]`**

- `fn from(s: &'a str) -> Box[str]`

**`impl std.convert.From[String] for Box[str]`**

- `fn from(s: String) -> Box[str]`

**`impl[T] std.convert.From[Box[[]T]] for Vec[T]`**

- `fn from(b: Box[[]T]) -> Vec[T]`

**`impl std.convert.From[Box[str]] for String`**

- `fn from(b: Box[str]) -> String`

**`impl[T] std.iter.FromIterator[T] for Box[[]T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](it: I) -> Box[[]T]`

**`impl[T] std.convert.AsRef[T] for Box[T]`**

- `fn as_ref(&self) -> &T`

**`impl[T] std.convert.AsMut[T] for Box[T]`**

- `fn as_mut(&mut self) -> &mut T`

## `std.rc`

単一スレッド用の参照カウント（L-M-08、§7.11）  `Rc[T]` は強参照（中身を生かす）、`Weak[T]` は弱参照（中身を生かさない）。 強参照が0になると中身を drop し、強参照・弱参照がともに0になると領域を解放する。

```tsurugi
pub struct Rc[T]
```

```tsurugi
pub struct Weak[T]
```
中身を生かさない参照。`upgrade()` で、中身がまだ生きていれば `Rc` を得られる。 循環する構造（親子の相互参照など）で、片方向を Weak にするとリークを防げる

**`impl[T] Rc[T]`**

- `pub fn new(v: T) -> Rc[T]`
- `pub fn strong_count(this: &Rc[T]) -> usize`
- `pub fn weak_count(this: &Rc[T]) -> usize`
- `pub fn downgrade(this: &Rc[T]) -> Weak[T]` — 弱参照を作る
- `pub fn ptr_eq(a: &Rc[T], b: &Rc[T]) -> bool` — 2つの Rc が同じ領域を指すか
- `pub fn get_mut(this: &mut Rc[T]) -> Option[&mut T]` — 他に強参照も弱参照もなければ、中身への可変参照を返す
- `pub fn try_unwrap(this: Rc[T]) -> Result[T, Rc[T]]` — 強参照が this だけなら中身を取り出す。そうでなければ this をそのまま返す
- `pub fn make_mut(this: &mut Rc[T]) -> &mut T where T: std.clone.Clone` — 中身への可変参照を返す（書込み時の複製）。ほかに強参照があれば中身を複製した新しい領域に this を付け替え、 弱参照だけがあれば中身を新しい領域へ移して古い領域から切り離す（その弱参照の upgrade は以後 None）。 どちらもなければ複製せずにそのまま返す（§7.11）
- `pub fn unwrap_or_clone(this: Rc[T]) -> T where T: std.clone.Clone` — 強参照が this だけなら中身を取り出し、そうでなければ中身を複製して返す（this は drop する）
- `pub fn get(&self) -> &T`

**`impl[T] std.clone.Clone for Rc[T]`**

- `fn clone(&self) -> Rc[T]`

**`impl[T] std.ops.Deref for Rc[T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl[T] std.ops.Drop for Rc[T]`**

- `fn drop(&mut self)`

**`impl[T: std.fmt.Debug] std.fmt.Debug for Rc[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.fmt.Display] std.fmt.Display for Rc[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.cmp.Eq] std.cmp.Eq for Rc[T]`**

- `fn eq(&self, other: &Rc[T]) -> bool`

**`impl[T] Weak[T]`**

- `pub fn new() -> Weak[T]` — どの値も指さない弱参照（upgrade は常に None）
- `pub fn upgrade(&self) -> Option[Rc[T]]` — 中身がまだ生きていれば、強参照を作って返す
- `pub fn strong_count(&self) -> usize` — 中身を指す強参照の数
- `pub fn weak_count(&self) -> usize` — 弱参照の数（強参照がなければ 0）
- `pub fn ptr_eq(&self, other: &Weak[T]) -> bool` — 2つの Weak が同じ領域を指すか

**`impl[T] std.clone.Clone for Weak[T]`**

- `fn clone(&self) -> Weak[T]`

**`impl[T] std.default.Default for Weak[T]`**

- `fn default() -> Weak[T]`

**`impl[T] std.ops.Drop for Weak[T]`**

- `fn drop(&mut self)`

**`impl[T] std.fmt.Debug for Weak[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.cmp.Ord] std.cmp.Ord for Rc[T]`**

- `fn cmp(&self, other: &Rc[T]) -> std.cmp.Ordering`

**`impl[T: std.hash.Hash] std.hash.Hash for Rc[T]`**

- `fn hash(&self, h: &mut std.hash.Hasher)`

**`impl[T] std.convert.From[Vec[T]] for Rc[[]T]`**

- `fn from(v: Vec[T]) -> Rc[[]T]`

**`impl['a, T: std.clone.Clone] std.convert.From[&'a []T] for Rc[[]T]`**

- `fn from(s: &'a []T) -> Rc[[]T]`

**`impl[T] std.convert.From[Box[[]T]] for Rc[[]T]`**

- `fn from(b: Box[[]T]) -> Rc[[]T]`

**`impl['a] std.convert.From[&'a str] for Rc[str]`**

- `fn from(s: &'a str) -> Rc[str]`

**`impl std.convert.From[String] for Rc[str]`**

- `fn from(s: String) -> Rc[str]`

**`impl[T] std.iter.FromIterator[T] for Rc[[]T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](it: I) -> Rc[[]T]`

**`impl[T] std.convert.AsRef[T] for Rc[T]`**

- `fn as_ref(&self) -> &T`

## `std.cell`

内部可変性（§7.11）：共有参照 `&` を通して中身を変更できる入れ物  - `UnsafeCell[T]`：内部可変性の土台。中身への生ポインタを返すだけで、検査はしない - `Cell[T]`：値を丸ごと出し入れする（中身への参照は作らない）。検査の費用がない - `RefCell[T]`：借用規則（共有はいくつでも、可変は1つだけ）を実行時に検査する。違反はパニック

```tsurugi
pub struct UnsafeCell[T]
```
内部可変性の土台。`&UnsafeCell[T]` から中身への `*mut T` を得られる。 中身を変更するときに、同じ中身への別の参照が生きていないことは使う側が保証する。 型引数は不変（invariant）として借用検査される（`Cell[&'a T]` に短い参照を書き込めないように）

**`impl[T] UnsafeCell[T]`**

- `pub fn new(v: T) -> UnsafeCell[T]`
- `pub fn get(&self) -> *mut T` — 中身への生ポインタ。参照外しは unsafe
- `pub fn get_mut(&mut self) -> &mut T` — `&mut self` は一意なので、検査なしに可変参照を返せる
- `pub fn into_inner(self) -> T`

```tsurugi
pub struct Cell[T]
```
値を丸ごと出し入れする内部可変の入れ物。中身への参照を外に出さないので、常に安全に変更できる

**`impl[T] Cell[T]`**

- `pub fn new(v: T) -> Cell[T]`
- `pub fn set(&self, v: T)` — 中身を v に置き換える（元の値は drop する）
- `pub fn replace(&self, v: T) -> T` — 中身を v に置き換え、元の値を返す
- `pub fn swap(&self, other: &Cell[T])` — 2つの Cell の中身を入れ替える
- `pub fn get_mut(&mut self) -> &mut T`
- `pub fn into_inner(self) -> T`

**`impl[T: Copy] Cell[T]`**

- `pub fn get(&self) -> T` — 中身の複製を返す
- `pub fn update[F: FnOnce(T) -> T](&self, f: F) -> T` — 中身に f を適用した値を書き込み、新しい値を返す

**`impl[T: Default] Cell[T]`**

- `pub fn take(&self) -> T` — 中身を既定値に置き換え、元の値を返す

**`impl[T: Copy] Clone for Cell[T]`**

- `fn clone(&self) -> Cell[T]`

**`impl[T: Default] Default for Cell[T]`**

- `fn default() -> Cell[T]`

**`impl[T: Copy + Eq] Eq for Cell[T]`**

- `fn eq(&self, other: &Cell[T]) -> bool`

**`impl[T: Copy + std.fmt.Debug] std.fmt.Debug for Cell[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct RefCell[T]
```
借用規則を実行時に検査する内部可変の入れ物。 `borrow()` は共有の借用 `Ref`、`borrow_mut()` は可変の借用 `RefMut` を返し、それらが drop されると借用が終わる

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct BorrowError
```
`RefCell.try_borrow`・`try_borrow_mut` が失敗したときのエラー

**`impl std.fmt.Display for BorrowError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T] RefCell[T]`**

- `pub fn new(v: T) -> RefCell[T]`
- `@track_caller pub fn borrow['a](&'a self) -> Ref['a, T]` — 共有の借用。可変の借用中ならパニックする
- `@track_caller pub fn borrow_mut['a](&'a self) -> RefMut['a, T]` — 可変の借用。他に借用があればパニックする
- `pub fn try_borrow['a](&'a self) -> Result[Ref['a, T], BorrowError]`
- `pub fn try_borrow_mut['a](&'a self) -> Result[RefMut['a, T], BorrowError]`
- `@track_caller pub fn replace(&self, v: T) -> T` — 中身を v に置き換え、元の値を返す。借用中ならパニックする
- `@track_caller pub fn swap(&self, other: &RefCell[T])` — 2つの RefCell の中身を入れ替える。どちらかが借用中ならパニックする
- `pub fn get_mut(&mut self) -> &mut T` — `&mut self` は一意なので、検査なしに可変参照を返せる
- `pub fn into_inner(self) -> T`
- `pub fn is_borrowed(&self) -> bool` — 借用中かどうか（共有・可変のどちらか）

**`impl[T: Default] RefCell[T]`**

- `@track_caller pub fn take(&self) -> T`

**`impl[T: Clone] Clone for RefCell[T]`**

- `@track_caller fn clone(&self) -> RefCell[T]`

**`impl[T: Default] Default for RefCell[T]`**

- `fn default() -> RefCell[T]`

**`impl[T: Eq] Eq for RefCell[T]`**

- `@track_caller fn eq(&self, other: &RefCell[T]) -> bool`

**`impl[T: std.fmt.Debug] std.fmt.Debug for RefCell[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Ref['a, T]
```
`RefCell.borrow` が返す共有の借用。drop すると借用が終わる

**`impl['a, T] Ref['a, T]`**

- `pub fn clone(r: &Ref['a, T]) -> Ref['a, T]` — 同じ中身を指す共有の借用をもう1つ作る

**`impl['a, T] std.ops.Deref for Ref['a, T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl['a, T] Drop for Ref['a, T]`**

- `fn drop(&mut self)`

**`impl['a, T: std.fmt.Debug] std.fmt.Debug for Ref['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, T: std.fmt.Display] std.fmt.Display for Ref['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct RefMut['a, T]
```
`RefCell.borrow_mut` が返す可変の借用。drop すると借用が終わる

**`impl['a, T] std.ops.Deref for RefMut['a, T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl['a, T] std.ops.DerefMut for RefMut['a, T]`**

- `fn deref_mut(&mut self) -> &mut T`

**`impl['a, T] Drop for RefMut['a, T]`**

- `fn drop(&mut self)`

**`impl['a, T: std.fmt.Debug] std.fmt.Debug for RefMut['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, T: std.fmt.Display] std.fmt.Display for RefMut['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct OnceCell[T]
```
1回だけ書き込める入れ物（1つのスレッドの中で使う。スレッド間では `std.sync.OnceLock`）。 書き込んだ後は共有参照 `&T` で中身を読める

**`impl[T] OnceCell[T]`**

- `pub fn new() -> OnceCell[T]`
- `pub fn get(&self) -> Option[&T]` — 書き込まれていれば中身
- `pub fn get_mut(&mut self) -> Option[&mut T]`
- `pub fn set(&self, v: T) -> Result[(), T]` — 空なら v を書き込んで Ok、既に書き込まれていれば Err(v)
- `pub fn get_or_init[F: FnOnce() -> T](&self, f: F) -> &T` — 空なら f の結果を書き込み、中身を返す。f の中で同じセルを初期化するとパニックする
- `pub fn get_or_try_init[E, F: FnOnce() -> Result[T, E]](&self, f: F) -> Result[&T, E]` — 空なら f の結果が Ok のときだけ書き込む。Err ならそのまま返し、空のまま
- `pub fn into_inner(self) -> Option[T]`
- `pub fn take(&mut self) -> Option[T]` — 中身を取り出して空に戻す

**`impl[T] Default for OnceCell[T]`**

- `fn default() -> OnceCell[T]`

**`impl[T: Clone] Clone for OnceCell[T]`**

- `fn clone(&self) -> OnceCell[T]`

**`impl[T] From[T] for OnceCell[T]`**

- `fn from(v: T) -> OnceCell[T]`

**`impl[T: Eq] Eq for OnceCell[T]`**

- `fn eq(&self, other: &OnceCell[T]) -> bool`

**`impl[T: std.fmt.Debug] std.fmt.Debug for OnceCell[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct LazyCell[T, F = fn() -> T]
```
初めて使うときに f で値を作る入れ物（1つのスレッドの中で使う。スレッド間では `std.sync.LazyLock`）。 `Deref` で中身を読める

**`impl[T, F: FnOnce() -> T] LazyCell[T, F]`**

- `pub fn new(f: F) -> LazyCell[T, F]`
- `pub fn force(this: &LazyCell[T, F]) -> &T` — 値を作っていなければ作り、中身を返す
- `pub fn into_inner(this: LazyCell[T, F]) -> Result[T, F]` — 作った値を Ok で、まだ作っていなければ初期化の関数を Err で返す

**`impl[T, F: FnOnce() -> T] std.ops.Deref for LazyCell[T, F]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl[T: std.fmt.Debug, F] std.fmt.Debug for LazyCell[T, F]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

## `std.collections`

コレクション（§13.6）  - HashMap・HashSet：開番地法（線形探索）のハッシュ表 - VecDeque：環状バッファによる両端キュー - BTreeMap・BTreeSet：B 木による順序付きの表と集合

```tsurugi
pub struct HashMap[K: Hash + Eq, V]
```

**`impl[K: Hash + Eq, V] HashMap[K, V]`**

- `pub fn new() -> HashMap[K, V]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `fn index_of[Q: Hash](&self, k: &Q) -> usize`
- `fn grow(&mut self)` — 作り直す。要素が多ければ倍に広げ、そうでなければ同じ大きさで削除済みの印を取り除く
- `pub fn insert(&mut self, k: K, v: V) -> Option[V]` — 値を挿入する。既にあれば古い値を返す
- `pub fn get[Q: Hash + Eq](&self, k: &Q) -> Option[&V] where K: Borrow[Q]` — k と等しいキーの値。k はキーを借用した形でよい（`HashMap[String, V]` を `&str` で引く。§13.6.1）
- `pub fn get_mut[Q: Hash + Eq](&mut self, k: &Q) -> Option[&mut V] where K: Borrow[Q]`
- `pub fn contains_key[Q: Hash + Eq](&self, k: &Q) -> bool where K: Borrow[Q]`
- `fn slot_index[Q: Hash + Eq](&self, k: &Q) -> Option[usize] where K: Borrow[Q]` — キー k の枠の位置（なければ None）
- `@track_caller pub fn get_disjoint_mut['a, Q: Hash + Eq, comptime N: usize](&'a mut self, ks: [N]&Q) -> [N]Option[&'a mut V] where K: Borrow[Q]` — N 個のキーの値への可変参照を同時に得る（ないキーは None）。同じ要素を指すキーが 2 つあればパニック
- `pub fn remove[Q: Hash + Eq](&mut self, k: &Q) -> Option[V] where K: Borrow[Q]`
- `pub fn keys(&self) -> Keys[K, V]` — キーの参照を返す反復子（順序は定めない）。v1.124 から Vec を作らない反復子（`Keys`）を返す
- `pub fn entries(&self) -> Iter[K, V]` — (キー, 値) の参照を返す反復子。`iter()` と同じ（v1.124 から Vec を作らない）

**`impl[K: Hash + Eq, V] HashMap[K, V]`**

- `pub fn iter(&self) -> Iter[K, V]` — (キー, 値) の参照を返す反復子（順序は定めない）
- `pub fn values(&self) -> Values[K, V]` — 値の参照を返す反復子
- `pub fn iter_mut['a](&'a mut self) -> IterMut['a, K, V]` — (キー, 値の可変参照) を返す反復子。値だけを書き換えられる（順序は定めない）
- `pub fn values_mut['a](&'a mut self) -> ValuesMut['a, K, V]` — 値の可変参照を返す反復子
- `pub fn into_keys(self) -> IntoKeys[K, V]` — キーを値で返す反復子（表を消費する）
- `pub fn into_values(self) -> IntoValues[K, V]` — 値を値で返す反復子（表を消費する）
- `pub fn drain(&mut self) -> IntoIter[K, V]` — すべての要素を取り除き、(キー, 値) で返す反復子。反復子を最後まで使わなくても表は空になる
- `pub fn clear(&mut self)` — すべての要素を取り除く
- `pub fn extract_if['a, F: FnMut(&K, &mut V) -> bool](&'a mut self, f: F) -> ExtractIf['a, K, V, F]` — f が true を返す要素を取り除いて (キー, 値) で返す反復子。反復子が進んだ分だけ調べて取り除き、 途中で手放すと、まだ調べていない要素は残る（順序は定めない）
- `pub fn retain[F: FnMut(&K, &mut V) -> bool](&mut self, mut f: F)` — f が false を返す要素を取り除く
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where HashMap[K, V]: std.iter.Extend[A]` — 反復子の要素をすべて挿入する 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`m.extend(other.iter())`。§13.6）

**`impl[K: Hash + Eq, V] std.default.Default for HashMap[K, V]`**

- `fn default() -> HashMap[K, V]`

**`impl[K: Hash + Eq, V] HashMap[K, V]`**

- `fn find_slot(&self, k: &K) -> Option[usize]` — k のある枠の位置
- `fn insert_absent(&mut self, k: K, v: V) -> usize` — 入っていないと分かっているキーを挿入し、その枠の位置を返す
- `pub fn entry['a](&'a mut self, k: K) -> Entry['a, K, V]` — k の入口。あれば Entry.Occupied、なければ Entry.Vacant を返し、探索1回で調べて書き換えられる

```tsurugi
pub enum Entry['a, K: Hash + Eq, V]
```
HashMap.entry の結果：キーがあるか（Occupied）ないか（Vacant）

**`impl['a, K: Hash + Eq, V] Entry['a, K, V]`**

- `pub fn or_insert(self, v: V) -> &'a mut V` — あれば値への可変参照を、なければ v を挿入してその可変参照を返す
- `pub fn or_insert_with[F: FnOnce() -> V](self, f: F) -> &'a mut V` — なければ f() の値を挿入する（f はキーがないときだけ呼ばれる）
- `pub fn or_insert_with_key[F: FnOnce(&K) -> V](self, f: F) -> &'a mut V` — なければ f(&key) の値を挿入する
- `pub fn and_modify[F: FnOnce(&mut V)](self, f: F) -> Entry['a, K, V]` — あれば f で値を書き換える。Entry をそのまま返すので or_insert などを続けられる
- `pub fn key(&self) -> &K`

**`impl['a, K: Hash + Eq, V: std.default.Default] Entry['a, K, V]`**

- `pub fn or_default(self) -> &'a mut V` — なければ V.default() を挿入する

```tsurugi
pub struct OccupiedEntry['a, K: Hash + Eq, V]
```
キーがある入口。枠の位置を覚えている

**`impl['a, K: Hash + Eq, V] OccupiedEntry['a, K, V]`**

- `pub fn key(&self) -> &K`
- `pub fn get(&self) -> &V`
- `pub fn get_mut(&mut self) -> &mut V`
- `pub fn into_mut(self) -> &'a mut V` — 表を借りている間ずっと使える、値への可変参照にする
- `pub fn insert(&mut self, v: V) -> V` — 値を置き換えて古い値を返す
- `pub fn remove(self) -> V` — 取り除いて値を返す
- `pub fn remove_entry(self) -> (K, V)` — 取り除いてキーと値を返す

```tsurugi
pub struct VacantEntry['a, K: Hash + Eq, V]
```
キーがない入口。挿入するキーを持っている

**`impl['a, K: Hash + Eq, V] VacantEntry['a, K, V]`**

- `pub fn key(&self) -> &K`
- `pub fn into_key(self) -> K` — 挿入せずにキーを取り戻す
- `pub fn insert(self, v: V) -> &'a mut V` — v を挿入して、その可変参照を返す

**`impl[K: Hash + Eq, V] HashMap[K, V]`**

- `fn extract_next[F: FnMut(&K, &mut V) -> bool](&mut self, i: &mut usize, f: &mut F) -> Option[(K, V)]` — 枠 i から先で、f が true を返す最初の要素を取り除いて返す。調べ終えた位置を i に残す
- `fn extract_next_key[F: FnMut(&K) -> bool](&mut self, i: &mut usize, f: &mut F) -> Option[K]` — 枠 i から先で、f(キー) が true を返す最初の要素を取り除いてキーを返す

```tsurugi
pub struct ExtractIf['a, K: Hash + Eq, V, F]
```
HashMap.extract_if の反復子

**`impl['a, K: Hash + Eq, V, F: FnMut(&K, &mut V) -> bool] std.iter.Iterator for ExtractIf['a, K, V, F]`**

- `type Item = (K, V)`
- `fn next(&mut self) -> Option[(K, V)]`

```tsurugi
pub struct SetExtractIf['a, T: Hash + Eq, F]
```
HashSet.extract_if の反復子

**`impl['a, T: Hash + Eq, F: FnMut(&T) -> bool] std.iter.Iterator for SetExtractIf['a, T, F]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

```tsurugi
pub struct Iter['a, K, V]
```
HashMap の (キー, 値) の参照を返す反復子

**`impl['a, K, V] std.iter.Iterator for Iter['a, K, V]`**

- `type Item = (&'a K, &'a V)`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[(&'a K, &'a V)]`

**`impl['a, K, V] std.iter.ExactSizeIterator for Iter['a, K, V]`**

- `fn len(&self) -> usize`

**`impl['a, K, V] std.clone.Clone for Iter['a, K, V]`**

- `fn clone(&self) -> Iter['a, K, V]`

```tsurugi
pub struct Keys['a, K, V]
```
HashMap のキーの参照を返す反復子（`keys()`）

**`impl['a, K, V] std.iter.Iterator for Keys['a, K, V]`**

- `type Item = &'a K`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[&'a K]`

**`impl['a, K, V] std.iter.ExactSizeIterator for Keys['a, K, V]`**

- `fn len(&self) -> usize`

**`impl['a, K, V] std.clone.Clone for Keys['a, K, V]`**

- `fn clone(&self) -> Keys['a, K, V]`

```tsurugi
pub struct Values['a, K, V]
```
HashMap の値の参照を返す反復子

**`impl['a, K, V] std.iter.Iterator for Values['a, K, V]`**

- `type Item = &'a V`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[&'a V]`

**`impl['a, K, V] std.iter.ExactSizeIterator for Values['a, K, V]`**

- `fn len(&self) -> usize`

```tsurugi
pub struct IterMut['a, K, V]
```
HashMap の (キー, 値の可変参照) を返す反復子

**`impl['a, K, V] std.iter.Iterator for IterMut['a, K, V]`**

- `type Item = (&'a K, &'a mut V)`
- `fn next(&mut self) -> Option[(&'a K, &'a mut V)]`

```tsurugi
pub struct ValuesMut['a, K, V]
```
HashMap の値の可変参照を返す反復子

**`impl['a, K, V] std.iter.Iterator for ValuesMut['a, K, V]`**

- `type Item = &'a mut V`
- `fn next(&mut self) -> Option[&'a mut V]`

```tsurugi
pub struct IntoKeys[K, V]
```
HashMap のキーを値で返す反復子

**`impl[K, V] std.iter.Iterator for IntoKeys[K, V]`**

- `type Item = K`
- `fn next(&mut self) -> Option[K]`

```tsurugi
pub struct IntoValues[K, V]
```
HashMap の値を値で返す反復子

**`impl[K, V] std.iter.Iterator for IntoValues[K, V]`**

- `type Item = V`
- `fn next(&mut self) -> Option[V]`

```tsurugi
pub struct IntoIter[K, V]
```
HashMap の要素を値で返す反復子

**`impl[K, V] std.iter.Iterator for IntoIter[K, V]`**

- `type Item = (K, V)`
- `fn next(&mut self) -> Option[(K, V)]`

**`impl[K: Hash + Eq, V] std.iter.IntoIterator for HashMap[K, V]`**

- `type Item = (K, V)`
- `type IntoIter = IntoIter[K, V]`
- `fn into_iter(self) -> IntoIter[K, V]`

**`impl['a, K: Hash + Eq, V] std.iter.IntoIterator for &'a HashMap[K, V]`**

- `type Item = (&'a K, &'a V)`
- `type IntoIter = Iter['a, K, V]`
- `fn into_iter(self) -> Iter['a, K, V]`

**`impl['a, K: Hash + Eq, V] std.iter.IntoIterator for &'a mut HashMap[K, V]`**

- `type Item = (&'a K, &'a mut V)`
- `type IntoIter = IterMut['a, K, V]`
- `fn into_iter(self) -> IterMut['a, K, V]`

**`impl['b, K: Hash + Eq, Q: Hash + Eq, V] std.ops.Index[&'b Q] for HashMap[K, V] where K: Borrow[Q]`**

- `type Output = V`
- `fn index(&self, k: &'b Q) -> &V`

**`impl[K: Hash + Eq, V] std.convert.From[Vec[(K, V)]] for HashMap[K, V]`**

- `fn from(v: Vec[(K, V)]) -> HashMap[K, V]`

**`impl[K: Hash + Eq, V, comptime N: usize] std.convert.From[[N](K, V)] for HashMap[K, V]`**

- `fn from(a: [N](K, V)) -> HashMap[K, V]`

**`impl[K: Hash + Eq + std.clone.Clone, V: std.clone.Clone] std.clone.Clone for HashMap[K, V]`**

- `fn clone(&self) -> HashMap[K, V]`

**`impl[K: Hash + Eq, V: Eq] Eq for HashMap[K, V]`**

- `fn eq(&self, other: &HashMap[K, V]) -> bool`

**`impl[K: Hash + Eq + std.fmt.Debug, V: std.fmt.Debug] std.fmt.Debug for HashMap[K, V]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct HashSet[T: Hash + Eq]
```
重複のない値の集合。`T: Hash + Eq`。挿入・検索・削除は平均 O(1)、反復の順序は定めない

**`impl[T: Hash + Eq] HashSet[T]`**

- `pub fn new() -> HashSet[T]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn insert(&mut self, v: T) -> bool` — 値を加える。新しく加えたら true（既にあれば何もせず false）
- `pub fn contains[Q: Hash + Eq](&self, v: &Q) -> bool where T: Borrow[Q]`
- `pub fn remove[Q: Hash + Eq](&mut self, v: &Q) -> bool where T: Borrow[Q]` — 値を取り除く。あれば true
- `pub fn clear(&mut self)`
- `pub fn iter(&self) -> SetIter[T]`
- `pub fn retain[F: FnMut(&T) -> bool](&mut self, mut f: F)` — f が false を返す値を取り除く
- `pub fn extract_if['a, F: FnMut(&T) -> bool](&'a mut self, f: F) -> SetExtractIf['a, T, F]` — f が true を返す要素を取り除いて返す反復子。反復子が進んだ分だけ調べて取り除き、 途中で手放すと、まだ調べていない要素は残る（順序は定めない）
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where HashSet[T]: std.iter.Extend[A]` — 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`s.extend(v.iter())`。§13.6）
- `pub fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> HashSet[T]` — Vec などの反復できる値から作る
- `pub fn union['a](&'a self, other: &'a HashSet[T]) -> Union['a, T]` — self か other の少なくとも一方にある値（和集合）
- `pub fn intersection['a](&'a self, other: &'a HashSet[T]) -> Intersection['a, T]` — self と other の両方にある値（積集合）
- `pub fn difference['a](&'a self, other: &'a HashSet[T]) -> Difference['a, T]` — self にあって other にない値（差集合）
- `pub fn symmetric_difference['a](&'a self, other: &'a HashSet[T]) -> SymmetricDifference['a, T]` — 一方だけにある値（対称差）
- `pub fn is_subset(&self, other: &HashSet[T]) -> bool`
- `pub fn is_superset(&self, other: &HashSet[T]) -> bool`
- `pub fn is_disjoint(&self, other: &HashSet[T]) -> bool`

**`impl[T: Hash + Eq] std.default.Default for HashSet[T]`**

- `fn default() -> HashSet[T]`

**`impl[T: Hash + Eq] Eq for HashSet[T]`**

- `fn eq(&self, other: &HashSet[T]) -> bool`

**`impl[T: Hash + Eq + std.clone.Clone] std.clone.Clone for HashSet[T]`**

- `fn clone(&self) -> HashSet[T]`

**`impl[T: Hash + Eq + std.fmt.Debug] std.fmt.Debug for HashSet[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: Hash + Eq, comptime N: usize] std.convert.From[[N]T] for HashSet[T]`**

- `fn from(a: [N]T) -> HashSet[T]`

**`impl[T: Hash + Eq] std.convert.From[Vec[T]] for HashSet[T]`**

- `fn from(v: Vec[T]) -> HashSet[T]`

```tsurugi
pub struct SetIter['a, T]
```
HashSet の値の参照を返す反復子

**`impl['a, T] std.iter.Iterator for SetIter['a, T]`**

- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct SetIntoIter[T]
```
HashSet の値を値で返す反復子

**`impl[T] std.iter.Iterator for SetIntoIter[T]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T: Hash + Eq] std.iter.IntoIterator for HashSet[T]`**

- `type Item = T`
- `type IntoIter = SetIntoIter[T]`
- `fn into_iter(self) -> SetIntoIter[T]`

**`impl['a, T: Hash + Eq] std.iter.IntoIterator for &'a HashSet[T]`**

- `type Item = &'a T`
- `type IntoIter = SetIter['a, T]`
- `fn into_iter(self) -> SetIter['a, T]`

```tsurugi
pub struct Union['a, T: Hash + Eq]
```

**`impl['a, T: Hash + Eq] std.iter.Iterator for Union['a, T]`**

- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct Intersection['a, T: Hash + Eq]
```

**`impl['a, T: Hash + Eq] std.iter.Iterator for Intersection['a, T]`**

- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct Difference['a, T: Hash + Eq]
```

**`impl['a, T: Hash + Eq] std.iter.Iterator for Difference['a, T]`**

- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct SymmetricDifference['a, T: Hash + Eq]
```

**`impl['a, T: Hash + Eq] std.iter.Iterator for SymmetricDifference['a, T]`**

- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct VecDeque[T]
```
両端キュー（環状バッファ）。両端への追加・取り出しは償却 O(1)、添字アクセスは O(1)

**`impl[T] VecDeque[T]`**

- `pub fn new() -> VecDeque[T]`
- `pub fn with_capacity(n: usize) -> VecDeque[T]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn capacity(&self) -> usize`
- `fn phys(&self, i: usize) -> usize` — 論理的な位置 i（0 が先頭、i < cap）の物理位置
- `fn raw_slice(&self, a: usize, n: usize) -> &[]T` — 物理位置 a から n 個（折り返さない範囲）の共有スライス
- `fn grow_to(&mut self, n: usize)` — 容量を n 以上にする。折り返していた部分は、広げた領域の続きへ移して並びを保つ
- `fn grow_if_full(&mut self)`
- `pub fn push_back(&mut self, v: T)`
- `pub fn push_front(&mut self, v: T)`
- `pub fn pop_front(&mut self) -> Option[T]`
- `pub fn pop_back(&mut self) -> Option[T]`
- `pub fn get(&self, i: usize) -> Option[&T]`
- `pub fn get_mut(&mut self, i: usize) -> Option[&mut T]`
- `pub fn front(&self) -> Option[&T]`
- `pub fn back(&self) -> Option[&T]`
- `pub fn front_mut(&mut self) -> Option[&mut T]`
- `pub fn back_mut(&mut self) -> Option[&mut T]`
- `pub fn swap(&mut self, a: usize, b: usize)` — 位置 a と b の要素を入れ替える（範囲外ならパニック）
- `pub fn insert(&mut self, i: usize, v: T)` — 位置 i に挿入する（i == len なら末尾。i > len ならパニック）。O(min(i, len - i))
- `pub fn remove(&mut self, i: usize) -> Option[T]` — 位置 i の要素を取り除いて返す。O(min(i, len - i))
- `pub fn truncate(&mut self, n: usize)` — 先頭の n 個を残して後ろを捨てる
- `pub fn clear(&mut self)`
- `pub fn rotate_left(&mut self, n: usize)` — 要素を先頭へ n 個ずらす（先頭の n 個が末尾へ回る）
- `pub fn rotate_right(&mut self, n: usize)` — 要素を末尾へ n 個ずらす（末尾の n 個が先頭へ回る）
- `pub fn retain[F: FnMut(&T) -> bool](&mut self, mut f: F)` — f が false を返す要素を取り除く（順序は保つ）
- `@track_caller fn range_bounds[R: std.ops.RangeBounds[usize]](&self, r: &R, what: &str) -> (usize, usize)` — 範囲 r を添字の区間 [a, b) にする。長さを超えるか a > b ならパニック（what はメソッド名）
- `@track_caller pub fn range[R: std.ops.RangeBounds[usize]](&self, r: R) -> DequeIter[T]` — 範囲 r（`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..`）の要素の参照を先頭から返す反復子（`rev()` で末尾から）。 範囲が長さを超えるとパニック
- `@track_caller pub fn range_mut['a, R: std.ops.RangeBounds[usize]](&'a mut self, r: R) -> DequeIterMut['a, T]` — 範囲 r の要素の可変参照を先頭から返す反復子。範囲が長さを超えるとパニック
- `pub fn resize_with[F: FnMut() -> T](&mut self, n: usize, mut f: F)` — 長さを n にする。短くするときは末尾を捨て、長くするときは f() の値を末尾に足す
- `@track_caller pub fn split_off(&mut self, at: usize) -> VecDeque[T]` — 位置 at 以降の要素を新しい VecDeque に移して返し、自分には先頭の at 個を残す（at > len ならパニック）。O(len - at)
- `pub fn append(&mut self, other: &mut VecDeque[T])` — other の要素をすべて末尾へ移す。other は空になる
- `@track_caller pub fn extract_if['a, R: std.ops.RangeBounds[usize], F: FnMut(&mut T) -> bool](&'a mut self, r: R, f: F) -> DequeExtractIf['a, T, F]` — 範囲 r の要素のうち f が true を返すものを取り除いて先頭から返す反復子。残す要素は順序を保って前へ詰める。 f は要素を `&mut` で受け取るので、残す要素を書き換えられる。反復子が進んだ分だけ調べ、 途中で手放すとまだ調べていない要素は残る。範囲が長さを超えるとパニック
- `@track_caller pub fn drain[R: std.ops.RangeBounds[usize]](&mut self, r: R) -> DequeDrain[T]` — 範囲 r（`a..b`・`a..=b`・`a..`・`..b`・`..=b`・`..`）の要素を取り除き、それを先頭から返す反復子にする。 要素は呼んだ時点で取り除かれる（反復子を最後まで使わなくてもよい）。範囲が不正ならパニック
- `pub fn as_slices(&self) -> (&[]T, &[]T)` — 要素を先頭から順に並べた2つのスライス（折り返していなければ2つ目は空）
- `pub fn as_mut_slices(&mut self) -> (&mut []T, &mut []T)` — as_slices の可変版
- `pub fn make_contiguous(&mut self) -> &mut []T` — 要素を領域の先頭から連続して並べ直し、その全体を1つの可変スライスとして返す。 折り返していれば O(n)（容量と同じ大きさの領域を新しく確保して移す）、折り返していなければ O(1)
- `pub fn iter(&self) -> DequeIter[T]`
- `pub fn iter_mut['a](&'a mut self) -> DequeIterMut['a, T]`
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where VecDeque[T]: std.iter.Extend[A]` — 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`s.extend(v.iter())`。§13.6）
- `pub fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> VecDeque[T]`
- `pub fn into_vec(mut self) -> Vec[T]` — 先頭から順に並べた Vec にする

**`impl[T] std.ops.Drop for VecDeque[T]`**

- `fn drop(&mut self)`

**`impl[T: std.clone.Clone] VecDeque[T]`**

- `pub fn resize(&mut self, n: usize, value: T)` — 長さを n にする。短くするときは末尾を捨て、長くするときは value の複製を末尾に足す

**`impl[T: Eq] VecDeque[T]`**

- `pub fn contains(&self, x: &T) -> bool`

**`impl[T] std.ops.Index[usize] for VecDeque[T]`**

- `type Output = T`
- `fn index(&self, i: usize) -> &T`

**`impl[T] std.ops.IndexMut[usize] for VecDeque[T]`**

- `fn index_mut(&mut self, i: usize) -> &mut T`

**`impl[T] std.default.Default for VecDeque[T]`**

- `fn default() -> VecDeque[T]`

**`impl[T: std.clone.Clone] std.clone.Clone for VecDeque[T]`**

- `fn clone(&self) -> VecDeque[T]`

**`impl[T: Eq] Eq for VecDeque[T]`**

- `fn eq(&self, other: &VecDeque[T]) -> bool`

**`impl[T: std.fmt.Debug] std.fmt.Debug for VecDeque[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T, comptime N: usize] std.convert.From[[N]T] for VecDeque[T]`**

- `fn from(a: [N]T) -> VecDeque[T]`

**`impl[T] std.convert.From[VecDeque[T]] for Vec[T]`**

- `fn from(d: VecDeque[T]) -> Vec[T]`

**`impl[T] std.convert.From[Vec[T]] for VecDeque[T]`**

- `fn from(v: Vec[T]) -> VecDeque[T]`

```tsurugi
pub struct DequeIter['a, T]
```
VecDeque の要素の参照を先頭から返す反復子

**`impl['a, T] std.iter.Iterator for DequeIter['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

**`impl['a, T] std.iter.DoubleEndedIterator for DequeIter['a, T]`**

- `fn next_back(&mut self) -> Option[&'a T]`

```tsurugi
pub struct DequeIterMut['a, T]
```
VecDeque の要素の可変参照を先頭から返す反復子

**`impl['a, T] std.iter.Iterator for DequeIterMut['a, T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a mut T`
- `fn next(&mut self) -> Option[&'a mut T]`

**`impl['a, T] std.iter.DoubleEndedIterator for DequeIterMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut T]`

```tsurugi
pub struct DequeExtractIf['a, T, F]
```
VecDeque.extract_if の反復子。idx が次に調べる論理位置、del がここまでに取り除いた個数で、 残す要素は論理位置で del だけ前へ詰める。deque.len は手放すときに戻す

**`impl['a, T, F: FnMut(&mut T) -> bool] std.iter.Iterator for DequeExtractIf['a, T, F]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T, F] std.ops.Drop for DequeExtractIf['a, T, F]`**

- `fn drop(&mut self)`

```tsurugi
pub struct DequeDrain[T]
```
VecDeque.drain が取り除いた要素を先頭から値で返す反復子。使い残した要素は drop で解放される

**`impl[T] DequeDrain[T]`**

- `pub fn len(&self) -> usize` — まだ返していない要素の数

**`impl[T] std.iter.DoubleEndedIterator for DequeDrain[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] std.iter.Iterator for DequeDrain[T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

```tsurugi
pub struct DequeIntoIter[T]
```
VecDeque の要素を先頭から値で返す反復子

**`impl[T] std.iter.Iterator for DequeIntoIter[T]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.DoubleEndedIterator for DequeIntoIter[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] std.iter.IntoIterator for VecDeque[T]`**

- `type Item = T`
- `type IntoIter = DequeIntoIter[T]`
- `fn into_iter(self) -> DequeIntoIter[T]`

**`impl['a, T] std.iter.IntoIterator for &'a VecDeque[T]`**

- `type Item = &'a T`
- `type IntoIter = DequeIter['a, T]`
- `fn into_iter(self) -> DequeIter['a, T]`

**`impl['a, T] std.iter.IntoIterator for &'a mut VecDeque[T]`**

- `type Item = &'a mut T`
- `type IntoIter = DequeIterMut['a, T]`
- `fn into_iter(self) -> DequeIterMut['a, T]`

**`impl[K, V] BNode[K, V]`**

- `fn leaf() -> BNode[K, V]`
- `fn is_leaf(&self) -> bool`
- `fn first(&self) -> (&K, &V)`
- `fn last(&self) -> (&K, &V)`

**`impl[K: Ord, V] BNode[K, V]`**

- `fn search[Q: Ord](&self, k: &Q) -> (usize, bool) where K: Borrow[Q]` — k 以上の最初のキーの位置と、それが k と等しいか（二分探索）
- `fn split_child(&mut self, i: usize)` — 満杯（2B-1 個）の子 i を2つに分け、中央のキーをこの節へ上げる
- `fn insert_nonfull(&mut self, k: K, v: V) -> Option[V]` — 満杯でない節への挿入。既にあれば値を置き換えて古い値を返す
- `fn insert_absent(&mut self, k: K, v: V) -> &mut V` — 入っていないと分かっているキーを満杯でない節へ挿入し、入れた値への可変参照を返す
- `fn find[Q: Ord](&self, k: &Q) -> Option[&V] where K: Borrow[Q]`
- `fn find_key(&self, k: &K) -> &K` — 表の中の k と等しいキー（あると分かっているとき）
- `fn find_mut[Q: Ord](&mut self, k: &Q) -> Option[&mut V] where K: Borrow[Q]`
- `fn merge(&mut self, i: usize)` — 子 i・キー i・子 i+1 を子 i にまとめる
- `fn fill(&mut self, i: usize) -> usize` — 子 i が B 個以上のキーを持つようにする（兄弟から借りるか、兄弟とまとめる）。子の新しい位置を返す
- `fn pop_min(&mut self) -> (K, V)` — 最小のキーを取り除く（この節は根か、B 個以上のキーを持つ）
- `fn pop_max(&mut self) -> (K, V)` — 最大のキーを取り除く（この節は根か、B 個以上のキーを持つ）
- `fn first_ge_index(&self, b: &Bound[&K]) -> usize` — 下限 b を満たす最初のキーの位置（なければ keys.len()）
- `fn max_satisfies(&self, b: &Bound[&K]) -> bool` — 部分木の最大のキーが下限 b を満たすか
- `fn first_ge(&self, b: &Bound[&K]) -> Option[(&K, &V)]` — 下限 b を満たす最初のキー（取り除かずに見る）
- `fn remove_first_ge(&mut self, b: &Bound[&K]) -> Option[(K, V)]` — 下限 b を満たす最初のキーを取り除く（この節は根か、B 個以上のキーを持つ）。 キーを持たずに境界だけで降りるので、木の外にキーの値がなくてもよい
- `fn remove[Q: Ord](&mut self, k: &Q) -> Option[(K, V)] where K: Borrow[Q]` — k を取り除く（この節は根か、B 個以上のキーを持つ）

**`impl[K: std.clone.Clone, V: std.clone.Clone] BNode[K, V]`**

- `fn clone_node(&self) -> BNode[K, V]`

```tsurugi
pub struct BTreeMap[K: Ord, V]
```
キーの順に並ぶ表。`K: Ord`。B 木で、挿入・検索・削除は O(log n)、反復はキーの昇順

**`impl[K: Ord, V] BTreeMap[K, V]`**

- `pub fn new() -> BTreeMap[K, V]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn clear(&mut self)`
- `pub fn insert(&mut self, k: K, v: V) -> Option[V]` — 挿入する。既にあったキーなら値を置き換えて古い値を返す
- `pub fn get[Q: Ord](&self, k: &Q) -> Option[&V] where K: Borrow[Q]` — k と等しいキーの値。k はキーを借用した形でよい（`BTreeMap[String, V]` を `&str` で引く。§13.6.1）
- `pub fn get_mut[Q: Ord](&mut self, k: &Q) -> Option[&mut V] where K: Borrow[Q]`
- `pub fn contains_key[Q: Ord](&self, k: &Q) -> bool where K: Borrow[Q]`
- `pub fn remove[Q: Ord](&mut self, k: &Q) -> Option[V] where K: Borrow[Q]` — k を取り除いて値を返す
- `pub fn remove_entry[Q: Ord](&mut self, k: &Q) -> Option[(K, V)] where K: Borrow[Q]` — k を取り除いてキーと値を返す
- `fn shrink_root(&mut self)` — 根が空になったら、葉なら木を空に、そうでなければ唯一の子を根にする（木の高さが1つ減る）
- `pub fn first_key_value(&self) -> Option[(&K, &V)]` — 最小のキーとその値
- `pub fn last_key_value(&self) -> Option[(&K, &V)]` — 最大のキーとその値
- `pub fn pop_first(&mut self) -> Option[(K, V)]` — 最小のキーを取り除いて返す
- `pub fn pop_last(&mut self) -> Option[(K, V)]` — 最大のキーを取り除いて返す
- `pub fn iter(&self) -> BTreeIter[K, V]` — キーの昇順に (&K, &V) を返す反復子
- `pub fn keys(&self) -> BTreeKeys[K, V]`
- `pub fn values(&self) -> BTreeValues[K, V]`
- `pub fn iter_mut['a](&'a mut self) -> BTreeIterMut['a, K, V]` — キーの昇順に (&K, &mut V) を返す反復子。値だけを書き換えられる
- `pub fn range_mut['a, R: std.ops.RangeBounds[K]](&'a mut self, r: R) -> BTreeRangeMut['a, K, V, R]` — キーが範囲 r に入る要素を昇順に (&K, &mut V) で返す反復子
- `pub fn values_mut['a](&'a mut self) -> BTreeValuesMut['a, K, V]` — 値の可変参照をキーの昇順に返す反復子
- `fn split_full_root(&mut self)` — 根が満杯なら、新しい根の下で2つに分けておく（木の高さが1つ増える）。挿入の前に呼ぶ
- `fn insert_absent(&mut self, k: K, v: V) -> &mut V` — 入っていないと分かっているキーを挿入し、入れた値への可変参照を返す
- `pub fn entry['a](&'a mut self, k: K) -> BTreeEntry['a, K, V]` — k の入口。あれば BTreeEntry.Occupied、なければ BTreeEntry.Vacant を返す
- `pub fn range[R: std.ops.RangeBounds[K]](&self, r: R) -> BTreeRange[K, V, R]` — キーが範囲 r（`a..b` `a..=b` `a..` `..b` `..=b` `..`）に入る要素を昇順に返す反復子
- `pub fn extract_range[R: std.ops.RangeBounds[K]](&mut self, r: R) -> Vec[(K, V)]` — キーが範囲 r に入る要素をすべて取り除き、キーの昇順の Vec で返す。O(k log² n)（k は取り除く数）
- `fn extract_bounds(&mut self, lo: Bound[&K], hi: Bound[&K]) -> Vec[(K, V)]` — 下限 lo・上限 hi の間の要素をすべて取り除き、キーの昇順の Vec で返す
- `pub fn extract_if['a, F: FnMut(&K, &mut V) -> bool](&'a mut self, f: F) -> BTreeExtractIf['a, K, V, F]` — f が true を返す要素を取り除いて (キー, 値) をキーの昇順に返す反復子。反復子が進んだ分だけ調べて取り除き、 途中で手放すと、まだ調べていない要素は残る
- `pub fn split_off(&mut self, k: &K) -> BTreeMap[K, V]` — キーが k 以上の要素を新しい BTreeMap に移して返し、自分には k より小さい要素を残す
- `pub fn retain[F: FnMut(&K, &mut V) -> bool](&mut self, mut f: F)` — f が false を返す要素を取り除く
- `pub fn append(&mut self, other: &mut BTreeMap[K, V])` — other の要素をすべて移す（同じキーは other の値になる）。other は空になる
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where BTreeMap[K, V]: std.iter.Extend[A]` — 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`m.extend(other.iter())`。§13.6）
- `pub fn from_iter[I: std.iter.IntoIterator[Item = (K, V)]](items: I) -> BTreeMap[K, V]`

**`impl[K: Ord, V] std.default.Default for BTreeMap[K, V]`**

- `fn default() -> BTreeMap[K, V]`

**`impl[K: Ord + std.clone.Clone, V: std.clone.Clone] std.clone.Clone for BTreeMap[K, V]`**

- `fn clone(&self) -> BTreeMap[K, V]`

**`impl[K: Ord, V: Eq] Eq for BTreeMap[K, V]`**

- `fn eq(&self, other: &BTreeMap[K, V]) -> bool`

**`impl[K: Ord + std.fmt.Debug, V: std.fmt.Debug] std.fmt.Debug for BTreeMap[K, V]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['b, K: Ord, Q: Ord, V] std.ops.Index[&'b Q] for BTreeMap[K, V] where K: Borrow[Q]`**

- `type Output = V`
- `fn index(&self, k: &'b Q) -> &V`

**`impl[K: Ord, V, comptime N: usize] std.convert.From[[N](K, V)] for BTreeMap[K, V]`**

- `fn from(a: [N](K, V)) -> BTreeMap[K, V]`

**`impl[K: Ord, V] std.convert.From[Vec[(K, V)]] for BTreeMap[K, V]`**

- `fn from(v: Vec[(K, V)]) -> BTreeMap[K, V]`

```tsurugi
pub struct BTreeIter['a, K, V]
```
BTreeMap の要素をキーの昇順に返す反復子

**`impl['a, K, V] BTreeIter['a, K, V]`**

- `fn descend(&mut self, n: &'a BNode[K, V])` — n から左端の葉まで降りる
- `fn descend_back(&mut self, n: &'a BNode[K, V])` — n から右端の葉まで降りる（next_back 用）

**`impl['a, K: Ord, V] BTreeIter['a, K, V]`**

- `fn seek(&mut self, n: &'a BNode[K, V], b: Bound[&K])` — 下限 b を満たす最初のキーの手前まで降りる

**`impl['a, K, V] std.iter.Iterator for BTreeIter['a, K, V]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = (&'a K, &'a V)`
- `fn next(&mut self) -> Option[(&'a K, &'a V)]`

**`impl['a, K, V] std.iter.DoubleEndedIterator for BTreeIter['a, K, V]`**

- `fn next_back(&mut self) -> Option[(&'a K, &'a V)]`

```tsurugi
pub struct BTreeRange['a, K, V, R]
```
BTreeMap.range の反復子

**`impl['a, K: Ord, V, R: std.ops.RangeBounds[K]] std.iter.Iterator for BTreeRange['a, K, V, R]`**

- `type Item = (&'a K, &'a V)`
- `fn next(&mut self) -> Option[(&'a K, &'a V)]`

```tsurugi
pub struct BTreeKeys['a, K, V]
```
BTreeMap のキーを昇順に返す反復子

**`impl['a, K, V] std.iter.Iterator for BTreeKeys['a, K, V]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a K`
- `fn next(&mut self) -> Option[&'a K]`

**`impl['a, K, V] std.iter.DoubleEndedIterator for BTreeKeys['a, K, V]`**

- `fn next_back(&mut self) -> Option[&'a K]`

```tsurugi
pub struct BTreeValues['a, K, V]
```
BTreeMap の値をキーの昇順に返す反復子

**`impl['a, K, V] std.iter.Iterator for BTreeValues['a, K, V]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = &'a V`
- `fn next(&mut self) -> Option[&'a V]`

**`impl['a, K, V] std.iter.DoubleEndedIterator for BTreeValues['a, K, V]`**

- `fn next_back(&mut self) -> Option[&'a V]`

```tsurugi
pub struct BTreeIntoIter[K: Ord, V]
```
BTreeMap の要素をキーの昇順に値で返す反復子

**`impl[K: Ord, V] std.iter.Iterator for BTreeIntoIter[K, V]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = (K, V)`
- `fn next(&mut self) -> Option[(K, V)]`

**`impl[K: Ord, V] std.iter.DoubleEndedIterator for BTreeIntoIter[K, V]`**

- `fn next_back(&mut self) -> Option[(K, V)]`

**`impl[K: Ord, V] std.iter.IntoIterator for BTreeMap[K, V]`**

- `type Item = (K, V)`
- `type IntoIter = BTreeIntoIter[K, V]`
- `fn into_iter(self) -> BTreeIntoIter[K, V]`

**`impl['a, K: Ord, V] std.iter.IntoIterator for &'a BTreeMap[K, V]`**

- `type Item = (&'a K, &'a V)`
- `type IntoIter = BTreeIter['a, K, V]`
- `fn into_iter(self) -> BTreeIter['a, K, V]`

```tsurugi
pub struct BTreeIterMut['a, K, V]
```
BTreeMap の要素をキーの昇順に (&K, &mut V) で返す反復子

**`impl['a, K, V] BTreeIterMut['a, K, V]`**

- `fn push_node(&mut self, n: &'a mut BNode[K, V])` — 節を3つの反復子に分けて積む（それぞれ別のフィールドを借りるので同時に持てる）

**`impl['a, K: Ord, V] BTreeIterMut['a, K, V]`**

- `fn seek(&mut self, n: &'a mut BNode[K, V], b: Bound[&K])` — 下限 b を満たす最初のキーの手前まで降りる。各節の反復子を、飛ばすキーと子の分だけ進めて積む

**`impl['a, K, V] std.iter.Iterator for BTreeIterMut['a, K, V]`**

- `type Item = (&'a K, &'a mut V)`
- `fn next(&mut self) -> Option[(&'a K, &'a mut V)]`

```tsurugi
pub struct BTreeRangeMut['a, K, V, R]
```
BTreeMap.range_mut の反復子

**`impl['a, K: Ord, V, R: std.ops.RangeBounds[K]] std.iter.Iterator for BTreeRangeMut['a, K, V, R]`**

- `type Item = (&'a K, &'a mut V)`
- `fn next(&mut self) -> Option[(&'a K, &'a mut V)]`

```tsurugi
pub struct BTreeExtractIf['a, K: Ord, V, F]
```
BTreeMap.extract_if の反復子。調べる前の要素を rest に移しておき、残す要素は昇順に表へ戻す。 手放すときに、まだ調べていない要素を表へ戻す

**`impl['a, K: Ord, V, F: FnMut(&K, &mut V) -> bool] std.iter.Iterator for BTreeExtractIf['a, K, V, F]`**

- `type Item = (K, V)`
- `fn next(&mut self) -> Option[(K, V)]`

**`impl['a, K: Ord, V, F] std.ops.Drop for BTreeExtractIf['a, K, V, F]`**

- `fn drop(&mut self)`

```tsurugi
pub struct BTreeSetExtractIf['a, T: Ord, F]
```
BTreeSet.extract_if の反復子

**`impl['a, T: Ord, F: FnMut(&T) -> bool] std.iter.Iterator for BTreeSetExtractIf['a, T, F]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T: Ord, F] std.ops.Drop for BTreeSetExtractIf['a, T, F]`**

- `fn drop(&mut self)`

```tsurugi
pub struct BTreeValuesMut['a, K, V]
```
BTreeMap の値の可変参照をキーの昇順に返す反復子

**`impl['a, K, V] std.iter.Iterator for BTreeValuesMut['a, K, V]`**

- `type Item = &'a mut V`
- `fn next(&mut self) -> Option[&'a mut V]`

**`impl['a, K: Ord, V] std.iter.IntoIterator for &'a mut BTreeMap[K, V]`**

- `type Item = (&'a K, &'a mut V)`
- `type IntoIter = BTreeIterMut['a, K, V]`
- `fn into_iter(self) -> BTreeIterMut['a, K, V]`

```tsurugi
pub enum BTreeEntry['a, K: Ord, V]
```
BTreeMap.entry の結果：キーがあるか（Occupied）ないか（Vacant）

**`impl['a, K: Ord, V] BTreeEntry['a, K, V]`**

- `pub fn or_insert(self, v: V) -> &'a mut V` — あれば値への可変参照を、なければ v を挿入してその可変参照を返す
- `pub fn or_insert_with[F: FnOnce() -> V](self, f: F) -> &'a mut V` — なければ f() の値を挿入する（f はキーがないときだけ呼ばれる）
- `pub fn or_insert_with_key[F: FnOnce(&K) -> V](self, f: F) -> &'a mut V` — なければ f(&key) の値を挿入する
- `pub fn and_modify[F: FnOnce(&mut V)](self, f: F) -> BTreeEntry['a, K, V]` — あれば f で値を書き換える。入口をそのまま返すので or_insert などを続けられる
- `pub fn key(&self) -> &K`

**`impl['a, K: Ord, V: std.default.Default] BTreeEntry['a, K, V]`**

- `pub fn or_default(self) -> &'a mut V` — なければ V.default() を挿入する

```tsurugi
pub struct BTreeOccupiedEntry['a, K: Ord, V]
```
キーがある入口。探したキーを持っていて、値はそのキーで引く（O(log n)）

**`impl['a, K: Ord, V] BTreeOccupiedEntry['a, K, V]`**

- `pub fn key(&self) -> &K` — 表の中のキー
- `pub fn get(&self) -> &V`
- `pub fn get_mut(&mut self) -> &mut V`
- `pub fn into_mut(self) -> &'a mut V` — 表を借りている間ずっと使える、値への可変参照にする
- `pub fn insert(&mut self, v: V) -> V` — 値を置き換えて古い値を返す
- `pub fn remove(self) -> V` — 取り除いて値を返す
- `pub fn remove_entry(self) -> (K, V)` — 取り除いて（表の中の）キーと値を返す

```tsurugi
pub struct BTreeVacantEntry['a, K: Ord, V]
```
キーがない入口。挿入するキーを持っている

**`impl['a, K: Ord, V] BTreeVacantEntry['a, K, V]`**

- `pub fn key(&self) -> &K`
- `pub fn into_key(self) -> K` — 挿入せずにキーを取り戻す
- `pub fn insert(self, v: V) -> &'a mut V` — v を挿入して、その可変参照を返す

```tsurugi
pub struct BTreeSet[T: Ord]
```
順序付きの集合。`T: Ord`。BTreeMap[T, ()] の上に作り、反復は昇順

**`impl[T: Ord] BTreeSet[T]`**

- `pub fn new() -> BTreeSet[T]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn clear(&mut self)`
- `pub fn insert(&mut self, x: T) -> bool` — 追加する。新しく入ったなら true
- `pub fn contains[Q: Ord](&self, x: &Q) -> bool where T: Borrow[Q]`
- `pub fn remove[Q: Ord](&mut self, x: &Q) -> bool where T: Borrow[Q]` — 取り除く。入っていたなら true
- `pub fn first(&self) -> Option[&T]`
- `pub fn last(&self) -> Option[&T]`
- `pub fn pop_first(&mut self) -> Option[T]`
- `pub fn pop_last(&mut self) -> Option[T]`
- `pub fn iter(&self) -> BTreeKeys[T, ()]`
- `pub fn range[R: std.ops.RangeBounds[T]](&self, r: R) -> BTreeSetRange[T, R]` — 範囲 r に入る要素を昇順に返す反復子
- `pub fn append(&mut self, other: &mut BTreeSet[T])` — other の要素をすべて移す。other は空になる
- `pub fn extract_if['a, F: FnMut(&T) -> bool](&'a mut self, f: F) -> BTreeSetExtractIf['a, T, F]` — f が true を返す要素を取り除いて昇順に返す反復子。反復子が進んだ分だけ調べて取り除き、 途中で手放すと、まだ調べていない要素は残る
- `pub fn split_off(&mut self, x: &T) -> BTreeSet[T]` — x 以上の要素を新しい BTreeSet に移して返し、自分には x より小さい要素を残す
- `pub fn extract_range[R: std.ops.RangeBounds[T]](&mut self, r: R) -> Vec[T]` — 範囲 r に入る要素をすべて取り除き、昇順の Vec で返す
- `pub fn range_mut['a, R: std.ops.RangeBounds[T]](&'a mut self, r: R) -> BTreeSetRangeMut['a, T]` — 範囲 r に入る要素を書き換えるための入れ物を返す。要素はいったん集合から取り除かれ、 入れ物（`iter_mut`・`&mut []T` として）で書き換えたあと、入れ物を手放すときに挿入し直されて順序が保たれる （書き換えで等しくなった要素は1つにまとまる）。O(k log n)
- `pub fn retain[F: FnMut(&T) -> bool](&mut self, mut f: F)` — f が false を返す要素を取り除く
- `pub fn is_subset(&self, other: &BTreeSet[T]) -> bool`
- `pub fn is_superset(&self, other: &BTreeSet[T]) -> bool`
- `pub fn is_disjoint(&self, other: &BTreeSet[T]) -> bool`
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where BTreeSet[T]: std.iter.Extend[A]` — 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`s.extend(v.iter())`。§13.6）
- `pub fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> BTreeSet[T]`

**`impl[T: Ord + std.clone.Clone] BTreeSet[T]`**

- `pub fn union(&self, other: &BTreeSet[T]) -> BTreeSet[T]` — どちらかにある要素（昇順）
- `pub fn intersection(&self, other: &BTreeSet[T]) -> BTreeSet[T]` — 両方にある要素（昇順）
- `pub fn difference(&self, other: &BTreeSet[T]) -> BTreeSet[T]` — self にあって other にない要素（昇順）
- `pub fn symmetric_difference(&self, other: &BTreeSet[T]) -> BTreeSet[T]` — どちらか一方にだけある要素（昇順）

**`impl[T: Ord] std.default.Default for BTreeSet[T]`**

- `fn default() -> BTreeSet[T]`

**`impl[T: Ord + std.clone.Clone] std.clone.Clone for BTreeSet[T]`**

- `fn clone(&self) -> BTreeSet[T]`

**`impl[T: Ord] Eq for BTreeSet[T]`**

- `fn eq(&self, other: &BTreeSet[T]) -> bool`

**`impl[T: Ord + std.fmt.Debug] std.fmt.Debug for BTreeSet[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: Ord, comptime N: usize] std.convert.From[[N]T] for BTreeSet[T]`**

- `fn from(a: [N]T) -> BTreeSet[T]`

**`impl[T: Ord] std.convert.From[Vec[T]] for BTreeSet[T]`**

- `fn from(v: Vec[T]) -> BTreeSet[T]`

```tsurugi
pub struct BTreeSetRangeMut['a, T: Ord]
```
BTreeSet.range_mut の入れ物。範囲の要素を昇順に持ち、手放すときに集合へ挿入し直す

**`impl['a, T: Ord] BTreeSetRangeMut['a, T]`**

- `pub fn len(&self) -> usize` — 取り出した要素の数
- `pub fn is_empty(&self) -> bool`
- `pub fn iter(&self) -> std.slice.Iter[T]` — 要素の参照（取り出したときの昇順）
- `pub fn iter_mut['b](&'b mut self) -> std.slice.IterMut['b, T]` — 要素の可変参照（取り出したときの昇順）

**`impl['a, T: Ord] std.ops.Deref for BTreeSetRangeMut['a, T]`**

- `type Target = []T`
- `fn deref(&self) -> &[]T`

**`impl['a, T: Ord] std.ops.DerefMut for BTreeSetRangeMut['a, T]`**

- `fn deref_mut(&mut self) -> &mut []T`

**`impl['a, 'b, T: Ord] std.iter.IntoIterator for &'b mut BTreeSetRangeMut['a, T]`**

- `type Item = &'b mut T`
- `type IntoIter = std.slice.IterMut['b, T]`
- `fn into_iter(self) -> std.slice.IterMut['b, T]`

**`impl['a, T: Ord] std.ops.Drop for BTreeSetRangeMut['a, T]`**

- `fn drop(&mut self)`

```tsurugi
pub struct BTreeSetRange['a, T, R]
```
BTreeSet.range の反復子

**`impl['a, T: Ord, R: std.ops.RangeBounds[T]] std.iter.Iterator for BTreeSetRange['a, T, R]`**

- `type Item = &'a T`
- `fn next(&mut self) -> Option[&'a T]`

```tsurugi
pub struct BTreeSetIntoIter[T: Ord]
```
BTreeSet の要素を昇順に値で返す反復子

**`impl[T: Ord] std.iter.Iterator for BTreeSetIntoIter[T]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T: Ord] std.iter.DoubleEndedIterator for BTreeSetIntoIter[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T: Ord] std.iter.IntoIterator for BTreeSet[T]`**

- `type Item = T`
- `type IntoIter = BTreeSetIntoIter[T]`
- `fn into_iter(self) -> BTreeSetIntoIter[T]`

**`impl['a, T: Ord] std.iter.IntoIterator for &'a BTreeSet[T]`**

- `type Item = &'a T`
- `type IntoIter = BTreeKeys['a, T, ()]`
- `fn into_iter(self) -> BTreeKeys['a, T, ()]`

```tsurugi
pub struct BinaryHeap[T: Ord]
```
最大値を先に取り出す優先度付きキュー（2分ヒープ）。`T: Ord`。 push・pop は O(log n)、peek は O(1)。最小値から取り出すには `std.cmp.Reverse` で包む

**`impl[T: Ord] BinaryHeap[T]`**

- `pub fn new() -> BinaryHeap[T]`
- `pub fn with_capacity(n: usize) -> BinaryHeap[T]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn clear(&mut self)`
- `fn sift_up(&mut self, i: usize)` — 位置 i の要素を、親より大きい間だけ上へ動かす
- `fn sift_down(&mut self, i: usize, n: usize)` — 位置 i の要素を、大きい方の子より小さい間だけ下へ動かす（先頭 n 個の範囲で）
- `fn rebuild(&mut self)` — 全体をヒープの順に並べ直す。O(n)
- `pub fn push(&mut self, x: T)`
- `pub fn pop(&mut self) -> Option[T]` — 最大の要素を取り除いて返す
- `pub fn peek(&self) -> Option[&T]` — 最大の要素
- `pub fn peek_mut['a](&'a mut self) -> Option[PeekMut['a, T]]` — 最大の要素への可変参照の代わり。PeekMut を手放すときにヒープの順を直す
- `pub fn iter(&self) -> std.slice.Iter[T]` — 順序を定めない要素の参照の反復子
- `pub fn into_vec(self) -> Vec[T]` — 中身の Vec（順序はヒープの内部の並び）
- `pub fn into_iter_sorted(self) -> HeapIntoIterSorted[T]` — 大きい順に要素を値で返す反復子。1つ取り出すごとに O(log n) で、使った分だけ並べる
- `pub fn drain_sorted['a](&'a mut self) -> HeapDrainSorted['a, T]` — 大きい順に要素を値で取り出す反復子。ヒープを可変で借り、反復子を手放すと残りの要素も取り除く（ヒープは空になる）
- `pub fn into_sorted_vec(mut self) -> Vec[T]` — 昇順に並べた Vec。O(n log n)
- `pub fn append(&mut self, other: &mut BinaryHeap[T])` — other の要素をすべて移す。other は空になる
- `pub fn retain[F: FnMut(&T) -> bool](&mut self, f: F)` — f が false を返す要素を取り除く
- `pub fn drain(&mut self) -> std.vec.IntoIter[T]` — すべての要素を取り出す（順序は定めない）。ヒープは空になる
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where BinaryHeap[T]: std.iter.Extend[A]` — 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`s.extend(v.iter())`。§13.6）
- `pub fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> BinaryHeap[T]`

**`impl[T: Ord] std.default.Default for BinaryHeap[T]`**

- `fn default() -> BinaryHeap[T]`

**`impl[T: Ord + std.clone.Clone] std.clone.Clone for BinaryHeap[T]`**

- `fn clone(&self) -> BinaryHeap[T]`

**`impl[T: Ord + std.fmt.Debug] std.fmt.Debug for BinaryHeap[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: Ord, comptime N: usize] std.convert.From[[N]T] for BinaryHeap[T]`**

- `fn from(a: [N]T) -> BinaryHeap[T]`

**`impl[T: Ord] std.convert.From[BinaryHeap[T]] for Vec[T]`**

- `fn from(h: BinaryHeap[T]) -> Vec[T]`

**`impl[T: Ord] std.convert.From[Vec[T]] for BinaryHeap[T]`**

- `fn from(v: Vec[T]) -> BinaryHeap[T]` — Vec をそのままヒープの順に並べ直す。O(n)

**`impl[T: Ord] std.iter.IntoIterator for BinaryHeap[T]`**

- `type Item = T`
- `type IntoIter = std.vec.IntoIter[T]`
- `fn into_iter(self) -> std.vec.IntoIter[T]`

**`impl['a, T: Ord] std.iter.IntoIterator for &'a BinaryHeap[T]`**

- `type Item = &'a T`
- `type IntoIter = std.slice.Iter['a, T]`
- `fn into_iter(self) -> std.slice.Iter['a, T]`

```tsurugi
pub struct HeapIntoIterSorted[T: Ord]
```
BinaryHeap.into_iter_sorted の反復子。残りはヒープのまま持ち、next ごとに最大の要素を取り出す

**`impl[T: Ord] HeapIntoIterSorted[T]`**

- `pub fn len(&self) -> usize` — まだ返していない要素の数

**`impl[T: Ord] std.iter.Iterator for HeapIntoIterSorted[T]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

```tsurugi
pub struct HeapDrainSorted['a, T: Ord]
```
BinaryHeap.drain_sorted の反復子。next ごとに最大の要素を取り出し、drop で残りを捨てる

**`impl['a, T: Ord] HeapDrainSorted['a, T]`**

- `pub fn len(&self) -> usize` — まだ返していない要素の数

**`impl['a, T: Ord] std.iter.Iterator for HeapDrainSorted['a, T]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl['a, T: Ord] std.ops.Drop for HeapDrainSorted['a, T]`**

- `fn drop(&mut self)`

```tsurugi
pub struct PeekMut['a, T: Ord]
```
BinaryHeap.peek_mut の結果。最大の要素を書き換えられ、手放すときに位置を直す

**`impl['a, T: Ord] PeekMut['a, T]`**

- `pub fn pop(mut self) -> T` — 最大の要素を取り除いて返す

**`impl['a, T: Ord] std.ops.Deref for PeekMut['a, T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl['a, T: Ord] std.ops.DerefMut for PeekMut['a, T]`**

- `fn deref_mut(&mut self) -> &mut T`

**`impl['a, T: Ord] std.ops.Drop for PeekMut['a, T]`**

- `fn drop(&mut self)`

**`impl[K: Hash + Eq, V] std.iter.FromIterator[(K, V)] for HashMap[K, V]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = (K, V)]](items: I) -> HashMap[K, V]`

**`impl[T: Hash + Eq] std.iter.FromIterator[T] for HashSet[T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> HashSet[T]`

**`impl[T] std.iter.FromIterator[T] for VecDeque[T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> VecDeque[T]`

**`impl[K: Ord, V] std.iter.FromIterator[(K, V)] for BTreeMap[K, V]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = (K, V)]](items: I) -> BTreeMap[K, V]`

**`impl[T: Ord] std.iter.FromIterator[T] for BTreeSet[T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> BTreeSet[T]`

**`impl[T: Ord] std.iter.FromIterator[T] for BinaryHeap[T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> BinaryHeap[T]`

**`impl['a, T] std.iter.ExactSizeIterator for DequeIter['a, T]`**

- `fn len(&self) -> usize`

**`impl['a, T] std.iter.ExactSizeIterator for DequeIterMut['a, T]`**

- `fn len(&self) -> usize`

**`impl[T] std.iter.ExactSizeIterator for DequeIntoIter[T]`**

- `fn len(&self) -> usize`

**`impl[T] std.iter.ExactSizeIterator for DequeDrain[T]`**

- `fn len(&self) -> usize`

**`impl['a, K, V] std.iter.ExactSizeIterator for BTreeIter['a, K, V]`**

- `fn len(&self) -> usize`

**`impl['a, K, V] std.iter.ExactSizeIterator for BTreeKeys['a, K, V]`**

- `fn len(&self) -> usize`

**`impl['a, K, V] std.iter.ExactSizeIterator for BTreeValues['a, K, V]`**

- `fn len(&self) -> usize`

**`impl[K: Ord, V] std.iter.ExactSizeIterator for BTreeIntoIter[K, V]`**

- `fn len(&self) -> usize`

```tsurugi
pub struct LinkedList[T]
```
双方向連結リスト。要素ごとに1つの節を確保し、両端への追加・削除、`append`（つなぐ）は O(1)

**`impl[T] LinkedList[T]`**

- `pub fn new() -> LinkedList[T]`
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn clear(&mut self)` — すべての要素を先頭から順に捨てる
- `pub fn push_front(&mut self, v: T)`
- `pub fn push_back(&mut self, v: T)`
- `pub fn pop_front(&mut self) -> Option[T]`
- `pub fn pop_back(&mut self) -> Option[T]`
- `pub fn front(&self) -> Option[&T]`
- `pub fn back(&self) -> Option[&T]`
- `pub fn front_mut(&mut self) -> Option[&mut T]`
- `pub fn back_mut(&mut self) -> Option[&mut T]`
- `pub fn iter['a](&'a self) -> ListIter['a, T]` — 先頭から順に要素の参照を返す反復子（後ろからも）
- `pub fn iter_mut['a](&'a mut self) -> ListIterMut['a, T]`
- `pub fn append(&mut self, other: &mut LinkedList[T])` — other の要素をすべて末尾へ移す（other は空になる）。O(1)
- `@track_caller pub fn split_off(&mut self, at: usize) -> LinkedList[T]` — at 番目以降を切り離して返す。at が長さを超えればパニック
- `fn node_at(&self, i: usize) -> *mut ListNode[T]` — i 番目の節（i < len）。近い端からたどる
- `fn unlink(&mut self, p: *mut ListNode[T]) -> T` — 節 p（このリストのもの）を外して値を返す
- `@track_caller pub fn remove(&mut self, i: usize) -> T` — i 番目の要素を取り除いて返す。i が長さ以上ならパニック
- `pub fn retain[F: FnMut(&T) -> bool](&mut self, mut f: F)` — f が false を返す要素を、順に取り除く
- `pub fn extend[A, I: std.iter.IntoIterator[Item = A]](&mut self, items: I) where LinkedList[T]: std.iter.Extend[A]` — 反復子の要素をすべて加える。要素が Copy なら参照の反復子も渡せる（`s.extend(v.iter())`。§13.6）

**`impl[T: Eq] LinkedList[T]`**

- `pub fn contains(&self, x: &T) -> bool`

**`impl[T] std.ops.Drop for LinkedList[T]`**

- `fn drop(&mut self)`

**`impl[T] std.default.Default for LinkedList[T]`**

- `fn default() -> LinkedList[T]`

**`impl[T: std.clone.Clone] std.clone.Clone for LinkedList[T]`**

- `fn clone(&self) -> LinkedList[T]`

**`impl[T: Eq] Eq for LinkedList[T]`**

- `fn eq(&self, other: &LinkedList[T]) -> bool`

**`impl[T: std.fmt.Debug] std.fmt.Debug for LinkedList[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: Hash] Hash for LinkedList[T]`**

- `fn hash(&self, h: &mut Hasher)`

**`impl[T, comptime N: usize] std.convert.From[[N]T] for LinkedList[T]`**

- `fn from(a: [N]T) -> LinkedList[T]`

**`impl[T] std.convert.From[Vec[T]] for LinkedList[T]`**

- `fn from(v: Vec[T]) -> LinkedList[T]`

**`impl[T] std.iter.FromIterator[T] for LinkedList[T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](items: I) -> LinkedList[T]`

```tsurugi
pub struct ListIter['a, T]
```
LinkedList の要素の参照を返す反復子

**`impl['a, T] std.iter.Iterator for ListIter['a, T]`**

- `type Item = &'a T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[&'a T]`

**`impl['a, T] std.iter.DoubleEndedIterator for ListIter['a, T]`**

- `fn next_back(&mut self) -> Option[&'a T]`

**`impl['a, T] std.iter.ExactSizeIterator for ListIter['a, T]`**

- `fn len(&self) -> usize`

```tsurugi
pub struct ListIterMut['a, T]
```
LinkedList の要素の可変参照を返す反復子

**`impl['a, T] std.iter.Iterator for ListIterMut['a, T]`**

- `type Item = &'a mut T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[&'a mut T]`

**`impl['a, T] std.iter.DoubleEndedIterator for ListIterMut['a, T]`**

- `fn next_back(&mut self) -> Option[&'a mut T]`

**`impl['a, T] std.iter.ExactSizeIterator for ListIterMut['a, T]`**

- `fn len(&self) -> usize`

```tsurugi
pub struct ListIntoIter[T]
```
LinkedList を値で消費する反復子

**`impl[T] std.iter.Iterator for ListIntoIter[T]`**

- `type Item = T`
- `fn size_hint(&self) -> (usize, Option[usize])`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.DoubleEndedIterator for ListIntoIter[T]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T] std.iter.ExactSizeIterator for ListIntoIter[T]`**

- `fn len(&self) -> usize`

**`impl[T] std.iter.IntoIterator for LinkedList[T]`**

- `type Item = T`
- `type IntoIter = ListIntoIter[T]`
- `fn into_iter(self) -> ListIntoIter[T]`

**`impl['a, T] std.iter.IntoIterator for &'a LinkedList[T]`**

- `type Item = &'a T`
- `type IntoIter = ListIter['a, T]`
- `fn into_iter(self) -> ListIter['a, T]`

**`impl['a, T] std.iter.IntoIterator for &'a mut LinkedList[T]`**

- `type Item = &'a mut T`
- `type IntoIter = ListIterMut['a, T]`
- `fn into_iter(self) -> ListIterMut['a, T]`

**`impl[K: Hash + Eq, V] std.iter.Extend[(K, V)] for HashMap[K, V]`**

- `fn extend_one(&mut self, item: (K, V))`

**`impl['a, K: Hash + Eq + Copy + 'a, V: Copy + 'a] std.iter.Extend[(&'a K, &'a V)] for HashMap[K, V]`**

- `fn extend_one(&mut self, item: (&'a K, &'a V))`

**`impl[T: Hash + Eq] std.iter.Extend[T] for HashSet[T]`**

- `fn extend_one(&mut self, item: T)`

**`impl['a, T: Hash + Eq + Copy + 'a] std.iter.Extend[&'a T] for HashSet[T]`**

- `fn extend_one(&mut self, item: &'a T)`

**`impl[T] std.iter.Extend[T] for VecDeque[T]`**

- `fn extend_one(&mut self, item: T)`

**`impl['a, T: Copy + 'a] std.iter.Extend[&'a T] for VecDeque[T]`**

- `fn extend_one(&mut self, item: &'a T)`

**`impl[K: Ord, V] std.iter.Extend[(K, V)] for BTreeMap[K, V]`**

- `fn extend_one(&mut self, item: (K, V))`

**`impl['a, K: Ord + Copy + 'a, V: Copy + 'a] std.iter.Extend[(&'a K, &'a V)] for BTreeMap[K, V]`**

- `fn extend_one(&mut self, item: (&'a K, &'a V))`

**`impl[T: Ord] std.iter.Extend[T] for BTreeSet[T]`**

- `fn extend_one(&mut self, item: T)`

**`impl['a, T: Ord + Copy + 'a] std.iter.Extend[&'a T] for BTreeSet[T]`**

- `fn extend_one(&mut self, item: &'a T)`

**`impl[T: Ord] std.iter.Extend[T] for BinaryHeap[T]`**

- `fn extend_one(&mut self, item: T)`

**`impl['a, T: Ord + Copy + 'a] std.iter.Extend[&'a T] for BinaryHeap[T]`**

- `fn extend_one(&mut self, item: &'a T)`

**`impl[T] std.iter.Extend[T] for LinkedList[T]`**

- `fn extend_one(&mut self, item: T)`

**`impl['a, T: Copy + 'a] std.iter.Extend[&'a T] for LinkedList[T]`**

- `fn extend_one(&mut self, item: &'a T)`

## `std.error`

アプリケーション向けの汎用エラー型（基本設計書 7.1）

```tsurugi
@derive(Clone)
pub struct Error
```

**`impl Error`**

- `pub fn new(msg: &str) -> Error`
- `pub fn with_context(ctx: &str, cause: String) -> Error`
- `pub fn message(&self) -> &str`
- `pub fn from_display[E: std.fmt.Display](e: E) -> Error` — `Display` を実装する任意のエラーを、その表示をメッセージとする Error にする。 `?` で Error を返す関数から抜けるとき、`From` の実装がなければこれで変換する（§9.2）。 `r.map_err(Error.from_display)` のようにも使える

**`impl std.fmt.Debug for Error`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Display for Error`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.convert.From[std.str.ParseIntError] for Error`**

- `fn from(e: std.str.ParseIntError) -> Error`

**`impl std.convert.From[std.convert.TryFromIntError] for Error`**

- `fn from(e: std.convert.TryFromIntError) -> Error`

**`impl std.convert.From[std.convert.CharTryFromError] for Error`**

- `fn from(e: std.convert.CharTryFromError) -> Error`

**`impl std.convert.From[std.convert.TryFromCharError] for Error`**

- `fn from(e: std.convert.TryFromCharError) -> Error`

**`impl std.convert.From[std.convert.TryFromSliceError] for Error`**

- `fn from(e: std.convert.TryFromSliceError) -> Error`

**`impl std.convert.From[std.convert.Infallible] for Error`**

- `fn from(e: std.convert.Infallible) -> Error`

**`impl std.convert.From[std.time.SystemTimeError] for Error`**

- `fn from(e: std.time.SystemTimeError) -> Error`

**`impl std.convert.From[std.str.ParseFloatError] for Error`**

- `fn from(e: std.str.ParseFloatError) -> Error`

**`impl std.convert.From[std.str.ParseBoolError] for Error`**

- `fn from(e: std.str.ParseBoolError) -> Error`

**`impl std.convert.From[std.str.ParseCharError] for Error`**

- `fn from(e: std.str.ParseCharError) -> Error`

**`impl std.convert.From[std.io.Error] for Error`**

- `fn from(e: std.io.Error) -> Error`

**`impl['a] std.convert.From[&'a str] for Error`**

- `fn from(s: &str) -> Error`

**`impl std.convert.From[String] for Error`**

- `fn from(s: String) -> Error`

## `std.panic`

パニック（回復不能なエラー）。フックを実行した後、プロセスを即時停止する（L-E-03, L-E-05）

```tsurugi
pub struct PanicInfo['a]
```

```tsurugi
pub fn set_hook(hook: fn(&PanicInfo))
```
パニックフックを登録する。停止前に呼ばれ、ログ出力などに使う

```tsurugi
pub fn default_hook(info: &PanicInfo)
```

```tsurugi
pub fn panic_impl(msg: &str, location: &str) -> !
```

```tsurugi
pub fn panic_formatter(f: std.fmt.Formatter, location: &str) -> !
```

## `std.process`

プロセス

```tsurugi
pub fn exit(code: i32) -> !
```

```tsurugi
pub fn abort() -> !
```

```tsurugi
pub trait Termination
```
main の戻り値を終了コードにする（§9.6）。`()`・`ExitCode`・`Result[T, E]`（`T: Termination`、`E: Debug`）が実装する

- `fn report(&self) -> i32` — 終了コード。`Err` なら `Error: {e:?}` を標準エラー出力に書いて 1

**`impl Termination for ()`**

- `fn report(&self) -> i32`

**`impl Termination for ExitCode`**

- `fn report(&self) -> i32`

**`impl[T: Termination, E: std.fmt.Debug] Termination for Result[T, E]`**

- `fn report(&self) -> i32`

```tsurugi
pub fn report_main_error[T: Termination](r: &T) -> i32
```
main の戻り値の報告（コンパイラが入口から呼ぶ）

```tsurugi
@derive(Debug, Clone, Copy, Eq, Hash)
pub struct ExitCode
```
プロセスの終了コード（0〜255）。`main` から返すと、その値で終わる（§9.6）

**`impl ExitCode`**

- `pub const SUCCESS: ExitCode = ExitCode` — 成功（0）
- `pub const FAILURE: ExitCode = ExitCode` — 失敗（1）
- `pub fn to_i32(&self) -> i32` — 終了コードの値
- `pub fn exit_process(self) -> !` — この終了コードでただちに終える（drop は実行しない。`std.process.exit` と同じ）

**`impl From[u8] for ExitCode`**

- `fn from(c: u8) -> ExitCode`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum ExitStatus
```
子プロセスの終わり方

**`impl ExitStatus`**

- `pub fn success(&self) -> bool`
- `pub fn code(&self) -> Option[i32]` — 終了コード（シグナルで終わったなら None）
- `pub fn signal(&self) -> Option[i32]` — 終わらせたシグナル（終了コードで終わったなら None）

**`impl std.fmt.Display for ExitStatus`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Child
```
起動した子プロセス。Command の stdin・stdout・stderr に Stdio.piped() を指定したものは、そのパイプを持つ （`take()` で取り出して使う。drop すると閉じる）

**`impl Child`**

- `pub fn id(&self) -> i64`
- `pub fn try_wait(&mut self) -> Option[ExitStatus]` — 終わっていれば終わり方を返す（待たない）
- `pub fn wait(&mut self) -> Option[ExitStatus]` — 終わるまで待つ。標準入力のパイプは先に閉じる（子が入力の終わりを待って止まらないように）
- `fn join_feeder(&mut self)` — 入力を書くスレッドを待つ（子が終わっていれば、読まれなかった分の書込みは失敗して終わっている）
- `pub fn kill(&mut self) -> bool` — 終了を求める（SIGTERM）
- `pub fn wait_with_output(mut self) -> Result[Output, std.io.Error]` — 標準入力のパイプを閉じ、標準出力・標準エラー出力のパイプを終わりまで読んで（両方あれば並行して）、終了を待つ。 パイプにしなかった出力は空。status は output と同じ（シグナルなら 128＋番号）

```tsurugi
pub struct Stdio
```
子プロセスの標準入出力の指定（Command.stdin・stdout・stderr）

**`impl Stdio`**

- `pub fn inherit() -> Stdio` — 親と同じものを使う（spawn の既定）
- `pub fn null() -> Stdio` — 何もつながない（入力は空、出力は捨てる）
- `pub fn piped() -> Stdio` — 親とのパイプにする（Child.stdin・stdout・stderr で読み書きする）
- `fn take_fd(&mut self) -> i64`

**`impl std.ops.Drop for Stdio`**

- `fn drop(&mut self)`

**`impl std.fmt.Debug for Stdio`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl From[&[]u8] for Stdio`**

- `fn from(b: &[]u8) -> Stdio`

**`impl['a, comptime N: usize] From[&'a [N]u8] for Stdio`**

- `fn from(b: &'a [N]u8) -> Stdio`

**`impl From[Vec[u8]] for Stdio`**

- `fn from(b: Vec[u8]) -> Stdio`

**`impl From[ChildStdout] for Stdio`**

- `fn from(mut o: ChildStdout) -> Stdio`

**`impl From[ChildStderr] for Stdio`**

- `fn from(mut o: ChildStderr) -> Stdio`

```tsurugi
pub struct ChildStdin
```
子の標準入力へ書く端（io.Write）。drop で閉じる（子は入力の終わりを読む）

```tsurugi
pub struct ChildStdout
```
子の標準出力を読む端（io.Read）

```tsurugi
pub struct ChildStderr
```
子の標準エラー出力を読む端（io.Read）

- `impl ChildStdout { fn take(&mut self) -> i64 { let h = self.h; self.h = -1; h } }`
- `impl ChildStderr { fn take(&mut self) -> i64 { let h = self.h; self.h = -1; h } }`
**`impl std.io.Write for ChildStdin`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, std.io.Error]`
- `fn flush(&mut self) -> Result[(), std.io.Error]`

**`impl std.io.Read for ChildStdout`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, std.io.Error]`

**`impl std.io.Read for ChildStderr`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, std.io.Error]`

- `impl std.ops.Drop for ChildStdin { fn drop(&mut self) { unsafe { std.sys.tsr_pipe_close(self.h) } } }`
- `impl std.ops.Drop for ChildStdout { fn drop(&mut self) { unsafe { std.sys.tsr_pipe_close(self.h) } } }`
- `impl std.ops.Drop for ChildStderr { fn drop(&mut self) { unsafe { std.sys.tsr_pipe_close(self.h) } } }`
```tsurugi
@derive(Debug, Clone)
pub struct Output
```
子プロセスの実行結果（output の戻り値）

**`impl Output`**

- `pub fn success(&self) -> bool`

```tsurugi
@derive(Clone, Copy, Debug, Eq)
pub struct Limits
```
起動するプロセスの指定。`Command.new("tsr").arg("build").current_dir(d)` のように値を受け取って返す形で組み立てる。 子プロセスの資源の上限（Command.limits）。0 は上限なし。 - cpu_pct：CPU 時間の割合（1〜99%。子孫を含むプロセスグループ全体） - memory_mib：メモリ（Linux はヒープなどの書込み可能な領域、Kura はヒープの大きさ） - net_kbps：外部通信の帯域（キロビット毎秒。Kura だけで強制。Linux では効かない） - low_priority：優先度を下げる（利用者の操作を妨げない、他ノード向けの計算など）

**`impl Limits`**

- `pub fn none() -> Limits`
- `pub fn is_none(&self) -> bool`
- `fn hand_over(&self)`

```tsurugi
pub struct Command
```
spawn は起動して待たない（作業ディレクトリ・環境変数・標準入出力の指定を使う。時間の上限・資源の上限は output と start だけが使う）。 start は output と同じ指定で起動して待たず、Process.poll で終わったかを見る（結果は output と同じ形）。 output と start は標準出力・標準エラー出力を常に集め、標準入力はバイト列を指定したときだけ渡す（ほかは空）

**`impl Command`**

- `pub fn new(program: &str) -> Command`
- `pub fn arg(mut self, a: &str) -> Command`
- `pub fn args(mut self, a: &[]&str) -> Command`
- `pub fn current_dir(mut self, dir: &str) -> Command` — 作業ディレクトリ（空なら親と同じ）
- `pub fn env(mut self, key: &str, value: &str) -> Command` — 環境変数を追加・上書きする
- `pub fn stdin[S: Into[Stdio]](mut self, s: S) -> Command` — 標準入力：バイト列（`b"text"`・`&[]u8`・`Vec[u8]`）を渡すか、Stdio（inherit・null・piped、ほかの子の出力）を指定する
- `pub fn stdout(mut self, s: Stdio) -> Command` — 標準出力の指定（spawn の既定は受け継ぐ。output・start は常に集める）
- `pub fn stderr(mut self, s: Stdio) -> Command` — 標準エラー出力の指定（同上）
- `fn input(&self) -> &[]u8` — output・start に渡す入力（バイト列を指定したときだけ。ほかの指定では data は空）
- `pub fn timeout_ms(mut self, ms: u64) -> Command` — 時間の上限（0 は無制限）。超えたらプロセスグループごと強制終了する
- `pub fn timeout(mut self, d: std.time.Duration) -> Command` — 時間の上限を Duration で（ミリ秒に切り上げる。0 は無制限）
- `pub fn limits(mut self, l: Limits) -> Command` — 資源の上限（output と start だけが使う）
- `pub fn status(&self) -> Result[ExitStatus, std.io.Error]` — 起動して待たずに返す。標準入出力は stdin・stdout・stderr の指定どおり（既定は受け継ぐ）。 標準入力にバイト列を指定したときは、std が書いて閉じる（4 KiB を超えれば別のスレッドで。Child.stdin は None）。 プログラムが見つからない・実行できないときは Err 標準入出力を受け継いで実行し、終わるまで待って終わり方を返す。起動できなければ Err（見つからないプログラムは NotFound）
- `pub fn spawn(&self) -> Result[Child, std.io.Error]` — 起動して待たずに返す。起動できなければ Err（見つからないプログラムは NotFound、引数・環境変数の NUL は InvalidInput）
- `pub fn start(&self) -> Result[Process, StartError]` — 起動して待たずに返す。作業ディレクトリ・環境変数・標準入力・時間の上限は output と同じに使い、 結果は Process.poll で受け取る（終わるまで標準出力・標準エラー出力を集める）
- `pub fn output(&self) -> Result[Output, std.io.Error]` — 実行して終了を待ち、標準出力・標準エラー出力を集める。起動できなければ Err（見つからないプログラムは終了コード 127）

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum StartError
```
Command.start が起動できなかった理由

```tsurugi
pub struct Process
```
Command.start で起動した、待たずに扱う子プロセス。poll を終わるまで呼ぶ（呼ばないと資源が残る）

**`impl Process`**

- `pub fn poll(&mut self, wait_ms: i32) -> Option[Output]` — 終わっていれば結果を返す。wait_ms のあいだ出力か終了を待つ（0 なら待たない）。 起動できなかったプログラムは終了コード 127
- `pub fn is_done(&self) -> bool` — 終わったか（poll が結果を返したか）
- `pub fn kill(&mut self)` — 強制終了する（プロセスグループごと）。結果はその後の poll で受け取る
- `pub fn wait(&mut self) -> Output` — 終わるまで待つ

```tsurugi
pub fn id() -> i64
```
現在のプロセスの ID

```tsurugi
pub struct Supervisor
```
子プロセスを監視し、異常終了したら再起動する（L-E-06）。 window_ms の間に max_restarts 回を超えて異常終了したら、再起動をやめて諦める

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum SupervisorEvent
```
Supervisor.poll の結果

**`impl Supervisor`**

- `pub fn new(command: Command, max_restarts: usize, window_ms: u64) -> Supervisor`
- `pub fn start(&mut self) -> Result[(), std.error.Error]`
- `pub fn pid(&self) -> Option[i64]`
- `pub fn gave_up(&self) -> bool`
- `pub fn poll(&mut self) -> SupervisorEvent` — 子プロセスの状態を確かめ、必要なら再起動する
- `pub fn stop(&mut self)` — 子プロセスを止める

## `std.env`

コマンドライン引数・環境変数

```tsurugi
pub fn args() -> Vec[String]
```

```tsurugi
pub fn var(name: &str) -> Option[String]
```

```tsurugi
pub fn var_os(name: &str) -> Option[String]
```
環境変数の値。var と違い、正しい UTF-8 でない部分は置き換え文字（U+FFFD）にして返す（OsString は持たない）

```tsurugi
pub fn vars() -> Vars
```
すべての環境変数の (名前, 値) の組（呼んだ時点の写し）。名前・値が UTF-8 でない項目は置き換え文字で表す

```tsurugi
pub unsafe fn set_var(name: &str, value: &str)
```
環境変数を設定する（あれば置き換える）。このプロセスと、以後に起動する子プロセスに見える。  # Safety 環境は全体で1つの共有された値なので、他のスレッド（C のライブラリを含む）が同時に環境変数を読み書きしていないこと。 スレッドを起動する前（main の始めなど）に呼ぶのが安全である（§13.9.1）

```tsurugi
pub unsafe fn remove_var(name: &str)
```
環境変数を消す（なければ何もしない）。  # Safety set_var と同じ

```tsurugi
pub fn current_dir() -> Result[String, std.io.Error]
```
現在の作業ディレクトリ（std.fs.current_dir と同じ）

```tsurugi
pub fn set_current_dir[P: AsRef[std.path.Path]](path: P) -> Result[(), std.io.Error]
```
作業ディレクトリを変える。以後の相対パスはここから解釈する（プロセス全体に効く）

```tsurugi
pub struct Vars
```
`vars()` が返す反復子

**`impl Iterator for Vars`**

- `type Item = (String, String)`
- `fn next(&mut self) -> Option[(String, String)]`

## `std.fs`

ファイル入出力（v0.1 は全体の読み書きと、ディレクトリ・ファイルの基本操作）。 パスは `AsRef[Path]` を実装する値（`&str`・`String`・`Path`・`PathBuf` とその参照）で渡す（§13.9.3）

```tsurugi
pub type IoError = std.io.Error
```
ファイル・ディレクトリの操作の誤り。`std.io.Error` の別名（v1.102 で統一した、§13.9.1）。 `kind()` で種類（`NotFound`・`PermissionDenied`・`AlreadyExists` など）、`raw_os_error()` で OS の番号を得る

```tsurugi
pub fn read_to_string[P: AsRef[Path]](path: P) -> Result[String, std.io.Error]
```

```tsurugi
pub fn write[P: AsRef[Path]](path: P, data: &str) -> Result[(), std.io.Error]
```

```tsurugi
pub fn read[P: AsRef[Path]](path: P) -> Result[Vec[u8], std.io.Error]
```
ファイル全体をバイト列として読む

```tsurugi
pub fn write_bytes[P: AsRef[Path]](path: P, data: &[]u8) -> Result[(), std.io.Error]
```
バイト列をファイルに書く（既存の内容は置き換える）

```tsurugi
pub fn write_private[P: AsRef[Path]](path: P, data: &[]u8) -> Result[(), std.io.Error]
```
所有者だけが読み書きできる権限（0600）でバイト列を書く

```tsurugi
pub fn exists[P: AsRef[Path]](path: P) -> bool
```
パスが存在するか

```tsurugi
pub fn is_dir[P: AsRef[Path]](path: P) -> bool
```
パスがディレクトリか

```tsurugi
pub fn create_dir_all[P: AsRef[Path]](path: P) -> Result[(), std.io.Error]
```
ディレクトリを親から順に作る（既にあれば何もしない）

```tsurugi
pub fn remove_file[P: AsRef[Path]](path: P) -> Result[(), std.io.Error]
```

```tsurugi
pub fn rename[P: AsRef[Path], Q: AsRef[Path]](from: P, to: Q) -> Result[(), std.io.Error]
```

```tsurugi
@derive(Debug, Clone, Eq)
pub struct DirEntry
```
ディレクトリの1項目（read_dir の結果）

```tsurugi
pub fn read_dir[P: AsRef[Path]](path: P) -> Result[Vec[DirEntry], std.io.Error]
```
ディレクトリの項目を名前順に返す（"." と ".." は含まない）

```tsurugi
pub fn remove_dir_all[P: AsRef[Path]](path: P) -> Result[(), std.io.Error]
```
ディレクトリを中身ごと削除する（存在しなければ何もしない）

```tsurugi
pub fn current_dir() -> Result[String, std.io.Error]
```
現在の作業ディレクトリ

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct FileType
```
ファイルの種類

**`impl FileType`**

- `pub fn is_file(&self) -> bool`
- `pub fn is_dir(&self) -> bool`
- `pub fn is_symlink(&self) -> bool` — シンボリックリンク（symlink_metadata のときだけ。metadata はリンクの先を調べる）

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Metadata
```
ファイル・ディレクトリの情報（`metadata` を呼んだ時点のもの）

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Permissions
```
ファイルの許可（§13.9.1）。Unix の許可の bit（`0o644` など）を持つ。Windows では読み取り専用の属性から作り、 設定するときは書込みの bit だけを読み取り専用の属性に写す

**`impl Permissions`**

- `pub fn from_mode(mode: u32) -> Permissions` — 許可の bit から作る
- `pub fn mode(&self) -> u32` — 許可の bit（`0o7777` の範囲）
- `pub fn set_mode(&mut self, mode: u32)`
- `pub fn readonly(&self) -> bool` — 書込みの bit（所有者・グループ・その他）がどれも立っていないか
- `pub fn set_readonly(&mut self, readonly: bool)` — true なら書込みの bit をすべて落とし、false ならすべて立てる（Rust と同じく、その他の利用者も書けるようになる）

**`impl Metadata`**

- `pub fn permissions(&self) -> Permissions` — 許可
- `pub fn file_type(&self) -> FileType`
- `pub fn is_file(&self) -> bool`
- `pub fn is_dir(&self) -> bool`
- `pub fn is_symlink(&self) -> bool`
- `pub fn len(&self) -> u64` — 大きさ（バイト数）
- `pub fn modified(&self) -> std.time.SystemTime` — 最後に内容を変えた時刻
- `pub fn readonly(&self) -> bool` — 書込みが禁じられているか（Unix では書込みの許可の bit がどれも立っていない）

```tsurugi
pub fn metadata[P: AsRef[Path]](path: P) -> Result[Metadata, std.io.Error]
```
パスの情報。シンボリックリンクはたどった先を調べる

```tsurugi
pub fn symlink_metadata[P: AsRef[Path]](path: P) -> Result[Metadata, std.io.Error]
```
パスの情報。シンボリックリンクはたどらず、リンクそのものを調べる

```tsurugi
pub fn create_dir[P: AsRef[Path]](path: P) -> Result[(), std.io.Error]
```
ディレクトリを1つ作る（親がなければ、またはすでにあれば誤り。途中も作るには create_dir_all）

```tsurugi
pub fn remove_dir[P: AsRef[Path]](path: P) -> Result[(), std.io.Error]
```
空のディレクトリを消す（中身があれば誤り。中身ごと消すには remove_dir_all）

```tsurugi
pub fn copy[P: AsRef[Path], Q: AsRef[Path]](from: P, to: Q) -> Result[u64, std.io.Error]
```
ファイルの内容（と許可）を写し、写したバイト数を返す。写す先はあれば上書きする

```tsurugi
pub fn set_permissions[P: AsRef[Path]](path: P, perm: Permissions) -> Result[(), std.io.Error]
```
許可を設定する（Unix では chmod。シンボリックリンクはたどる）

```tsurugi
pub fn symlink[P: AsRef[Path], Q: AsRef[Path]](original: P, link: Q) -> Result[(), std.io.Error]
```
シンボリックリンク link を作り、original を指す。original は書いたまま記録する（相対パスなら link のある ディレクトリから見た位置）。link がすでにあれば誤り。Windows では original がディレクトリならディレクトリへのリンクにする

```tsurugi
pub fn hard_link[P: AsRef[Path], Q: AsRef[Path]](original: P, link: Q) -> Result[(), std.io.Error]
```
ハードリンク link を作り、original と同じファイルを指す（ディレクトリには作れない）

```tsurugi
pub fn read_link[P: AsRef[Path]](path: P) -> Result[std.path.PathBuf, std.io.Error]
```
シンボリックリンクが記録している行き先（たどらずに、書かれたまま返す）。リンクでなければ誤り（InvalidInput）。 Windows では v0.1 は対応しない（誤りを返す）

```tsurugi
pub struct File
```
開いたファイル。位置を指定して読み書きする（大きなファイルを全体を読まずに扱う）

**`impl File`**

- `pub fn open[P: AsRef[Path]](path: P) -> Result[File, std.io.Error]` — 読込み用に開く
- `pub fn open_rw[P: AsRef[Path]](path: P) -> Result[File, std.io.Error]` — 読み書き用に開く（なければ所有者だけが読み書きできる権限で作る）
- `pub fn create[P: AsRef[Path]](path: P) -> Result[File, std.io.Error]` — 書込み用に作る（あれば中身を空にする）。`io.Write` で先頭から順に書く
- `pub fn options() -> OpenOptions` — 開き方を細かく指定する `OpenOptions`（`File.options().append(true).open(p)`）
- `pub fn create_new[P: AsRef[Path]](path: P) -> Result[File, std.io.Error]` — 新しく作る。すでにあれば AlreadyExists（読み書き用）
- `pub fn set_len(&self, size: u64) -> Result[(), std.io.Error]` — 長さを変える（短くすれば切り詰め、長くすれば 0 で埋める）。位置は変えない
- `pub fn stream_position(&self) -> u64` — `io.Read`・`io.Write` で次に読み書きする位置（`io.Seek.stream_position` と違い、失敗しない）
- `pub fn seek_to(&mut self, pos: u64)` — `io.Read`・`io.Write` で次に読み書きする位置を変える
- `pub fn len(&self) -> Result[u64, std.io.Error]`
- `pub fn read_at(&self, off: u64, len: usize) -> Result[Vec[u8], std.io.Error]` — off から最大 len バイトを読む（ファイルの終わりでは短くなる）
- `pub fn write_at(&self, off: u64, data: &[]u8) -> Result[(), std.io.Error]`
- `pub fn sync(&self) -> Result[(), std.io.Error]`

**`impl std.io.Read for File`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, std.io.Error]`

**`impl std.io.Write for File`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, std.io.Error]`
- `fn flush(&mut self) -> Result[(), std.io.Error]`

**`impl std.io.Seek for File`**

- `fn seek(&mut self, pos: std.io.SeekFrom) -> Result[u64, std.io.Error]`

**`impl std.ops.Drop for File`**

- `fn drop(&mut self)`

```tsurugi
@derive(Debug, Clone)
pub struct OpenOptions
```
ファイルの開き方。`OpenOptions.new()` は何も許さないので、`read`・`write`・`append` の少なくとも1つを指定する

**`impl OpenOptions`**

- `pub fn new() -> OpenOptions`
- `pub fn read(&mut self, on: bool) -> &mut OpenOptions` — 読めるようにする
- `pub fn write(&mut self, on: bool) -> &mut OpenOptions` — 書けるようにする
- `pub fn append(&mut self, on: bool) -> &mut OpenOptions` — 書けるようにし、`io.Write` の書込みをいつも終わりに足す（`write_at` は指定した位置に書く）
- `pub fn truncate(&mut self, on: bool) -> &mut OpenOptions` — 開くときに中身を空にする（write が必要。append とは併用できない）
- `pub fn create(&mut self, on: bool) -> &mut OpenOptions` — なければ作る（write か append が必要）
- `pub fn create_new(&mut self, on: bool) -> &mut OpenOptions` — 必ず新しく作る。すでにあれば AlreadyExists（create・truncate より優先。write か append が必要）
- `pub fn open[P: AsRef[Path]](&self, path: P) -> Result[File, std.io.Error]` — 指定した開き方で開く。組合せが正しくなければ InvalidInput

```tsurugi
pub fn canonicalize[P: AsRef[Path]](path: P) -> Result[std.path.PathBuf, std.io.Error]
```
正規の絶対パス：作業ディレクトリを基準にし、`.`・`..`・シンボリックリンクを解く。なければ NotFound

## `std.time`

時刻と時間の長さ（§13.9.1）

```tsurugi
@derive(Clone, Copy, Eq, Ord, Hash, Default)
pub struct Duration
```
時間の長さ（秒とナノ秒。負にならない）。`Instant` の差や `std.thread.sleep` に使う

**`impl Duration`**

- `pub const ZERO: Duration = Duration`
- `pub const MAX: Duration = Duration`
- `pub const SECOND: Duration = Duration`
- `pub const MILLISECOND: Duration = Duration`
- `pub const MICROSECOND: Duration = Duration`
- `pub const NANOSECOND: Duration = Duration`
- `@track_caller pub fn new(secs: u64, nanos: u32) -> Duration` — secs 秒と nanos ナノ秒。nanos が 1 秒以上なら秒に繰り上げる（秒があふれればパニック）
- `pub fn from_secs(secs: u64) -> Duration`
- `pub fn from_millis(ms: u64) -> Duration`
- `pub fn from_micros(us: u64) -> Duration`
- `pub fn from_nanos(ns: u64) -> Duration`
- `@track_caller pub fn from_secs_f64(secs: f64) -> Duration` — 秒の浮動小数点数から作る。負・NaN・表せないほど大きい値はパニック
- `pub fn from_secs_f32(secs: f32) -> Duration`
- `pub fn try_from_secs_f64(secs: f64) -> Option[Duration]` — 秒の浮動小数点数から作る。負・NaN・表せないほど大きい値なら None
- `pub fn is_zero(&self) -> bool`
- `pub fn as_secs(&self) -> u64` — 秒の部分（端数を切り捨てた秒数）
- `pub fn subsec_millis(&self) -> u32` — 1 秒未満の部分（ミリ秒・マイクロ秒・ナノ秒）
- `pub fn subsec_micros(&self) -> u32`
- `pub fn subsec_nanos(&self) -> u32`
- `pub fn as_millis(&self) -> u128` — 全体をミリ秒・マイクロ秒・ナノ秒で（端数は切り捨て）
- `pub fn as_micros(&self) -> u128`
- `pub fn as_nanos(&self) -> u128`
- `pub fn as_secs_f64(&self) -> f64`
- `pub fn as_secs_f32(&self) -> f32`
- `pub fn as_millis_f64(&self) -> f64`
- `pub fn checked_add(self, rhs: Duration) -> Option[Duration]` — 足し算・引き算・掛け算・割り算。あふれる（引き算では負になる・0 で割る）なら None
- `pub fn checked_sub(self, rhs: Duration) -> Option[Duration]`
- `pub fn checked_mul(self, rhs: u32) -> Option[Duration]`
- `pub fn checked_div(self, rhs: u32) -> Option[Duration]`
- `pub fn saturating_add(self, rhs: Duration) -> Duration` — あふれるなら Duration.MAX、負になるなら Duration.ZERO
- `pub fn saturating_sub(self, rhs: Duration) -> Duration`
- `pub fn saturating_mul(self, rhs: u32) -> Duration`
- `pub fn abs_diff(self, other: Duration) -> Duration` — 2 つの長さの差（大きい方から小さい方を引く）
- `pub fn mul_f64(self, rhs: f64) -> Duration` — 浮動小数点数倍・浮動小数点数で割る（結果が負・NaN・大きすぎればパニック）
- `pub fn div_f64(self, rhs: f64) -> Duration`
- `pub fn div_duration_f64(self, rhs: Duration) -> f64` — 2 つの長さの比

**`impl Add for Duration`**

- `type Output = Duration`
- `fn add(self, rhs: Duration) -> Duration`

**`impl Sub for Duration`**

- `type Output = Duration`
- `fn sub(self, rhs: Duration) -> Duration`

**`impl Mul[u32] for Duration`**

- `type Output = Duration`
- `fn mul(self, rhs: u32) -> Duration`

**`impl Mul[Duration] for u32`**

- `type Output = Duration`
- `fn mul(self, rhs: Duration) -> Duration`

**`impl Div[u32] for Duration`**

- `type Output = Duration`
- `fn div(self, rhs: u32) -> Duration`

**`impl AddAssign for Duration`**

- `fn add_assign(&mut self, rhs: Duration)`

**`impl SubAssign for Duration`**

- `fn sub_assign(&mut self, rhs: Duration)`

**`impl MulAssign[u32] for Duration`**

- `fn mul_assign(&mut self, rhs: u32)`

**`impl DivAssign[u32] for Duration`**

- `fn div_assign(&mut self, rhs: u32)`

**`impl std.iter.Sum[Duration] for Duration`**

- `fn sum[I: std.iter.Iterator[Item = Duration]](mut it: I) -> Duration`

**`impl['a] std.iter.Sum[&'a Duration] for Duration`**

- `fn sum[I: std.iter.Iterator[Item = &'a Duration]](mut it: I) -> Duration`

**`impl Debug for Duration`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

**`impl Display for Duration`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq, Ord, Hash)
pub struct Instant
```
単調時計の時刻。経過時間の計測に使う（OS の時刻合わせの影響を受けない）

**`impl Instant`**

- `pub fn now() -> Instant`
- `pub fn elapsed(&self) -> Duration` — この時刻から今までの経過時間
- `pub fn elapsed_ns(&self) -> u64`
- `pub fn elapsed_ms(&self) -> u64`
- `pub fn duration_since(&self, earlier: Instant) -> Duration` — earlier から self までの時間。earlier の方が後なら Duration.ZERO
- `pub fn checked_duration_since(&self, earlier: Instant) -> Option[Duration]` — earlier から self までの時間。earlier の方が後なら None
- `pub fn saturating_duration_since(&self, earlier: Instant) -> Duration`
- `pub fn checked_add(&self, d: Duration) -> Option[Instant]` — d だけ後・前の時刻。表せなければ None
- `pub fn checked_sub(&self, d: Duration) -> Option[Instant]`

**`impl Add[Duration] for Instant`**

- `type Output = Instant`
- `fn add(self, d: Duration) -> Instant`

**`impl Sub[Duration] for Instant`**

- `type Output = Instant`
- `fn sub(self, d: Duration) -> Instant`

**`impl Sub for Instant`**

- `type Output = Duration`
- `fn sub(self, earlier: Instant) -> Duration`

**`impl AddAssign[Duration] for Instant`**

- `fn add_assign(&mut self, d: Duration)`

**`impl SubAssign[Duration] for Instant`**

- `fn sub_assign(&mut self, d: Duration)`

```tsurugi
@derive(Debug, Clone, Copy, Eq, Ord, Hash)
pub struct SystemTime
```
実時間（UNIX 時刻）。単調ではなく、OS の時刻合わせで戻ることがある

```tsurugi
pub const UNIX_EPOCH: SystemTime = SystemTime
```
UNIX 時刻の起点（1970-01-01 00:00:00 UTC）

**`impl SystemTime`**

- `pub const UNIX_EPOCH: SystemTime = SystemTime`
- `pub fn now() -> SystemTime`
- `pub fn unix_secs(&self) -> u64`
- `pub fn unix_ms(&self) -> u64`
- `pub fn unix_ns(&self) -> u64`
- `pub fn duration_since(&self, earlier: SystemTime) -> Result[Duration, SystemTimeError]` — earlier から self までの時間。earlier の方が後なら、その差を持つ SystemTimeError
- `pub fn elapsed(&self) -> Result[Duration, SystemTimeError]` — この時刻から今までの経過時間（時刻合わせで戻っていれば SystemTimeError）
- `pub fn checked_add(&self, d: Duration) -> Option[SystemTime]`
- `pub fn checked_sub(&self, d: Duration) -> Option[SystemTime]`

**`impl Add[Duration] for SystemTime`**

- `type Output = SystemTime`
- `fn add(self, d: Duration) -> SystemTime`

**`impl Sub[Duration] for SystemTime`**

- `type Output = SystemTime`
- `fn sub(self, d: Duration) -> SystemTime`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct SystemTimeError
```
`SystemTime.duration_since` で、起点の方が後だったときの誤り。`duration()` はその差

**`impl SystemTimeError`**

- `pub fn duration(&self) -> Duration`

**`impl Display for SystemTimeError`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

```tsurugi
pub fn unix_secs() -> u64
```
現在の UNIX 時刻（秒）

```tsurugi
pub fn unix_ms() -> u64
```
現在の UNIX 時刻（ミリ秒）

## `std.thread`

スレッド（§7.12）  `spawn(f)` は f を新しいスレッドで実行し、`JoinHandle` を返す。`join()` はスレッドの終了を待って f の戻り値を返す。 f と戻り値はスレッドをまたいで移るので `Send` を満たし、借用を含まない（`'static`）必要がある。 スレッドを共有したいデータは `std.sync.Arc` で包み、変更するなら `std.sync.Mutex` などで保護する。 スレッドの中でパニックすると、プロセス全体がパニックの終了コードで終わる。

```tsurugi
pub struct JoinHandle[T]
```
実行中のスレッド。`join()` で終了を待ち、戻り値を受け取る。join せずに drop すると、スレッドは切り離されて動き続ける

```tsurugi
@track_caller
pub fn spawn[F: FnOnce() -> T + Send + 'static, T: Send + 'static](f: F) -> JoinHandle[T]
```

```tsurugi
@derive(Debug, Clone, Copy, Eq, Hash, Ord)
pub struct ThreadId(u64)
```
スレッドの識別子。プロセスの中で一意で、再利用しない。最初のスレッド（main）は 1

```tsurugi
@derive(Clone)
pub struct Thread
```
スレッドへの共有の取っ手。`current()`・`JoinHandle.thread()` で得て、`id`・`name`・`unpark` を使う。複製は安い（参照数）

**`impl Thread`**

- `fn new_inner(id: ThreadId, name: Option[String]) -> Thread`
- `fn new_named(name: Option[String]) -> Thread`
- `fn new_unnamed() -> Thread`
- `pub fn id(&self) -> ThreadId` — スレッドの識別子
- `pub fn name(&self) -> Option[&str]` — `Builder.name` で付けた名前。最初のスレッドは `"main"`、名前のないスレッドは None
- `pub fn unpark(&self)` — このスレッドの `park` を起こす。止まっていなければ、次の `park` がすぐ戻る（許可は1つまでで、重ねても増えない）

**`impl std.fmt.Debug for Thread`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn current() -> Thread
```
今のスレッドへの取っ手

```tsurugi
pub fn park()
```
許可（`unpark`）があるまで今のスレッドを止める。許可があればそれを使ってすぐ戻る。 理由なく戻ることもあるので、条件を確かめながら繰り返し呼ぶ

```tsurugi
pub fn park_timeout(d: std.time.Duration)
```
`park` と同じだが、d が過ぎれば許可がなくても戻る

```tsurugi
pub struct Builder
```
スレッドの作り方を指定する。`Builder.new().name(String.from("w")).spawn(f)`

**`impl Builder`**

- `pub fn new() -> Builder`
- `pub fn name(self, name: String) -> Builder` — スレッドの名前（`Thread.name()` で見える）
- `pub fn stack_size(self, size: usize) -> Builder` — スタックの大きさの希望（バイト）。今の処理系は記録するだけで、既定の大きさを使う
- `pub fn spawn[F: FnOnce() -> T + Send + 'static, T: Send + 'static](self, f: F) -> Result[JoinHandle[T], std.io.Error]` — f を新しいスレッドで実行する。スレッドを作れなければ Err（`spawn` はパニックする）
- `pub fn spawn_scoped['scope, 'env, F: FnOnce() -> T + Send + 'env, T: Send + 'env](self, s: &'scope Scope['env], f: F) -> Result[ScopedJoinHandle[T], std.io.Error]` — スコープ付きスレッドとして f を実行する（§7.12.9）

**`impl[T] JoinHandle[T]`**

- `pub fn thread(&self) -> &Thread` — このスレッドへの取っ手
- `pub fn is_finished(&self) -> bool` — スレッドが終わったか（待たずに確かめる）
- `pub fn join(self) -> T` — スレッドの終了を待ち、戻り値を返す

**`impl[T] Drop for JoinHandle[T]`**

- `fn drop(&mut self)`

```tsurugi
pub fn sleep(d: std.time.Duration)
```
現在のスレッドを d だけ止める（ナノ秒で表せないほど長ければ、表せる最大まで）

```tsurugi
pub fn sleep_until(t: std.time.Instant)
```
現在のスレッドを、時刻 t（`time.Instant`）まで止める。t が過ぎていればすぐ戻る

```tsurugi
pub fn sleep_ms(ms: u64)
```
現在のスレッドを ms ミリ秒止める

```tsurugi
pub fn sleep_ns(ns: u64)
```
現在のスレッドを ns ナノ秒止める

```tsurugi
pub fn yield_now()
```
他のスレッドに実行を譲る

```tsurugi
pub fn available_parallelism() -> usize
```
同時に実行できるスレッドの数の目安（CPU の数）

```tsurugi
pub struct Scope['env]
```
`scope` の中でスレッドを起動するためのもの。`s.spawn(f)` の f は、scope の外の局所変数を借用できる。 'env は借用できるデータの生存期間で、Scope['env] は 'env について不変である

```tsurugi
pub struct ScopedJoinHandle[T]
```
スコープ付きスレッドの終了を待ち、戻り値を受け取るもの。join しなくても、scope が戻る前にスレッドは終わる

```tsurugi
pub fn scope['env, T, F: FnOnce(&'env Scope['env]) -> T](f: F) -> T
```
スコープ付きスレッドを使う区間を作る。f には `&Scope` が渡され、`s.spawn(…)` で起動したスレッドは scope の外の局所変数を借用できる。scope は、f が戻った後、起動されたすべてのスレッドの終了を待ってから f の戻り値を返す  ``` let mut v = Vec.new() let n = 3 std.thread.scope(|s| { s.spawn(|| v.push(n)) }) ```

**`impl['env] Scope['env]`**

- `@track_caller pub fn spawn[F: FnOnce() -> T + Send + 'env, T: Send + 'env](&self, f: F) -> ScopedJoinHandle[T]` — f を新しいスレッドで実行する。f と戻り値は 'env の間有効なデータ（scope の外の局所変数への参照など）を借用できる

**`impl[T] ScopedJoinHandle[T]`**

- `pub fn thread(&self) -> &Thread` — このスレッドへの取っ手
- `pub fn is_finished(&self) -> bool` — スレッドが終わったか
- `pub fn join(self) -> T` — スレッドの終了を待ち、戻り値を返す

**`impl[T] Drop for ScopedJoinHandle[T]`**

- `fn drop(&mut self)`

```tsurugi
pub struct LocalKey[T: 'static]
```
スレッドごとに別の値を持つ大域変数。`static` で宣言し、`with` で今のスレッドの値を借りる。  ``` static COUNT: LocalKey[Cell[u32]] = LocalKey.new(|| Cell.new(0)) COUNT.with(|c| c.set(c.get() + 1)) ```  値は各スレッドで最初に使うときに `init` で作り、スレッドが終わるとき（`std.thread` で作ったスレッドは f が戻った後、 最初のスレッドは main が戻った後）に、作った順と逆の順に drop する。値を借りられるのは `with` に渡した関数の中だけで、 参照をその外へ持ち出すことはできない。T は Send でも Share でもなくてよい（ほかのスレッドから見えないため）

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct AccessError
```
後始末の最中・後のスレッドで、まだ値のない LocalKey を使おうとした（`try_with` の誤り）

**`impl std.fmt.Display for AccessError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: 'static] LocalKey[T]`**

- `pub fn new(init: fn() -> T) -> LocalKey[T]` — init は各スレッドで最初に使うときに1回呼ぶ（捕捉のないクロージャも渡せる）
- `@track_caller pub fn with[R, F: FnOnce(&T) -> R](&'static self, f: F) -> R` — 今のスレッドの値への参照を f に渡し、f の結果を返す。後始末の最中・後で値がなければパニックする
- `@track_caller pub fn try_with[R, F: FnOnce(&T) -> R](&'static self, f: F) -> Result[R, AccessError]` — with と同じだが、後始末の最中・後で値がなければ Err(AccessError)（f は呼ばない）

**`impl[T: Copy + 'static] LocalKey[std.cell.Cell[T]]`**

- `pub fn get(&'static self) -> T` — 今のスレッドの値を写して返す
- `pub fn set(&'static self, v: T)` — 今のスレッドの値を v にする
- `pub fn replace(&'static self, v: T) -> T` — 今のスレッドの値を v にして、前の値を返す

**`impl[T: 'static] LocalKey[std.cell.RefCell[T]]`**

- `pub fn with_borrow[R, F: FnOnce(&T) -> R](&'static self, f: F) -> R` — 今のスレッドの値を共有で借りて f に渡す（可変で借りられていればパニック）
- `pub fn with_borrow_mut[R, F: FnOnce(&mut T) -> R](&'static self, f: F) -> R` — 今のスレッドの値を可変で借りて f に渡す（借りられていればパニック）
- `pub fn set(&'static self, v: T)` — 今のスレッドの値を v にする
- `pub fn replace(&'static self, v: T) -> T` — 今のスレッドの値を v にして、前の値を返す

**`impl[T: Default + 'static] LocalKey[std.cell.RefCell[T]]`**

- `pub fn take(&'static self) -> T` — 今のスレッドの値を既定の値にして、前の値を返す

## `std.sync`

スレッド間の共有と同期（§7.12）  - `Arc[T]`：スレッド間で共有できる参照カウント（参照数をアトミックに数える `Rc`）。`Weak[T]` はその弱参照 - `Mutex[T]`：中身への排他的なアクセスを与えるロック。`lock()` が返す `MutexGuard` が生きている間だけ中身に触れられる - `Condvar`：条件が成り立つまで Mutex を手放して待つ - `RwLock[T]`：複数の読み手か1つの書き手に中身へのアクセスを与えるロック - `channel()`：複数の送り手から1つの受け手へ値を送る通路（`Sender`・`Receiver`）。`sync_channel(n)` は容量に上限のある通路（`SyncSender`）

```tsurugi
pub struct Arc[T]
```
スレッド間で共有できる参照カウント。中身は共有参照 `&T` でしか触れられないので、 変更するには `Mutex`・アトミック型などと組み合わせる

```tsurugi
pub struct Weak[T]
```
中身を生かさない Arc の参照。`upgrade()` で、中身がまだ生きていれば `Arc` を得られる

**`impl[T] Arc[T]`**

- `pub fn new(v: T) -> Arc[T]`
- `fn inner(&self) -> &ArcHeader`
- `pub fn strong_count(this: &Arc[T]) -> usize`
- `pub fn weak_count(this: &Arc[T]) -> usize`
- `pub fn downgrade(this: &Arc[T]) -> Weak[T]` — 弱参照を作る
- `pub fn ptr_eq(a: &Arc[T], b: &Arc[T]) -> bool` — 2つの Arc が同じ領域を指すか
- `pub fn get_mut(this: &mut Arc[T]) -> Option[&mut T]` — 他に強参照も弱参照もなければ、中身への可変参照を返す
- `pub fn try_unwrap(this: Arc[T]) -> Result[T, Arc[T]]` — 強参照が this だけなら中身を取り出す。そうでなければ this をそのまま返す
- `pub fn make_mut(this: &mut Arc[T]) -> &mut T where T: Clone` — 中身への可変参照を返す（書込み時の複製）。ほかに強参照があれば中身を複製した新しい領域に this を付け替え、 弱参照だけがあれば中身を新しい領域へ移して古い領域から切り離す（その弱参照の upgrade は以後 None）。 どちらもなければ複製せずにそのまま返す（§7.11）
- `pub fn unwrap_or_clone(this: Arc[T]) -> T where T: Clone` — 強参照が this だけなら中身を取り出し、そうでなければ中身を複製して返す（this は drop する）
- `pub fn get(&self) -> &T`

**`impl[T] Clone for Arc[T]`**

- `fn clone(&self) -> Arc[T]`

**`impl[T] std.ops.Deref for Arc[T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl[T] Drop for Arc[T]`**

- `fn drop(&mut self)`

**`impl[T: std.fmt.Debug] std.fmt.Debug for Arc[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.fmt.Display] std.fmt.Display for Arc[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: Eq] Eq for Arc[T]`**

- `fn eq(&self, other: &Arc[T]) -> bool`

**`impl[T] Weak[T]`**

- `pub fn new() -> Weak[T]` — どの値も指さない弱参照（upgrade は常に None）
- `pub fn upgrade(&self) -> Option[Arc[T]]` — 中身がまだ生きていれば、強参照を作って返す
- `pub fn strong_count(&self) -> usize` — 中身を指す強参照の数
- `pub fn weak_count(&self) -> usize` — 弱参照の数（強参照がなければ 0）
- `pub fn ptr_eq(&self, other: &Weak[T]) -> bool` — 2つの Weak が同じ領域を指すか

**`impl[T] Clone for Weak[T]`**

- `fn clone(&self) -> Weak[T]`

**`impl[T] Default for Weak[T]`**

- `fn default() -> Weak[T]`

**`impl[T] Drop for Weak[T]`**

- `fn drop(&mut self)`

**`impl[T] std.fmt.Debug for Weak[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Mutex[T]
```
中身への排他的なアクセスを与えるロック。`lock()` が返す `MutexGuard` を通して中身を読み書きし、 ガードを drop するとロックが外れる。ロック中にパニックするとプロセスが終わるため、ロックの「毒」状態はない

```tsurugi
pub struct MutexGuard['a, T]
```
`Mutex.lock` が返すロックの保持。drop するとロックが外れる

**`impl[T] Mutex[T]`**

- `pub fn new(v: T) -> Mutex[T]`
- `pub fn lock['a](&'a self) -> MutexGuard['a, T]` — ロックを取る。他のスレッドが持っていれば、外れるまで待つ。 同じスレッドで2回ロックすると、永久に待つ（デッドロック）
- `fn lock_contended(&self)`
- `pub fn try_lock['a](&'a self) -> Option[MutexGuard['a, T]]` — ロックが空いていれば取る。空いていなければ None
- `fn unlock(&self)`
- `pub fn get_mut(&mut self) -> &mut T` — `&mut self` は一意なので、ロックせずに可変参照を返せる
- `pub fn into_inner(self) -> T`

**`impl[T: Default] Default for Mutex[T]`**

- `fn default() -> Mutex[T]`

**`impl[T: std.fmt.Debug] std.fmt.Debug for Mutex[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, T] std.ops.Deref for MutexGuard['a, T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl['a, T] std.ops.DerefMut for MutexGuard['a, T]`**

- `fn deref_mut(&mut self) -> &mut T`

**`impl['a, T] Drop for MutexGuard['a, T]`**

- `fn drop(&mut self)`

**`impl['a, T: std.fmt.Debug] std.fmt.Debug for MutexGuard['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, T: std.fmt.Display] std.fmt.Display for MutexGuard['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Condvar
```
条件変数。Mutex で守った条件が成り立つまで、ロックを手放して待つ。 `wait` は通知がなくても戻ることがあるので、条件はループで確かめる（または `wait_while` を使う）

**`impl Condvar`**

- `pub fn new() -> Condvar`
- `pub fn wait['a, T](&self, guard: MutexGuard['a, T]) -> MutexGuard['a, T]` — ガードのロックを外して通知を待ち、ロックを取り直して返す
- `pub fn wait_while['a, T, F: FnMut(&mut T) -> bool](&self, guard: MutexGuard['a, T], mut cond: F) -> MutexGuard['a, T]` — cond が true の間、待ち続ける。戻ったときは cond が false でロックを持っている
- `pub fn wait_timeout['a, T](&self, guard: MutexGuard['a, T], dur: Duration) -> (MutexGuard['a, T], WaitTimeoutResult)` — ガードのロックを外して、通知か時間切れ（dur）を待ち、ロックを取り直して返す。 戻ったときに dur が過ぎていれば `timed_out()` が true（通知がなくても戻ることがあるので、条件はループで確かめる）
- `pub fn wait_timeout_while['a, T, F: FnMut(&mut T) -> bool](&self, guard: MutexGuard['a, T], dur: Duration, mut cond: F) -> (MutexGuard['a, T], WaitTimeoutResult)` — cond が true の間、時間切れ（dur）まで待ち続ける。時間切れのときにまだ cond が true なら `timed_out()` が true
- `fn wait_deadline['a, T](&self, guard: MutexGuard['a, T], deadline: Option[Instant]) -> (MutexGuard['a, T], WaitTimeoutResult)` — 期限 deadline（None なら期限なし）まで待つ
- `pub fn notify_one(&self)` — 待っているスレッドを1つ起こす
- `pub fn notify_all(&self)` — 待っているスレッドをすべて起こす

**`impl Default for Condvar`**

- `fn default() -> Condvar`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct WaitTimeoutResult
```
`Condvar.wait_timeout` の結果：時間切れで戻ったか

**`impl WaitTimeoutResult`**

- `pub fn timed_out(&self) -> bool`

```tsurugi
pub struct Barrier
```
n 個のスレッドが `wait` にそろうまで待ち合わせる。そろうと全員が進み、次の回に使える

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct BarrierWaitResult
```
`Barrier.wait` の結果。各回でちょうど1つのスレッドが leader になる

**`impl BarrierWaitResult`**

- `pub fn is_leader(&self) -> bool`

**`impl Barrier`**

- `pub fn new(n: usize) -> Barrier` — n 個のスレッドで待ち合わせる（n が 0 か 1 なら wait は待たない）
- `pub fn wait(&self) -> BarrierWaitResult` — ほかのスレッドがそろうまで待つ。最後に来たスレッドが leader

```tsurugi
pub struct RwLock[T]
```
複数の読み手か、1つの書き手に中身へのアクセスを与えるロック。 書き手が待っている間は新しい読み手を入れないので、読み手が絶えなくても書き手は飢えない。 同じスレッドで読みロックを持ったまま書きロックを取ると、永久に待つ（デッドロック）

```tsurugi
pub struct RwLockReadGuard['a, T]
```
`RwLock.read` が返す読みロックの保持

```tsurugi
pub struct RwLockWriteGuard['a, T]
```
`RwLock.write` が返す書きロックの保持

**`impl[T] RwLock[T]`**

- `pub fn new(v: T) -> RwLock[T]`
- `pub fn read['a](&'a self) -> RwLockReadGuard['a, T]` — 読みロックを取る。書き手が持っているか待っていれば、外れるまで待つ
- `pub fn try_read['a](&'a self) -> Option[RwLockReadGuard['a, T]]` — 読みロックが取れれば取る
- `pub fn write['a](&'a self) -> RwLockWriteGuard['a, T]` — 書きロックを取る。読み手か書き手がいれば、いなくなるまで待つ
- `pub fn try_write['a](&'a self) -> Option[RwLockWriteGuard['a, T]]` — 書きロックが取れれば取る
- `fn read_unlock(&self)`
- `fn write_unlock(&self)`
- `pub fn get_mut(&mut self) -> &mut T` — `&mut self` は一意なので、ロックせずに可変参照を返せる
- `pub fn into_inner(self) -> T`

**`impl[T: Default] Default for RwLock[T]`**

- `fn default() -> RwLock[T]`

**`impl[T: std.fmt.Debug] std.fmt.Debug for RwLock[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, T] std.ops.Deref for RwLockReadGuard['a, T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl['a, T] Drop for RwLockReadGuard['a, T]`**

- `fn drop(&mut self)`

**`impl['a, T] std.ops.Deref for RwLockWriteGuard['a, T]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl['a, T] std.ops.DerefMut for RwLockWriteGuard['a, T]`**

- `fn deref_mut(&mut self) -> &mut T`

**`impl['a, T] Drop for RwLockWriteGuard['a, T]`**

- `fn drop(&mut self)`

**`impl['a, T: std.fmt.Debug] std.fmt.Debug for RwLockReadGuard['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, T: std.fmt.Debug] std.fmt.Debug for RwLockWriteGuard['a, T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Sender[T]
```
値を送る側。複製して複数のスレッドから送れる。すべての Sender が drop されると、受け手の `recv` は Err を返す

```tsurugi
pub struct Receiver[T]
```
値を受け取る側

```tsurugi
pub struct SyncSender[T]
```
容量に上限のある通路の送り手（`sync_channel`）。容量がいっぱいなら `send` は空くまで待つ。 複製して複数のスレッドから送れる

```tsurugi
pub enum TrySendError[T]
```
`SyncSender.try_send` が送れなかった理由。送ろうとした値を返す

**`impl[T] std.fmt.Debug for TrySendError[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T] std.fmt.Display for TrySendError[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct SendError[T]
```
受け手が drop されていて送れなかった。送ろうとした値を返す

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct RecvError
```
すべての送り手が drop されていて、もう値が来ない

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum RecvTimeoutError
```
`recv_timeout` が値を返せなかった理由

**`impl std.fmt.Display for RecvTimeoutError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum TryRecvError
```
`try_recv` が値を返せなかった理由

**`impl[T] std.fmt.Debug for SendError[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T] std.fmt.Display for SendError[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Display for RecvError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn channel[T]() -> (Sender[T], Receiver[T])
```
送り手と受け手の組を作る。送った値は送った順に受け取られる（送り手ごと）。容量の上限はない

```tsurugi
pub fn sync_channel[T](cap: usize) -> (SyncSender[T], Receiver[T])
```
容量 cap の通路を作る。受け取られていない値が cap 個あると、`send` は受け手が取り出すまで待つ。 cap が 0 なら、受け手が `recv` で待っているときにだけ値を渡す（待ち合わせ）

**`impl[T] SyncSender[T]`**

- `pub fn send(&self, v: T) -> Result[(), SendError[T]]` — 値を送る。容量がいっぱいなら空くまで待つ。受け手が drop されていれば Err で値を返す
- `pub fn try_send(&self, v: T) -> Result[(), TrySendError[T]]` — 待たずに送る。容量がいっぱいか受け手がいなければ Err で値を返す

**`impl[T] Clone for SyncSender[T]`**

- `fn clone(&self) -> SyncSender[T]`

**`impl[T] Drop for SyncSender[T]`**

- `fn drop(&mut self)`

**`impl[T] Sender[T]`**

- `pub fn send(&self, v: T) -> Result[(), SendError[T]]` — 値を送る。受け手が drop されていれば Err で値を返す

**`impl[T] Clone for Sender[T]`**

- `fn clone(&self) -> Sender[T]`

**`impl[T] Drop for Sender[T]`**

- `fn drop(&mut self)`

**`impl[T] Queue[T]`**

- `fn len(&self) -> usize`
- `fn has_room(&self) -> bool` — もう1つ値を置けるか（容量 0 なら、待っている受け手の数より少なければ置ける）
- `fn pop(&mut self) -> Option[T]`

**`impl[T] Receiver[T]`**

- `pub fn recv(&self) -> Result[T, RecvError]` — 値が来るまで待って受け取る。すべての送り手が drop されていて、残っている値もなければ Err
- `pub fn recv_timeout(&self, dur: Duration) -> Result[T, RecvTimeoutError]` — 値が来るまで、最長 dur 待って受け取る
- `pub fn recv_deadline(&self, deadline: Instant) -> Result[T, RecvTimeoutError]` — 値が来るまで、期限 deadline まで待って受け取る
- `fn recv_until(&self, deadline: Option[Instant]) -> Result[T, RecvTimeoutError]`
- `pub fn try_recv(&self) -> Result[T, TryRecvError]` — 待たずに受け取る
- `pub fn iter['a](&'a self) -> Iter['a, T]` — すべての送り手が drop されるまで、来た値を順に返す反復子

**`impl[T] Drop for Receiver[T]`**

- `fn drop(&mut self)`

```tsurugi
pub struct Iter['a, T]
```
`Receiver.iter` が返す反復子

**`impl['a, T] std.iter.Iterator for Iter['a, T]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T] std.iter.IntoIterator for Receiver[T]`**

- `type Item = T`
- `type IntoIter = IntoIter[T]`
- `fn into_iter(self) -> IntoIter[T]`

```tsurugi
pub struct IntoIter[T]
```
Receiver を消費して、来た値を順に返す反復子

**`impl[T] std.iter.Iterator for IntoIter[T]`**

- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T: std.cmp.Ord] std.cmp.Ord for Arc[T]`**

- `fn cmp(&self, other: &Arc[T]) -> std.cmp.Ordering`

**`impl[T: std.hash.Hash] std.hash.Hash for Arc[T]`**

- `fn hash(&self, h: &mut std.hash.Hasher)`

```tsurugi
pub struct OnceLock[T]
```
1回だけ書き込める、スレッド間で共有できる入れ物。`static` に置いて、実行時に1回だけ初期化する値に使う。 初期化中のスレッドがあれば、ほかのスレッドは終わるまで待つ

**`impl[T] OnceLock[T]`**

- `pub fn new() -> OnceLock[T]`
- `pub fn get(&self) -> Option[&T]` — 初期化が終わっていれば中身
- `pub fn get_mut(&mut self) -> Option[&mut T]`
- `pub fn set(&self, v: T) -> Result[(), T]` — 空なら v を書き込んで Ok、既に書き込まれていれば（初期化中ならそれが終わるのを待ってから）Err(v)
- `pub fn get_or_init[F: FnOnce() -> T](&self, f: F) -> &T` — 空なら f の結果を書き込み、中身を返す。ほかのスレッドが初期化中なら終わるまで待つ。 f の中で同じ OnceLock を初期化しようとするとデッドロックする
- `pub fn get_or_try_init[E, F: FnOnce() -> Result[T, E]](&self, f: F) -> Result[&T, E]` — 空なら f の結果が Ok のときだけ書き込む。Err ならそのまま返し、空のまま（ほかのスレッドが初期化できる）
- `pub fn wait(&self) -> &T` — 初期化が終わるまで待って中身を返す
- `pub fn into_inner(self) -> Option[T]`
- `pub fn take(&mut self) -> Option[T]` — 中身を取り出して空に戻す
- `fn init_with[F: FnOnce() -> T](&self, f: F)` — まだ誰も初期化していなければ f で初期化する（終われば DONE）
- `fn finish(&self, v: T)`
- `fn wait_running(&self)`

**`impl[T] Default for OnceLock[T]`**

- `fn default() -> OnceLock[T]`

**`impl[T: Clone] Clone for OnceLock[T]`**

- `fn clone(&self) -> OnceLock[T]`

**`impl[T] From[T] for OnceLock[T]`**

- `fn from(v: T) -> OnceLock[T]`

**`impl[T: Eq] Eq for OnceLock[T]`**

- `fn eq(&self, other: &OnceLock[T]) -> bool`

**`impl[T: std.fmt.Debug] std.fmt.Debug for OnceLock[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct LazyLock[T, F = fn() -> T]
```
初めて使うときに f で値を作る、スレッド間で共有できる入れ物。`static` に置ける （`static TABLE: LazyLock[Vec[u32]] = LazyLock.new(|| ...)`、F の既定は `fn() -> T`）。`Deref` で中身を読める

**`impl[T, F: FnOnce() -> T] LazyLock[T, F]`**

- `pub fn new(f: F) -> LazyLock[T, F]`
- `pub fn force(this: &LazyLock[T, F]) -> &T` — 値を作っていなければ作り（ほかのスレッドが作っていれば待ち）、中身を返す
- `pub fn into_inner(this: LazyLock[T, F]) -> Result[T, F]` — 作った値を Ok で、まだ作っていなければ初期化の関数を Err で返す

**`impl[T, F: FnOnce() -> T] std.ops.Deref for LazyLock[T, F]`**

- `type Target = T`
- `fn deref(&self) -> &T`

**`impl[T: std.fmt.Debug, F] std.fmt.Debug for LazyLock[T, F]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct Once
```
処理を1回だけ実行する（`static INIT: Once = Once.new()`）

**`impl Once`**

- `pub fn new() -> Once`
- `pub fn call_once[F: FnOnce()](&self, f: F)` — まだ実行していなければ f を実行する。ほかのスレッドが実行中なら終わるまで待つ
- `pub fn is_completed(&self) -> bool` — call_once の f が終わっているか

**`impl std.fmt.Debug for Once`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T] std.convert.From[Vec[T]] for Arc[[]T]`**

- `fn from(v: Vec[T]) -> Arc[[]T]`

**`impl['a, T: Clone] std.convert.From[&'a []T] for Arc[[]T]`**

- `fn from(s: &'a []T) -> Arc[[]T]`

**`impl[T] std.convert.From[Box[[]T]] for Arc[[]T]`**

- `fn from(b: Box[[]T]) -> Arc[[]T]`

**`impl['a] std.convert.From[&'a str] for Arc[str]`**

- `fn from(s: &'a str) -> Arc[str]`

**`impl std.convert.From[String] for Arc[str]`**

- `fn from(s: String) -> Arc[str]`

**`impl[T] std.iter.FromIterator[T] for Arc[[]T]`**

- `fn from_iter[I: std.iter.IntoIterator[Item = T]](it: I) -> Arc[[]T]`

**`impl[T] std.convert.AsRef[T] for Arc[T]`**

- `fn as_ref(&self) -> &T`

## `std.sys`

OS とのやり取りを閉じ込める薄い層（詳細設計書 12章）。実装は runtime/tsr_rt.c。

## `std.prim`

**`impl std.fmt.LowerHex for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.UpperHex for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Binary for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Octal for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.LowerExp for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.UpperExp for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Display for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for i32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.clone.Clone for i32`**

- `fn clone(&self) -> i32`

**`impl std.cmp.Eq for i32`**

- `fn eq(&self, other: &i32) -> bool`

**`impl std.cmp.Ord for i32`**

- `fn cmp(&self, other: &i32) -> std.cmp.Ordering`
- `fn lt(&self, other: &i32) -> bool`
- `fn le(&self, other: &i32) -> bool`
- `fn gt(&self, other: &i32) -> bool`
- `fn ge(&self, other: &i32) -> bool`

**`impl std.default.Default for i32`**

- `fn default() -> i32`

**`impl std.hash.Hash for i32`**

- `fn hash(&self, h: &mut std.hash.Hasher)`

**`impl std.iter.Sum[i32] for i32`**

- `fn sum[I: std.iter.Iterator[Item = i32]](mut it: I) -> i32`

**`impl['a] std.iter.Sum[&'a i32] for i32`**

- `fn sum[I: std.iter.Iterator[Item = &'a i32]](mut it: I) -> i32`

**`impl std.iter.Product[i32] for i32`**

- `fn product[I: std.iter.Iterator[Item = i32]](mut it: I) -> i32`

**`impl['a] std.iter.Product[&'a i32] for i32`**

- `fn product[I: std.iter.Iterator[Item = &'a i32]](mut it: I) -> i32`

**`impl std.str.FromStr for i32`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[i32, std.str.ParseIntError]`

**`impl i32`**

- `pub const MIN: i32 = -2147483647 - 1`
- `pub const MAX: i32 = 2147483647`
- `pub const BITS: u32 = 32` — 型の幅（ビット数。§4.2）
- `pub fn min(self, other: i32) -> i32`
- `pub fn max(self, other: i32) -> i32`
- `pub fn pow(self, exp: u32) -> i32`
- `pub fn wrapping_add(self, other: i32) -> i32`
- `pub fn wrapping_sub(self, other: i32) -> i32`
- `pub fn wrapping_mul(self, other: i32) -> i32`
- `pub fn checked_add(self, other: i32) -> Option[i32]`
- `pub fn checked_sub(self, other: i32) -> Option[i32]`
- `pub fn checked_mul(self, other: i32) -> Option[i32]`
- `pub fn saturating_add(self, other: i32) -> i32`
- `pub fn saturating_sub(self, other: i32) -> i32`
- `pub fn to_string(self) -> String`
- `pub fn from_str_radix(s: &str, radix: u32) -> Result[i32, std.str.ParseIntError]` — radix 進（2〜36）の文字列を解析する。符号 `+`（符号付きなら `-` も）を付けてよい
- `pub fn count_ones(self) -> u32` — 2進表現の 1 の数
- `pub fn count_zeros(self) -> u32`
- `pub fn leading_zeros(self) -> u32` — 上位から続く 0 の数
- `pub fn trailing_zeros(self) -> u32` — 下位から続く 0 の数
- `pub fn leading_ones(self) -> u32`
- `pub fn trailing_ones(self) -> u32`
- `pub fn rotate_left(self, n: u32) -> i32` — 左に n ビット回転する
- `pub fn rotate_right(self, n: u32) -> i32`
- `pub fn swap_bytes(self) -> i32` — バイトの順序を逆にする
- `pub fn reverse_bits(self) -> i32` — ビットの順序を逆にする（最下位のビットが最上位になる。§4.2）
- `pub fn to_le_bytes(self) -> [4]u8` — リトルエンディアンのバイト列
- `pub fn to_be_bytes(self) -> [4]u8` — ビッグエンディアンのバイト列
- `pub fn to_ne_bytes(self) -> [4]u8` — 実行環境のバイト順（対象はリトルエンディアン。§15.3）
- `pub fn from_le_bytes(b: [4]u8) -> i32`
- `pub fn from_be_bytes(b: [4]u8) -> i32`
- `pub fn from_ne_bytes(b: [4]u8) -> i32`
- `pub fn abs_diff(self, other: i32) -> u32` — 差の絶対値（符号なしの型で返すのであふれない）
- `pub fn div_euclid(self, rhs: i32) -> i32` — ユークリッド除算の商（余りが 0 以上になる。rhs が 0 ならパニック）
- `pub fn rem_euclid(self, rhs: i32) -> i32` — ユークリッド除算の余り（0 以上 |rhs| 未満）
- `pub fn checked_pow(self, exp: u32) -> Option[i32]` — あふれたら None
- `pub fn wrapping_pow(self, exp: u32) -> i32`
- `pub fn saturating_pow(self, exp: u32) -> i32`
- `pub fn checked_div(self, rhs: i32) -> Option[i32]`
- `pub fn checked_rem(self, rhs: i32) -> Option[i32]`
- `pub fn checked_neg(self) -> Option[i32]`
- `pub fn wrapping_neg(self) -> i32`
- `pub fn saturating_mul(self, other: i32) -> i32` — 積。あふれれば最大値・最小値に張り付く
- `pub fn saturating_neg(self) -> i32` — 符号を反転する。あふれれば張り付く（符号なしでは 0）
- `pub fn checked_abs(self) -> Option[i32]` — 絶対値。MIN ではあふれるので None
- `pub fn wrapping_abs(self) -> i32` — 絶対値。MIN は MIN のまま（折り返す）
- `pub fn saturating_abs(self) -> i32` — 絶対値。MIN は MAX に張り付く
- `pub fn ilog2(self) -> u32` — 2 を底とする対数の整数部分（0 以下ならパニック）
- `pub fn ilog10(self) -> u32` — 10 を底とする対数の整数部分（0 以下ならパニック）
- `pub fn isqrt(self) -> i32` — 平方根の整数部分（負ならパニック）
- `pub fn overflowing_add(self, other: i32) -> (i32, bool)` — 和と、あふれたか（あふれた値は折り返す）
- `pub fn overflowing_sub(self, other: i32) -> (i32, bool)` — 差と、あふれたか
- `pub fn overflowing_mul(self, other: i32) -> (i32, bool)` — 積と、あふれたか
- `pub fn overflowing_neg(self) -> (i32, bool)` — 符号の反転と、あふれたか（MIN だけがあふれる）
- `pub fn overflowing_pow(self, exp: u32) -> (i32, bool)` — べき乗と、途中で1度でもあふれたか
- `pub fn overflowing_div(self, rhs: i32) -> (i32, bool)` — 商と、あふれたか（MIN / -1 だけがあふれて MIN を返す。rhs が 0 ならパニック）
- `pub fn overflowing_rem(self, rhs: i32) -> (i32, bool)` — 余りと、あふれたか（MIN % -1 はあふれて 0 を返す。rhs が 0 ならパニック）
- `pub fn overflowing_shl(self, rhs: u32) -> (i32, bool)` — 左シフトと、シフト量がビット数以上か（そのときシフト量はビット数で割った余りにする）
- `pub fn overflowing_shr(self, rhs: u32) -> (i32, bool)` — 右シフトと、シフト量がビット数以上か
- `pub fn wrapping_div(self, rhs: i32) -> i32` — 商（MIN / -1 は MIN に折り返す。rhs が 0 ならパニック）
- `pub fn wrapping_rem(self, rhs: i32) -> i32` — 余り（MIN % -1 は 0。rhs が 0 ならパニック）
- `pub fn wrapping_shl(self, rhs: u32) -> i32` — シフト量をビット数で割った余りにして左シフトする
- `pub fn wrapping_shr(self, rhs: u32) -> i32` — シフト量をビット数で割った余りにして右シフトする
- `pub fn checked_shl(self, rhs: u32) -> Option[i32]` — シフト量がビット数以上なら None
- `pub fn checked_shr(self, rhs: u32) -> Option[i32]` — シフト量がビット数以上なら None
- `pub fn saturating_div(self, rhs: i32) -> i32` — 商。MIN / -1 は MAX に張り付く（rhs が 0 ならパニック）
- `pub fn midpoint(self, rhs: i32) -> i32` — 平均（あふれない。0 に向けて丸める）
- `pub fn unsigned_abs(self) -> u32` — 絶対値（符号なしの型で返すので MIN でもあふれない）
- `pub fn is_positive(self) -> bool`
- `pub fn signum(self) -> i32` — 符号：負なら -1、0 なら 0、正なら 1（§4.2）
- `pub fn is_negative(self) -> bool`
- `pub fn abs(self) -> i32`

**`impl std.iter.Sum[f64] for f64`**

- `fn sum[I: std.iter.Iterator[Item = f64]](mut it: I) -> f64`

**`impl['a] std.iter.Sum[&'a f64] for f64`**

- `fn sum[I: std.iter.Iterator[Item = &'a f64]](mut it: I) -> f64`

**`impl std.iter.Product[f64] for f64`**

- `fn product[I: std.iter.Iterator[Item = f64]](mut it: I) -> f64`

**`impl['a] std.iter.Product[&'a f64] for f64`**

- `fn product[I: std.iter.Iterator[Item = &'a f64]](mut it: I) -> f64`

**`impl std.clone.Clone for f64`**

- `fn clone(&self) -> f64`

**`impl std.cmp.Eq for f64`**

- `fn eq(&self, other: &f64) -> bool`

**`impl std.default.Default for f64`**

- `fn default() -> f64`

**`impl f64`**

- `pub const NAN: f64 = f64.from_bits(0x7ff8000000000000u64)` — 符号ビットの立っていない静かな NaN
- `pub const INFINITY: f64 = 1.0 / 0.0`
- `pub const NEG_INFINITY: f64 = -1.0 / 0.0`
- `pub const MAX: f64 = 1.7976931348623157e308`
- `pub const MIN: f64 = -1.7976931348623157e308`
- `pub const EPSILON: f64 = 2.220446049250313e-16` — 1.0 と次に大きい値の差
- `pub const PI: f64 = 3.141592653589793` — 円周率 π
- `pub const TAU: f64 = 6.283185307179586` — 2π
- `pub const E: f64 = 2.718281828459045` — ネイピア数 e
- `pub const SQRT_2: f64 = 1.4142135623730951`
- `pub const LN_2: f64 = 0.6931471805599453`
- `pub const LN_10: f64 = 2.302585092994046`
- `pub fn abs(self) -> f64`
- `pub fn min(self, other: f64) -> f64` — 小さいほう（片方が NaN ならもう片方）
- `pub fn max(self, other: f64) -> f64` — 大きいほう（片方が NaN ならもう片方）
- `pub fn clamp(self, lo: f64, hi: f64) -> f64` — lo..=hi に収める（NaN は NaN のまま）
- `pub fn total_cmp(&self, other: &f64) -> std.cmp.Ordering` — IEEE 754 の全順序（-NaN < -∞ < … < -0.0 < +0.0 < … < +∞ < +NaN）での比較
- `pub fn partial_cmp(&self, other: &f64) -> Option[std.cmp.Ordering]` — 数としての比較。どちらかが NaN なら None
- `pub fn is_finite(self) -> bool`
- `pub fn is_infinite(self) -> bool`
- `pub fn is_sign_negative(self) -> bool` — 符号ビットが立っているか（-0.0 と負の NaN を含む）
- `pub fn is_sign_positive(self) -> bool`
- `pub fn signum(self) -> f64` — 1.0・-1.0（符号ビットによる）か NaN
- `pub fn ceil(self) -> f64`
- `pub fn trunc(self) -> f64` — 0 の方向に切り捨てる
- `pub fn round(self) -> f64` — 最も近い整数（ちょうど中間なら 0 から遠いほう）
- `pub fn sqrt(self) -> f64`
- `pub fn floor(self) -> f64`
- `pub fn exp(self) -> f64` — e の self 乗
- `pub fn ln(self) -> f64` — 自然対数
- `pub fn sin(self) -> f64`
- `pub fn cos(self) -> f64`
- `pub fn tanh(self) -> f64`
- `pub fn powf(self, e: f64) -> f64` — self の e 乗
- `pub fn tan(self) -> f64` — 正接
- `pub fn asin(self) -> f64` — 逆正弦（|self| > 1 なら NaN）
- `pub fn acos(self) -> f64` — 逆余弦（|self| > 1 なら NaN）
- `pub fn atan(self) -> f64` — 逆正接
- `pub fn sinh(self) -> f64` — 双曲線正弦
- `pub fn cosh(self) -> f64` — 双曲線余弦
- `pub fn asinh(self) -> f64` — 逆双曲線正弦
- `pub fn acosh(self) -> f64` — 逆双曲線余弦
- `pub fn atanh(self) -> f64` — 逆双曲線正接
- `pub fn log2(self) -> f64` — 2 を底とする対数
- `pub fn log10(self) -> f64` — 10 を底とする対数
- `pub fn cbrt(self) -> f64` — 立方根
- `pub fn exp2(self) -> f64` — 2 の self 乗
- `pub fn exp_m1(self) -> f64` — e の self 乗 - 1（self が 0 に近くても精度を失わない）
- `pub fn ln_1p(self) -> f64` — ln(1 + self)（self が 0 に近くても精度を失わない）
- `pub fn sin_cos(self) -> (f64, f64)` — (sin, cos) の組
- `pub fn atan2(self, other: f64) -> f64` — 点 (other, self) の偏角（self が y、other が x。(-π, π]）
- `pub fn hypot(self, other: f64) -> f64` — sqrt(self² + other²)（途中で桁あふれしない）
- `pub fn log(self, base: f64) -> f64` — base を底とする対数
- `pub fn mul_add(self, a: f64, b: f64) -> f64` — self * a + b を1回の丸めで計算する
- `pub fn fract(self) -> f64` — 小数部分（self - self.trunc()。符号は self と同じ）
- `pub fn recip(self) -> f64` — 逆数 1 / self
- `pub fn to_degrees(self) -> f64` — ラジアンを度に変換する
- `pub fn to_radians(self) -> f64` — 度をラジアンに変換する
- `pub fn copysign(self, sign: f64) -> f64` — 絶対値が self、符号が sign と同じ値
- `pub fn div_euclid(self, rhs: f64) -> f64` — ユークリッド除算の商（剰余が 0 以上になるように切り捨てる）
- `pub fn rem_euclid(self, rhs: f64) -> f64` — ユークリッド除算の剰余（0 以上 |rhs| 未満）
- `pub fn powi(self, n: i32) -> f64` — 整数乗（繰り返し二乗法。n が負なら逆数）
- `pub fn is_nan(self) -> bool`
- `pub fn to_bits(self) -> u64` — IEEE 754 のビット列
- `pub fn from_bits(b: u64) -> f64`
- `pub fn to_string(self) -> String`

**`impl std.clone.Clone for bool`**

- `fn clone(&self) -> bool`

**`impl std.cmp.Eq for bool`**

- `fn eq(&self, other: &bool) -> bool`

**`impl std.cmp.Ord for bool`**

- `fn cmp(&self, other: &bool) -> std.cmp.Ordering`

**`impl std.default.Default for bool`**

- `fn default() -> bool`

**`impl std.clone.Clone for char`**

- `fn clone(&self) -> char`

**`impl std.cmp.Eq for char`**

- `fn eq(&self, other: &char) -> bool`

**`impl std.cmp.Ord for char`**

- `fn cmp(&self, other: &char) -> std.cmp.Ordering`

**`impl std.default.Default for char`**

- `fn default() -> char`

**`impl char`**

- `pub const MAX: char = '\u` — 最大の Unicode スカラー値（U+10FFFF）
- `pub const REPLACEMENT_CHARACTER: char = '\u` — 置き換え文字（U+FFFD）。正しくない UTF-8・UTF-16 の代わりに使う
- `pub const UNICODE_VERSION: (u8, u8, u8) = (15, 0, 0)` — 文字の分類（is_alphabetic など）が従う Unicode の版（(15, 0, 0)）
- `pub fn is_digit(self) -> bool`
- `pub fn is_alphabetic(self) -> bool` — 英字（Unicode の Alphabetic。`é`・`漢`・`ア` を含む）か
- `pub fn is_whitespace(self) -> bool` — 空白（Unicode の White_Space。全角空白 U+3000 などを含む）か
- `pub fn to_digit(self) -> Option[u32]`
- `pub fn is_alphanumeric(self) -> bool` — 英字か数字か（is_alphabetic または is_numeric）
- `pub fn is_numeric(self) -> bool` — 数字（Unicode の一般カテゴリ Nd・Nl・No。`٣`・`Ⅻ`・`½` を含む）か
- `pub fn is_uppercase(self) -> bool` — 大文字（Unicode の Uppercase）か
- `pub fn is_lowercase(self) -> bool` — 小文字（Unicode の Lowercase）か
- `pub fn to_uppercase(self) -> std.unicode.ToUppercase` — 大文字にした文字の並び（`ß` → `SS` のように2〜3文字になることがある）
- `pub fn to_lowercase(self) -> std.unicode.ToLowercase` — 小文字にした文字の並び（`İ` → `i̇` のように2文字になることがある）
- `pub fn is_control(self) -> bool` — 制御文字（U+0000〜U+001F、U+007F〜U+009F）か
- `pub fn is_ascii(self) -> bool` — ASCII（U+0000〜U+007F）か
- `pub fn is_ascii_digit(self) -> bool`
- `pub fn is_ascii_alphabetic(self) -> bool`
- `pub fn is_ascii_alphanumeric(self) -> bool`
- `pub fn is_ascii_uppercase(self) -> bool`
- `pub fn is_ascii_lowercase(self) -> bool`
- `pub fn is_ascii_hexdigit(self) -> bool`
- `pub fn is_ascii_whitespace(self) -> bool` — ASCII の空白（空白・タブ・改行・改ページ・復帰）か
- `fn char_succ(c: char) -> char` — 文字の範囲の反復（§13.5）：Unicode スカラー値の順に進み、サロゲート（U+D800〜U+DFFF）を飛ばす
- `fn char_pred(c: char) -> char`
- `fn char_dist(start: char, end: char) -> usize` — start 以上 end 未満の文字の数（start <= end のとき）

## `std.alloc`

メモリの確保とアロケータの差し替え（L-M-09、§13.6）  - `Layout`：確保する領域の大きさと整列 - `Allocator`：アロケータのトレイト。`allocate`・`deallocate` を実装する（`reallocate` は既定の実装がある） - `System`：C の `malloc`・`realloc`・`free` を使う既定のアロケータ - `Global`：プログラム全体のアロケータ（`@global_allocator` で差し替えたもの。なければ `System`） - `Arena`：個々には解放せず、まとめて捨てるバンプアロケータ - `Counting[A]`：確保の回数と使用中のバイト数を数えるラッパ  `@global_allocator static A: T = …`（`T: Allocator + Share`）と書くと、`Vec`・`String`・`Box`・`Rc`・`Arc`・ `HashMap`・`VecDeque`・非同期のフレームなど、標準ライブラリのヒープ確保がすべて `A` を通る。 グローバルアロケータの中で標準ライブラリのヒープ（`Vec` など）を使うと再帰になるので使わないこと。

```tsurugi
@derive(Clone, Copy, Eq, Debug)
pub struct Layout
```
確保する領域の大きさ（バイト）と整列（2 の冪）

**`impl Layout`**

- `pub fn new(size: usize, align: usize) -> Layout` — 整列が 2 の冪でなければパニックする
- `pub fn of[T]() -> Layout` — 型 T の値 1 つ分
- `pub fn array[T](n: usize) -> Layout` — 型 T の値 n 個の配列。大きさが溢れるとパニックする
- `pub fn size(&self) -> usize`
- `pub fn align(&self) -> usize`

```tsurugi
pub trait Allocator
```
アロケータ。`allocate` は layout.size バイト・layout.align に整列した領域を返し、確保できなければ null を返す。 layout.size は 0 より大きい（大きさ 0 の確保は呼出し側が避ける）。

- `fn allocate(&self, layout: Layout) -> *mut u8`

```tsurugi
pub struct System
```
C の malloc を使うアロケータ。整列が 16 を超える領域は余分に確保して揃える

**`impl Allocator for System`**

- `fn allocate(&self, layout: Layout) -> *mut u8`

```tsurugi
pub struct Global
```
プログラム全体のアロケータ（`@global_allocator` で差し替えたもの、なければ System）。 標準ライブラリのコレクションが使うのと同じ領域を確保する

**`impl Allocator for Global`**

- `fn allocate(&self, layout: Layout) -> *mut u8`

```tsurugi
pub fn alloc_raw(size: usize, align: usize) -> *mut u8
```
グローバルアロケータで size バイト（align に整列）を確保する。失敗すると null を返す

```tsurugi
pub unsafe fn dealloc_raw(p: *mut u8, size: usize, align: usize)
```
グローバルアロケータの領域を解放する  # Safety p は alloc_raw・realloc_raw が同じ大きさ・整列で返した領域で、まだ解放していないこと。

```tsurugi
pub unsafe fn realloc_raw(p: *mut u8, old_size: usize, align: usize, new_size: usize) -> *mut u8
```
グローバルアロケータの領域の大きさを変える。p が null なら新しく確保する。失敗すると null を返す  # Safety p は null か、alloc_raw・realloc_raw が old_size・align で返した領域で、まだ解放していないこと。

```tsurugi
pub fn handle_alloc_error(layout: Layout) -> !
```
確保に失敗したことを知らせて停止する

```tsurugi
pub struct Arena
```
個々には解放せず、`reset` か drop でまとめて捨てるアロケータ（バンプアロケータ）。 確保は先頭から詰めていくだけなので速い。容量を超えると null を返す。`Cell` を使うので Share ではない

**`impl Arena`**

- `pub fn new(cap: usize) -> Arena` — グローバルアロケータから cap バイトを確保して使う
- `pub unsafe fn from_buffer(base: *mut u8, len: usize) -> Arena` — 呼出し側が用意した領域を使う（ヒープを使わないので core 層でも使える）  # Safety base から len バイトは書込み可能で、Arena とそこから確保した領域を使い終わるまで有効なこと。
- `pub fn used(&self) -> usize` — 使用中のバイト数（整列の詰め物を含む）
- `pub fn peak(&self) -> usize` — これまでの使用量の最大
- `pub fn capacity(&self) -> usize`
- `pub fn reset(&mut self)` — 確保した領域をすべて捨てる。&mut self を取るので、確保した領域への参照が残っていないことは借用検査で保証される

**`impl Allocator for Arena`**

- `fn allocate(&self, layout: Layout) -> *mut u8`

**`impl Drop for Arena`**

- `fn drop(&mut self)`

```tsurugi
pub struct Counting[A]
```
内側のアロケータへ転送しながら、確保・解放の回数と使用中のバイト数を数える。 数は不可分操作で更新するので、内側が Share なら `@global_allocator` にも使える

**`impl[A] Counting[A]`**

- `pub fn new(inner: A) -> Counting[A]`
- `pub fn allocations(&self) -> u64` — 確保（reallocate による新規確保を含む）の回数
- `pub fn deallocations(&self) -> u64` — 解放の回数
- `pub fn live_bytes(&self) -> u64` — 使用中のバイト数
- `pub fn peak_bytes(&self) -> u64` — 使用中のバイト数の最大
- `pub fn inner(&self) -> &A`
- `fn grow(&self, n: u64)`

**`impl[A: Allocator] Allocator for Counting[A]`**

- `fn allocate(&self, layout: Layout) -> *mut u8`

## `std.any`

実行時の型の識別と、トレイトオブジェクトの具体的な型への変換（§13.10a）

```tsurugi
@derive(Clone, Copy, Eq, Ord, Hash)
pub struct TypeId
```
型の識別子。同じプログラムの中で、型が同じなら等しく、違えば等しくない（ビルドをまたいでは変わりうる）

**`impl TypeId`**

- `pub fn of[T: 'static]() -> TypeId` — 型 T の識別子

**`impl std.fmt.Debug for TypeId`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn type_name[T]() -> &'static str
```
型 T の名前（診断用。書式は版によって変わりうる）

```tsurugi
pub fn type_name_of_val[T](_x: &T) -> &'static str
```
値 x の型の名前

```tsurugi
pub trait Any
```
実行時に型を調べられる値。`'static` のすべての型が実装する。 `&dyn Any`・`&mut dyn Any`・`Box[dyn Any]` から、元の型へ戻せる

- `fn type_id(&self) -> TypeId` — 値の（トレイトオブジェクトなら中身の）型の識別子

**`impl[T: 'static] Any for T`**

- `fn type_id(&self) -> TypeId`

**`impl dyn Any`**

- `pub fn is[T: 'static](&self) -> bool` — 中身の型が T か
- `pub fn downcast_ref[T: 'static](&self) -> Option[&T]` — 中身の型が T なら、その参照
- `pub fn downcast_mut[T: 'static](&mut self) -> Option[&mut T]` — 中身の型が T なら、その可変参照

**`impl dyn Any + Send`**

- `pub fn is[T: 'static](&self) -> bool`
- `pub fn downcast_ref[T: 'static](&self) -> Option[&T]`
- `pub fn downcast_mut[T: 'static](&mut self) -> Option[&mut T]`

**`impl Box[dyn Any]`**

- `pub fn downcast[T: 'static](self) -> Result[Box[T], Box[dyn Any]]` — 中身の型が T なら `Ok(Box[T])`、そうでなければ元の箱を `Err` で返す。 `Box[dyn Any]` 自身も Any を実装するので、`b.type_id()` は箱の型の識別子になることに注意（中身は `(*b).type_id()`）

**`impl Box[dyn Any + Send]`**

- `pub fn downcast[T: 'static](self) -> Result[Box[T], Box[dyn Any + Send]]`

**`impl std.fmt.Debug for dyn Any`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

## `std.array`

固定長配列 `[N]T` を作る関数と、配列のメソッド

```tsurugi
pub fn from_fn[T, comptime N: usize, F: FnMut(usize) -> T](mut f: F) -> [N]T
```
f(0), f(1), …, f(N-1) を要素とする配列。N は結果の型から決まる（`let a: [4]usize = std.array.from_fn(|i| i * i)`）

**`impl[T, comptime N: usize] [N]T`**

- `pub fn is_empty(&self) -> bool`
- `pub fn map[U, F: FnMut(T) -> U](self, mut f: F) -> [N]U` — 各要素を f で変換した配列（要素を先頭から順に f へ移す）
- `pub fn each_ref['a](&'a self) -> [N]&'a T` — 各要素への参照の配列
- `pub fn each_mut['a](&'a mut self) -> [N]&'a mut T` — 各要素への可変参照の配列
- `pub fn zip[U](self, other: [N]U) -> [N](T, U)` — 2つの配列の同じ位置の要素の組の配列
- `pub fn concat[comptime M: usize](self, other: [M]T) -> [N + M]T` — 2つの配列をつなげた配列 `[N + M]T`（要素を移す。`[1, 2].concat([3])` は `[1, 2, 3]`）
- `@track_caller pub fn split_array[comptime K: usize](self) -> ([K]T, [N - K]T)` — 先頭の K 個と残りに分けた組 `([K]T, [N - K]T)`（要素を移す）。K > N ならパニックする
- `pub fn into_vec(self) -> Vec[T]` — 要素を移した Vec

**`impl[T, comptime N: usize, comptime M: usize] [N][M]T`**

- `pub fn flatten(self) -> [N * M]T` — 配列の配列を1つの配列 `[N * M]T` に平らにする（要素を移す。`[[1, 2], [3, 4]].flatten()` は `[1, 2, 3, 4]`）

**`impl[T, comptime N: usize] std.iter.IntoIterator for [N]T`**

- `type Item = T`
- `type IntoIter = IntoIter[T, N]`
- `fn into_iter(self) -> IntoIter[T, N]`

**`impl['a, T, comptime N: usize] std.iter.IntoIterator for &'a [N]T`**

- `type Item = &'a T`
- `type IntoIter = std.slice.Iter['a, T]`
- `fn into_iter(self) -> std.slice.Iter['a, T]`

**`impl['a, T, comptime N: usize] std.iter.IntoIterator for &'a mut [N]T`**

- `type Item = &'a mut T`
- `type IntoIter = std.slice.IterMut['a, T]`
- `fn into_iter(self) -> std.slice.IterMut['a, T]`

```tsurugi
pub struct IntoIter[T, comptime N: usize]
```
配列の要素を値で返す反復子（`[N]T` の `into_iter`）。 配列を `ManuallyDrop` に包んで持ち、まだ返していない添字 start..end の要素だけを drop で解放する

**`impl[T, comptime N: usize] IntoIter[T, N]`**

- `fn base(&mut self) -> *mut T`
- `pub fn as_slice(&self) -> &[]T` — まだ返していない要素のスライス
- `pub fn as_mut_slice(&mut self) -> &mut []T` — まだ返していない要素の可変スライス

**`impl[T, comptime N: usize] std.iter.Iterator for IntoIter[T, N]`**

- `fn size_hint(&self) -> (usize, Option[usize])`
- `type Item = T`
- `fn next(&mut self) -> Option[T]`

**`impl[T, comptime N: usize] std.iter.DoubleEndedIterator for IntoIter[T, N]`**

- `fn next_back(&mut self) -> Option[T]`

**`impl[T, comptime N: usize] std.ops.Drop for IntoIter[T, N]`**

- `fn drop(&mut self)`

**`impl[T: std.clone.Clone, comptime N: usize] std.clone.Clone for IntoIter[T, N]`**

- `fn clone(&self) -> IntoIter[T, N]`

**`impl[T: std.fmt.Debug, comptime N: usize] std.fmt.Debug for IntoIter[T, N]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[T: std.default.Default, comptime N: usize] std.default.Default for [N]T`**

- `fn default() -> [N]T`

**`impl[T, comptime N: usize] std.convert.From[[N]T] for Vec[T]`**

- `fn from(a: [N]T) -> Vec[T]`

**`impl[T] []T`**

- `pub fn as_array['a, comptime N: usize](&'a self) -> Option[&'a [N]T]` — 長さがちょうど N なら、同じ要素を配列 `[N]T` として見た参照（`let a: Option[&[3]i32] = s.as_array()`）
- `pub fn as_mut_array['a, comptime N: usize](&'a mut self) -> Option[&'a mut [N]T]` — 長さがちょうど N なら、配列 `[N]T` として見た可変参照
- `pub fn first_chunk['a, comptime N: usize](&'a self) -> Option[&'a [N]T]` — 先頭の N 個を配列として見た参照（長さが N 未満なら None）
- `pub fn last_chunk['a, comptime N: usize](&'a self) -> Option[&'a [N]T]` — 末尾の N 個を配列として見た参照（長さが N 未満なら None）

**`impl[T: Copy] []T`**

- `pub fn to_array[comptime N: usize](&self) -> Option[[N]T]` — 長さがちょうど N なら、要素をコピーした配列

**`impl[T, comptime N: usize] std.iter.ExactSizeIterator for IntoIter[T, N]`**

- `fn len(&self) -> usize`

**`impl[T] []T`**

- `@track_caller pub fn array_windows['a, comptime N: usize](&'a self) -> ArrayWindows['a, T, N]` — 長さ N の連続した部分を、1 つずつずらしながら配列 `&[N]T` として返す反復子（`windows` の配列版。重なりあり）。 長さが N 未満なら何も返さない。N が 0 ならパニック
- `@track_caller pub fn array_chunks['a, comptime N: usize](&'a self) -> ArrayChunks['a, T, N]` — 長さ N ずつに区切った部分を配列 `&[N]T` として返す反復子（重なりなし）。最後の N 未満の部分は返さず、`remainder()` で得る。 N が 0 ならパニック
- `@track_caller pub fn as_chunks['a, comptime N: usize](&'a self) -> (&'a [][N]T, &'a []T)` — 先頭から長さ N ずつの配列のスライスと、残り（N 未満）に分ける。N が 0 ならパニック
- `@track_caller pub fn as_rchunks['a, comptime N: usize](&'a self) -> (&'a []T, &'a [][N]T)` — 末尾から長さ N ずつの配列のスライスと、先頭の残り（N 未満）に分ける：(残り, 配列のスライス)。N が 0 ならパニック
- `@track_caller pub fn as_chunks_mut['a, comptime N: usize](&'a mut self) -> (&'a mut [][N]T, &'a mut []T)` — as_chunks の可変版。N が 0 ならパニック
- `pub fn get_disjoint_mut['a, comptime N: usize](&'a mut self, idx: [N]usize) -> Result[[N]&'a mut T, std.slice.GetDisjointMutError]` — 互いに異なる添字 N 個の要素の可変参照を同時に得る。範囲外の添字があれば `GetDisjointMutError.IndexOutOfBounds`、 同じ添字が 2 回あれば `OverlappingIndices`
- `pub unsafe fn get_disjoint_unchecked_mut['a, comptime N: usize](&'a mut self, idx: [N]usize) -> [N]&'a mut T` — get_disjoint_mut の確かめない版  # Safety 添字はすべて範囲内で、互いに異なること

```tsurugi
pub struct ArrayWindows['a, T, comptime N: usize]
```
`array_windows` の反復子

**`impl['a, T, comptime N: usize] Clone for ArrayWindows['a, T, N]`**

- `fn clone(&self) -> ArrayWindows['a, T, N]`

**`impl['a, T, comptime N: usize] Iterator for ArrayWindows['a, T, N]`**

- `type Item = &'a [N]T`
- `fn next(&mut self) -> Option[&'a [N]T]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl['a, T, comptime N: usize] DoubleEndedIterator for ArrayWindows['a, T, N]`**

- `fn next_back(&mut self) -> Option[&'a [N]T]`

**`impl['a, T, comptime N: usize] ExactSizeIterator for ArrayWindows['a, T, N]`**

- `fn len(&self) -> usize`

```tsurugi
pub struct ArrayChunks['a, T, comptime N: usize]
```
`array_chunks` の反復子

**`impl['a, T, comptime N: usize] ArrayChunks['a, T, N]`**

- `pub fn remainder(&self) -> &'a []T` — 最後の N 未満の部分（どの配列にも入らなかった要素）

**`impl['a, T, comptime N: usize] Clone for ArrayChunks['a, T, N]`**

- `fn clone(&self) -> ArrayChunks['a, T, N]`

**`impl['a, T, comptime N: usize] Iterator for ArrayChunks['a, T, N]`**

- `type Item = &'a [N]T`
- `fn next(&mut self) -> Option[&'a [N]T]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl['a, T, comptime N: usize] DoubleEndedIterator for ArrayChunks['a, T, N]`**

- `fn next_back(&mut self) -> Option[&'a [N]T]`

**`impl['a, T, comptime N: usize] ExactSizeIterator for ArrayChunks['a, T, N]`**

- `fn len(&self) -> usize`

## `std.atomic`

アトミック型（LR-04、§13.8a）。SMP のカーネルやユーザ空間ランタイムでの同期に使う。 アトミック型は「共有参照（&self）を通じた変更」が許される唯一の型である。参照実装は &T に readonly や noalias を付けないため、 内部の値は常にアトミック命令でのみ読み書きする（通常の読み書きと混ぜない）。  このファイルは scripts/gen_atomic.py が生成する（直接編集しない）。

```tsurugi
@derive(Clone, Copy, Eq, Debug)
pub enum Ordering
```
メモリオーダリング（C++ / LLVM と同じ意味）

```tsurugi
pub struct AtomicU8
```
8 ビットの符号なしアトミック整数

**`impl AtomicU8`**

- `pub fn new(v: u8) -> AtomicU8`
- `fn ptr(&self) -> *mut u8`
- `@track_caller pub fn load(&self, o: Ordering) -> u8` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: u8, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: u8, o: Ordering) -> u8` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: u8, new: u8, success: Ordering, failure: Ordering) -> Result[u8, u8]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: u8, new: u8, success: Ordering, failure: Ordering) -> Result[u8, u8]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(u8) -> Option[u8]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[u8, u8]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut u8` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> u8`
- `pub fn as_ptr(&self) -> *mut u8` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: u8, o: Ordering) -> u8` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: u8, o: Ordering) -> u8` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: u8, o: Ordering) -> u8` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: u8, o: Ordering) -> u8` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: u8, o: Ordering) -> u8` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: u8, o: Ordering) -> u8` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: u8, o: Ordering) -> u8` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: u8, o: Ordering) -> u8` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicU8`**

- `fn default() -> AtomicU8`

**`impl std.convert.From[u8] for AtomicU8`**

- `fn from(v: u8) -> AtomicU8`

**`impl std.fmt.Debug for AtomicU8`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicU16
```
16 ビットの符号なしアトミック整数

**`impl AtomicU16`**

- `pub fn new(v: u16) -> AtomicU16`
- `fn ptr(&self) -> *mut u16`
- `@track_caller pub fn load(&self, o: Ordering) -> u16` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: u16, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: u16, o: Ordering) -> u16` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: u16, new: u16, success: Ordering, failure: Ordering) -> Result[u16, u16]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: u16, new: u16, success: Ordering, failure: Ordering) -> Result[u16, u16]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(u16) -> Option[u16]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[u16, u16]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut u16` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> u16`
- `pub fn as_ptr(&self) -> *mut u16` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: u16, o: Ordering) -> u16` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: u16, o: Ordering) -> u16` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: u16, o: Ordering) -> u16` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: u16, o: Ordering) -> u16` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: u16, o: Ordering) -> u16` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: u16, o: Ordering) -> u16` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: u16, o: Ordering) -> u16` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: u16, o: Ordering) -> u16` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicU16`**

- `fn default() -> AtomicU16`

**`impl std.convert.From[u16] for AtomicU16`**

- `fn from(v: u16) -> AtomicU16`

**`impl std.fmt.Debug for AtomicU16`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicU32
```
32 ビットの符号なしアトミック整数

**`impl AtomicU32`**

- `pub fn new(v: u32) -> AtomicU32`
- `fn ptr(&self) -> *mut u32`
- `@track_caller pub fn load(&self, o: Ordering) -> u32` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: u32, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: u32, o: Ordering) -> u32` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: u32, new: u32, success: Ordering, failure: Ordering) -> Result[u32, u32]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: u32, new: u32, success: Ordering, failure: Ordering) -> Result[u32, u32]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(u32) -> Option[u32]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[u32, u32]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut u32` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> u32`
- `pub fn as_ptr(&self) -> *mut u32` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: u32, o: Ordering) -> u32` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: u32, o: Ordering) -> u32` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: u32, o: Ordering) -> u32` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: u32, o: Ordering) -> u32` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: u32, o: Ordering) -> u32` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: u32, o: Ordering) -> u32` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: u32, o: Ordering) -> u32` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: u32, o: Ordering) -> u32` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicU32`**

- `fn default() -> AtomicU32`

**`impl std.convert.From[u32] for AtomicU32`**

- `fn from(v: u32) -> AtomicU32`

**`impl std.fmt.Debug for AtomicU32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicU64
```
64 ビットの符号なしアトミック整数

**`impl AtomicU64`**

- `pub fn new(v: u64) -> AtomicU64`
- `fn ptr(&self) -> *mut u64`
- `@track_caller pub fn load(&self, o: Ordering) -> u64` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: u64, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: u64, o: Ordering) -> u64` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: u64, new: u64, success: Ordering, failure: Ordering) -> Result[u64, u64]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: u64, new: u64, success: Ordering, failure: Ordering) -> Result[u64, u64]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(u64) -> Option[u64]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[u64, u64]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut u64` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> u64`
- `pub fn as_ptr(&self) -> *mut u64` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: u64, o: Ordering) -> u64` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: u64, o: Ordering) -> u64` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: u64, o: Ordering) -> u64` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: u64, o: Ordering) -> u64` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: u64, o: Ordering) -> u64` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: u64, o: Ordering) -> u64` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: u64, o: Ordering) -> u64` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: u64, o: Ordering) -> u64` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicU64`**

- `fn default() -> AtomicU64`

**`impl std.convert.From[u64] for AtomicU64`**

- `fn from(v: u64) -> AtomicU64`

**`impl std.fmt.Debug for AtomicU64`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicUsize
```
ポインタと同じ幅の符号なしアトミック整数

**`impl AtomicUsize`**

- `pub fn new(v: usize) -> AtomicUsize`
- `fn ptr(&self) -> *mut usize`
- `@track_caller pub fn load(&self, o: Ordering) -> usize` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: usize, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: usize, o: Ordering) -> usize` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: usize, new: usize, success: Ordering, failure: Ordering) -> Result[usize, usize]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: usize, new: usize, success: Ordering, failure: Ordering) -> Result[usize, usize]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(usize) -> Option[usize]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[usize, usize]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut usize` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> usize`
- `pub fn as_ptr(&self) -> *mut usize` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: usize, o: Ordering) -> usize` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: usize, o: Ordering) -> usize` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: usize, o: Ordering) -> usize` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: usize, o: Ordering) -> usize` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: usize, o: Ordering) -> usize` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: usize, o: Ordering) -> usize` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: usize, o: Ordering) -> usize` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: usize, o: Ordering) -> usize` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicUsize`**

- `fn default() -> AtomicUsize`

**`impl std.convert.From[usize] for AtomicUsize`**

- `fn from(v: usize) -> AtomicUsize`

**`impl std.fmt.Debug for AtomicUsize`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicI8
```
8 ビットの符号付きアトミック整数

**`impl AtomicI8`**

- `pub fn new(v: i8) -> AtomicI8`
- `fn ptr(&self) -> *mut i8`
- `@track_caller pub fn load(&self, o: Ordering) -> i8` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: i8, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: i8, o: Ordering) -> i8` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: i8, new: i8, success: Ordering, failure: Ordering) -> Result[i8, i8]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: i8, new: i8, success: Ordering, failure: Ordering) -> Result[i8, i8]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(i8) -> Option[i8]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[i8, i8]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut i8` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> i8`
- `pub fn as_ptr(&self) -> *mut i8` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: i8, o: Ordering) -> i8` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: i8, o: Ordering) -> i8` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: i8, o: Ordering) -> i8` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: i8, o: Ordering) -> i8` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: i8, o: Ordering) -> i8` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: i8, o: Ordering) -> i8` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: i8, o: Ordering) -> i8` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: i8, o: Ordering) -> i8` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicI8`**

- `fn default() -> AtomicI8`

**`impl std.convert.From[i8] for AtomicI8`**

- `fn from(v: i8) -> AtomicI8`

**`impl std.fmt.Debug for AtomicI8`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicI16
```
16 ビットの符号付きアトミック整数

**`impl AtomicI16`**

- `pub fn new(v: i16) -> AtomicI16`
- `fn ptr(&self) -> *mut i16`
- `@track_caller pub fn load(&self, o: Ordering) -> i16` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: i16, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: i16, o: Ordering) -> i16` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: i16, new: i16, success: Ordering, failure: Ordering) -> Result[i16, i16]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: i16, new: i16, success: Ordering, failure: Ordering) -> Result[i16, i16]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(i16) -> Option[i16]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[i16, i16]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut i16` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> i16`
- `pub fn as_ptr(&self) -> *mut i16` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: i16, o: Ordering) -> i16` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: i16, o: Ordering) -> i16` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: i16, o: Ordering) -> i16` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: i16, o: Ordering) -> i16` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: i16, o: Ordering) -> i16` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: i16, o: Ordering) -> i16` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: i16, o: Ordering) -> i16` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: i16, o: Ordering) -> i16` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicI16`**

- `fn default() -> AtomicI16`

**`impl std.convert.From[i16] for AtomicI16`**

- `fn from(v: i16) -> AtomicI16`

**`impl std.fmt.Debug for AtomicI16`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicI32
```
32 ビットの符号付きアトミック整数

**`impl AtomicI32`**

- `pub fn new(v: i32) -> AtomicI32`
- `fn ptr(&self) -> *mut i32`
- `@track_caller pub fn load(&self, o: Ordering) -> i32` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: i32, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: i32, o: Ordering) -> i32` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: i32, new: i32, success: Ordering, failure: Ordering) -> Result[i32, i32]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: i32, new: i32, success: Ordering, failure: Ordering) -> Result[i32, i32]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(i32) -> Option[i32]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[i32, i32]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut i32` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> i32`
- `pub fn as_ptr(&self) -> *mut i32` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: i32, o: Ordering) -> i32` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: i32, o: Ordering) -> i32` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: i32, o: Ordering) -> i32` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: i32, o: Ordering) -> i32` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: i32, o: Ordering) -> i32` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: i32, o: Ordering) -> i32` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: i32, o: Ordering) -> i32` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: i32, o: Ordering) -> i32` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicI32`**

- `fn default() -> AtomicI32`

**`impl std.convert.From[i32] for AtomicI32`**

- `fn from(v: i32) -> AtomicI32`

**`impl std.fmt.Debug for AtomicI32`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicI64
```
64 ビットの符号付きアトミック整数

**`impl AtomicI64`**

- `pub fn new(v: i64) -> AtomicI64`
- `fn ptr(&self) -> *mut i64`
- `@track_caller pub fn load(&self, o: Ordering) -> i64` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: i64, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: i64, o: Ordering) -> i64` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: i64, new: i64, success: Ordering, failure: Ordering) -> Result[i64, i64]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: i64, new: i64, success: Ordering, failure: Ordering) -> Result[i64, i64]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(i64) -> Option[i64]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[i64, i64]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut i64` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> i64`
- `pub fn as_ptr(&self) -> *mut i64` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: i64, o: Ordering) -> i64` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: i64, o: Ordering) -> i64` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: i64, o: Ordering) -> i64` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: i64, o: Ordering) -> i64` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: i64, o: Ordering) -> i64` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: i64, o: Ordering) -> i64` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: i64, o: Ordering) -> i64` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: i64, o: Ordering) -> i64` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicI64`**

- `fn default() -> AtomicI64`

**`impl std.convert.From[i64] for AtomicI64`**

- `fn from(v: i64) -> AtomicI64`

**`impl std.fmt.Debug for AtomicI64`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicIsize
```
ポインタと同じ幅の符号付きアトミック整数

**`impl AtomicIsize`**

- `pub fn new(v: isize) -> AtomicIsize`
- `fn ptr(&self) -> *mut isize`
- `@track_caller pub fn load(&self, o: Ordering) -> isize` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: isize, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: isize, o: Ordering) -> isize` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: isize, new: isize, success: Ordering, failure: Ordering) -> Result[isize, isize]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: isize, new: isize, success: Ordering, failure: Ordering) -> Result[isize, isize]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(isize) -> Option[isize]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[isize, isize]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut isize` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> isize`
- `pub fn as_ptr(&self) -> *mut isize` — 中身へのポインタ（futex などの OS の呼出しに渡す）
- `pub fn fetch_add(&self, v: isize, o: Ordering) -> isize` — v を足し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_sub(&self, v: isize, o: Ordering) -> isize` — v を引し、直前の値を返す（桁あふれは折り返す）
- `pub fn fetch_and(&self, v: isize, o: Ordering) -> isize` — v とのビット積にし、直前の値を返す
- `pub fn fetch_or(&self, v: isize, o: Ordering) -> isize` — v とのビット和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: isize, o: Ordering) -> isize` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: isize, o: Ordering) -> isize` — !(値 & v) にし、直前の値を返す
- `pub fn fetch_max(&self, v: isize, o: Ordering) -> isize` — 大きいほうにし、直前の値を返す
- `pub fn fetch_min(&self, v: isize, o: Ordering) -> isize` — 小さいほうにし、直前の値を返す

**`impl std.default.Default for AtomicIsize`**

- `fn default() -> AtomicIsize`

**`impl std.convert.From[isize] for AtomicIsize`**

- `fn from(v: isize) -> AtomicIsize`

**`impl std.fmt.Debug for AtomicIsize`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicBool
```
アトミックな真偽値（内部は u8 の 0 か 1）

**`impl AtomicBool`**

- `pub fn new(v: bool) -> AtomicBool`
- `fn ptr(&self) -> *mut u8`
- `@track_caller pub fn load(&self, o: Ordering) -> bool` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: bool, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: bool, o: Ordering) -> bool` — v に置き換え、直前の値を返す（スピンロックの取得に使う）
- `@track_caller pub fn compare_exchange(&self, current: bool, new: bool, success: Ordering, failure: Ordering) -> Result[bool, bool]` — 値が current なら new に置き換えて Ok(直前の値)、違えば Err(今の値)
- `@track_caller pub fn compare_exchange_weak(&self, current: bool, new: bool, success: Ordering, failure: Ordering) -> Result[bool, bool]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `pub fn fetch_and(&self, v: bool, o: Ordering) -> bool` — v との論理積にし、直前の値を返す
- `pub fn fetch_or(&self, v: bool, o: Ordering) -> bool` — v との論理和にし、直前の値を返す
- `pub fn fetch_xor(&self, v: bool, o: Ordering) -> bool` — v との排他的論理和にし、直前の値を返す
- `pub fn fetch_nand(&self, v: bool, o: Ordering) -> bool` — !(値 && v) にし、直前の値を返す
- `pub fn fetch_not(&self, o: Ordering) -> bool` — 反転し、直前の値を返す
- `@track_caller pub fn fetch_update[F: FnMut(bool) -> Option[bool]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[bool, bool]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut bool` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> bool`
- `pub fn as_ptr(&self) -> *mut bool`

**`impl std.default.Default for AtomicBool`**

- `fn default() -> AtomicBool`

**`impl std.convert.From[bool] for AtomicBool`**

- `fn from(v: bool) -> AtomicBool`

**`impl std.fmt.Debug for AtomicBool`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct AtomicPtr[T]
```
アトミックな生ポインタ。指す先の所有や寿命は扱わない（読み書きは利用者が unsafe で行う）

**`impl[T] AtomicPtr[T]`**

- `pub fn new(p: *mut T) -> AtomicPtr[T]`
- `fn ptr(&self) -> *mut *mut T`
- `@track_caller pub fn load(&self, o: Ordering) -> *mut T` — 値を読む（オーダーは Relaxed・Acquire・SeqCst）
- `@track_caller pub fn store(&self, v: *mut T, o: Ordering)` — 値を書く（オーダーは Relaxed・Release・SeqCst）
- `pub fn swap(&self, v: *mut T, o: Ordering) -> *mut T` — v に置き換え、直前の値を返す
- `@track_caller pub fn compare_exchange(&self, current: *mut T, new: *mut T, success: Ordering, failure: Ordering) -> Result[*mut T, *mut T]` — 値が current なら new に置き換えて Ok(直前の値)、違えば置き換えずに Err(今の値)。 success は置き換えたときの、failure は置き換えなかったとき（読み出し）のオーダー
- `@track_caller pub fn compare_exchange_weak(&self, current: *mut T, new: *mut T, success: Ordering, failure: Ordering) -> Result[*mut T, *mut T]` — compare_exchange と同じ（この処理系では見かけの失敗をしない）
- `@track_caller pub fn fetch_update[F: FnMut(*mut T) -> Option[*mut T]](&self, set_order: Ordering, fetch_order: Ordering, mut f: F) -> Result[*mut T, *mut T]` — f が Some(新しい値) を返す間、置き換えを試みる。置き換えたら Ok(直前の値)、f が None なら Err(今の値)
- `pub fn get_mut(&mut self) -> &mut *mut T` — 排他的に借りているので、アトミック命令なしで中身を変えられる
- `pub fn into_inner(self) -> *mut T`
- `pub fn as_ptr(&self) -> *mut *mut T` — 中身へのポインタ（futex などの OS の呼出しに渡す）

**`impl[T] std.default.Default for AtomicPtr[T]`**

- `fn default() -> AtomicPtr[T]`

**`impl[T] std.convert.From[*mut T] for AtomicPtr[T]`**

- `fn from(p: *mut T) -> AtomicPtr[T]`

**`impl[T] std.fmt.Debug for AtomicPtr[T]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn fence(o: Ordering)
```
メモリフェンス

```tsurugi
pub fn compiler_fence(o: Ordering)
```
コンパイラだけに対するフェンス（この処理系では fence と同じ）

```tsurugi
pub unsafe fn read_volatile[T](p: *const T) -> T
```
volatile 読み出し（MMIO 用）  # Safety p は有効で整列した T を指すこと

```tsurugi
pub unsafe fn write_volatile[T](p: *mut T, v: T)
```
volatile 書込み（MMIO 用）  # Safety p は有効で整列した T を指すこと

## `std.borrow`

借用した形での参照（§13.6.1）。`HashMap[String, V]` を `&str` で引くなど、所有する型の値を その借用した形（String → str、Vec[T] → []T）と同じものとして扱う。  `Borrow[Q]` を実装する型は、`as_borrowed()` が返す `&Q` について、`Eq`・`Ord`・`Hash` の結果が自分自身と同じでなければならない。 トレイトのメソッドは取り込まなくても使えるため（§5.7.2）、`RefCell.borrow` などと衝突しない名前にしている。

```tsurugi
pub trait Borrow[Q]
```

- `fn as_borrowed(&self) -> &Q`

**`impl[T] Borrow[T] for T`**

- `fn as_borrowed(&self) -> &T`

**`impl['a, T] Borrow[T] for &'a T`**

- `fn as_borrowed(&self) -> &T`

**`impl['a, T] Borrow[T] for &'a mut T`**

- `fn as_borrowed(&self) -> &T`

**`impl Borrow[str] for String`**

- `fn as_borrowed(&self) -> &str`

**`impl[T] Borrow[[]T] for Vec[T]`**

- `fn as_borrowed(&self) -> &[]T`

**`impl[T, comptime N: usize] Borrow[[]T] for [N]T`**

- `fn as_borrowed(&self) -> &[]T`

**`impl[T] Borrow[T] for Box[T]`**

- `fn as_borrowed(&self) -> &T`

**`impl[T] Borrow[T] for std.rc.Rc[T]`**

- `fn as_borrowed(&self) -> &T`

**`impl[T] Borrow[T] for std.sync.Arc[T]`**

- `fn as_borrowed(&self) -> &T`

```tsurugi
pub trait ToOwned
```
借用した形から所有する値を作る（str → String、[]T → Vec[T]、Clone な T → T）

- `type Owned: Borrow[Self]`
- `fn to_owned(&self) -> Self.Owned`

**`impl[T: Clone] ToOwned for T`**

- `type Owned = T`
- `fn to_owned(&self) -> T`

**`impl ToOwned for str`**

- `type Owned = String`
- `fn to_owned(&self) -> String`

**`impl[T: Clone] ToOwned for []T`**

- `type Owned = Vec[T]`
- `fn to_owned(&self) -> Vec[T]`

```tsurugi
pub enum Cow['a, B: ToOwned]
```
借用した値か所有する値のどちらか（clone-on-write）。変更が要るときだけ写しを作る。 `Deref` で `&B` として読める

**`impl['a, B: ToOwned] Cow['a, B]`**

- `pub fn is_borrowed(&self) -> bool`
- `pub fn is_owned(&self) -> bool`
- `pub fn into_owned(self) -> B.Owned` — 所有する値にする（借用していれば写しを作る）
- `pub fn to_mut(&mut self) -> &mut B.Owned` — 所有する値への可変参照（借用していれば、先に写しを作って Owned に切り替える）

**`impl['a, B: ToOwned] std.ops.Deref for Cow['a, B]`**

- `type Target = B`
- `fn deref(&self) -> &B`

**`impl['a, B: ToOwned] Clone for Cow['a, B]`**

- `fn clone(&self) -> Cow['a, B]`

**`impl['a, B: ToOwned + Eq] Eq for Cow['a, B]`**

- `fn eq(&self, other: &Cow['a, B]) -> bool`

**`impl['a, B: ToOwned + std.fmt.Debug] std.fmt.Debug for Cow['a, B]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a, B: ToOwned + std.fmt.Display] std.fmt.Display for Cow['a, B]`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl['a] From[&'a str] for Cow['a, str]`**

- `fn from(s: &'a str) -> Cow['a, str]`

**`impl['a] From[String] for Cow['a, str]`**

- `fn from(s: String) -> Cow['a, str]`

**`impl['a, T: Clone] From[&'a []T] for Cow['a, []T]`**

- `fn from(s: &'a []T) -> Cow['a, []T]`

**`impl['a, T: Clone] From[Vec[T]] for Cow['a, []T]`**

- `fn from(v: Vec[T]) -> Cow['a, []T]`

**`impl['a] From[Cow['a, str]] for String`**

- `fn from(c: Cow['a, str]) -> String`

## `std.char`

文字のエスケープ（§13.5a）：`char.escape_debug`・`escape_default`・`escape_unicode` が返す反復子。 どれも文字の反復子（`Iterator[Item = char]`・`ExactSizeIterator`）で、`Display` で書ける（`to_string()` で文字列になる）

**`impl Escape`**

- `fn one(c: char) -> Escape`
- `fn two(c: char) -> Escape`
- `fn unicode(c: char) -> Escape` — `\u{hex}`（16 進は小文字、先頭の 0 は書かない）
- `fn default(c: char) -> Escape`
- `fn debug(c: char, ext: bool, sq: bool, dq: bool) -> Escape` — `{:?}` の形。ext：結合文字をエスケープするか、sq・dq：' と " をエスケープするか
- `fn len(&self) -> usize`
- `fn as_chars(&self) -> &[]char`

**`impl Iterator for Escape`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl std.fmt.Display for Escape`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn escape_unicode(c: char) -> EscapeUnicode
```
`c.escape_unicode()` と同じ

```tsurugi
pub fn escape_default(c: char) -> EscapeDefault
```
`c.escape_default()` と同じ

```tsurugi
pub fn escape_debug(c: char) -> EscapeDebug
```
`c.escape_debug()` と同じ（' と " の両方をエスケープし、結合文字も `\u{..}` にする）

```tsurugi
pub fn escape_debug_ext(c: char, ext: bool, sq: bool, dq: bool) -> EscapeDebug
```
`{:?}` の形（ext：結合文字をエスケープするか、sq・dq：' と " をエスケープするか。`str.escape_debug` が使う）

```tsurugi
pub fn write_debug(f: &mut std.fmt.Formatter, c: char, ext: bool, sq: bool, dq: bool) -> std.fmt.Result
```
`{:?}` の形で 1 文字を書く（ext：結合文字をエスケープするか、sq・dq：' と " をエスケープするか）

```tsurugi
@derive(Clone)
pub struct EscapeUnicode
```
`char.escape_unicode()` の反復子

```tsurugi
@derive(Clone)
pub struct EscapeDefault
```
`char.escape_default()` の反復子

```tsurugi
@derive(Clone)
pub struct EscapeDebug
```
`char.escape_debug()` の反復子

**`impl Iterator for EscapeUnicode`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl ExactSizeIterator for EscapeUnicode`**

- `fn len(&self) -> usize`

**`impl std.fmt.Display for EscapeUnicode`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for EscapeUnicode`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl Iterator for EscapeDefault`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl ExactSizeIterator for EscapeDefault`**

- `fn len(&self) -> usize`

**`impl std.fmt.Display for EscapeDefault`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for EscapeDefault`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl Iterator for EscapeDebug`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl ExactSizeIterator for EscapeDebug`**

- `fn len(&self) -> usize`

**`impl std.fmt.Display for EscapeDebug`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for EscapeDebug`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub fn from_u32(v: u32) -> Option[char]
```
`char.from_u32` と同じ：有効な Unicode スカラー値なら文字

```tsurugi
pub fn from_digit(d: u32, radix: u32) -> Option[char]
```
`char.from_digit` と同じ：radix 進の 1 桁の数字

```tsurugi
pub unsafe fn from_u32_unchecked(v: u32) -> char
```
`char.from_u32_unchecked` と同じ  # Safety v は有効な Unicode スカラー値であること

```tsurugi
pub fn decode_utf16[I: std.iter.IntoIterator[Item = u16]](iter: I) -> DecodeUtf16[I.IntoIter]
```
UTF-16 の符号単位の並びを文字に復号する反復子。対になっていないサロゲートは `Err(DecodeUtf16Error)`

```tsurugi
pub struct DecodeUtf16[I]
```
`decode_utf16` の反復子

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct DecodeUtf16Error
```
対になっていないサロゲート

**`impl DecodeUtf16Error`**

- `pub fn unpaired_surrogate(&self) -> u16` — 対になっていなかったサロゲートの符号単位

**`impl std.fmt.Display for DecodeUtf16Error`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl[I: Iterator[Item = u16]] Iterator for DecodeUtf16[I]`**

- `type Item = Result[char, DecodeUtf16Error]`
- `fn next(&mut self) -> Option[Result[char, DecodeUtf16Error]]`

## `std.hint`

最適化とスピン待ちのヒント（§13.8c）

```tsurugi
pub fn black_box[T](v: T) -> T
```
v をそのまま返すが、コンパイラには中身が見えない値として扱わせる（ベンチマークで計算が消されないようにする）。 最適化を妨げるだけで、正しさの保証には使えない

```tsurugi
pub fn spin_loop()
```
スピン待ちの繰り返しの中で呼ぶ。x86_64 では pause、AArch64 では yield 命令になり、 インタプリタ（--interp）ではほかのスレッドに順番を譲る

```tsurugi
@track_caller
pub unsafe fn unreachable_unchecked() -> !
```
ここには到達しないと約束する。到達すると未定義動作（デバッグ時の安全なビルドではパニックする）

```tsurugi
@track_caller
pub unsafe fn assert_unchecked(c: bool)
```
条件 c が成り立つと約束する。成り立たなければ未定義動作（v0.1 では確かめてパニックする）

## `std.io`

標準入出力（§13.9.1）：標準入力の読込み（`stdin()`・`read_line()`・`lines()`）、 標準出力・標準エラー出力への書込み（`stdout()`・`stderr()`）、読み書きのトレイト `Read`・`Write`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum ErrorKind
```
入出力の誤りの種類

**`impl ErrorKind`**

- `pub fn as_str(&self) -> &'static str` — 種類の短い説明（英語。`Display` と同じ）

**`impl std.fmt.Display for ErrorKind`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Debug, Clone, Eq)
pub struct Error
```
入出力の誤り （§13.9.1）`std.fs`・`std.env`・`std.process` のファイル・ディレクトリの操作もこの型で失敗を返す

**`impl Error`**

- `pub fn new(kind: ErrorKind, msg: &str) -> Error`
- `pub fn other(msg: &str) -> Error` — 種類 Other の誤り
- `pub fn kind(&self) -> ErrorKind`
- `pub fn raw_os_error(&self) -> Option[i32]` — OS から得た誤りなら、その番号（POSIX の errno・Windows の GetLastError）
- `pub fn last_os_error() -> Error` — 直前に失敗した OS の呼出しの誤り。メッセージは種類の説明と番号（`"entity not found (os error 2)"`）
- `pub fn last_os_error_at(what: &str) -> Error` — 直前に失敗した OS の呼出しの誤りに、対象（パスなど）を添える：`"<what>: entity not found (os error 2)"`。 失敗した呼出しの直後に、ほかの OS の呼出しより先に呼ぶ

**`impl std.convert.From[ErrorKind] for Error`**

- `fn from(k: ErrorKind) -> Error`

**`impl std.fmt.Display for Error`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub trait Read
```
読み込み元。`read` は buf に読んで、読んだバイト数を返す（0 は終わり）

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`
- `fn read_to_end(&mut self, out: &mut Vec[u8]) -> Result[usize, Error]` — 終わりまで読んで out の後ろに足し、足したバイト数を返す
- `fn read_to_string(&mut self, out: &mut String) -> Result[usize, Error]` — 終わりまで読んで out の後ろに足す。正しい UTF-8 でなければ InvalidData（out は変えない）
- `fn read_exact(&mut self, buf: &mut []u8) -> Result[(), Error]` — buf をちょうど埋めるまで読む。途中で終わりに達したら UnexpectedEof
- `fn bytes(self) -> Bytes[Self]` — 1 バイトずつの反復子（要素は `Result[u8, Error]`）。BufReader で包むと速い
- `fn take(self, limit: u64) -> Take[Self]` — 最大 limit バイトだけ読む読み手
- `fn chain[R: Read](self, next: R) -> Chain[Self, R]` — self を終わりまで読んだら next を読む読み手
- `fn by_ref(&mut self) -> &mut Self` — 所有権を渡さずにアダプタで包むための可変参照

```tsurugi
pub fn write_fmt_to[W: Write](w: &mut W, f: std.fmt.Formatter) -> Result[(), Error]
```
`std.io.Write` への組込みの `write`・`writeln`（§13.3.1）：書式化した結果をまとめて write_all で書く

```tsurugi
pub trait Write
```
書込み先。`write` は buf の先頭から書いて、書いたバイト数を返す

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`
- `fn flush(&mut self) -> Result[(), Error]` — ためている出力を書き出す（既定では何もしない）
- `fn write_all(&mut self, buf: &[]u8) -> Result[(), Error]` — buf をすべて書く。書込み先が 1 バイトも受け取らなければ WriteZero
- `fn write_str(&mut self, s: &str) -> Result[(), Error]` — 文字列を UTF-8 のバイト列として書く
- `fn by_ref(&mut self) -> &mut Self` — 所有権を渡さずにアダプタで包むための可変参照

**`impl['a] Read for &'a []u8`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl['a, R: Read] Read for &'a mut R`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl['a, W: Write] Write for &'a mut W`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`
- `fn flush(&mut self) -> Result[(), Error]`

**`impl Write for Vec[u8]`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

```tsurugi
pub struct Stdin
```
標準入力。先読みのバッファはプロセスで1つで、すべての `Stdin` とスレッドが共有する

```tsurugi
pub fn stdin() -> Stdin
```
標準入力を返す

**`impl Stdin`**

- `pub fn lock(&self) -> StdinLock` — 先読みのバッファを直接見る読み手（`BufRead`）。読み残した分はランタイムのバッファに残るので、 手放した後の `read_line` などがそこから続けて読む
- `pub fn read_line(&self, out: &mut String) -> Result[usize, Error]` — 1 行（改行を含む）を読んで out の後ろに足し、読んだバイト数を返す。終わりに達していれば 0。 正しい UTF-8 でなければ InvalidData（その行は読み捨て、out は変えない）
- `pub fn lines(&self) -> Lines` — 行ごとの反復子。各行から末尾の改行（`\n` と `\r\n`）を除く

**`impl Read for Stdin`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

```tsurugi
pub struct Lines
```
標準入力の行の反復子（`Stdin.lines`・`std.io.lines`）。誤りがあればそれを返して終わる

**`impl Iterator for Lines`**

- `type Item = Result[String, Error]`
- `fn next(&mut self) -> Option[Result[String, Error]]`

```tsurugi
pub fn read_line() -> Option[String]
```
標準入力から 1 行を読み、末尾の改行を除いて返す。終わりに達しているか、読めなければ None

```tsurugi
pub fn lines() -> Lines
```
標準入力の行の反復子（`stdin().lines()` と同じ）

```tsurugi
pub fn read_to_string() -> Result[String, Error]
```
標準入力を終わりまで読んで文字列で返す

```tsurugi
pub struct Stdout
```
標準出力。`print`・`println` と同じく、ためずにすぐ書く

```tsurugi
pub struct Stderr
```
標準エラー出力。`eprint`・`eprintln` と同じく、ためずにすぐ書く

```tsurugi
pub fn stdout() -> Stdout
```
標準出力を返す

```tsurugi
pub fn stderr() -> Stderr
```
標準エラー出力を返す

**`impl Stdout`**

- `pub fn lock(&self) -> StdoutLock` — 書き手（`Stdout` と同じく、ためずにすぐ書く）

**`impl Stderr`**

- `pub fn lock(&self) -> StderrLock` — 書き手（`Stderr` と同じく、ためずにすぐ書く）

```tsurugi
pub struct StdoutLock
```
`Stdout.lock()` の書き手

```tsurugi
pub struct StderrLock
```
`Stderr.lock()` の書き手

**`impl Write for StdoutLock`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

**`impl Write for StderrLock`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

**`impl Write for Stdout`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

**`impl Write for Stderr`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

```tsurugi
pub trait BufRead: Read
```
内部にバッファを持つ読み手。行ごと・区切りのバイトごとに読める

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]` — バッファの中のまだ読んでいない部分（空ならバッファを満たしてから返す。空のままなら終わり）
- `fn consume(&mut self, n: usize)` — fill_buf が返したうち、先頭の n バイトを読んだことにする
- `fn has_data_left(&mut self) -> Result[bool, Error]` — まだ読むものがあるか
- `fn read_until(&mut self, byte: u8, out: &mut Vec[u8]) -> Result[usize, Error]` — byte（を含む）まで、または終わりまで読んで out に足す。読んだバイト数を返す（0 なら終わり）
- `fn read_line(&mut self, out: &mut String) -> Result[usize, Error]` — 改行（を含む）まで読んで out に足す。読んだバイト数を返す（0 なら終わり）。正しい UTF-8 でなければ InvalidData
- `fn lines(self) -> BufLines[Self]` — 行の反復子（末尾の改行 `\n`・`\r\n` を除く）
- `fn split(self, byte: u8) -> Split[Self]` — byte で区切った部分の反復子（区切りのバイトを除く）

```tsurugi
pub struct BufLines[B]
```
`BufRead.lines` の反復子。誤りがあればそれを返して終わる

**`impl[B: BufRead] Iterator for BufLines[B]`**

- `type Item = Result[String, Error]`
- `fn next(&mut self) -> Option[Result[String, Error]]`

```tsurugi
pub struct Split[B]
```
`BufRead.split` の反復子

**`impl[B: BufRead] Iterator for Split[B]`**

- `type Item = Result[Vec[u8], Error]`
- `fn next(&mut self) -> Option[Result[Vec[u8], Error]]`

**`impl['a, B: BufRead] BufRead for &'a mut B`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

**`impl['a] BufRead for &'a []u8`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

```tsurugi
pub struct BufReader[R]
```
読み手 R の前にバッファを置き、小さな読込みをまとめる。`BufRead` で行ごとに読める

**`impl[R: Read] BufReader[R]`**

- `pub fn new(inner: R) -> BufReader[R]` — 8 KiB のバッファで包む
- `pub fn with_capacity(cap: usize, inner: R) -> BufReader[R]` — cap バイトのバッファで包む（cap が 0 なら 1）
- `pub fn get_ref(&self) -> &R`
- `pub fn get_mut(&mut self) -> &mut R` — 中の読み手への可変参照（直接読むと、バッファの中身と順序が食い違う）
- `pub fn into_inner(self) -> R` — 中の読み手を返す（バッファに残っていたデータは捨てる）
- `pub fn buffer(&self) -> &[]u8` — バッファの中のまだ読んでいない部分
- `pub fn capacity(&self) -> usize`

**`impl[R: Read] Read for BufReader[R]`**

- `fn read(&mut self, out: &mut []u8) -> Result[usize, Error]`

**`impl[R: Read] BufRead for BufReader[R]`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

```tsurugi
pub struct BufWriter[W: Write]
```
書き手 W の前にバッファを置き、小さな書込みをまとめる。drop・`flush`・`into_inner` のときに残りを書く （drop のときの書込みの誤りは無視されるので、確かめるには `flush` を呼ぶ）

**`impl[W: Write] BufWriter[W]`**

- `pub fn new(inner: W) -> BufWriter[W]` — 8 KiB のバッファで包む
- `pub fn with_capacity(cap: usize, inner: W) -> BufWriter[W]` — cap バイトのバッファで包む
- `pub fn get_ref(&self) -> &W`
- `pub fn get_mut(&mut self) -> &mut W` — 中の書き手への可変参照（直接書くと、バッファの中身と順序が食い違う）
- `pub fn buffer(&self) -> &[]u8` — バッファの中のまだ書いていない部分
- `pub fn capacity(&self) -> usize`
- `pub fn into_inner(mut self) -> Result[W, Error]` — 残りを書いてから中の書き手を返す
- `fn flush_buf(&mut self) -> Result[(), Error]`

**`impl[W: Write] Write for BufWriter[W]`**

- `fn write(&mut self, data: &[]u8) -> Result[usize, Error]`
- `fn flush(&mut self) -> Result[(), Error]`

**`impl[W: Write] Drop for BufWriter[W]`**

- `fn drop(&mut self)`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum SeekFrom
```
シークの基準：先頭から・終わりから・今の位置から

```tsurugi
pub trait Seek
```
読み書きする位置を動かせるもの（`File`・`BufReader`・`BufWriter`、`&mut S`）

- `fn seek(&mut self, pos: SeekFrom) -> Result[u64, Error]` — 位置を動かし、新しい位置（先頭からのバイト数）を返す。負の位置になるなら InvalidInput
- `fn rewind(&mut self) -> Result[(), Error]` — 先頭に戻す
- `fn stream_position(&mut self) -> Result[u64, Error]` — 今の位置
- `fn stream_len(&mut self) -> Result[u64, Error]` — 全体の長さ（位置は元に戻す）
- `fn seek_relative(&mut self, offset: i64) -> Result[(), Error]` — 今の位置から offset だけ動かす

**`impl['a, S: Seek] Seek for &'a mut S`**

- `fn seek(&mut self, pos: SeekFrom) -> Result[u64, Error]`

```tsurugi
pub fn seek_offset(base: u64, delta: i64) -> Result[u64, Error]
```
基準の位置 base に delta を足した位置。負・溢れなら InvalidInput（シークを実装する型が使う）

**`impl[R: Read + Seek] Seek for BufReader[R]`**

- `fn seek(&mut self, pos: SeekFrom) -> Result[u64, Error]`

**`impl[W: Write + Seek] Seek for BufWriter[W]`**

- `fn seek(&mut self, pos: SeekFrom) -> Result[u64, Error]`

```tsurugi
pub struct StdinLock
```
`Stdin.lock()` の読み手。`fill_buf` はランタイムの先読みを読み進めずに写し、`consume` で読み進める

**`impl Read for StdinLock`**

- `fn read(&mut self, out: &mut []u8) -> Result[usize, Error]`

**`impl BufRead for StdinLock`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

```tsurugi
pub struct Bytes[R]
```
`Read.bytes` の反復子

**`impl[R: Read] Iterator for Bytes[R]`**

- `type Item = Result[u8, Error]`
- `fn next(&mut self) -> Option[Result[u8, Error]]`

```tsurugi
pub struct Take[R]
```
`Read.take` の読み手：最大 limit バイトで終わる

**`impl[R] Take[R]`**

- `pub fn limit(&self) -> u64` — 残りの上限
- `pub fn set_limit(&mut self, limit: u64)`
- `pub fn get_ref(&self) -> &R`
- `pub fn get_mut(&mut self) -> &mut R`
- `pub fn into_inner(self) -> R`

**`impl[R: Read] Read for Take[R]`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl[R: BufRead] BufRead for Take[R]`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

```tsurugi
pub struct Chain[A, B]
```
`Read.chain` の読み手：1 つ目を終わりまで読んだら 2 つ目を読む

**`impl[A, B] Chain[A, B]`**

- `pub fn get_ref(&self) -> (&A, &B)`
- `pub fn into_inner(self) -> (A, B)`

**`impl[A: Read, B: Read] Read for Chain[A, B]`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl[A: BufRead, B: BufRead] BufRead for Chain[A, B]`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

```tsurugi
@derive(Debug, Clone, Eq)
pub struct Cursor[T]
```
メモリ上のバッファ（`Vec[u8]`・`&[]u8`・`&mut []u8`・`[N]u8` など）を、位置を持つ読み手・書き手にする

**`impl[T] Cursor[T]`**

- `pub fn new(inner: T) -> Cursor[T]` — 位置 0 で包む
- `pub fn into_inner(self) -> T`
- `pub fn get_ref(&self) -> &T`
- `pub fn get_mut(&mut self) -> &mut T` — 中のバッファへの可変参照（位置は変わらない）
- `pub fn position(&self) -> u64` — 次に読み書きする位置
- `pub fn set_position(&mut self, pos: u64)`

**`impl[T: AsRef[[]u8]] Cursor[T]`**

- `pub fn remaining_slice(&self) -> &[]u8` — 位置から後ろのまだ読んでいない部分（位置が終わりより先なら空）
- `pub fn is_empty(&self) -> bool` — 読み終えたか

**`impl[T: AsRef[[]u8]] Read for Cursor[T]`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl[T: AsRef[[]u8]] BufRead for Cursor[T]`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

**`impl[T: AsRef[[]u8]] Seek for Cursor[T]`**

- `fn seek(&mut self, pos: SeekFrom) -> Result[u64, Error]`

**`impl Write for Cursor[Vec[u8]]`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

**`impl['a] Write for Cursor[&'a mut Vec[u8]]`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

**`impl['a] Write for Cursor[&'a mut []u8]`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

**`impl[comptime N: usize] Write for Cursor[[N]u8]`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

```tsurugi
pub fn copy[R: Read, W: Write](r: &mut R, w: &mut W) -> Result[u64, Error]
```
r を終わりまで読んで w に書き、写したバイト数を返す（8 KiB ずつ）

```tsurugi
@derive(Debug, Clone, Copy, Default)
pub struct Sink
```
書いたものを捨てる書き手

```tsurugi
pub fn sink() -> Sink
```
書いたものを捨てる書き手を返す

**`impl Write for Sink`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

```tsurugi
@derive(Debug, Clone, Copy, Default)
pub struct Empty
```
いつも終わりの読み手（書いたものは捨てる）

```tsurugi
pub fn empty() -> Empty
```
いつも終わりの読み手を返す

**`impl Read for Empty`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl BufRead for Empty`**

- `fn fill_buf(&mut self) -> Result[&[]u8, Error]`
- `fn consume(&mut self, n: usize)`

**`impl Write for Empty`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`

```tsurugi
@derive(Debug, Clone, Copy)
pub struct Repeat
```
同じバイトを限りなく返す読み手（`take` と組み合わせる）

```tsurugi
pub fn repeat(byte: u8) -> Repeat
```
同じバイトを限りなく返す読み手を返す

**`impl Read for Repeat`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

## `std.math`

浮動小数点の数学関数（C の libm を使う）とビット列との変換。 利用者は `x.exp()`・`x.sin()`・`f32.from_bits(b)` などのメソッドとして使う。

```tsurugi
pub const PI: f64 = 3.141592653589793
```

```tsurugi
pub const E: f64 = 2.718281828459045
```

```tsurugi
pub const TAU: f64 = 6.283185307179586
```
2π

```tsurugi
pub const FRAC_PI_2: f64 = 1.5707963267948966
```

```tsurugi
pub const FRAC_PI_4: f64 = 0.7853981633974483
```

```tsurugi
pub const SQRT_2: f64 = 1.4142135623730951
```

```tsurugi
pub const FRAC_1_SQRT_2: f64 = 0.7071067811865476
```

```tsurugi
pub const LN_2: f64 = 0.6931471805599453
```

```tsurugi
pub const LN_10: f64 = 2.302585092994046
```

```tsurugi
pub const LOG2_E: f64 = 1.4426950408889634
```

```tsurugi
pub const LOG10_E: f64 = 0.4342944819032518
```

```tsurugi
pub fn exp(x: f64) -> f64
```

```tsurugi
pub fn ln(x: f64) -> f64
```

```tsurugi
pub fn sin(x: f64) -> f64
```

```tsurugi
pub fn cos(x: f64) -> f64
```

```tsurugi
pub fn tanh(x: f64) -> f64
```

```tsurugi
pub fn pow(x: f64, y: f64) -> f64
```

```tsurugi
pub fn tan(x: f64) -> f64
```
正接

```tsurugi
pub fn asin(x: f64) -> f64
```
逆正弦（[-π/2, π/2]。|x| > 1 なら NaN）

```tsurugi
pub fn acos(x: f64) -> f64
```
逆余弦（[0, π]。|x| > 1 なら NaN）

```tsurugi
pub fn atan(x: f64) -> f64
```
逆正接（(-π/2, π/2)）

```tsurugi
pub fn sinh(x: f64) -> f64
```
双曲線正弦

```tsurugi
pub fn cosh(x: f64) -> f64
```
双曲線余弦

```tsurugi
pub fn asinh(x: f64) -> f64
```
逆双曲線正弦

```tsurugi
pub fn acosh(x: f64) -> f64
```
逆双曲線余弦（x < 1 なら NaN）

```tsurugi
pub fn atanh(x: f64) -> f64
```
逆双曲線正接（|x| > 1 なら NaN）

```tsurugi
pub fn log2(x: f64) -> f64
```
2 を底とする対数

```tsurugi
pub fn log10(x: f64) -> f64
```
10 を底とする対数

```tsurugi
pub fn cbrt(x: f64) -> f64
```
立方根（負の数にも定義される）

```tsurugi
pub fn exp2(x: f64) -> f64
```
2 の x 乗

```tsurugi
pub fn expm1(x: f64) -> f64
```
e の x 乗から 1 を引いた値（x が 0 に近くても精度を失わない）

```tsurugi
pub fn log1p(x: f64) -> f64
```
1 + x の自然対数（x が 0 に近くても精度を失わない）

```tsurugi
pub fn atan2(y: f64, x: f64) -> f64
```
点 (x, y) の偏角（(-π, π]。象限を考慮する）

```tsurugi
pub fn hypot(x: f64, y: f64) -> f64
```
sqrt(x² + y²)（途中で桁あふれしない）

```tsurugi
pub fn fma(x: f64, y: f64, z: f64) -> f64
```
x * y + z を1回の丸めで計算する

```tsurugi
pub fn f64_to_bits(x: f64) -> u64
```

```tsurugi
pub fn f64_from_bits(b: u64) -> f64
```

```tsurugi
pub fn f32_to_bits(x: f32) -> u32
```

```tsurugi
pub fn f32_from_bits(b: u32) -> f32
```

## `std.net`

ネットワーク（§13.9.6）：IP アドレス・ソケットアドレス、TCP（`TcpStream`・`TcpListener`）と UDP（`UdpSocket`）。  ソケットはブロックする（読み書き・accept は終わるまで待つ）。待つ時間の上限は `set_read_timeout`・`set_write_timeout`、 接続の上限は `TcpStream.connect_timeout` で決める。誤りは `std.io.Error`（種類は `ErrorKind.ConnectionRefused` など）。

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct AddrParseError
```
IP アドレス・ソケットアドレスの文字列が正しくない（`parse` の誤り）

**`impl std.fmt.Display for AddrParseError`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Clone, Copy, Eq, Ord, Hash)
pub struct Ipv4Addr
```
IPv4 のアドレス

**`impl Ipv4Addr`**

- `pub const LOCALHOST: Ipv4Addr = Ipv4Addr` — 127.0.0.1
- `pub const UNSPECIFIED: Ipv4Addr = Ipv4Addr` — 0.0.0.0（すべてのアドレスで待つ）
- `pub const BROADCAST: Ipv4Addr = Ipv4Addr` — 255.255.255.255
- `pub fn new(a: u8, b: u8, c: u8, d: u8) -> Ipv4Addr`
- `pub fn octets(&self) -> [4]u8`
- `pub fn to_bits(&self) -> u32`
- `pub fn from_bits(v: u32) -> Ipv4Addr`
- `pub fn is_loopback(&self) -> bool` — 127.0.0.0/8
- `pub fn is_unspecified(&self) -> bool`
- `pub fn is_broadcast(&self) -> bool`
- `pub fn is_multicast(&self) -> bool` — 224.0.0.0/4
- `pub fn is_private(&self) -> bool` — 10.0.0.0/8・172.16.0.0/12・192.168.0.0/16
- `pub fn is_link_local(&self) -> bool` — 169.254.0.0/16
- `pub fn to_ipv6_mapped(&self) -> Ipv6Addr` — ::ffff:a.b.c.d

**`impl std.fmt.Display for Ipv4Addr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for Ipv4Addr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.str.FromStr for Ipv4Addr`**

- `type Err = AddrParseError`
- `fn from_str(s: &str) -> Result[Ipv4Addr, AddrParseError]` — "a.b.c.d"（各部分は 0〜255 の 10 進。先頭の 0 は許さない）

**`impl From[[4]u8] for Ipv4Addr`**

- `fn from(o: [4]u8) -> Ipv4Addr`

```tsurugi
@derive(Clone, Copy, Eq, Ord, Hash)
pub struct Ipv6Addr
```
IPv6 のアドレス

**`impl Ipv6Addr`**

- `pub const LOCALHOST: Ipv6Addr = Ipv6Addr` — ::1
- `pub const UNSPECIFIED: Ipv6Addr = Ipv6Addr` — ::
- `pub fn new(a: u16, b: u16, c: u16, d: u16, e: u16, f: u16, g: u16, h: u16) -> Ipv6Addr`
- `pub fn segments(&self) -> [8]u16`
- `pub fn octets(&self) -> [16]u8`
- `pub fn from_octets(o: [16]u8) -> Ipv6Addr`
- `pub fn is_loopback(&self) -> bool`
- `pub fn is_unspecified(&self) -> bool`
- `pub fn is_multicast(&self) -> bool` — ff00::/8
- `pub fn to_ipv4_mapped(&self) -> Option[Ipv4Addr]` — ::ffff:a.b.c.d なら a.b.c.d

**`impl std.fmt.Display for Ipv6Addr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result` — RFC 5952 の形：小文字の 16 進、最も長い（2 つ以上の）0 の並びを :: にする。::ffff:a.b.c.d は IPv4 の形で書く

**`impl std.fmt.Debug for Ipv6Addr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.str.FromStr for Ipv6Addr`**

- `type Err = AddrParseError`
- `fn from_str(s: &str) -> Result[Ipv6Addr, AddrParseError]`

**`impl From[[16]u8] for Ipv6Addr`**

- `fn from(o: [16]u8) -> Ipv6Addr`

**`impl From[[8]u16] for Ipv6Addr`**

- `fn from(s: [8]u16) -> Ipv6Addr`

```tsurugi
@derive(Clone, Copy, Eq, Ord, Hash)
pub enum IpAddr
```
IPv4 か IPv6 のアドレス

**`impl IpAddr`**

- `pub fn is_ipv4(&self) -> bool`
- `pub fn is_ipv6(&self) -> bool`
- `pub fn is_loopback(&self) -> bool`
- `pub fn is_unspecified(&self) -> bool`
- `pub fn is_multicast(&self) -> bool`

**`impl std.fmt.Display for IpAddr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for IpAddr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.str.FromStr for IpAddr`**

- `type Err = AddrParseError`
- `fn from_str(s: &str) -> Result[IpAddr, AddrParseError]`

- `impl From[Ipv4Addr] for IpAddr { fn from(a: Ipv4Addr) -> IpAddr { IpAddr.V4(a) } }`
- `impl From[Ipv6Addr] for IpAddr { fn from(a: Ipv6Addr) -> IpAddr { IpAddr.V6(a) } }`
- `impl From[[4]u8] for IpAddr { fn from(o: [4]u8) -> IpAddr { IpAddr.V4(Ipv4Addr { o: o }) } }`
- `impl From[[16]u8] for IpAddr { fn from(o: [16]u8) -> IpAddr { IpAddr.V6(Ipv6Addr.from_octets(o)) } }`
```tsurugi
@derive(Clone, Copy, Eq, Ord, Hash)
pub struct SocketAddr
```
IP アドレスとポートの組（IPv6 ならスコープの番号も持つ）

**`impl SocketAddr`**

- `pub fn new(ip: IpAddr, port: u16) -> SocketAddr`
- `pub fn new_v6(ip: Ipv6Addr, port: u16, flowinfo: u32, scope_id: u32) -> SocketAddr` — IPv6 のアドレスに、フロー情報とスコープ（インターフェースの番号）を付けたもの
- `pub fn ip(&self) -> IpAddr`
- `pub fn port(&self) -> u16`
- `pub fn set_ip(&mut self, ip: IpAddr)`
- `pub fn set_port(&mut self, port: u16)`
- `pub fn scope_id(&self) -> u32`
- `pub fn flowinfo(&self) -> u32`
- `pub fn is_ipv4(&self) -> bool`
- `pub fn is_ipv6(&self) -> bool`
- `fn encode(&self) -> [32]u8` — ランタイムとやり取りする 32 バイトの形
- `fn decode(a: &[32]u8) -> SocketAddr`

**`impl std.fmt.Display for SocketAddr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result` — "a.b.c.d:port"、IPv6 は "[addr]:port"（スコープがあれば "[addr%scope]:port"）

**`impl std.fmt.Debug for SocketAddr`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.str.FromStr for SocketAddr`**

- `type Err = AddrParseError`
- `fn from_str(s: &str) -> Result[SocketAddr, AddrParseError]` — "a.b.c.d:port" か "[IPv6]:port"（"[IPv6%scope]:port" も可）

**`impl[I: Into[IpAddr]] From[(I, u16)] for SocketAddr`**

- `fn from(p: (I, u16)) -> SocketAddr`

```tsurugi
pub trait ToSocketAddrs
```
ソケットアドレスの列に変換できる値（`TcpStream.connect` などが受け取る）。 `SocketAddr`、`(IpAddr, u16)`、`("名前", u16)`、`"名前:port"`（`&str`・`String`）、`&[]SocketAddr` が実装する

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl ToSocketAddrs for SocketAddr`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl ToSocketAddrs for (IpAddr, u16)`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl ToSocketAddrs for (Ipv4Addr, u16)`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl ToSocketAddrs for (Ipv6Addr, u16)`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl['a] ToSocketAddrs for (&'a str, u16)`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl ToSocketAddrs for (String, u16)`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl['a] ToSocketAddrs for &'a str`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl ToSocketAddrs for String`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl['a] ToSocketAddrs for &'a []SocketAddr`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

**`impl['a, T: ToSocketAddrs] ToSocketAddrs for &'a T`**

- `fn to_socket_addrs(&self) -> Result[Vec[SocketAddr], Error]`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum Shutdown
```
`TcpStream.shutdown` で閉じる向き

```tsurugi
@derive(Debug)
pub struct TcpStream
```
TCP の接続。`io.Read`・`io.Write` を実装し、drop で閉じる

**`impl TcpStream`**

- `pub fn connect[A: ToSocketAddrs](addr: A) -> Result[TcpStream, Error]` — 接続する。名前が複数のアドレスになれば、順に試して最初に接続できたものを使う
- `pub fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> Result[TcpStream, Error]` — timeout までに接続できなければ ErrorKind.TimedOut（0 の時間は InvalidInput）
- `pub fn peer_addr(&self) -> Result[SocketAddr, Error]`
- `pub fn local_addr(&self) -> Result[SocketAddr, Error]`
- `pub fn shutdown(&self, how: Shutdown) -> Result[(), Error]` — 読む側・書く側・両方を閉じる（Write を閉じると、相手は入力の終わりを読む）
- `pub fn try_clone(&self) -> Result[TcpStream, Error]` — 同じ接続を指す別の値（ほかのスレッドで読み、こちらで書く、など）
- `pub fn set_read_timeout(&self, d: Option[Duration]) -> Result[(), Error]` — 読込みで待つ時間の上限（None は上限なし）。過ぎると ErrorKind.TimedOut
- `pub fn set_write_timeout(&self, d: Option[Duration]) -> Result[(), Error]`
- `pub fn read_timeout(&self) -> Result[Option[Duration], Error]`
- `pub fn write_timeout(&self) -> Result[Option[Duration], Error]`
- `pub fn set_nodelay(&self, on: bool) -> Result[(), Error]` — 小さな書込みをまとめずにすぐ送る（Nagle のアルゴリズムを止める）
- `pub fn nodelay(&self) -> Result[bool, Error]`
- `pub fn set_ttl(&self, ttl: u32) -> Result[(), Error]`
- `pub fn ttl(&self) -> Result[u32, Error]`
- `pub fn peek(&self, buf: &mut []u8) -> Result[usize, Error]` — 読むが、受け取ったデータを取り除かない

**`impl std.io.Read for TcpStream`**

- `fn read(&mut self, buf: &mut []u8) -> Result[usize, Error]`

**`impl std.io.Write for TcpStream`**

- `fn write(&mut self, buf: &[]u8) -> Result[usize, Error]`
- `fn flush(&mut self) -> Result[(), Error]`

**`impl std.ops.Drop for TcpStream`**

- `fn drop(&mut self)`

```tsurugi
@derive(Debug)
pub struct TcpListener
```
TCP の接続を待つソケット。drop で閉じる

**`impl TcpListener`**

- `pub fn bind[A: ToSocketAddrs](addr: A) -> Result[TcpListener, Error]` — アドレスで待ち始める。ポート 0 なら OS が空いているポートを選ぶ（local_addr で分かる）
- `pub fn local_addr(&self) -> Result[SocketAddr, Error]`
- `pub fn accept(&self) -> Result[(TcpStream, SocketAddr), Error]` — 次の接続を待ち、(接続, 相手のアドレス) を返す
- `pub fn incoming(&self) -> Incoming` — 接続を順に受け取る反復子（終わらない。誤りは Err として返す）
- `pub fn try_clone(&self) -> Result[TcpListener, Error]`
- `pub fn set_ttl(&self, ttl: u32) -> Result[(), Error]`
- `pub fn ttl(&self) -> Result[u32, Error]`

**`impl std.ops.Drop for TcpListener`**

- `fn drop(&mut self)`

```tsurugi
pub struct Incoming['a]
```
`TcpListener.incoming` の反復子

**`impl['a] Iterator for Incoming['a]`**

- `type Item = Result[TcpStream, Error]`
- `fn next(&mut self) -> Option[Result[TcpStream, Error]]`

```tsurugi
@derive(Debug)
pub struct UdpSocket
```
UDP のソケット。drop で閉じる

**`impl UdpSocket`**

- `pub fn bind[A: ToSocketAddrs](addr: A) -> Result[UdpSocket, Error]` — アドレスに結び付ける（ポート 0 なら OS が選ぶ）
- `pub fn local_addr(&self) -> Result[SocketAddr, Error]`
- `pub fn peer_addr(&self) -> Result[SocketAddr, Error]` — connect した相手
- `pub fn send_to[A: ToSocketAddrs](&self, buf: &[]u8, addr: A) -> Result[usize, Error]` — buf を1つのデータグラムとして addr へ送る（名前は最初のアドレスを使う）。送ったバイト数を返す
- `pub fn recv_from(&self, buf: &mut []u8) -> Result[(usize, SocketAddr), Error]` — データグラムを1つ受け取り、(バイト数, 送り手) を返す。buf に入らない部分は捨てられる
- `pub fn peek_from(&self, buf: &mut []u8) -> Result[(usize, SocketAddr), Error]` — recv_from と同じだが、データグラムを取り除かない
- `fn recv_from_impl(&self, buf: &mut []u8, peek: i32) -> Result[(usize, SocketAddr), Error]`
- `pub fn connect[A: ToSocketAddrs](&self, addr: A) -> Result[(), Error]` — 相手を決める。以後 send・recv はその相手とだけやり取りする
- `pub fn send(&self, buf: &[]u8) -> Result[usize, Error]` — connect した相手へ送る
- `pub fn recv(&self, buf: &mut []u8) -> Result[usize, Error]` — connect した相手から受け取る
- `pub fn peek(&self, buf: &mut []u8) -> Result[usize, Error]`
- `pub fn set_read_timeout(&self, d: Option[Duration]) -> Result[(), Error]`
- `pub fn set_write_timeout(&self, d: Option[Duration]) -> Result[(), Error]`
- `pub fn read_timeout(&self) -> Result[Option[Duration], Error]`
- `pub fn write_timeout(&self) -> Result[Option[Duration], Error]`
- `pub fn set_broadcast(&self, on: bool) -> Result[(), Error]` — ブロードキャストのアドレスへ送れるようにする
- `pub fn broadcast(&self) -> Result[bool, Error]`
- `pub fn set_ttl(&self, ttl: u32) -> Result[(), Error]`
- `pub fn ttl(&self) -> Result[u32, Error]`
- `pub fn try_clone(&self) -> Result[UdpSocket, Error]`

**`impl std.ops.Drop for UdpSocket`**

- `fn drop(&mut self)`

## `std.num`

数値の補助型（§13.8b）。このファイルは scripts/gen_num.py が生成する  - `Wrapping[T]`：演算があふれると折り返す整数（`Wrapping(250u8) + Wrapping(10u8) == Wrapping(4u8)`） - `Saturating[T]`：演算があふれると最大値・最小値に張り付く整数 - `NonZero[T]`（`NonZeroU32` など）：0 でないことが型で保証された整数。 `Option[NonZeroU32]` は 0 を `None` に使うので、`u32` と同じ大きさになる（§15.1.4） - 数値の変換の誤りの型 `ParseIntError`・`ParseFloatError`（定義は `std.str`）・`TryFromIntError`（定義は `std.convert`）もここから使える

```tsurugi
pub use std.str.{ParseIntError, ParseFloatError}
pub use std.convert.TryFromIntError
```

```tsurugi
pub struct Wrapping[T](pub T)
```
演算があふれると折り返す整数。中身は `.0` で読み書きできる

```tsurugi
pub struct Saturating[T](pub T)
```
演算があふれると最大値・最小値に張り付く整数。中身は `.0` で読み書きできる

```tsurugi
pub struct NonZero[T]
```
0 でない整数。`NonZero[u32].new(v)`（または `NonZeroU32.new(v)`）で作り、`get()` で値を得る

```tsurugi
pub type NonZeroU8 = NonZero[u8]
```

```tsurugi
pub type NonZeroU16 = NonZero[u16]
```

```tsurugi
pub type NonZeroU32 = NonZero[u32]
```

```tsurugi
pub type NonZeroU64 = NonZero[u64]
```

```tsurugi
pub type NonZeroU128 = NonZero[u128]
```

```tsurugi
pub type NonZeroUsize = NonZero[usize]
```

```tsurugi
pub type NonZeroI8 = NonZero[i8]
```

```tsurugi
pub type NonZeroI16 = NonZero[i16]
```

```tsurugi
pub type NonZeroI32 = NonZero[i32]
```

```tsurugi
pub type NonZeroI64 = NonZero[i64]
```

```tsurugi
pub type NonZeroI128 = NonZero[i128]
```

```tsurugi
pub type NonZeroIsize = NonZero[isize]
```

- `impl std.ops.Add for Wrapping[u8] { type Output = Wrapping[u8]; fn add(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[u8] { fn add_assign(&mut self, rhs: Wrapping[u8]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[u8] { type Output = Wrapping[u8]; fn sub(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[u8] { fn sub_assign(&mut self, rhs: Wrapping[u8]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[u8] { type Output = Wrapping[u8]; fn mul(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[u8] { fn mul_assign(&mut self, rhs: Wrapping[u8]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[u8] { type Output = Wrapping[u8]; fn div(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Wrapping[u8] { fn div_assign(&mut self, rhs: Wrapping[u8]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[u8] { type Output = Wrapping[u8]; fn rem(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0 % rhs.0) } }`
- `impl std.ops.RemAssign for Wrapping[u8] { fn rem_assign(&mut self, rhs: Wrapping[u8]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[u8] { type Output = Wrapping[u8]; fn bitand(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[u8] { fn bitand_assign(&mut self, rhs: Wrapping[u8]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[u8] { type Output = Wrapping[u8]; fn bitor(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[u8] { fn bitor_assign(&mut self, rhs: Wrapping[u8]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[u8] { type Output = Wrapping[u8]; fn bitxor(self, rhs: Wrapping[u8]) -> Wrapping[u8] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[u8] { fn bitxor_assign(&mut self, rhs: Wrapping[u8]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[u8] { type Output = Wrapping[u8]; fn not(self) -> Wrapping[u8] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[u8] { type Output = Wrapping[u8]; fn neg(self) -> Wrapping[u8] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[u8] { type Output = Wrapping[u8]; fn shl(self, rhs: usize) -> Wrapping[u8] { Wrapping(self.0 << ((rhs as u32) & 7u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[u8] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[u8] { type Output = Wrapping[u8]; fn shr(self, rhs: usize) -> Wrapping[u8] { Wrapping(self.0 >> ((rhs as u32) & 7u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[u8] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[u8] { fn clone(&self) -> Wrapping[u8] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[u8] {}`
- `impl std.cmp.Eq for Wrapping[u8] { fn eq(&self, other: &Wrapping[u8]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[u8] { fn cmp(&self, other: &Wrapping[u8]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[u8] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[u8] { fn default() -> Wrapping[u8] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[u8]] for Wrapping[u8] { fn sum[I: Iterator[Item = Wrapping[u8]]](it: I) -> Wrapping[u8] { let mut s = Wrapping(0 as u8); for x in it { s = s + x }; s } }`
**`impl Wrapping[u8]`**

- `pub const MIN: Wrapping[u8] = Wrapping(u8.MIN)`
- `pub const MAX: Wrapping[u8] = Wrapping(u8.MAX)`
- `pub const BITS: u32 = 8`
- `pub fn pow(self, exp: u32) -> Wrapping[u8]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

- `impl std.ops.Add for Saturating[u8] { type Output = Saturating[u8]; fn add(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[u8] { fn add_assign(&mut self, rhs: Saturating[u8]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[u8] { type Output = Saturating[u8]; fn sub(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[u8] { fn sub_assign(&mut self, rhs: Saturating[u8]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[u8] { type Output = Saturating[u8]; fn mul(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[u8] { fn mul_assign(&mut self, rhs: Saturating[u8]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[u8] { type Output = Saturating[u8]; fn div(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Saturating[u8] { fn div_assign(&mut self, rhs: Saturating[u8]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[u8] { type Output = Saturating[u8]; fn bitand(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[u8] { fn bitand_assign(&mut self, rhs: Saturating[u8]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[u8] { type Output = Saturating[u8]; fn bitor(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[u8] { fn bitor_assign(&mut self, rhs: Saturating[u8]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[u8] { type Output = Saturating[u8]; fn bitxor(self, rhs: Saturating[u8]) -> Saturating[u8] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[u8] { fn bitxor_assign(&mut self, rhs: Saturating[u8]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[u8] { type Output = Saturating[u8]; fn not(self) -> Saturating[u8] { Saturating(!self.0) } }`
- `impl std.clone.Clone for Saturating[u8] { fn clone(&self) -> Saturating[u8] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[u8] {}`
- `impl std.cmp.Eq for Saturating[u8] { fn eq(&self, other: &Saturating[u8]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[u8] { fn cmp(&self, other: &Saturating[u8]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[u8] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[u8] { fn default() -> Saturating[u8] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[u8]] for Saturating[u8] { fn sum[I: Iterator[Item = Saturating[u8]]](it: I) -> Saturating[u8] { let mut s = Saturating(0 as u8); for x in it { s = s + x }; s } }`
**`impl Saturating[u8]`**

- `pub const MIN: Saturating[u8] = Saturating(u8.MIN)`
- `pub const MAX: Saturating[u8] = Saturating(u8.MAX)`
- `pub const BITS: u32 = 8`
- `pub fn pow(self, exp: u32) -> Saturating[u8]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

**`impl NonZero[u8]`**

- `pub const BITS: u32 = 8`
- `pub const MIN: NonZero[u8] = NonZero`
- `pub const MAX: NonZero[u8] = NonZero`
- `pub fn new(v: u8) -> Option[NonZero[u8]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: u8) -> NonZero[u8]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> u8`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[u8]) -> Option[NonZero[u8]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[u8]) -> NonZero[u8]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[u8]]`
- `pub fn checked_add(self, other: u8) -> Option[NonZero[u8]]` — 和があふれれば None（0 にはならない）
- `pub fn saturating_add(self, other: u8) -> NonZero[u8]`
- `pub fn is_power_of_two(self) -> bool`
- `pub fn ilog2(self) -> u32` — 2 を底とする対数（切り捨て）。0 でないので常に定義される
- `pub fn ilog10(self) -> u32`

- `impl std.clone.Clone for NonZero[u8] { fn clone(&self) -> NonZero[u8] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[u8] {}`
- `impl std.cmp.Eq for NonZero[u8] { fn eq(&self, other: &NonZero[u8]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[u8] { fn cmp(&self, other: &NonZero[u8]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[u8] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[u8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[u8]] for u8 { fn from(n: NonZero[u8]) -> u8 { n.value } }`
- `impl std.ops.BitOr for NonZero[u8] { type Output = NonZero[u8]; fn bitor(self, rhs: NonZero[u8]) -> NonZero[u8] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[u8] for NonZero[u8] { type Output = NonZero[u8]; fn bitor(self, rhs: u8) -> NonZero[u8] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[u8]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[u8], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[u16] { type Output = Wrapping[u16]; fn add(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[u16] { fn add_assign(&mut self, rhs: Wrapping[u16]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[u16] { type Output = Wrapping[u16]; fn sub(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[u16] { fn sub_assign(&mut self, rhs: Wrapping[u16]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[u16] { type Output = Wrapping[u16]; fn mul(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[u16] { fn mul_assign(&mut self, rhs: Wrapping[u16]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[u16] { type Output = Wrapping[u16]; fn div(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Wrapping[u16] { fn div_assign(&mut self, rhs: Wrapping[u16]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[u16] { type Output = Wrapping[u16]; fn rem(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0 % rhs.0) } }`
- `impl std.ops.RemAssign for Wrapping[u16] { fn rem_assign(&mut self, rhs: Wrapping[u16]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[u16] { type Output = Wrapping[u16]; fn bitand(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[u16] { fn bitand_assign(&mut self, rhs: Wrapping[u16]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[u16] { type Output = Wrapping[u16]; fn bitor(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[u16] { fn bitor_assign(&mut self, rhs: Wrapping[u16]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[u16] { type Output = Wrapping[u16]; fn bitxor(self, rhs: Wrapping[u16]) -> Wrapping[u16] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[u16] { fn bitxor_assign(&mut self, rhs: Wrapping[u16]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[u16] { type Output = Wrapping[u16]; fn not(self) -> Wrapping[u16] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[u16] { type Output = Wrapping[u16]; fn neg(self) -> Wrapping[u16] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[u16] { type Output = Wrapping[u16]; fn shl(self, rhs: usize) -> Wrapping[u16] { Wrapping(self.0 << ((rhs as u32) & 15u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[u16] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[u16] { type Output = Wrapping[u16]; fn shr(self, rhs: usize) -> Wrapping[u16] { Wrapping(self.0 >> ((rhs as u32) & 15u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[u16] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[u16] { fn clone(&self) -> Wrapping[u16] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[u16] {}`
- `impl std.cmp.Eq for Wrapping[u16] { fn eq(&self, other: &Wrapping[u16]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[u16] { fn cmp(&self, other: &Wrapping[u16]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[u16] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[u16] { fn default() -> Wrapping[u16] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[u16]] for Wrapping[u16] { fn sum[I: Iterator[Item = Wrapping[u16]]](it: I) -> Wrapping[u16] { let mut s = Wrapping(0 as u16); for x in it { s = s + x }; s } }`
**`impl Wrapping[u16]`**

- `pub const MIN: Wrapping[u16] = Wrapping(u16.MIN)`
- `pub const MAX: Wrapping[u16] = Wrapping(u16.MAX)`
- `pub const BITS: u32 = 16`
- `pub fn pow(self, exp: u32) -> Wrapping[u16]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

- `impl std.ops.Add for Saturating[u16] { type Output = Saturating[u16]; fn add(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[u16] { fn add_assign(&mut self, rhs: Saturating[u16]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[u16] { type Output = Saturating[u16]; fn sub(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[u16] { fn sub_assign(&mut self, rhs: Saturating[u16]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[u16] { type Output = Saturating[u16]; fn mul(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[u16] { fn mul_assign(&mut self, rhs: Saturating[u16]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[u16] { type Output = Saturating[u16]; fn div(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Saturating[u16] { fn div_assign(&mut self, rhs: Saturating[u16]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[u16] { type Output = Saturating[u16]; fn bitand(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[u16] { fn bitand_assign(&mut self, rhs: Saturating[u16]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[u16] { type Output = Saturating[u16]; fn bitor(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[u16] { fn bitor_assign(&mut self, rhs: Saturating[u16]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[u16] { type Output = Saturating[u16]; fn bitxor(self, rhs: Saturating[u16]) -> Saturating[u16] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[u16] { fn bitxor_assign(&mut self, rhs: Saturating[u16]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[u16] { type Output = Saturating[u16]; fn not(self) -> Saturating[u16] { Saturating(!self.0) } }`
- `impl std.clone.Clone for Saturating[u16] { fn clone(&self) -> Saturating[u16] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[u16] {}`
- `impl std.cmp.Eq for Saturating[u16] { fn eq(&self, other: &Saturating[u16]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[u16] { fn cmp(&self, other: &Saturating[u16]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[u16] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[u16] { fn default() -> Saturating[u16] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[u16]] for Saturating[u16] { fn sum[I: Iterator[Item = Saturating[u16]]](it: I) -> Saturating[u16] { let mut s = Saturating(0 as u16); for x in it { s = s + x }; s } }`
**`impl Saturating[u16]`**

- `pub const MIN: Saturating[u16] = Saturating(u16.MIN)`
- `pub const MAX: Saturating[u16] = Saturating(u16.MAX)`
- `pub const BITS: u32 = 16`
- `pub fn pow(self, exp: u32) -> Saturating[u16]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

**`impl NonZero[u16]`**

- `pub const BITS: u32 = 16`
- `pub const MIN: NonZero[u16] = NonZero`
- `pub const MAX: NonZero[u16] = NonZero`
- `pub fn new(v: u16) -> Option[NonZero[u16]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: u16) -> NonZero[u16]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> u16`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[u16]) -> Option[NonZero[u16]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[u16]) -> NonZero[u16]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[u16]]`
- `pub fn checked_add(self, other: u16) -> Option[NonZero[u16]]` — 和があふれれば None（0 にはならない）
- `pub fn saturating_add(self, other: u16) -> NonZero[u16]`
- `pub fn is_power_of_two(self) -> bool`
- `pub fn ilog2(self) -> u32` — 2 を底とする対数（切り捨て）。0 でないので常に定義される
- `pub fn ilog10(self) -> u32`

- `impl std.clone.Clone for NonZero[u16] { fn clone(&self) -> NonZero[u16] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[u16] {}`
- `impl std.cmp.Eq for NonZero[u16] { fn eq(&self, other: &NonZero[u16]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[u16] { fn cmp(&self, other: &NonZero[u16]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[u16] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[u16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[u16]] for u16 { fn from(n: NonZero[u16]) -> u16 { n.value } }`
- `impl std.ops.BitOr for NonZero[u16] { type Output = NonZero[u16]; fn bitor(self, rhs: NonZero[u16]) -> NonZero[u16] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[u16] for NonZero[u16] { type Output = NonZero[u16]; fn bitor(self, rhs: u16) -> NonZero[u16] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[u16]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[u16], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[u32] { type Output = Wrapping[u32]; fn add(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[u32] { fn add_assign(&mut self, rhs: Wrapping[u32]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[u32] { type Output = Wrapping[u32]; fn sub(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[u32] { fn sub_assign(&mut self, rhs: Wrapping[u32]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[u32] { type Output = Wrapping[u32]; fn mul(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[u32] { fn mul_assign(&mut self, rhs: Wrapping[u32]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[u32] { type Output = Wrapping[u32]; fn div(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Wrapping[u32] { fn div_assign(&mut self, rhs: Wrapping[u32]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[u32] { type Output = Wrapping[u32]; fn rem(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0 % rhs.0) } }`
- `impl std.ops.RemAssign for Wrapping[u32] { fn rem_assign(&mut self, rhs: Wrapping[u32]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[u32] { type Output = Wrapping[u32]; fn bitand(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[u32] { fn bitand_assign(&mut self, rhs: Wrapping[u32]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[u32] { type Output = Wrapping[u32]; fn bitor(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[u32] { fn bitor_assign(&mut self, rhs: Wrapping[u32]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[u32] { type Output = Wrapping[u32]; fn bitxor(self, rhs: Wrapping[u32]) -> Wrapping[u32] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[u32] { fn bitxor_assign(&mut self, rhs: Wrapping[u32]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[u32] { type Output = Wrapping[u32]; fn not(self) -> Wrapping[u32] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[u32] { type Output = Wrapping[u32]; fn neg(self) -> Wrapping[u32] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[u32] { type Output = Wrapping[u32]; fn shl(self, rhs: usize) -> Wrapping[u32] { Wrapping(self.0 << ((rhs as u32) & 31u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[u32] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[u32] { type Output = Wrapping[u32]; fn shr(self, rhs: usize) -> Wrapping[u32] { Wrapping(self.0 >> ((rhs as u32) & 31u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[u32] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[u32] { fn clone(&self) -> Wrapping[u32] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[u32] {}`
- `impl std.cmp.Eq for Wrapping[u32] { fn eq(&self, other: &Wrapping[u32]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[u32] { fn cmp(&self, other: &Wrapping[u32]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[u32] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[u32] { fn default() -> Wrapping[u32] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[u32]] for Wrapping[u32] { fn sum[I: Iterator[Item = Wrapping[u32]]](it: I) -> Wrapping[u32] { let mut s = Wrapping(0 as u32); for x in it { s = s + x }; s } }`
**`impl Wrapping[u32]`**

- `pub const MIN: Wrapping[u32] = Wrapping(u32.MIN)`
- `pub const MAX: Wrapping[u32] = Wrapping(u32.MAX)`
- `pub const BITS: u32 = 32`
- `pub fn pow(self, exp: u32) -> Wrapping[u32]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

- `impl std.ops.Add for Saturating[u32] { type Output = Saturating[u32]; fn add(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[u32] { fn add_assign(&mut self, rhs: Saturating[u32]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[u32] { type Output = Saturating[u32]; fn sub(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[u32] { fn sub_assign(&mut self, rhs: Saturating[u32]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[u32] { type Output = Saturating[u32]; fn mul(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[u32] { fn mul_assign(&mut self, rhs: Saturating[u32]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[u32] { type Output = Saturating[u32]; fn div(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Saturating[u32] { fn div_assign(&mut self, rhs: Saturating[u32]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[u32] { type Output = Saturating[u32]; fn bitand(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[u32] { fn bitand_assign(&mut self, rhs: Saturating[u32]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[u32] { type Output = Saturating[u32]; fn bitor(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[u32] { fn bitor_assign(&mut self, rhs: Saturating[u32]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[u32] { type Output = Saturating[u32]; fn bitxor(self, rhs: Saturating[u32]) -> Saturating[u32] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[u32] { fn bitxor_assign(&mut self, rhs: Saturating[u32]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[u32] { type Output = Saturating[u32]; fn not(self) -> Saturating[u32] { Saturating(!self.0) } }`
- `impl std.clone.Clone for Saturating[u32] { fn clone(&self) -> Saturating[u32] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[u32] {}`
- `impl std.cmp.Eq for Saturating[u32] { fn eq(&self, other: &Saturating[u32]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[u32] { fn cmp(&self, other: &Saturating[u32]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[u32] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[u32] { fn default() -> Saturating[u32] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[u32]] for Saturating[u32] { fn sum[I: Iterator[Item = Saturating[u32]]](it: I) -> Saturating[u32] { let mut s = Saturating(0 as u32); for x in it { s = s + x }; s } }`
**`impl Saturating[u32]`**

- `pub const MIN: Saturating[u32] = Saturating(u32.MIN)`
- `pub const MAX: Saturating[u32] = Saturating(u32.MAX)`
- `pub const BITS: u32 = 32`
- `pub fn pow(self, exp: u32) -> Saturating[u32]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

**`impl NonZero[u32]`**

- `pub const BITS: u32 = 32`
- `pub const MIN: NonZero[u32] = NonZero`
- `pub const MAX: NonZero[u32] = NonZero`
- `pub fn new(v: u32) -> Option[NonZero[u32]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: u32) -> NonZero[u32]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[u32]) -> Option[NonZero[u32]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[u32]) -> NonZero[u32]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[u32]]`
- `pub fn checked_add(self, other: u32) -> Option[NonZero[u32]]` — 和があふれれば None（0 にはならない）
- `pub fn saturating_add(self, other: u32) -> NonZero[u32]`
- `pub fn is_power_of_two(self) -> bool`
- `pub fn ilog2(self) -> u32` — 2 を底とする対数（切り捨て）。0 でないので常に定義される
- `pub fn ilog10(self) -> u32`

- `impl std.clone.Clone for NonZero[u32] { fn clone(&self) -> NonZero[u32] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[u32] {}`
- `impl std.cmp.Eq for NonZero[u32] { fn eq(&self, other: &NonZero[u32]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[u32] { fn cmp(&self, other: &NonZero[u32]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[u32] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[u32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[u32]] for u32 { fn from(n: NonZero[u32]) -> u32 { n.value } }`
- `impl std.ops.BitOr for NonZero[u32] { type Output = NonZero[u32]; fn bitor(self, rhs: NonZero[u32]) -> NonZero[u32] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[u32] for NonZero[u32] { type Output = NonZero[u32]; fn bitor(self, rhs: u32) -> NonZero[u32] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[u32]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[u32], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[u64] { type Output = Wrapping[u64]; fn add(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[u64] { fn add_assign(&mut self, rhs: Wrapping[u64]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[u64] { type Output = Wrapping[u64]; fn sub(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[u64] { fn sub_assign(&mut self, rhs: Wrapping[u64]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[u64] { type Output = Wrapping[u64]; fn mul(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[u64] { fn mul_assign(&mut self, rhs: Wrapping[u64]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[u64] { type Output = Wrapping[u64]; fn div(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Wrapping[u64] { fn div_assign(&mut self, rhs: Wrapping[u64]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[u64] { type Output = Wrapping[u64]; fn rem(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0 % rhs.0) } }`
- `impl std.ops.RemAssign for Wrapping[u64] { fn rem_assign(&mut self, rhs: Wrapping[u64]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[u64] { type Output = Wrapping[u64]; fn bitand(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[u64] { fn bitand_assign(&mut self, rhs: Wrapping[u64]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[u64] { type Output = Wrapping[u64]; fn bitor(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[u64] { fn bitor_assign(&mut self, rhs: Wrapping[u64]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[u64] { type Output = Wrapping[u64]; fn bitxor(self, rhs: Wrapping[u64]) -> Wrapping[u64] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[u64] { fn bitxor_assign(&mut self, rhs: Wrapping[u64]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[u64] { type Output = Wrapping[u64]; fn not(self) -> Wrapping[u64] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[u64] { type Output = Wrapping[u64]; fn neg(self) -> Wrapping[u64] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[u64] { type Output = Wrapping[u64]; fn shl(self, rhs: usize) -> Wrapping[u64] { Wrapping(self.0 << ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[u64] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[u64] { type Output = Wrapping[u64]; fn shr(self, rhs: usize) -> Wrapping[u64] { Wrapping(self.0 >> ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[u64] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[u64] { fn clone(&self) -> Wrapping[u64] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[u64] {}`
- `impl std.cmp.Eq for Wrapping[u64] { fn eq(&self, other: &Wrapping[u64]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[u64] { fn cmp(&self, other: &Wrapping[u64]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[u64] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[u64] { fn default() -> Wrapping[u64] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[u64]] for Wrapping[u64] { fn sum[I: Iterator[Item = Wrapping[u64]]](it: I) -> Wrapping[u64] { let mut s = Wrapping(0 as u64); for x in it { s = s + x }; s } }`
**`impl Wrapping[u64]`**

- `pub const MIN: Wrapping[u64] = Wrapping(u64.MIN)`
- `pub const MAX: Wrapping[u64] = Wrapping(u64.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Wrapping[u64]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

- `impl std.ops.Add for Saturating[u64] { type Output = Saturating[u64]; fn add(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[u64] { fn add_assign(&mut self, rhs: Saturating[u64]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[u64] { type Output = Saturating[u64]; fn sub(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[u64] { fn sub_assign(&mut self, rhs: Saturating[u64]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[u64] { type Output = Saturating[u64]; fn mul(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[u64] { fn mul_assign(&mut self, rhs: Saturating[u64]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[u64] { type Output = Saturating[u64]; fn div(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Saturating[u64] { fn div_assign(&mut self, rhs: Saturating[u64]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[u64] { type Output = Saturating[u64]; fn bitand(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[u64] { fn bitand_assign(&mut self, rhs: Saturating[u64]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[u64] { type Output = Saturating[u64]; fn bitor(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[u64] { fn bitor_assign(&mut self, rhs: Saturating[u64]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[u64] { type Output = Saturating[u64]; fn bitxor(self, rhs: Saturating[u64]) -> Saturating[u64] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[u64] { fn bitxor_assign(&mut self, rhs: Saturating[u64]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[u64] { type Output = Saturating[u64]; fn not(self) -> Saturating[u64] { Saturating(!self.0) } }`
- `impl std.clone.Clone for Saturating[u64] { fn clone(&self) -> Saturating[u64] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[u64] {}`
- `impl std.cmp.Eq for Saturating[u64] { fn eq(&self, other: &Saturating[u64]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[u64] { fn cmp(&self, other: &Saturating[u64]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[u64] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[u64] { fn default() -> Saturating[u64] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[u64]] for Saturating[u64] { fn sum[I: Iterator[Item = Saturating[u64]]](it: I) -> Saturating[u64] { let mut s = Saturating(0 as u64); for x in it { s = s + x }; s } }`
**`impl Saturating[u64]`**

- `pub const MIN: Saturating[u64] = Saturating(u64.MIN)`
- `pub const MAX: Saturating[u64] = Saturating(u64.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Saturating[u64]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

**`impl NonZero[u64]`**

- `pub const BITS: u32 = 64`
- `pub const MIN: NonZero[u64] = NonZero`
- `pub const MAX: NonZero[u64] = NonZero`
- `pub fn new(v: u64) -> Option[NonZero[u64]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: u64) -> NonZero[u64]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> u64`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[u64]) -> Option[NonZero[u64]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[u64]) -> NonZero[u64]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[u64]]`
- `pub fn checked_add(self, other: u64) -> Option[NonZero[u64]]` — 和があふれれば None（0 にはならない）
- `pub fn saturating_add(self, other: u64) -> NonZero[u64]`
- `pub fn is_power_of_two(self) -> bool`
- `pub fn ilog2(self) -> u32` — 2 を底とする対数（切り捨て）。0 でないので常に定義される
- `pub fn ilog10(self) -> u32`

- `impl std.clone.Clone for NonZero[u64] { fn clone(&self) -> NonZero[u64] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[u64] {}`
- `impl std.cmp.Eq for NonZero[u64] { fn eq(&self, other: &NonZero[u64]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[u64] { fn cmp(&self, other: &NonZero[u64]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[u64] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[u64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[u64]] for u64 { fn from(n: NonZero[u64]) -> u64 { n.value } }`
- `impl std.ops.BitOr for NonZero[u64] { type Output = NonZero[u64]; fn bitor(self, rhs: NonZero[u64]) -> NonZero[u64] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[u64] for NonZero[u64] { type Output = NonZero[u64]; fn bitor(self, rhs: u64) -> NonZero[u64] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[u64]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[u64], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[u128] { type Output = Wrapping[u128]; fn add(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[u128] { fn add_assign(&mut self, rhs: Wrapping[u128]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[u128] { type Output = Wrapping[u128]; fn sub(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[u128] { fn sub_assign(&mut self, rhs: Wrapping[u128]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[u128] { type Output = Wrapping[u128]; fn mul(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[u128] { fn mul_assign(&mut self, rhs: Wrapping[u128]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[u128] { type Output = Wrapping[u128]; fn div(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Wrapping[u128] { fn div_assign(&mut self, rhs: Wrapping[u128]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[u128] { type Output = Wrapping[u128]; fn rem(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0 % rhs.0) } }`
- `impl std.ops.RemAssign for Wrapping[u128] { fn rem_assign(&mut self, rhs: Wrapping[u128]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[u128] { type Output = Wrapping[u128]; fn bitand(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[u128] { fn bitand_assign(&mut self, rhs: Wrapping[u128]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[u128] { type Output = Wrapping[u128]; fn bitor(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[u128] { fn bitor_assign(&mut self, rhs: Wrapping[u128]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[u128] { type Output = Wrapping[u128]; fn bitxor(self, rhs: Wrapping[u128]) -> Wrapping[u128] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[u128] { fn bitxor_assign(&mut self, rhs: Wrapping[u128]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[u128] { type Output = Wrapping[u128]; fn not(self) -> Wrapping[u128] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[u128] { type Output = Wrapping[u128]; fn neg(self) -> Wrapping[u128] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[u128] { type Output = Wrapping[u128]; fn shl(self, rhs: usize) -> Wrapping[u128] { Wrapping(self.0 << ((rhs as u32) & 127u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[u128] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[u128] { type Output = Wrapping[u128]; fn shr(self, rhs: usize) -> Wrapping[u128] { Wrapping(self.0 >> ((rhs as u32) & 127u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[u128] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[u128] { fn clone(&self) -> Wrapping[u128] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[u128] {}`
- `impl std.cmp.Eq for Wrapping[u128] { fn eq(&self, other: &Wrapping[u128]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[u128] { fn cmp(&self, other: &Wrapping[u128]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[u128] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[u128] { fn default() -> Wrapping[u128] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[u128]] for Wrapping[u128] { fn sum[I: Iterator[Item = Wrapping[u128]]](it: I) -> Wrapping[u128] { let mut s = Wrapping(0 as u128); for x in it { s = s + x }; s } }`
**`impl Wrapping[u128]`**

- `pub const MIN: Wrapping[u128] = Wrapping(u128.MIN)`
- `pub const MAX: Wrapping[u128] = Wrapping(u128.MAX)`
- `pub const BITS: u32 = 128`
- `pub fn pow(self, exp: u32) -> Wrapping[u128]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

- `impl std.ops.Add for Saturating[u128] { type Output = Saturating[u128]; fn add(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[u128] { fn add_assign(&mut self, rhs: Saturating[u128]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[u128] { type Output = Saturating[u128]; fn sub(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[u128] { fn sub_assign(&mut self, rhs: Saturating[u128]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[u128] { type Output = Saturating[u128]; fn mul(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[u128] { fn mul_assign(&mut self, rhs: Saturating[u128]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[u128] { type Output = Saturating[u128]; fn div(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Saturating[u128] { fn div_assign(&mut self, rhs: Saturating[u128]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[u128] { type Output = Saturating[u128]; fn bitand(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[u128] { fn bitand_assign(&mut self, rhs: Saturating[u128]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[u128] { type Output = Saturating[u128]; fn bitor(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[u128] { fn bitor_assign(&mut self, rhs: Saturating[u128]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[u128] { type Output = Saturating[u128]; fn bitxor(self, rhs: Saturating[u128]) -> Saturating[u128] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[u128] { fn bitxor_assign(&mut self, rhs: Saturating[u128]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[u128] { type Output = Saturating[u128]; fn not(self) -> Saturating[u128] { Saturating(!self.0) } }`
- `impl std.clone.Clone for Saturating[u128] { fn clone(&self) -> Saturating[u128] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[u128] {}`
- `impl std.cmp.Eq for Saturating[u128] { fn eq(&self, other: &Saturating[u128]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[u128] { fn cmp(&self, other: &Saturating[u128]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[u128] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[u128] { fn default() -> Saturating[u128] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[u128]] for Saturating[u128] { fn sum[I: Iterator[Item = Saturating[u128]]](it: I) -> Saturating[u128] { let mut s = Saturating(0 as u128); for x in it { s = s + x }; s } }`
**`impl Saturating[u128]`**

- `pub const MIN: Saturating[u128] = Saturating(u128.MIN)`
- `pub const MAX: Saturating[u128] = Saturating(u128.MAX)`
- `pub const BITS: u32 = 128`
- `pub fn pow(self, exp: u32) -> Saturating[u128]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

**`impl NonZero[u128]`**

- `pub const BITS: u32 = 128`
- `pub const MIN: NonZero[u128] = NonZero`
- `pub const MAX: NonZero[u128] = NonZero`
- `pub fn new(v: u128) -> Option[NonZero[u128]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: u128) -> NonZero[u128]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> u128`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[u128]) -> Option[NonZero[u128]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[u128]) -> NonZero[u128]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[u128]]`
- `pub fn checked_add(self, other: u128) -> Option[NonZero[u128]]` — 和があふれれば None（0 にはならない）
- `pub fn saturating_add(self, other: u128) -> NonZero[u128]`
- `pub fn is_power_of_two(self) -> bool`
- `pub fn ilog2(self) -> u32` — 2 を底とする対数（切り捨て）。0 でないので常に定義される
- `pub fn ilog10(self) -> u32`

- `impl std.clone.Clone for NonZero[u128] { fn clone(&self) -> NonZero[u128] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[u128] {}`
- `impl std.cmp.Eq for NonZero[u128] { fn eq(&self, other: &NonZero[u128]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[u128] { fn cmp(&self, other: &NonZero[u128]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[u128] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[u128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[u128]] for u128 { fn from(n: NonZero[u128]) -> u128 { n.value } }`
- `impl std.ops.BitOr for NonZero[u128] { type Output = NonZero[u128]; fn bitor(self, rhs: NonZero[u128]) -> NonZero[u128] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[u128] for NonZero[u128] { type Output = NonZero[u128]; fn bitor(self, rhs: u128) -> NonZero[u128] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[u128]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[u128], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[usize] { type Output = Wrapping[usize]; fn add(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[usize] { fn add_assign(&mut self, rhs: Wrapping[usize]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[usize] { type Output = Wrapping[usize]; fn sub(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[usize] { fn sub_assign(&mut self, rhs: Wrapping[usize]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[usize] { type Output = Wrapping[usize]; fn mul(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[usize] { fn mul_assign(&mut self, rhs: Wrapping[usize]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[usize] { type Output = Wrapping[usize]; fn div(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Wrapping[usize] { fn div_assign(&mut self, rhs: Wrapping[usize]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[usize] { type Output = Wrapping[usize]; fn rem(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0 % rhs.0) } }`
- `impl std.ops.RemAssign for Wrapping[usize] { fn rem_assign(&mut self, rhs: Wrapping[usize]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[usize] { type Output = Wrapping[usize]; fn bitand(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[usize] { fn bitand_assign(&mut self, rhs: Wrapping[usize]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[usize] { type Output = Wrapping[usize]; fn bitor(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[usize] { fn bitor_assign(&mut self, rhs: Wrapping[usize]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[usize] { type Output = Wrapping[usize]; fn bitxor(self, rhs: Wrapping[usize]) -> Wrapping[usize] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[usize] { fn bitxor_assign(&mut self, rhs: Wrapping[usize]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[usize] { type Output = Wrapping[usize]; fn not(self) -> Wrapping[usize] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[usize] { type Output = Wrapping[usize]; fn neg(self) -> Wrapping[usize] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[usize] { type Output = Wrapping[usize]; fn shl(self, rhs: usize) -> Wrapping[usize] { Wrapping(self.0 << ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[usize] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[usize] { type Output = Wrapping[usize]; fn shr(self, rhs: usize) -> Wrapping[usize] { Wrapping(self.0 >> ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[usize] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[usize] { fn clone(&self) -> Wrapping[usize] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[usize] {}`
- `impl std.cmp.Eq for Wrapping[usize] { fn eq(&self, other: &Wrapping[usize]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[usize] { fn cmp(&self, other: &Wrapping[usize]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[usize] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[usize] { fn default() -> Wrapping[usize] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[usize]] for Wrapping[usize] { fn sum[I: Iterator[Item = Wrapping[usize]]](it: I) -> Wrapping[usize] { let mut s = Wrapping(0 as usize); for x in it { s = s + x }; s } }`
**`impl Wrapping[usize]`**

- `pub const MIN: Wrapping[usize] = Wrapping(usize.MIN)`
- `pub const MAX: Wrapping[usize] = Wrapping(usize.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Wrapping[usize]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

- `impl std.ops.Add for Saturating[usize] { type Output = Saturating[usize]; fn add(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[usize] { fn add_assign(&mut self, rhs: Saturating[usize]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[usize] { type Output = Saturating[usize]; fn sub(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[usize] { fn sub_assign(&mut self, rhs: Saturating[usize]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[usize] { type Output = Saturating[usize]; fn mul(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[usize] { fn mul_assign(&mut self, rhs: Saturating[usize]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[usize] { type Output = Saturating[usize]; fn div(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0 / rhs.0) } }`
- `impl std.ops.DivAssign for Saturating[usize] { fn div_assign(&mut self, rhs: Saturating[usize]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[usize] { type Output = Saturating[usize]; fn bitand(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[usize] { fn bitand_assign(&mut self, rhs: Saturating[usize]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[usize] { type Output = Saturating[usize]; fn bitor(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[usize] { fn bitor_assign(&mut self, rhs: Saturating[usize]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[usize] { type Output = Saturating[usize]; fn bitxor(self, rhs: Saturating[usize]) -> Saturating[usize] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[usize] { fn bitxor_assign(&mut self, rhs: Saturating[usize]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[usize] { type Output = Saturating[usize]; fn not(self) -> Saturating[usize] { Saturating(!self.0) } }`
- `impl std.clone.Clone for Saturating[usize] { fn clone(&self) -> Saturating[usize] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[usize] {}`
- `impl std.cmp.Eq for Saturating[usize] { fn eq(&self, other: &Saturating[usize]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[usize] { fn cmp(&self, other: &Saturating[usize]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[usize] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[usize] { fn default() -> Saturating[usize] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[usize]] for Saturating[usize] { fn sum[I: Iterator[Item = Saturating[usize]]](it: I) -> Saturating[usize] { let mut s = Saturating(0 as usize); for x in it { s = s + x }; s } }`
**`impl Saturating[usize]`**

- `pub const MIN: Saturating[usize] = Saturating(usize.MIN)`
- `pub const MAX: Saturating[usize] = Saturating(usize.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Saturating[usize]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`

**`impl NonZero[usize]`**

- `pub const BITS: u32 = 64`
- `pub const MIN: NonZero[usize] = NonZero`
- `pub const MAX: NonZero[usize] = NonZero`
- `pub fn new(v: usize) -> Option[NonZero[usize]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: usize) -> NonZero[usize]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> usize`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[usize]) -> Option[NonZero[usize]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[usize]) -> NonZero[usize]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[usize]]`
- `pub fn checked_add(self, other: usize) -> Option[NonZero[usize]]` — 和があふれれば None（0 にはならない）
- `pub fn saturating_add(self, other: usize) -> NonZero[usize]`
- `pub fn is_power_of_two(self) -> bool`
- `pub fn ilog2(self) -> u32` — 2 を底とする対数（切り捨て）。0 でないので常に定義される
- `pub fn ilog10(self) -> u32`

- `impl std.clone.Clone for NonZero[usize] { fn clone(&self) -> NonZero[usize] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[usize] {}`
- `impl std.cmp.Eq for NonZero[usize] { fn eq(&self, other: &NonZero[usize]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[usize] { fn cmp(&self, other: &NonZero[usize]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[usize] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[usize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[usize]] for usize { fn from(n: NonZero[usize]) -> usize { n.value } }`
- `impl std.ops.BitOr for NonZero[usize] { type Output = NonZero[usize]; fn bitor(self, rhs: NonZero[usize]) -> NonZero[usize] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[usize] for NonZero[usize] { type Output = NonZero[usize]; fn bitor(self, rhs: usize) -> NonZero[usize] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[usize]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[usize], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[i8] { type Output = Wrapping[i8]; fn add(self, rhs: Wrapping[i8]) -> Wrapping[i8] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[i8] { fn add_assign(&mut self, rhs: Wrapping[i8]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[i8] { type Output = Wrapping[i8]; fn sub(self, rhs: Wrapping[i8]) -> Wrapping[i8] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[i8] { fn sub_assign(&mut self, rhs: Wrapping[i8]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[i8] { type Output = Wrapping[i8]; fn mul(self, rhs: Wrapping[i8]) -> Wrapping[i8] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[i8] { fn mul_assign(&mut self, rhs: Wrapping[i8]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[i8] { type Output = Wrapping[i8]; fn div(self, rhs: Wrapping[i8]) -> Wrapping[i8] { if rhs.0 == -1 { Wrapping(self.0.wrapping_neg()) } else { Wrapping(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Wrapping[i8] { fn div_assign(&mut self, rhs: Wrapping[i8]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[i8] { type Output = Wrapping[i8]; fn rem(self, rhs: Wrapping[i8]) -> Wrapping[i8] { if rhs.0 == -1 { Wrapping(0) } else { Wrapping(self.0 % rhs.0) } } }`
- `impl std.ops.RemAssign for Wrapping[i8] { fn rem_assign(&mut self, rhs: Wrapping[i8]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[i8] { type Output = Wrapping[i8]; fn bitand(self, rhs: Wrapping[i8]) -> Wrapping[i8] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[i8] { fn bitand_assign(&mut self, rhs: Wrapping[i8]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[i8] { type Output = Wrapping[i8]; fn bitor(self, rhs: Wrapping[i8]) -> Wrapping[i8] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[i8] { fn bitor_assign(&mut self, rhs: Wrapping[i8]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[i8] { type Output = Wrapping[i8]; fn bitxor(self, rhs: Wrapping[i8]) -> Wrapping[i8] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[i8] { fn bitxor_assign(&mut self, rhs: Wrapping[i8]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[i8] { type Output = Wrapping[i8]; fn not(self) -> Wrapping[i8] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[i8] { type Output = Wrapping[i8]; fn neg(self) -> Wrapping[i8] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[i8] { type Output = Wrapping[i8]; fn shl(self, rhs: usize) -> Wrapping[i8] { Wrapping(self.0 << ((rhs as u32) & 7u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[i8] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[i8] { type Output = Wrapping[i8]; fn shr(self, rhs: usize) -> Wrapping[i8] { Wrapping(self.0 >> ((rhs as u32) & 7u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[i8] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[i8] { fn clone(&self) -> Wrapping[i8] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[i8] {}`
- `impl std.cmp.Eq for Wrapping[i8] { fn eq(&self, other: &Wrapping[i8]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[i8] { fn cmp(&self, other: &Wrapping[i8]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[i8] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[i8] { fn default() -> Wrapping[i8] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[i8]] for Wrapping[i8] { fn sum[I: Iterator[Item = Wrapping[i8]]](it: I) -> Wrapping[i8] { let mut s = Wrapping(0 as i8); for x in it { s = s + x }; s } }`
**`impl Wrapping[i8]`**

- `pub const MIN: Wrapping[i8] = Wrapping(i8.MIN)`
- `pub const MAX: Wrapping[i8] = Wrapping(i8.MAX)`
- `pub const BITS: u32 = 8`
- `pub fn pow(self, exp: u32) -> Wrapping[i8]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Wrapping[i8]`
- `pub fn is_negative(self) -> bool`

- `impl std.ops.Add for Saturating[i8] { type Output = Saturating[i8]; fn add(self, rhs: Saturating[i8]) -> Saturating[i8] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[i8] { fn add_assign(&mut self, rhs: Saturating[i8]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[i8] { type Output = Saturating[i8]; fn sub(self, rhs: Saturating[i8]) -> Saturating[i8] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[i8] { fn sub_assign(&mut self, rhs: Saturating[i8]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[i8] { type Output = Saturating[i8]; fn mul(self, rhs: Saturating[i8]) -> Saturating[i8] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[i8] { fn mul_assign(&mut self, rhs: Saturating[i8]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[i8] { type Output = Saturating[i8]; fn div(self, rhs: Saturating[i8]) -> Saturating[i8] { if rhs.0 == -1 { Saturating(self.0.saturating_neg()) } else { Saturating(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Saturating[i8] { fn div_assign(&mut self, rhs: Saturating[i8]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[i8] { type Output = Saturating[i8]; fn bitand(self, rhs: Saturating[i8]) -> Saturating[i8] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[i8] { fn bitand_assign(&mut self, rhs: Saturating[i8]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[i8] { type Output = Saturating[i8]; fn bitor(self, rhs: Saturating[i8]) -> Saturating[i8] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[i8] { fn bitor_assign(&mut self, rhs: Saturating[i8]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[i8] { type Output = Saturating[i8]; fn bitxor(self, rhs: Saturating[i8]) -> Saturating[i8] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[i8] { fn bitxor_assign(&mut self, rhs: Saturating[i8]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[i8] { type Output = Saturating[i8]; fn not(self) -> Saturating[i8] { Saturating(!self.0) } }`
- `impl std.ops.Neg for Saturating[i8] { type Output = Saturating[i8]; fn neg(self) -> Saturating[i8] { Saturating(self.0.saturating_neg()) } }`
- `impl std.clone.Clone for Saturating[i8] { fn clone(&self) -> Saturating[i8] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[i8] {}`
- `impl std.cmp.Eq for Saturating[i8] { fn eq(&self, other: &Saturating[i8]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[i8] { fn cmp(&self, other: &Saturating[i8]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[i8] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[i8] { fn default() -> Saturating[i8] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[i8]] for Saturating[i8] { fn sum[I: Iterator[Item = Saturating[i8]]](it: I) -> Saturating[i8] { let mut s = Saturating(0 as i8); for x in it { s = s + x }; s } }`
**`impl Saturating[i8]`**

- `pub const MIN: Saturating[i8] = Saturating(i8.MIN)`
- `pub const MAX: Saturating[i8] = Saturating(i8.MAX)`
- `pub const BITS: u32 = 8`
- `pub fn pow(self, exp: u32) -> Saturating[i8]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Saturating[i8]`
- `pub fn is_negative(self) -> bool`

**`impl NonZero[i8]`**

- `pub const BITS: u32 = 8`
- `pub const MIN: NonZero[i8] = NonZero`
- `pub const MAX: NonZero[i8] = NonZero`
- `pub fn new(v: i8) -> Option[NonZero[i8]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: i8) -> NonZero[i8]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> i8`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[i8]) -> Option[NonZero[i8]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[i8]) -> NonZero[i8]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[i8]]`
- `pub fn is_negative(self) -> bool`
- `pub fn is_positive(self) -> bool`
- `pub fn checked_abs(self) -> Option[NonZero[i8]]` — 絶対値。MIN ではあふれるので None
- `pub fn checked_neg(self) -> Option[NonZero[i8]]`
- `pub fn unsigned_abs(self) -> NonZero[u8]`

- `impl std.clone.Clone for NonZero[i8] { fn clone(&self) -> NonZero[i8] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[i8] {}`
- `impl std.cmp.Eq for NonZero[i8] { fn eq(&self, other: &NonZero[i8]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[i8] { fn cmp(&self, other: &NonZero[i8]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[i8] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[i8] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[i8]] for i8 { fn from(n: NonZero[i8]) -> i8 { n.value } }`
- `impl std.ops.BitOr for NonZero[i8] { type Output = NonZero[i8]; fn bitor(self, rhs: NonZero[i8]) -> NonZero[i8] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[i8] for NonZero[i8] { type Output = NonZero[i8]; fn bitor(self, rhs: i8) -> NonZero[i8] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[i8]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[i8], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[i16] { type Output = Wrapping[i16]; fn add(self, rhs: Wrapping[i16]) -> Wrapping[i16] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[i16] { fn add_assign(&mut self, rhs: Wrapping[i16]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[i16] { type Output = Wrapping[i16]; fn sub(self, rhs: Wrapping[i16]) -> Wrapping[i16] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[i16] { fn sub_assign(&mut self, rhs: Wrapping[i16]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[i16] { type Output = Wrapping[i16]; fn mul(self, rhs: Wrapping[i16]) -> Wrapping[i16] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[i16] { fn mul_assign(&mut self, rhs: Wrapping[i16]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[i16] { type Output = Wrapping[i16]; fn div(self, rhs: Wrapping[i16]) -> Wrapping[i16] { if rhs.0 == -1 { Wrapping(self.0.wrapping_neg()) } else { Wrapping(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Wrapping[i16] { fn div_assign(&mut self, rhs: Wrapping[i16]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[i16] { type Output = Wrapping[i16]; fn rem(self, rhs: Wrapping[i16]) -> Wrapping[i16] { if rhs.0 == -1 { Wrapping(0) } else { Wrapping(self.0 % rhs.0) } } }`
- `impl std.ops.RemAssign for Wrapping[i16] { fn rem_assign(&mut self, rhs: Wrapping[i16]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[i16] { type Output = Wrapping[i16]; fn bitand(self, rhs: Wrapping[i16]) -> Wrapping[i16] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[i16] { fn bitand_assign(&mut self, rhs: Wrapping[i16]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[i16] { type Output = Wrapping[i16]; fn bitor(self, rhs: Wrapping[i16]) -> Wrapping[i16] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[i16] { fn bitor_assign(&mut self, rhs: Wrapping[i16]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[i16] { type Output = Wrapping[i16]; fn bitxor(self, rhs: Wrapping[i16]) -> Wrapping[i16] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[i16] { fn bitxor_assign(&mut self, rhs: Wrapping[i16]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[i16] { type Output = Wrapping[i16]; fn not(self) -> Wrapping[i16] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[i16] { type Output = Wrapping[i16]; fn neg(self) -> Wrapping[i16] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[i16] { type Output = Wrapping[i16]; fn shl(self, rhs: usize) -> Wrapping[i16] { Wrapping(self.0 << ((rhs as u32) & 15u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[i16] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[i16] { type Output = Wrapping[i16]; fn shr(self, rhs: usize) -> Wrapping[i16] { Wrapping(self.0 >> ((rhs as u32) & 15u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[i16] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[i16] { fn clone(&self) -> Wrapping[i16] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[i16] {}`
- `impl std.cmp.Eq for Wrapping[i16] { fn eq(&self, other: &Wrapping[i16]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[i16] { fn cmp(&self, other: &Wrapping[i16]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[i16] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[i16] { fn default() -> Wrapping[i16] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[i16]] for Wrapping[i16] { fn sum[I: Iterator[Item = Wrapping[i16]]](it: I) -> Wrapping[i16] { let mut s = Wrapping(0 as i16); for x in it { s = s + x }; s } }`
**`impl Wrapping[i16]`**

- `pub const MIN: Wrapping[i16] = Wrapping(i16.MIN)`
- `pub const MAX: Wrapping[i16] = Wrapping(i16.MAX)`
- `pub const BITS: u32 = 16`
- `pub fn pow(self, exp: u32) -> Wrapping[i16]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Wrapping[i16]`
- `pub fn is_negative(self) -> bool`

- `impl std.ops.Add for Saturating[i16] { type Output = Saturating[i16]; fn add(self, rhs: Saturating[i16]) -> Saturating[i16] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[i16] { fn add_assign(&mut self, rhs: Saturating[i16]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[i16] { type Output = Saturating[i16]; fn sub(self, rhs: Saturating[i16]) -> Saturating[i16] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[i16] { fn sub_assign(&mut self, rhs: Saturating[i16]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[i16] { type Output = Saturating[i16]; fn mul(self, rhs: Saturating[i16]) -> Saturating[i16] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[i16] { fn mul_assign(&mut self, rhs: Saturating[i16]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[i16] { type Output = Saturating[i16]; fn div(self, rhs: Saturating[i16]) -> Saturating[i16] { if rhs.0 == -1 { Saturating(self.0.saturating_neg()) } else { Saturating(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Saturating[i16] { fn div_assign(&mut self, rhs: Saturating[i16]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[i16] { type Output = Saturating[i16]; fn bitand(self, rhs: Saturating[i16]) -> Saturating[i16] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[i16] { fn bitand_assign(&mut self, rhs: Saturating[i16]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[i16] { type Output = Saturating[i16]; fn bitor(self, rhs: Saturating[i16]) -> Saturating[i16] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[i16] { fn bitor_assign(&mut self, rhs: Saturating[i16]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[i16] { type Output = Saturating[i16]; fn bitxor(self, rhs: Saturating[i16]) -> Saturating[i16] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[i16] { fn bitxor_assign(&mut self, rhs: Saturating[i16]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[i16] { type Output = Saturating[i16]; fn not(self) -> Saturating[i16] { Saturating(!self.0) } }`
- `impl std.ops.Neg for Saturating[i16] { type Output = Saturating[i16]; fn neg(self) -> Saturating[i16] { Saturating(self.0.saturating_neg()) } }`
- `impl std.clone.Clone for Saturating[i16] { fn clone(&self) -> Saturating[i16] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[i16] {}`
- `impl std.cmp.Eq for Saturating[i16] { fn eq(&self, other: &Saturating[i16]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[i16] { fn cmp(&self, other: &Saturating[i16]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[i16] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[i16] { fn default() -> Saturating[i16] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[i16]] for Saturating[i16] { fn sum[I: Iterator[Item = Saturating[i16]]](it: I) -> Saturating[i16] { let mut s = Saturating(0 as i16); for x in it { s = s + x }; s } }`
**`impl Saturating[i16]`**

- `pub const MIN: Saturating[i16] = Saturating(i16.MIN)`
- `pub const MAX: Saturating[i16] = Saturating(i16.MAX)`
- `pub const BITS: u32 = 16`
- `pub fn pow(self, exp: u32) -> Saturating[i16]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Saturating[i16]`
- `pub fn is_negative(self) -> bool`

**`impl NonZero[i16]`**

- `pub const BITS: u32 = 16`
- `pub const MIN: NonZero[i16] = NonZero`
- `pub const MAX: NonZero[i16] = NonZero`
- `pub fn new(v: i16) -> Option[NonZero[i16]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: i16) -> NonZero[i16]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> i16`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[i16]) -> Option[NonZero[i16]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[i16]) -> NonZero[i16]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[i16]]`
- `pub fn is_negative(self) -> bool`
- `pub fn is_positive(self) -> bool`
- `pub fn checked_abs(self) -> Option[NonZero[i16]]` — 絶対値。MIN ではあふれるので None
- `pub fn checked_neg(self) -> Option[NonZero[i16]]`
- `pub fn unsigned_abs(self) -> NonZero[u16]`

- `impl std.clone.Clone for NonZero[i16] { fn clone(&self) -> NonZero[i16] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[i16] {}`
- `impl std.cmp.Eq for NonZero[i16] { fn eq(&self, other: &NonZero[i16]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[i16] { fn cmp(&self, other: &NonZero[i16]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[i16] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[i16] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[i16]] for i16 { fn from(n: NonZero[i16]) -> i16 { n.value } }`
- `impl std.ops.BitOr for NonZero[i16] { type Output = NonZero[i16]; fn bitor(self, rhs: NonZero[i16]) -> NonZero[i16] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[i16] for NonZero[i16] { type Output = NonZero[i16]; fn bitor(self, rhs: i16) -> NonZero[i16] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[i16]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[i16], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[i32] { type Output = Wrapping[i32]; fn add(self, rhs: Wrapping[i32]) -> Wrapping[i32] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[i32] { fn add_assign(&mut self, rhs: Wrapping[i32]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[i32] { type Output = Wrapping[i32]; fn sub(self, rhs: Wrapping[i32]) -> Wrapping[i32] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[i32] { fn sub_assign(&mut self, rhs: Wrapping[i32]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[i32] { type Output = Wrapping[i32]; fn mul(self, rhs: Wrapping[i32]) -> Wrapping[i32] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[i32] { fn mul_assign(&mut self, rhs: Wrapping[i32]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[i32] { type Output = Wrapping[i32]; fn div(self, rhs: Wrapping[i32]) -> Wrapping[i32] { if rhs.0 == -1 { Wrapping(self.0.wrapping_neg()) } else { Wrapping(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Wrapping[i32] { fn div_assign(&mut self, rhs: Wrapping[i32]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[i32] { type Output = Wrapping[i32]; fn rem(self, rhs: Wrapping[i32]) -> Wrapping[i32] { if rhs.0 == -1 { Wrapping(0) } else { Wrapping(self.0 % rhs.0) } } }`
- `impl std.ops.RemAssign for Wrapping[i32] { fn rem_assign(&mut self, rhs: Wrapping[i32]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[i32] { type Output = Wrapping[i32]; fn bitand(self, rhs: Wrapping[i32]) -> Wrapping[i32] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[i32] { fn bitand_assign(&mut self, rhs: Wrapping[i32]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[i32] { type Output = Wrapping[i32]; fn bitor(self, rhs: Wrapping[i32]) -> Wrapping[i32] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[i32] { fn bitor_assign(&mut self, rhs: Wrapping[i32]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[i32] { type Output = Wrapping[i32]; fn bitxor(self, rhs: Wrapping[i32]) -> Wrapping[i32] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[i32] { fn bitxor_assign(&mut self, rhs: Wrapping[i32]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[i32] { type Output = Wrapping[i32]; fn not(self) -> Wrapping[i32] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[i32] { type Output = Wrapping[i32]; fn neg(self) -> Wrapping[i32] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[i32] { type Output = Wrapping[i32]; fn shl(self, rhs: usize) -> Wrapping[i32] { Wrapping(self.0 << ((rhs as u32) & 31u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[i32] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[i32] { type Output = Wrapping[i32]; fn shr(self, rhs: usize) -> Wrapping[i32] { Wrapping(self.0 >> ((rhs as u32) & 31u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[i32] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[i32] { fn clone(&self) -> Wrapping[i32] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[i32] {}`
- `impl std.cmp.Eq for Wrapping[i32] { fn eq(&self, other: &Wrapping[i32]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[i32] { fn cmp(&self, other: &Wrapping[i32]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[i32] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[i32] { fn default() -> Wrapping[i32] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[i32]] for Wrapping[i32] { fn sum[I: Iterator[Item = Wrapping[i32]]](it: I) -> Wrapping[i32] { let mut s = Wrapping(0 as i32); for x in it { s = s + x }; s } }`
**`impl Wrapping[i32]`**

- `pub const MIN: Wrapping[i32] = Wrapping(i32.MIN)`
- `pub const MAX: Wrapping[i32] = Wrapping(i32.MAX)`
- `pub const BITS: u32 = 32`
- `pub fn pow(self, exp: u32) -> Wrapping[i32]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Wrapping[i32]`
- `pub fn is_negative(self) -> bool`

- `impl std.ops.Add for Saturating[i32] { type Output = Saturating[i32]; fn add(self, rhs: Saturating[i32]) -> Saturating[i32] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[i32] { fn add_assign(&mut self, rhs: Saturating[i32]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[i32] { type Output = Saturating[i32]; fn sub(self, rhs: Saturating[i32]) -> Saturating[i32] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[i32] { fn sub_assign(&mut self, rhs: Saturating[i32]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[i32] { type Output = Saturating[i32]; fn mul(self, rhs: Saturating[i32]) -> Saturating[i32] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[i32] { fn mul_assign(&mut self, rhs: Saturating[i32]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[i32] { type Output = Saturating[i32]; fn div(self, rhs: Saturating[i32]) -> Saturating[i32] { if rhs.0 == -1 { Saturating(self.0.saturating_neg()) } else { Saturating(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Saturating[i32] { fn div_assign(&mut self, rhs: Saturating[i32]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[i32] { type Output = Saturating[i32]; fn bitand(self, rhs: Saturating[i32]) -> Saturating[i32] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[i32] { fn bitand_assign(&mut self, rhs: Saturating[i32]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[i32] { type Output = Saturating[i32]; fn bitor(self, rhs: Saturating[i32]) -> Saturating[i32] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[i32] { fn bitor_assign(&mut self, rhs: Saturating[i32]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[i32] { type Output = Saturating[i32]; fn bitxor(self, rhs: Saturating[i32]) -> Saturating[i32] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[i32] { fn bitxor_assign(&mut self, rhs: Saturating[i32]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[i32] { type Output = Saturating[i32]; fn not(self) -> Saturating[i32] { Saturating(!self.0) } }`
- `impl std.ops.Neg for Saturating[i32] { type Output = Saturating[i32]; fn neg(self) -> Saturating[i32] { Saturating(self.0.saturating_neg()) } }`
- `impl std.clone.Clone for Saturating[i32] { fn clone(&self) -> Saturating[i32] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[i32] {}`
- `impl std.cmp.Eq for Saturating[i32] { fn eq(&self, other: &Saturating[i32]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[i32] { fn cmp(&self, other: &Saturating[i32]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[i32] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[i32] { fn default() -> Saturating[i32] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[i32]] for Saturating[i32] { fn sum[I: Iterator[Item = Saturating[i32]]](it: I) -> Saturating[i32] { let mut s = Saturating(0 as i32); for x in it { s = s + x }; s } }`
**`impl Saturating[i32]`**

- `pub const MIN: Saturating[i32] = Saturating(i32.MIN)`
- `pub const MAX: Saturating[i32] = Saturating(i32.MAX)`
- `pub const BITS: u32 = 32`
- `pub fn pow(self, exp: u32) -> Saturating[i32]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Saturating[i32]`
- `pub fn is_negative(self) -> bool`

**`impl NonZero[i32]`**

- `pub const BITS: u32 = 32`
- `pub const MIN: NonZero[i32] = NonZero`
- `pub const MAX: NonZero[i32] = NonZero`
- `pub fn new(v: i32) -> Option[NonZero[i32]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: i32) -> NonZero[i32]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> i32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[i32]) -> Option[NonZero[i32]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[i32]) -> NonZero[i32]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[i32]]`
- `pub fn is_negative(self) -> bool`
- `pub fn is_positive(self) -> bool`
- `pub fn checked_abs(self) -> Option[NonZero[i32]]` — 絶対値。MIN ではあふれるので None
- `pub fn checked_neg(self) -> Option[NonZero[i32]]`
- `pub fn unsigned_abs(self) -> NonZero[u32]`

- `impl std.clone.Clone for NonZero[i32] { fn clone(&self) -> NonZero[i32] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[i32] {}`
- `impl std.cmp.Eq for NonZero[i32] { fn eq(&self, other: &NonZero[i32]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[i32] { fn cmp(&self, other: &NonZero[i32]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[i32] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[i32] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[i32]] for i32 { fn from(n: NonZero[i32]) -> i32 { n.value } }`
- `impl std.ops.BitOr for NonZero[i32] { type Output = NonZero[i32]; fn bitor(self, rhs: NonZero[i32]) -> NonZero[i32] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[i32] for NonZero[i32] { type Output = NonZero[i32]; fn bitor(self, rhs: i32) -> NonZero[i32] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[i32]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[i32], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[i64] { type Output = Wrapping[i64]; fn add(self, rhs: Wrapping[i64]) -> Wrapping[i64] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[i64] { fn add_assign(&mut self, rhs: Wrapping[i64]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[i64] { type Output = Wrapping[i64]; fn sub(self, rhs: Wrapping[i64]) -> Wrapping[i64] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[i64] { fn sub_assign(&mut self, rhs: Wrapping[i64]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[i64] { type Output = Wrapping[i64]; fn mul(self, rhs: Wrapping[i64]) -> Wrapping[i64] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[i64] { fn mul_assign(&mut self, rhs: Wrapping[i64]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[i64] { type Output = Wrapping[i64]; fn div(self, rhs: Wrapping[i64]) -> Wrapping[i64] { if rhs.0 == -1 { Wrapping(self.0.wrapping_neg()) } else { Wrapping(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Wrapping[i64] { fn div_assign(&mut self, rhs: Wrapping[i64]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[i64] { type Output = Wrapping[i64]; fn rem(self, rhs: Wrapping[i64]) -> Wrapping[i64] { if rhs.0 == -1 { Wrapping(0) } else { Wrapping(self.0 % rhs.0) } } }`
- `impl std.ops.RemAssign for Wrapping[i64] { fn rem_assign(&mut self, rhs: Wrapping[i64]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[i64] { type Output = Wrapping[i64]; fn bitand(self, rhs: Wrapping[i64]) -> Wrapping[i64] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[i64] { fn bitand_assign(&mut self, rhs: Wrapping[i64]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[i64] { type Output = Wrapping[i64]; fn bitor(self, rhs: Wrapping[i64]) -> Wrapping[i64] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[i64] { fn bitor_assign(&mut self, rhs: Wrapping[i64]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[i64] { type Output = Wrapping[i64]; fn bitxor(self, rhs: Wrapping[i64]) -> Wrapping[i64] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[i64] { fn bitxor_assign(&mut self, rhs: Wrapping[i64]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[i64] { type Output = Wrapping[i64]; fn not(self) -> Wrapping[i64] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[i64] { type Output = Wrapping[i64]; fn neg(self) -> Wrapping[i64] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[i64] { type Output = Wrapping[i64]; fn shl(self, rhs: usize) -> Wrapping[i64] { Wrapping(self.0 << ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[i64] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[i64] { type Output = Wrapping[i64]; fn shr(self, rhs: usize) -> Wrapping[i64] { Wrapping(self.0 >> ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[i64] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[i64] { fn clone(&self) -> Wrapping[i64] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[i64] {}`
- `impl std.cmp.Eq for Wrapping[i64] { fn eq(&self, other: &Wrapping[i64]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[i64] { fn cmp(&self, other: &Wrapping[i64]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[i64] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[i64] { fn default() -> Wrapping[i64] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[i64]] for Wrapping[i64] { fn sum[I: Iterator[Item = Wrapping[i64]]](it: I) -> Wrapping[i64] { let mut s = Wrapping(0 as i64); for x in it { s = s + x }; s } }`
**`impl Wrapping[i64]`**

- `pub const MIN: Wrapping[i64] = Wrapping(i64.MIN)`
- `pub const MAX: Wrapping[i64] = Wrapping(i64.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Wrapping[i64]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Wrapping[i64]`
- `pub fn is_negative(self) -> bool`

- `impl std.ops.Add for Saturating[i64] { type Output = Saturating[i64]; fn add(self, rhs: Saturating[i64]) -> Saturating[i64] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[i64] { fn add_assign(&mut self, rhs: Saturating[i64]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[i64] { type Output = Saturating[i64]; fn sub(self, rhs: Saturating[i64]) -> Saturating[i64] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[i64] { fn sub_assign(&mut self, rhs: Saturating[i64]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[i64] { type Output = Saturating[i64]; fn mul(self, rhs: Saturating[i64]) -> Saturating[i64] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[i64] { fn mul_assign(&mut self, rhs: Saturating[i64]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[i64] { type Output = Saturating[i64]; fn div(self, rhs: Saturating[i64]) -> Saturating[i64] { if rhs.0 == -1 { Saturating(self.0.saturating_neg()) } else { Saturating(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Saturating[i64] { fn div_assign(&mut self, rhs: Saturating[i64]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[i64] { type Output = Saturating[i64]; fn bitand(self, rhs: Saturating[i64]) -> Saturating[i64] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[i64] { fn bitand_assign(&mut self, rhs: Saturating[i64]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[i64] { type Output = Saturating[i64]; fn bitor(self, rhs: Saturating[i64]) -> Saturating[i64] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[i64] { fn bitor_assign(&mut self, rhs: Saturating[i64]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[i64] { type Output = Saturating[i64]; fn bitxor(self, rhs: Saturating[i64]) -> Saturating[i64] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[i64] { fn bitxor_assign(&mut self, rhs: Saturating[i64]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[i64] { type Output = Saturating[i64]; fn not(self) -> Saturating[i64] { Saturating(!self.0) } }`
- `impl std.ops.Neg for Saturating[i64] { type Output = Saturating[i64]; fn neg(self) -> Saturating[i64] { Saturating(self.0.saturating_neg()) } }`
- `impl std.clone.Clone for Saturating[i64] { fn clone(&self) -> Saturating[i64] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[i64] {}`
- `impl std.cmp.Eq for Saturating[i64] { fn eq(&self, other: &Saturating[i64]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[i64] { fn cmp(&self, other: &Saturating[i64]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[i64] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[i64] { fn default() -> Saturating[i64] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[i64]] for Saturating[i64] { fn sum[I: Iterator[Item = Saturating[i64]]](it: I) -> Saturating[i64] { let mut s = Saturating(0 as i64); for x in it { s = s + x }; s } }`
**`impl Saturating[i64]`**

- `pub const MIN: Saturating[i64] = Saturating(i64.MIN)`
- `pub const MAX: Saturating[i64] = Saturating(i64.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Saturating[i64]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Saturating[i64]`
- `pub fn is_negative(self) -> bool`

**`impl NonZero[i64]`**

- `pub const BITS: u32 = 64`
- `pub const MIN: NonZero[i64] = NonZero`
- `pub const MAX: NonZero[i64] = NonZero`
- `pub fn new(v: i64) -> Option[NonZero[i64]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: i64) -> NonZero[i64]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> i64`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[i64]) -> Option[NonZero[i64]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[i64]) -> NonZero[i64]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[i64]]`
- `pub fn is_negative(self) -> bool`
- `pub fn is_positive(self) -> bool`
- `pub fn checked_abs(self) -> Option[NonZero[i64]]` — 絶対値。MIN ではあふれるので None
- `pub fn checked_neg(self) -> Option[NonZero[i64]]`
- `pub fn unsigned_abs(self) -> NonZero[u64]`

- `impl std.clone.Clone for NonZero[i64] { fn clone(&self) -> NonZero[i64] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[i64] {}`
- `impl std.cmp.Eq for NonZero[i64] { fn eq(&self, other: &NonZero[i64]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[i64] { fn cmp(&self, other: &NonZero[i64]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[i64] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[i64] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[i64]] for i64 { fn from(n: NonZero[i64]) -> i64 { n.value } }`
- `impl std.ops.BitOr for NonZero[i64] { type Output = NonZero[i64]; fn bitor(self, rhs: NonZero[i64]) -> NonZero[i64] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[i64] for NonZero[i64] { type Output = NonZero[i64]; fn bitor(self, rhs: i64) -> NonZero[i64] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[i64]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[i64], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[i128] { type Output = Wrapping[i128]; fn add(self, rhs: Wrapping[i128]) -> Wrapping[i128] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[i128] { fn add_assign(&mut self, rhs: Wrapping[i128]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[i128] { type Output = Wrapping[i128]; fn sub(self, rhs: Wrapping[i128]) -> Wrapping[i128] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[i128] { fn sub_assign(&mut self, rhs: Wrapping[i128]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[i128] { type Output = Wrapping[i128]; fn mul(self, rhs: Wrapping[i128]) -> Wrapping[i128] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[i128] { fn mul_assign(&mut self, rhs: Wrapping[i128]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[i128] { type Output = Wrapping[i128]; fn div(self, rhs: Wrapping[i128]) -> Wrapping[i128] { if rhs.0 == -1 { Wrapping(self.0.wrapping_neg()) } else { Wrapping(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Wrapping[i128] { fn div_assign(&mut self, rhs: Wrapping[i128]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[i128] { type Output = Wrapping[i128]; fn rem(self, rhs: Wrapping[i128]) -> Wrapping[i128] { if rhs.0 == -1 { Wrapping(0) } else { Wrapping(self.0 % rhs.0) } } }`
- `impl std.ops.RemAssign for Wrapping[i128] { fn rem_assign(&mut self, rhs: Wrapping[i128]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[i128] { type Output = Wrapping[i128]; fn bitand(self, rhs: Wrapping[i128]) -> Wrapping[i128] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[i128] { fn bitand_assign(&mut self, rhs: Wrapping[i128]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[i128] { type Output = Wrapping[i128]; fn bitor(self, rhs: Wrapping[i128]) -> Wrapping[i128] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[i128] { fn bitor_assign(&mut self, rhs: Wrapping[i128]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[i128] { type Output = Wrapping[i128]; fn bitxor(self, rhs: Wrapping[i128]) -> Wrapping[i128] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[i128] { fn bitxor_assign(&mut self, rhs: Wrapping[i128]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[i128] { type Output = Wrapping[i128]; fn not(self) -> Wrapping[i128] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[i128] { type Output = Wrapping[i128]; fn neg(self) -> Wrapping[i128] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[i128] { type Output = Wrapping[i128]; fn shl(self, rhs: usize) -> Wrapping[i128] { Wrapping(self.0 << ((rhs as u32) & 127u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[i128] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[i128] { type Output = Wrapping[i128]; fn shr(self, rhs: usize) -> Wrapping[i128] { Wrapping(self.0 >> ((rhs as u32) & 127u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[i128] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[i128] { fn clone(&self) -> Wrapping[i128] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[i128] {}`
- `impl std.cmp.Eq for Wrapping[i128] { fn eq(&self, other: &Wrapping[i128]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[i128] { fn cmp(&self, other: &Wrapping[i128]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[i128] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[i128] { fn default() -> Wrapping[i128] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[i128]] for Wrapping[i128] { fn sum[I: Iterator[Item = Wrapping[i128]]](it: I) -> Wrapping[i128] { let mut s = Wrapping(0 as i128); for x in it { s = s + x }; s } }`
**`impl Wrapping[i128]`**

- `pub const MIN: Wrapping[i128] = Wrapping(i128.MIN)`
- `pub const MAX: Wrapping[i128] = Wrapping(i128.MAX)`
- `pub const BITS: u32 = 128`
- `pub fn pow(self, exp: u32) -> Wrapping[i128]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Wrapping[i128]`
- `pub fn is_negative(self) -> bool`

- `impl std.ops.Add for Saturating[i128] { type Output = Saturating[i128]; fn add(self, rhs: Saturating[i128]) -> Saturating[i128] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[i128] { fn add_assign(&mut self, rhs: Saturating[i128]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[i128] { type Output = Saturating[i128]; fn sub(self, rhs: Saturating[i128]) -> Saturating[i128] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[i128] { fn sub_assign(&mut self, rhs: Saturating[i128]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[i128] { type Output = Saturating[i128]; fn mul(self, rhs: Saturating[i128]) -> Saturating[i128] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[i128] { fn mul_assign(&mut self, rhs: Saturating[i128]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[i128] { type Output = Saturating[i128]; fn div(self, rhs: Saturating[i128]) -> Saturating[i128] { if rhs.0 == -1 { Saturating(self.0.saturating_neg()) } else { Saturating(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Saturating[i128] { fn div_assign(&mut self, rhs: Saturating[i128]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[i128] { type Output = Saturating[i128]; fn bitand(self, rhs: Saturating[i128]) -> Saturating[i128] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[i128] { fn bitand_assign(&mut self, rhs: Saturating[i128]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[i128] { type Output = Saturating[i128]; fn bitor(self, rhs: Saturating[i128]) -> Saturating[i128] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[i128] { fn bitor_assign(&mut self, rhs: Saturating[i128]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[i128] { type Output = Saturating[i128]; fn bitxor(self, rhs: Saturating[i128]) -> Saturating[i128] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[i128] { fn bitxor_assign(&mut self, rhs: Saturating[i128]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[i128] { type Output = Saturating[i128]; fn not(self) -> Saturating[i128] { Saturating(!self.0) } }`
- `impl std.ops.Neg for Saturating[i128] { type Output = Saturating[i128]; fn neg(self) -> Saturating[i128] { Saturating(self.0.saturating_neg()) } }`
- `impl std.clone.Clone for Saturating[i128] { fn clone(&self) -> Saturating[i128] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[i128] {}`
- `impl std.cmp.Eq for Saturating[i128] { fn eq(&self, other: &Saturating[i128]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[i128] { fn cmp(&self, other: &Saturating[i128]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[i128] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[i128] { fn default() -> Saturating[i128] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[i128]] for Saturating[i128] { fn sum[I: Iterator[Item = Saturating[i128]]](it: I) -> Saturating[i128] { let mut s = Saturating(0 as i128); for x in it { s = s + x }; s } }`
**`impl Saturating[i128]`**

- `pub const MIN: Saturating[i128] = Saturating(i128.MIN)`
- `pub const MAX: Saturating[i128] = Saturating(i128.MAX)`
- `pub const BITS: u32 = 128`
- `pub fn pow(self, exp: u32) -> Saturating[i128]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Saturating[i128]`
- `pub fn is_negative(self) -> bool`

**`impl NonZero[i128]`**

- `pub const BITS: u32 = 128`
- `pub const MIN: NonZero[i128] = NonZero`
- `pub const MAX: NonZero[i128] = NonZero`
- `pub fn new(v: i128) -> Option[NonZero[i128]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: i128) -> NonZero[i128]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> i128`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[i128]) -> Option[NonZero[i128]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[i128]) -> NonZero[i128]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[i128]]`
- `pub fn is_negative(self) -> bool`
- `pub fn is_positive(self) -> bool`
- `pub fn checked_abs(self) -> Option[NonZero[i128]]` — 絶対値。MIN ではあふれるので None
- `pub fn checked_neg(self) -> Option[NonZero[i128]]`
- `pub fn unsigned_abs(self) -> NonZero[u128]`

- `impl std.clone.Clone for NonZero[i128] { fn clone(&self) -> NonZero[i128] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[i128] {}`
- `impl std.cmp.Eq for NonZero[i128] { fn eq(&self, other: &NonZero[i128]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[i128] { fn cmp(&self, other: &NonZero[i128]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[i128] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[i128] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[i128]] for i128 { fn from(n: NonZero[i128]) -> i128 { n.value } }`
- `impl std.ops.BitOr for NonZero[i128] { type Output = NonZero[i128]; fn bitor(self, rhs: NonZero[i128]) -> NonZero[i128] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[i128] for NonZero[i128] { type Output = NonZero[i128]; fn bitor(self, rhs: i128) -> NonZero[i128] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[i128]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[i128], std.str.ParseIntError]`

- `impl std.ops.Add for Wrapping[isize] { type Output = Wrapping[isize]; fn add(self, rhs: Wrapping[isize]) -> Wrapping[isize] { Wrapping(self.0.wrapping_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Wrapping[isize] { fn add_assign(&mut self, rhs: Wrapping[isize]) { self.0 = self.0.wrapping_add(rhs.0) } }`
- `impl std.ops.Sub for Wrapping[isize] { type Output = Wrapping[isize]; fn sub(self, rhs: Wrapping[isize]) -> Wrapping[isize] { Wrapping(self.0.wrapping_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Wrapping[isize] { fn sub_assign(&mut self, rhs: Wrapping[isize]) { self.0 = self.0.wrapping_sub(rhs.0) } }`
- `impl std.ops.Mul for Wrapping[isize] { type Output = Wrapping[isize]; fn mul(self, rhs: Wrapping[isize]) -> Wrapping[isize] { Wrapping(self.0.wrapping_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Wrapping[isize] { fn mul_assign(&mut self, rhs: Wrapping[isize]) { self.0 = self.0.wrapping_mul(rhs.0) } }`
- `impl std.ops.Div for Wrapping[isize] { type Output = Wrapping[isize]; fn div(self, rhs: Wrapping[isize]) -> Wrapping[isize] { if rhs.0 == -1 { Wrapping(self.0.wrapping_neg()) } else { Wrapping(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Wrapping[isize] { fn div_assign(&mut self, rhs: Wrapping[isize]) { *self = *self / rhs } }`
- `impl std.ops.Rem for Wrapping[isize] { type Output = Wrapping[isize]; fn rem(self, rhs: Wrapping[isize]) -> Wrapping[isize] { if rhs.0 == -1 { Wrapping(0) } else { Wrapping(self.0 % rhs.0) } } }`
- `impl std.ops.RemAssign for Wrapping[isize] { fn rem_assign(&mut self, rhs: Wrapping[isize]) { *self = *self % rhs } }`
- `impl std.ops.BitAnd for Wrapping[isize] { type Output = Wrapping[isize]; fn bitand(self, rhs: Wrapping[isize]) -> Wrapping[isize] { Wrapping(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Wrapping[isize] { fn bitand_assign(&mut self, rhs: Wrapping[isize]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Wrapping[isize] { type Output = Wrapping[isize]; fn bitor(self, rhs: Wrapping[isize]) -> Wrapping[isize] { Wrapping(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Wrapping[isize] { fn bitor_assign(&mut self, rhs: Wrapping[isize]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Wrapping[isize] { type Output = Wrapping[isize]; fn bitxor(self, rhs: Wrapping[isize]) -> Wrapping[isize] { Wrapping(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Wrapping[isize] { fn bitxor_assign(&mut self, rhs: Wrapping[isize]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Wrapping[isize] { type Output = Wrapping[isize]; fn not(self) -> Wrapping[isize] { Wrapping(!self.0) } }`
- `impl std.ops.Neg for Wrapping[isize] { type Output = Wrapping[isize]; fn neg(self) -> Wrapping[isize] { Wrapping(self.0.wrapping_neg()) } }`
- `impl std.ops.Shl[usize] for Wrapping[isize] { type Output = Wrapping[isize]; fn shl(self, rhs: usize) -> Wrapping[isize] { Wrapping(self.0 << ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShlAssign[usize] for Wrapping[isize] { fn shl_assign(&mut self, rhs: usize) { *self = *self << rhs } }`
- `impl std.ops.Shr[usize] for Wrapping[isize] { type Output = Wrapping[isize]; fn shr(self, rhs: usize) -> Wrapping[isize] { Wrapping(self.0 >> ((rhs as u32) & 63u32)) } }`
- `impl std.ops.ShrAssign[usize] for Wrapping[isize] { fn shr_assign(&mut self, rhs: usize) { *self = *self >> rhs } }`
- `impl std.clone.Clone for Wrapping[isize] { fn clone(&self) -> Wrapping[isize] { Wrapping(self.0) } }`
- `impl std.marker.Copy for Wrapping[isize] {}`
- `impl std.cmp.Eq for Wrapping[isize] { fn eq(&self, other: &Wrapping[isize]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Wrapping[isize] { fn cmp(&self, other: &Wrapping[isize]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Wrapping[isize] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Wrapping[isize] { fn default() -> Wrapping[isize] { Wrapping(0) } }`
- `impl std.fmt.Display for Wrapping[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Wrapping[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Wrapping[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Wrapping[isize]] for Wrapping[isize] { fn sum[I: Iterator[Item = Wrapping[isize]]](it: I) -> Wrapping[isize] { let mut s = Wrapping(0 as isize); for x in it { s = s + x }; s } }`
**`impl Wrapping[isize]`**

- `pub const MIN: Wrapping[isize] = Wrapping(isize.MIN)`
- `pub const MAX: Wrapping[isize] = Wrapping(isize.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Wrapping[isize]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Wrapping[isize]`
- `pub fn is_negative(self) -> bool`

- `impl std.ops.Add for Saturating[isize] { type Output = Saturating[isize]; fn add(self, rhs: Saturating[isize]) -> Saturating[isize] { Saturating(self.0.saturating_add(rhs.0)) } }`
- `impl std.ops.AddAssign for Saturating[isize] { fn add_assign(&mut self, rhs: Saturating[isize]) { self.0 = self.0.saturating_add(rhs.0) } }`
- `impl std.ops.Sub for Saturating[isize] { type Output = Saturating[isize]; fn sub(self, rhs: Saturating[isize]) -> Saturating[isize] { Saturating(self.0.saturating_sub(rhs.0)) } }`
- `impl std.ops.SubAssign for Saturating[isize] { fn sub_assign(&mut self, rhs: Saturating[isize]) { self.0 = self.0.saturating_sub(rhs.0) } }`
- `impl std.ops.Mul for Saturating[isize] { type Output = Saturating[isize]; fn mul(self, rhs: Saturating[isize]) -> Saturating[isize] { Saturating(self.0.saturating_mul(rhs.0)) } }`
- `impl std.ops.MulAssign for Saturating[isize] { fn mul_assign(&mut self, rhs: Saturating[isize]) { self.0 = self.0.saturating_mul(rhs.0) } }`
- `impl std.ops.Div for Saturating[isize] { type Output = Saturating[isize]; fn div(self, rhs: Saturating[isize]) -> Saturating[isize] { if rhs.0 == -1 { Saturating(self.0.saturating_neg()) } else { Saturating(self.0 / rhs.0) } } }`
- `impl std.ops.DivAssign for Saturating[isize] { fn div_assign(&mut self, rhs: Saturating[isize]) { *self = *self / rhs } }`
- `impl std.ops.BitAnd for Saturating[isize] { type Output = Saturating[isize]; fn bitand(self, rhs: Saturating[isize]) -> Saturating[isize] { Saturating(self.0 & rhs.0) } }`
- `impl std.ops.BitAndAssign for Saturating[isize] { fn bitand_assign(&mut self, rhs: Saturating[isize]) { self.0 = self.0 & rhs.0 } }`
- `impl std.ops.BitOr for Saturating[isize] { type Output = Saturating[isize]; fn bitor(self, rhs: Saturating[isize]) -> Saturating[isize] { Saturating(self.0 | rhs.0) } }`
- `impl std.ops.BitOrAssign for Saturating[isize] { fn bitor_assign(&mut self, rhs: Saturating[isize]) { self.0 = self.0 | rhs.0 } }`
- `impl std.ops.BitXor for Saturating[isize] { type Output = Saturating[isize]; fn bitxor(self, rhs: Saturating[isize]) -> Saturating[isize] { Saturating(self.0 ^ rhs.0) } }`
- `impl std.ops.BitXorAssign for Saturating[isize] { fn bitxor_assign(&mut self, rhs: Saturating[isize]) { self.0 = self.0 ^ rhs.0 } }`
- `impl std.ops.Not for Saturating[isize] { type Output = Saturating[isize]; fn not(self) -> Saturating[isize] { Saturating(!self.0) } }`
- `impl std.ops.Neg for Saturating[isize] { type Output = Saturating[isize]; fn neg(self) -> Saturating[isize] { Saturating(self.0.saturating_neg()) } }`
- `impl std.clone.Clone for Saturating[isize] { fn clone(&self) -> Saturating[isize] { Saturating(self.0) } }`
- `impl std.marker.Copy for Saturating[isize] {}`
- `impl std.cmp.Eq for Saturating[isize] { fn eq(&self, other: &Saturating[isize]) -> bool { self.0 == other.0 } }`
- `impl std.cmp.Ord for Saturating[isize] { fn cmp(&self, other: &Saturating[isize]) -> std.cmp.Ordering { self.0.cmp(&other.0) } }`
- `impl std.hash.Hash for Saturating[isize] { fn hash(&self, h: &mut std.hash.Hasher) { self.0.hash(h) } }`
- `impl std.default.Default for Saturating[isize] { fn default() -> Saturating[isize] { Saturating(0) } }`
- `impl std.fmt.Display for Saturating[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.0.fmt(f) } }`
- `impl std.fmt.Debug for Saturating[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.0, f) } }`
- `impl std.fmt.LowerHex for Saturating[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.LowerHex.fmt(&self.0, f) } }`
- `impl std.iter.Sum[Saturating[isize]] for Saturating[isize] { fn sum[I: Iterator[Item = Saturating[isize]]](it: I) -> Saturating[isize] { let mut s = Saturating(0 as isize); for x in it { s = s + x }; s } }`
**`impl Saturating[isize]`**

- `pub const MIN: Saturating[isize] = Saturating(isize.MIN)`
- `pub const MAX: Saturating[isize] = Saturating(isize.MAX)`
- `pub const BITS: u32 = 64`
- `pub fn pow(self, exp: u32) -> Saturating[isize]`
- `pub fn count_ones(self) -> u32`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn abs(self) -> Saturating[isize]`
- `pub fn is_negative(self) -> bool`

**`impl NonZero[isize]`**

- `pub const BITS: u32 = 64`
- `pub const MIN: NonZero[isize] = NonZero`
- `pub const MAX: NonZero[isize] = NonZero`
- `pub fn new(v: isize) -> Option[NonZero[isize]]` — v が 0 なら None
- `pub unsafe fn new_unchecked(v: isize) -> NonZero[isize]` — 0 でないことを確かめずに作る。v は 0 であってはならない（0 なら未定義動作）
- `pub fn get(self) -> isize`
- `pub fn leading_zeros(self) -> u32`
- `pub fn trailing_zeros(self) -> u32`
- `pub fn count_ones(self) -> u32`
- `pub fn checked_mul(self, other: NonZero[isize]) -> Option[NonZero[isize]]` — 積があふれれば None
- `pub fn saturating_mul(self, other: NonZero[isize]) -> NonZero[isize]`
- `pub fn checked_pow(self, exp: u32) -> Option[NonZero[isize]]`
- `pub fn is_negative(self) -> bool`
- `pub fn is_positive(self) -> bool`
- `pub fn checked_abs(self) -> Option[NonZero[isize]]` — 絶対値。MIN ではあふれるので None
- `pub fn checked_neg(self) -> Option[NonZero[isize]]`
- `pub fn unsigned_abs(self) -> NonZero[usize]`

- `impl std.clone.Clone for NonZero[isize] { fn clone(&self) -> NonZero[isize] { NonZero { value: self.value } } }`
- `impl std.marker.Copy for NonZero[isize] {}`
- `impl std.cmp.Eq for NonZero[isize] { fn eq(&self, other: &NonZero[isize]) -> bool { self.value == other.value } }`
- `impl std.cmp.Ord for NonZero[isize] { fn cmp(&self, other: &NonZero[isize]) -> std.cmp.Ordering { self.value.cmp(&other.value) } }`
- `impl std.hash.Hash for NonZero[isize] { fn hash(&self, h: &mut std.hash.Hasher) { self.value.hash(h) } }`
- `impl std.fmt.Display for NonZero[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.value.fmt(f) } }`
- `impl std.fmt.Debug for NonZero[isize] { fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { std.fmt.Debug.fmt(&self.value, f) } }`
- `impl std.convert.From[NonZero[isize]] for isize { fn from(n: NonZero[isize]) -> isize { n.value } }`
- `impl std.ops.BitOr for NonZero[isize] { type Output = NonZero[isize]; fn bitor(self, rhs: NonZero[isize]) -> NonZero[isize] { NonZero { value: self.value | rhs.value } } }`
- `impl std.ops.BitOr[isize] for NonZero[isize] { type Output = NonZero[isize]; fn bitor(self, rhs: isize) -> NonZero[isize] { NonZero { value: self.value | rhs } } }`
**`impl std.str.FromStr for NonZero[isize]`**

- `type Err = std.str.ParseIntError`
- `fn from_str(s: &str) -> Result[NonZero[isize], std.str.ParseIntError]`

## `std.path`

パス（§13.9.3）。`Path` は借用したパス（`str` と同じ形の、大きさが実行時に決まる型）、`PathBuf` は所有するパス。 区切りは `/`（POSIX）。パスは UTF-8 の文字列として扱う。  パスは構成要素（ルート `/`・`.`・`..`・名前）の並びとして比べる：`a//b` と `a/b/` と `a/./b` は等しい。 構成要素への分け方：先頭の `/` はルート、空の要素（`//`）と途中・末尾の `.` は捨てる、 相対パスの先頭の `.` は `CurDir` として残す。

```tsurugi
pub const MAIN_SEPARATOR: char = '/'
```
パスの区切り文字

```tsurugi
pub const MAIN_SEPARATOR_STR: &str = "/"
```

```tsurugi
@derive(Clone, Copy, Debug)
pub enum Component['a]
```
パスの構成要素

**`impl['a] Component['a]`**

- `pub fn as_str(self) -> &'a str` — 構成要素の文字列（ルートは `/`）
- `pub fn as_path(self) -> &'a Path`

**`impl['a] std.cmp.Eq for Component['a]`**

- `fn eq(&self, other: &Component['a]) -> bool`

**`impl['a] Component['a]`**

- `fn rank(&self) -> u8`

**`impl['a] std.cmp.Ord for Component['a]`**

- `fn cmp(&self, other: &Component['a]) -> std.cmp.Ordering`

```tsurugi
pub struct Components['a]
```
構成要素を順に返す反復子（`Path.components`）。末尾からも取り出せる

**`impl['a] Components['a]`**

- `fn make(&self, p: (u8, usize, usize)) -> Component['a]`
- `pub fn as_path(&self) -> &'a Path` — まだ返していない構成要素からなるパス

**`impl['a] std.iter.Iterator for Components['a]`**

- `type Item = Component['a]`
- `fn next(&mut self) -> Option[Component['a]]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl['a] std.iter.DoubleEndedIterator for Components['a]`**

- `fn next_back(&mut self) -> Option[Component['a]]`

```tsurugi
pub struct Iter['a]
```
構成要素を文字列で返す反復子（`Path.iter`）。ルートは `/`

**`impl['a] std.iter.Iterator for Iter['a]`**

- `type Item = &'a str`
- `fn next(&mut self) -> Option[&'a str]`
- `fn size_hint(&self) -> (usize, Option[usize])`

**`impl['a] std.iter.DoubleEndedIterator for Iter['a]`**

- `fn next_back(&mut self) -> Option[&'a str]`

```tsurugi
pub struct Ancestors['a]
```
祖先（自分・親・親の親…）を返す反復子（`Path.ancestors`）

**`impl['a] std.iter.Iterator for Ancestors['a]`**

- `type Item = &'a Path`
- `fn next(&mut self) -> Option[&'a Path]`

```tsurugi
@derive(Debug, Clone)
pub struct StripPrefixError
```
`Path.strip_prefix` の失敗（接頭辺ではなかった）

**`impl std.fmt.Display for StripPrefixError`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

```tsurugi
pub struct Path
```
借用したパス。`&Path` は `&str` と同じ形（先頭のアドレスとバイト数）

**`impl Path`**

- `pub fn new(s: &str) -> &Path` — 文字列をパスとして見る（複製しない）
- `pub fn as_str(&self) -> &str`
- `pub fn to_str(&self) -> Option[&str]` — パスの文字列（パスはいつも UTF-8 なので必ず Some）
- `pub fn to_string_lossy(&self) -> String`
- `pub fn to_path_buf(&self) -> PathBuf`
- `pub fn display(&self) -> Display['_]` — 表示用の値（`{}` で表示できる）
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub fn is_absolute(&self) -> bool` — `/` で始まるか
- `pub fn is_relative(&self) -> bool`
- `pub fn has_root(&self) -> bool`
- `pub fn components(&self) -> Components['_]`
- `pub fn iter(&self) -> Iter['_]`
- `pub fn ancestors(&self) -> Ancestors['_]`
- `pub fn parent(&self) -> Option[&Path]` — 最後の構成要素を除いたパス。ルートだけ・空のパスなら None
- `pub fn file_name(&self) -> Option[&str]` — 最後の構成要素が名前ならそれ（`..` やルートで終わるなら None）
- `pub fn file_stem(&self) -> Option[&str]` — ファイル名から最後の `.` 以降を除いたもの（`.bashrc` のように先頭の `.` だけなら全体）
- `pub fn extension(&self) -> Option[&str]` — ファイル名の最後の `.` より後（`.` がない・先頭の `.` だけなら None）
- `pub fn join[P: AsRef[Path]](&self, p: P) -> PathBuf` — パスをつなげる。p が絶対パスなら p で置き換える
- `pub fn with_file_name(&self, name: &str) -> PathBuf`
- `pub fn with_extension(&self, ext: &str) -> PathBuf`
- `pub fn starts_with[P: AsRef[Path]](&self, base: P) -> bool` — base の構成要素で始まるか（`/a/bc` は `/a/b` で始まらない）
- `pub fn ends_with[P: AsRef[Path]](&self, child: P) -> bool` — child の構成要素で終わるか
- `pub fn strip_prefix[P: AsRef[Path]](&self, base: P) -> Result[&Path, StripPrefixError]` — base を除いた残りのパス。base で始まらなければ Err
- `pub fn exists(&self) -> bool` — ファイル・ディレクトリがあるか
- `pub fn is_dir(&self) -> bool`
- `pub fn is_file(&self) -> bool`

```tsurugi
pub struct Display['a]
```
`Path.display` が返す、`{}` で表示できる値

**`impl['a] std.fmt.Display for Display['a]`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

**`impl['a] std.fmt.Debug for Display['a]`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

**`impl std.fmt.Debug for Path`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

**`impl std.cmp.Eq for Path`**

- `fn eq(&self, other: &Path) -> bool`

**`impl std.cmp.Ord for Path`**

- `fn cmp(&self, other: &Path) -> std.cmp.Ordering`

**`impl std.hash.Hash for Path`**

- `fn hash(&self, h: &mut std.hash.Hasher)`

```tsurugi
pub struct PathBuf
```
所有するパス

**`impl PathBuf`**

- `pub fn new() -> PathBuf`
- `pub fn with_capacity(n: usize) -> PathBuf`
- `pub fn as_path(&self) -> &Path`
- `pub fn into_string(self) -> String`
- `pub fn capacity(&self) -> usize`
- `pub fn clear(&mut self)`
- `pub fn push[P: AsRef[Path]](&mut self, p: P)` — パスをつなげる。p が絶対パスなら p で置き換える。そうでなければ必要なら `/` を挟んで後ろに足す
- `pub fn pop(&mut self) -> bool` — 最後の構成要素を取り除く。親がなければ何もせず false
- `pub fn set_file_name(&mut self, name: &str)` — ファイル名を置き換える（ファイル名がなければ後ろに足す）
- `pub fn set_extension(&mut self, ext: &str) -> bool` — 拡張子を置き換える（ext が空なら取り除く）。ファイル名がなければ何もせず false

**`impl std.ops.Deref for PathBuf`**

- `type Target = Path`
- `fn deref(&self) -> &Path`

**`impl std.borrow.Borrow[Path] for PathBuf`**

- `fn as_borrowed(&self) -> &Path`

**`impl std.clone.Clone for PathBuf`**

- `fn clone(&self) -> PathBuf`

**`impl std.default.Default for PathBuf`**

- `fn default() -> PathBuf`

**`impl std.fmt.Debug for PathBuf`**

- `fn fmt(&self, f: &mut Formatter) -> std.fmt.Result`

**`impl std.cmp.Eq for PathBuf`**

- `fn eq(&self, other: &PathBuf) -> bool`

**`impl std.cmp.Ord for PathBuf`**

- `fn cmp(&self, other: &PathBuf) -> std.cmp.Ordering`

**`impl std.hash.Hash for PathBuf`**

- `fn hash(&self, h: &mut std.hash.Hasher)`

**`impl['a] From[&'a str] for PathBuf`**

- `fn from(s: &'a str) -> PathBuf`

**`impl From[String] for PathBuf`**

- `fn from(s: String) -> PathBuf`

**`impl['a] From[&'a Path] for PathBuf`**

- `fn from(p: &'a Path) -> PathBuf`

**`impl['a] std.iter.FromIterator[&'a str] for PathBuf`**

- `fn from_iter[I: IntoIterator[Item = &'a str]](it: I) -> PathBuf`

**`impl AsRef[Path] for Path`**

- `fn as_ref(&self) -> &Path`

**`impl AsRef[Path] for PathBuf`**

- `fn as_ref(&self) -> &Path`

**`impl AsRef[Path] for str`**

- `fn as_ref(&self) -> &Path`

**`impl AsRef[Path] for String`**

- `fn as_ref(&self) -> &Path`

**`impl AsRef[str] for Path`**

- `fn as_ref(&self) -> &str`

**`impl AsRef[str] for PathBuf`**

- `fn as_ref(&self) -> &str`

## `std.target`

出力の対象の性質（§13.9、§3.12）。`@cfg` で対象ごとに1つだけが残る定数で、実行時の分岐にも使える。 定数なので、`if std.target.OS == "windows" { … }` の偽の側はコード生成で取り除かれる。

```tsurugi
pub const OS: &str = "linux"
```
OS：`"linux"`、`"windows"`、`"none"`（フリースタンディング）、`"uefi"`

```tsurugi
pub const OS: &str = "windows"
```

```tsurugi
pub const OS: &str = "none"
```

```tsurugi
pub const OS: &str = "uefi"
```

```tsurugi
pub const OS: &str = "unknown"
```

```tsurugi
pub const FAMILY: &str = "unix"
```
OS の系統：`"unix"`、`"windows"`、`"none"`

```tsurugi
pub const FAMILY: &str = "windows"
```

```tsurugi
pub const FAMILY: &str = "none"
```

```tsurugi
pub const ARCH: &str = "x86_64"
```
アーキテクチャ：`"x86_64"`、`"aarch64"`、`"riscv64"`

```tsurugi
pub const ARCH: &str = "aarch64"
```

```tsurugi
pub const ARCH: &str = "riscv64"
```

```tsurugi
pub const EXE_SUFFIX: &str = ".exe"
```
実行ファイルの名前の末尾（Windows は `".exe"`）

```tsurugi
pub const EXE_SUFFIX: &str = ""
```

## `std.task`

非同期処理と構造化並行性（§7.13、L-C・L-E-06）  - `Future[T]`：まだ終わっていない計算。`async fn` の戻り値と `async { … }` の値はこの型になる。 `poll` で少しずつ進め、値が出たら `Some` を返す。`.await`（`async` の中）は、待つ Future が まだ終わっていなければ自分も中断して呼出し元に制御を返し、次の poll で続きから再開する - `async` の本体は処理系が状態機械に変換する（中断点をまたぐ局所変数はヒープ上のフレームに置く）。 そのため 1つのスレッドの上で多数のタスクを切り替えて実行できる（`run_all`・`join_local`・`Executor`）。 中断中の Future を drop すると、中断点で生きていた局所変数（待っていた Future を含む）も drop される - `Waker`：待っているものが進んだときにタスクを起こす。`waker(cx)` で受け取り、別のスレッドからでも `wake()` を呼べる。待つ側（`block_on`・`Executor`）は、起こされるか期限が来るまで眠る - `Borrowed['a, T]`：借用を引数に取る `async fn` が返す Future。借用した値より長く生きられない - `sleep(ms)`・`yield_now()`：スレッドを止めずに待つ Future - `spawn(fut)`：Future を新しいスレッドで今すぐ実行し始め、`Task[T]` を返す。`.await`・`join()` で終了を待つ - `join(a, b)`・`join_all(fs)`：複数の Future を別々のスレッドで並行に実行して、すべての値を待つ Future を作る - `CancelToken`：協調的な取消しの合図。親を取り消すと子も取り消された状態になる - `TaskGroup[T, E]`：構造化並行性。起動したタスクはグループより長く生き残らない。 1つが Err を返すと残りに取消しを合図し、すべての終了を待ってから最初の Err を返す - `Supervisor[E]`：スレッド単位の監督（L-E-06）。子が Err を返したら、期間内の再起動回数の上限まで再起動する  `.await` で中断できるのは `async` の本体の中だけである。同期的な関数から待つ `wait()`・`block_on` は、 終わるまで現在のスレッドで poll を繰り返す（起こされるまで眠る。起こす手段のないものを待つときは短く眠る）。 パニックはプロセス全体を終えるので（§9.5）、監督・取消しの対象になるのは Err で戻ったタスクだけである。

```tsurugi
pub struct Context
```
1回の poll の文脈。処理系が生成する状態機械（coroutine.rs）はフィールドを番号で読み書きするので、 順序を変えないこと：0 = 中断したか、1 = フレームのアドレスを置く場所

**`impl Context`**

- `fn new(frame: *mut usize) -> Context`
- `fn with_waker(frame: *mut usize, w: *const Waker) -> Context`
- `fn wake_at_ms(&mut self, at: u64)` — 期限 at（ミリ秒）に起こしてほしいと伝える
- `fn not_armed(&self) -> bool` — 起こす手段がないまま未完了になった

```tsurugi
pub struct Once
```
`async` の本体を FnOnce にするための目印（処理系が本体の先頭で消費する）

**`impl Once`**

- `pub fn consume(self)`

```tsurugi
pub fn suspend(cx: *mut Context)
```
中断点。`async` の本体の中の呼出しは処理系が「状態を保存して Pending で戻る」に置き換える

```tsurugi
pub fn cancelled(cx: *mut Context) -> bool
```
`.await` の脱糖が使う：中断から再開したのが取消し（中断中の Future の drop）のためなら true

```tsurugi
pub fn abandon[T]() -> T
```
`.await` の脱糖が使う：取消しのときに本体から抜けるための戻り値（読まれずに捨てられる）

```tsurugi
pub fn frame_alloc[F]() -> *mut F
```
状態機械のフレームを確保する（処理系が最初の poll で呼ぶ）

```tsurugi
@derive(Clone)
pub struct Waker
```
タスクを起こすための値。複製して、ほかのスレッドへ送れる。`wake()` を呼ぶと、そのタスクがまた poll される

**`impl WakeHub`**

- `fn new() -> WakeHub`
- `fn seq(&self) -> u32`
- `fn take(&self) -> Vec[usize]` — 起こされたタスクの番号を取り出す
- `fn sleep(&self, s: u32, at: u64)` — 番号が s から変わるか、期限 at（ミリ秒。0 = なし）が来るまで眠る

**`impl Waker`**

- `pub fn wake(&self)` — タスクを起こす（何度呼んでもよい。どのスレッドからでも呼べる）
- `pub fn will_wake(&self, other: &Waker) -> bool` — 同じタスクを起こす Waker か

```tsurugi
pub fn waker(cx: *mut Context) -> Option[Waker]
```
poll の中で、いま poll しているタスクを起こす Waker を受け取る。受け取ったら、待っているものが 進んだときに `wake()` を呼ぶこと（呼ばないとタスクは眠ったままになる）。 Waker がないとき（cx が null か、Waker を渡さない poll）は None：そのときはすぐに poll し直してもらえる

```tsurugi
pub struct Future[T]
```
まだ終わっていない計算。`poll` で進め、値が出たら Some を返す。 何もせずに drop すると計算は実行されない。中断中に drop すると、中断点で生きていた値を drop する

**`impl[F] Drop for CoroCell[F]`**

- `fn drop(&mut self)`

**`impl[T] Future[T]`**

- `pub fn poll(&mut self, cx: *mut Context) -> Option[T]` — 1歩進める。終わっていれば Some(値)。cx は呼出し元の Context（null なら最上位）
- `pub fn wait(mut self) -> T` — Future を現在のスレッドで最後まで実行し、値を返す（`block_on` と同じ）
- `fn coroutine_any[F: FnOnce(*mut Context) -> T + Send](f: F) -> Future[T]` — 状態機械の本体から Future を作る（借用を捕捉してもよい。寿命は呼出し側が Borrowed で縛る）
- `pub fn coroutine_borrowed['a, F: FnOnce(*mut Context) -> T + Send + 'a](f: F) -> Borrowed['a, T]` — 借用を引数に取る `async fn` の本体から Future を作る（処理系が生成する呼出し。§7.13.1）

**`impl[T] Drop for Future[T]`**

- `fn drop(&mut self)`

**`impl[T: 'static] Future[T]`**

- `pub fn new[F: FnOnce() -> T + Send + 'static](f: F) -> Future[T]` — f を実行する Future を作る（f はまだ実行しない。最初の poll で最後まで実行する）
- `pub fn poll_fn[F: FnMut(*mut Context) -> Option[T] + Send + 'static](f: F) -> Future[T]` — poll のたびに f を呼ぶ Future を作る。f が None を返すと「まだ」（Pending）。 待っているものが進んだら起こしてほしいときは、f の中で `waker(cx)` を受け取っておく
- `pub fn coroutine[F: FnOnce(*mut Context) -> T + Send + 'static](f: F) -> Future[T]` — 状態機械に変換した `async` の本体から Future を作る（処理系が生成する呼出し。§7.13）。 本体は中断すると Context の pending を立てて戻る。そのときの戻り値は意味を持たないので捨てる
- `pub fn map[U: 'static, G: FnOnce(T) -> U + Send + 'static](self, g: G) -> Future[U]` — 値を g で変換する Future を作る

**`impl[T: Send + 'static] Future[T]`**

- `pub fn ready(v: T) -> Future[T]` — すでに値が決まっている Future を作る

```tsurugi
pub struct Borrowed['a, T]
```
借用を引数に取る `async fn` が返す Future（§7.13.1）。借用した値（寿命 'a）より長く生きられない。 `.await`・`block_on`・`wait()` で待つ。スレッドへ送る関数（`spawn`・`join` など）や `Executor` には渡せない

**`impl['a, T] Borrowed['a, T]`**

- `pub fn poll(&mut self, cx: *mut Context) -> Option[T]` — 1歩進める。終わっていれば Some(値)
- `pub fn wait(self) -> T` — 現在のスレッドで最後まで実行し、値を返す

```tsurugi
pub trait Awaitable
```
`.await` で待てるもの。`Future[T]`・`Task[T]`・`Borrowed['a, T]` が実装する

- `type Output`
- `fn poll_await(&mut self, cx: *mut Context) -> Option[Self.Output]` — 1歩進める。終わっていれば Some(値)（`.await` の脱糖と `block_on` が使う）

**`impl[T] Awaitable for Future[T]`**

- `type Output = T`
- `fn poll_await(&mut self, cx: *mut Context) -> Option[T]`

**`impl['a, T] Awaitable for Borrowed['a, T]`**

- `type Output = T`
- `fn poll_await(&mut self, cx: *mut Context) -> Option[T]`

```tsurugi
pub fn into_future[A: Awaitable + Send + 'static](a: A) -> Future[A.Output]
```
待てるものを Future に変える（`join_local` などに渡すため）

```tsurugi
pub fn awaiting[A: Awaitable](a: A) -> A
```
`e.await` の脱糖が使う：待つものをそのまま受け取る（Awaitable でなければここで誤りになる）

```tsurugi
pub fn empty_slot[T]() -> Option[T]
```
`e.await` の脱糖が使う：値を置く場所

```tsurugi
pub fn slot_for[A: Awaitable](a: &A) -> Option[A.Output]
```
`e.await` の脱糖が使う：a の値を置く場所（型を待つものから決めるので、`.await` の値をすぐに演算に使える）

```tsurugi
pub fn poll_into[A: Awaitable](f: &mut A, cx: *mut Context, out: &mut Option[A.Output]) -> bool
```
`e.await` の脱糖が使う：1歩進め、まだ終わっていなければ true（中断して待つ）

```tsurugi
pub fn take_slot[T](out: Option[T]) -> T
```
`e.await` の脱糖が使う：値を取り出す

```tsurugi
pub fn await_value[A: Awaitable](a: A) -> A.Output
```
値が得られるまで待つ（同期的な関数から。`block_on` と同じ）

```tsurugi
pub fn block_on[A: Awaitable](a: A) -> A.Output
```
待てるもの（Future・Task・Borrowed）を現在のスレッドで実行し、値を返す（同期的な関数から `async fn` を呼ぶとき）

```tsurugi
pub fn sleep(ms: u64) -> Future[()]
```
ms ミリ秒後に終わる Future（スレッドを止めない。`async` の中で `.await` すると、その間ほかのタスクが動く）

```tsurugi
pub fn yield_now() -> Future[()]
```
1回だけ中断して、ほかのタスクに順番を譲る Future

```tsurugi
pub fn join_local[A: Send + 'static, B: Send + 'static](a: Future[A], b: Future[B]) -> Future[(A, B)]
```
2つの Future を現在のスレッドの上で交互に進め、両方の値を待つ Future を作る（スレッドを作らない）

```tsurugi
pub fn join_all_local[T: Send + 'static](fs: Vec[Future[T]]) -> Future[Vec[T]]
```
Future をすべて現在のスレッドの上で交互に進め、値を元の順に並べた Vec を返す Future を作る（スレッドを作らない）

```tsurugi
pub fn run_all[T: Send + 'static](fs: Vec[Future[T]]) -> Vec[T]
```
Future をすべて現在のスレッドの上で実行し、値を元の順に返す（`join_all_local(fs).wait()`）

```tsurugi
pub struct Executor
```
1つのスレッドの上で多数のタスクを切り替えて実行する実行器。 `spawn` で加えたタスクを `run` が poll し、`.await` で中断したタスクは後で続きから再開する。 タスクごとに Waker を渡すので、`run` は起こされたタスク・期限の来たタスク・起こす手段のないタスクだけを poll し直す

**`impl Executor`**

- `pub fn new() -> Executor`
- `pub fn spawn(&mut self, f: Future[()])` — タスクを加える（`run` まで実行しない）
- `pub fn pending(&self) -> usize` — まだ終わっていないタスクの数
- `pub fn polls(&self) -> u64` — これまでに行った poll の回数
- `fn poll_task(&mut self, i: usize) -> (bool, bool, u64)` — タスク i を1回 poll する。(終わったか, すぐに poll し直す必要があるか, 期限)
- `pub fn run_once(&mut self) -> bool` — すべてのタスクを1回ずつ poll する。まだ終わっていないタスクがあれば true
- `pub fn run(&mut self)` — すべてのタスクが終わるまで実行する

```tsurugi
pub struct Task[T]
```
`spawn` で実行を始めた Future。`.await`・`join()` で終了を待って値を受け取る。 待たずに drop すると、タスクは切り離されて動き続ける

```tsurugi
@track_caller
pub fn spawn[T: Send + 'static](f: Future[T]) -> Task[T]
```
Future を新しいスレッドで今すぐ実行し始める

**`impl[T] Task[T]`**

- `pub fn join(mut self) -> T` — タスクの終了を待ち、値を返す
- `pub fn is_finished(&self) -> bool` — タスクが終わったか（待たずに確かめる）

**`impl[T: Send + 'static] Task[T]`**

- `pub fn into_future(self) -> Future[T]` — 終わるまで Pending を返し続ける Future に変える（待つ側のスレッドを止めない。終わると待つ側を起こす）

**`impl[T] Awaitable for Task[T]`**

- `type Output = T`
- `fn poll_await(&mut self, cx: *mut Context) -> Option[T]`

```tsurugi
pub fn join[A: Send + 'static, B: Send + 'static](a: Future[A], b: Future[B]) -> Future[(A, B)]
```
2つの Future を並行に実行し、両方の値を待つ Future を作る（a は別のスレッド、b は待つ側で poll する）

```tsurugi
pub fn join_all[T: Send + 'static](fs: Vec[Future[T]]) -> Future[Vec[T]]
```
Future をすべて別々のスレッドで並行に実行し、値を元の順に並べた Vec を返す Future を作る

```tsurugi
@derive(Clone)
pub struct CancelToken
```
協調的な取消しの合図。複製したものは同じ合図を共有する。`child()` で作った子は、親が取り消されると 取り消された状態になる（子を取り消しても親は取り消されない）。タスクは `is_cancelled()` を見て自分で止まる

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub struct Cancelled
```
取り消されたことを表すエラー（`CancelToken.check` が返す）

**`impl std.fmt.Display for Cancelled`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl CancelToken`**

- `pub fn new() -> CancelToken`
- `pub fn child(&self) -> CancelToken` — 子の合図を作る
- `pub fn cancel(&self)` — 取り消す（この合図とその子孫）
- `pub fn is_cancelled(&self) -> bool` — 自分か祖先が取り消されたか
- `pub fn check(&self) -> Result[(), Cancelled]` — 取り消されていれば Err(Cancelled)。`token.check()?` と書ける
- `pub fn sleep(&self, d: std.time.Duration) -> bool` — 最大 d だけ眠る（ミリ秒に切り上げる）。取り消されたら早めに戻り、false を返す（眠り切ったら true）
- `pub fn sleep_ms(&self, ms: u64) -> bool` — 最大 ms ミリ秒眠る。取り消されたら早めに戻り、false を返す（眠り切ったら true）

**`impl Default for CancelToken`**

- `fn default() -> CancelToken`

**`impl std.fmt.Debug for CancelToken`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
pub struct TaskGroup[T, E]
```
構造化並行性のためのタスクの集まり。`spawn` で起動したタスクは、`wait` が戻る（または drop される）までに必ず終わる。 どれかが Err を返すと、グループの CancelToken を取り消して残りに止まるよう合図し、すべての終了を待ってから 最初の Err を返す。すべて Ok なら値を起動した順に並べて返す

**`impl[T: Send + 'static, E: Send + 'static] TaskGroup[T, E]`**

- `pub fn new() -> TaskGroup[T, E]`
- `pub fn with_token(parent: CancelToken) -> TaskGroup[T, E]` — 親の合図の子を使うグループを作る（親を取り消すとグループのタスクも取り消される）
- `pub fn token(&self) -> CancelToken` — グループの取消しの合図
- `pub fn cancel(&self)` — グループのすべてのタスクに取消しを合図する
- `pub fn len(&self) -> usize` — 起動したタスクの数
- `@track_caller pub fn spawn[F: FnOnce(CancelToken) -> Result[T, E] + Send + 'static](&mut self, f: F)` — f(合図) を新しいスレッドで実行する
- `@track_caller pub fn spawn_future(&mut self, f: Future[Result[T, E]])` — Future を新しいスレッドで実行する（取消しの合図を受け取らないタスク）
- `pub fn wait(mut self) -> Result[Vec[T], E]` — すべてのタスクの終了を待つ。すべて Ok なら値を起動した順に返し、そうでなければ最初に終わった Err を返す

**`impl[T, E] Drop for TaskGroup[T, E]`**

- `fn drop(&mut self)`

```tsurugi
@derive(Debug, Clone, Copy, Eq)
pub enum Strategy
```
子が失敗したときに何を再起動するか

```tsurugi
@derive(Debug)
pub struct GaveUp[E]
```
再起動の上限を超えたので監督をやめた

```tsurugi
@derive(Debug)
pub enum SupervisorEvent[E]
```
監督の記録（`Supervisor.run` が通知する）

```tsurugi
pub struct Supervisor[E]
```
スレッド単位の監督（L-E-06）。子は `Fn(CancelToken) -> Result[(), E]` で、Err を返したら再起動する。 `window_ms` ミリ秒の間に再起動が `max_restarts` 回を超えたら、すべての子を止めて `GaveUp` を返す。 すべての子が Ok で終わるか、`token()` を取り消して子がすべて止まると `run` は Ok を返す

**`impl[E: Send + 'static] Supervisor[E]`**

- `pub fn new(strategy: Strategy, max_restarts: usize, window_ms: u64) -> Supervisor[E]`
- `pub fn child[F: Fn(CancelToken) -> Result[(), E] + Send + Share + 'static](&mut self, name: &str, f: F)` — 監督する子を加える
- `pub fn token(&self) -> CancelToken` — 監督全体の取消しの合図。取り消すと子に止まるよう合図する
- `fn start(&self, i: usize, gen: u64, tx: &Sender[(usize, u64, Result[(), E])]) -> Running`
- `pub fn run[F: FnMut(SupervisorEvent[E])](self, mut on_event: F) -> Result[(), GaveUp[E]]` — 子をすべて起動して監督する。失敗・再起動のたびに on_event を呼ぶ

## `std.testing`

プロパティベーステスト（T-09、§15.5.2）  `@property` を付けた関数は、引数をランダムに作って何度も（既定 100 回）呼ばれるテストになる。 戻り値は `bool`・`()`・`Result[T, E]` のどれか（`Testable`）。偽・`Err`・パニックを失敗とみなし、 失敗した入力を縮めて（`Arbitrary.shrink`）最小の反例を表示する。  ```tsurugi use std.testing.Gen let mut g = Gen.new(7) let x = g.below(10) assert(x < 10) ```  - `Gen`：乱数（SplitMix64）と大きさの目安。シードが同じなら同じ値の列を作る - `Arbitrary`：値の作り方（`arbitrary`）と縮め方（`shrink`）。整数・bool・char・f64・String・Vec・Option・組に実装済み - `forall_with`：作り方・縮め方を関数で渡す汎用の検査  各ケースは子プロセス（fork）で実行するので、プロパティの中のパニック（`assert_eq` など）も失敗として扱い、縮められる。 fork のない環境（Windows）では、同じテストの実行ファイルを子として起動し、子はシードから同じ値を作り直して調べる （環境変数 `TSR_PROPTEST_NOFORK` を設定すると Linux でもこの方式になる）。 環境変数 `TSR_PROPTEST_SEED` でシードを、`TSR_PROPTEST_CASES` でケース数を変えられる。シードの既定はテスト名から決まる（再現可能）。

```tsurugi
pub struct Gen
```
乱数の生成器（SplitMix64）と、作る値の大きさの目安（ケースが進むほど大きくなる）

**`impl Gen`**

- `pub fn new(seed: u64) -> Gen`
- `pub fn with_size(seed: u64, size: usize) -> Gen`
- `pub fn size(&self) -> usize` — 大きさの目安（コレクションの長さ・整数の絶対値の上限に使う）
- `pub fn set_size(&mut self, s: usize)`
- `pub fn next_u64(&mut self) -> u64`
- `pub fn below(&mut self, n: u64) -> u64` — 0 以上 n 未満（n が 0 なら 0）
- `pub fn range_i64(&mut self, lo: i64, hi: i64) -> i64` — lo 以上 hi 以下
- `pub fn bool(&mut self) -> bool`
- `pub fn one_in(&mut self, n: u64) -> bool` — 1/n の確率で真
- `pub fn choose[T: Clone](&mut self, items: &[]T) -> T` — 要素を1つ選ぶ（空ならパニック）
- `pub fn gen_u64(&mut self) -> u64` — 符号なしの整数：小さい値・境界の値・全範囲を混ぜる
- `pub fn gen_i64(&mut self) -> i64` — 符号付きの整数：0 の周り・境界の値・全範囲を混ぜる

```tsurugi
pub trait Arbitrary
```
ランダムに作れて、縮められる型

- `fn arbitrary(g: &mut Gen) -> Self`
- `fn shrink(&self) -> Vec[Self]` — 自分より「小さい」候補（反例を縮めるのに使う）。小さいものから順に返す

**`impl Arbitrary for u64`**

- `fn arbitrary(g: &mut Gen) -> u64`
- `fn shrink(&self) -> Vec[u64]`

**`impl Arbitrary for u32`**

- `fn arbitrary(g: &mut Gen) -> u32`
- `fn shrink(&self) -> Vec[u32]`

**`impl Arbitrary for u16`**

- `fn arbitrary(g: &mut Gen) -> u16`
- `fn shrink(&self) -> Vec[u16]`

**`impl Arbitrary for u8`**

- `fn arbitrary(g: &mut Gen) -> u8`
- `fn shrink(&self) -> Vec[u8]`

**`impl Arbitrary for usize`**

- `fn arbitrary(g: &mut Gen) -> usize`
- `fn shrink(&self) -> Vec[usize]`

**`impl Arbitrary for i64`**

- `fn arbitrary(g: &mut Gen) -> i64`
- `fn shrink(&self) -> Vec[i64]`

**`impl Arbitrary for i32`**

- `fn arbitrary(g: &mut Gen) -> i32`
- `fn shrink(&self) -> Vec[i32]`

**`impl Arbitrary for i16`**

- `fn arbitrary(g: &mut Gen) -> i16`
- `fn shrink(&self) -> Vec[i16]`

**`impl Arbitrary for i8`**

- `fn arbitrary(g: &mut Gen) -> i8`
- `fn shrink(&self) -> Vec[i8]`

**`impl Arbitrary for isize`**

- `fn arbitrary(g: &mut Gen) -> isize`
- `fn shrink(&self) -> Vec[isize]`

**`impl Arbitrary for bool`**

- `fn arbitrary(g: &mut Gen) -> bool`
- `fn shrink(&self) -> Vec[bool]`

**`impl Arbitrary for char`**

- `fn arbitrary(g: &mut Gen) -> char` — 多くは ASCII の印字可能文字、ときどき制御文字・非 ASCII（2〜4 バイトの UTF-8）
- `fn shrink(&self) -> Vec[char]`

**`impl Arbitrary for f64`**

- `fn arbitrary(g: &mut Gen) -> f64` — 有限の値（0・±1・小さい整数・広い範囲の値を混ぜる）。NaN・無限大は作らない
- `fn shrink(&self) -> Vec[f64]`

**`impl Arbitrary for ()`**

- `fn arbitrary(g: &mut Gen) -> ()`

**`impl[T: Arbitrary + Clone] Arbitrary for Vec[T]`**

- `fn arbitrary(g: &mut Gen) -> Vec[T]` — 長さは 0〜size
- `fn shrink(&self) -> Vec[Vec[T]]` — 空・前半・後半・1要素ずつ除いたもの・要素を縮めたもの

**`impl Arbitrary for String`**

- `fn arbitrary(g: &mut Gen) -> String`
- `fn shrink(&self) -> Vec[String]`

**`impl[T: Arbitrary + Clone] Arbitrary for Option[T]`**

- `fn arbitrary(g: &mut Gen) -> Option[T]`
- `fn shrink(&self) -> Vec[Option[T]]`

**`impl[A: Arbitrary + Clone, B: Arbitrary + Clone] Arbitrary for (A, B)`**

- `fn arbitrary(g: &mut Gen) -> (A, B)`
- `fn shrink(&self) -> Vec[(A, B)]`

**`impl[A: Arbitrary + Clone, B: Arbitrary + Clone, C: Arbitrary + Clone] Arbitrary for (A, B, C)`**

- `fn arbitrary(g: &mut Gen) -> (A, B, C)`
- `fn shrink(&self) -> Vec[(A, B, C)]`

**`impl[A: Arbitrary + Clone, B: Arbitrary + Clone, C: Arbitrary + Clone, D: Arbitrary + Clone] Arbitrary for (A, B, C, D)`**

- `fn arbitrary(g: &mut Gen) -> (A, B, C, D)`
- `fn shrink(&self) -> Vec[(A, B, C, D)]`

```tsurugi
pub trait Testable
```
プロパティの戻り値。偽・Err を失敗とみなす

- `fn passed(self) -> bool`

**`impl Testable for bool`**

- `fn passed(self) -> bool`

**`impl Testable for ()`**

- `fn passed(self) -> bool`

**`impl[T, E] Testable for Result[T, E]`**

- `fn passed(self) -> bool`

```tsurugi
pub const DEFAULT_CASES: u32 = 100
```
ケース数の既定値

```tsurugi
pub fn forall_with[T: std.fmt.Debug + Clone](
```
作り方・縮め方を関数で渡す汎用の検査。cases 回（環境変数 TSR_PROPTEST_CASES が優先）値を作ってプロパティを調べ、 失敗すれば反例を縮めて表示し、最小の反例でもう一度（このプロセスで）実行してパニックする

```tsurugi
pub fn forall[T: Arbitrary + std.fmt.Debug + Clone](name: &str, cases: u32, prop: &dyn Fn(T) -> bool)
```
Arbitrary の型について検査する（`@property` の展開先）

```tsurugi
pub fn forall1[A: Arbitrary + std.fmt.Debug + Clone, R: Testable](f: fn(A) -> R, name: &str, cases: u32)
```

```tsurugi
pub fn forall2[A: Arbitrary + std.fmt.Debug + Clone, B: Arbitrary + std.fmt.Debug + Clone, R: Testable](f: fn(A, B) -> R, name: &str, cases: u32)
```

```tsurugi
pub fn forall3[A: Arbitrary + std.fmt.Debug + Clone, B: Arbitrary + std.fmt.Debug + Clone, C: Arbitrary + std.fmt.Debug + Clone, R: Testable](
```

```tsurugi
pub fn forall4[
```

## `std.unicode`

文字の性質と大文字・小文字の対応の表（Unicode 15.0.0）。scripts/gen_unicode_tables.pl が生成する。手で編集しない。  性質の表は、性質を持つ文字の閉区間 [先頭, 末尾] を昇順に並べたもの（二分探索で引く）。 大文字・小文字の対応の表は、1文字に対応する文字の連続（先頭, 末尾, 間隔, 差）と、 2〜3文字に対応する文字（ß → SS など）の表に分ける。

```tsurugi
pub fn is_alphabetic(c: char) -> bool
```
英字（Unicode の Alphabetic）か

```tsurugi
pub fn is_lowercase(c: char) -> bool
```
小文字（Unicode の Lowercase）か

```tsurugi
pub fn is_uppercase(c: char) -> bool
```
大文字（Unicode の Uppercase）か

```tsurugi
pub fn is_whitespace(c: char) -> bool
```
空白（Unicode の White_Space）か

```tsurugi
pub fn is_numeric(c: char) -> bool
```
数字（一般カテゴリ Nd・Nl・No）か

```tsurugi
pub fn is_cased(c: char) -> bool
```
大文字・小文字の区別がある文字（Cased）か

```tsurugi
pub fn is_case_ignorable(c: char) -> bool
```
大文字・小文字の判定で読み飛ばす文字（Case_Ignorable）か

```tsurugi
pub fn is_grapheme_extend(c: char) -> bool
```
直前の文字に結合する文字（Grapheme_Extend）か

```tsurugi
pub fn is_printable(c: char) -> bool
```
表示できる文字か（制御文字・書式文字・私用文字・未割当て・空白以外の区切り文字でない。`char.escape_debug` が使う）

```tsurugi
pub fn to_upper(c: char) -> [3]char
```
c の大文字（1〜3文字。足りない分は '\0'）

```tsurugi
pub fn to_lower(c: char) -> [3]char
```
c の小文字（1〜3文字。足りない分は '\0'）。語末のシグマは考えない（Σ → σ）

```tsurugi
@derive(Clone)
pub struct CaseMapping
```
大文字・小文字に変換した1〜3文字の並び（反復子）

**`impl CaseMapping`**

- `pub fn new(chars: [3]char) -> CaseMapping`
- `fn next(&mut self) -> Option[char]`
- `fn next_back(&mut self) -> Option[char]`
- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

```tsurugi
@derive(Clone)
pub struct ToUppercase
```
`char.to_uppercase()` の結果：大文字にした1〜3文字を返す反復子。`{}` で表示すると文字を並べる

```tsurugi
@derive(Clone)
pub struct ToLowercase
```
`char.to_lowercase()` の結果：小文字にした1〜2文字を返す反復子。`{}` で表示すると文字を並べる

**`impl std.iter.Iterator for ToUppercase`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`

**`impl std.iter.DoubleEndedIterator for ToUppercase`**

- `fn next_back(&mut self) -> Option[char]`

**`impl std.fmt.Display for ToUppercase`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`

**`impl std.iter.Iterator for ToLowercase`**

- `type Item = char`
- `fn next(&mut self) -> Option[char]`

**`impl std.iter.DoubleEndedIterator for ToLowercase`**

- `fn next_back(&mut self) -> Option[char]`

**`impl std.fmt.Display for ToLowercase`**

- `fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result`


