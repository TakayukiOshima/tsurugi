# 第2章　構文

## 2.1 文脈自由性

**条項 2.1**：Tsurugi の文法は文脈自由であり、構文解析に型・名前の情報を必要としない（L-S-01）。
ジェネリクスの引数には `<>` ではなく `[]` を使う。これにより比較演算子との曖昧さが生じない。

`a[b]` は「添字アクセス」と「型引数の指定」の両方を表しうる。構文解析器は両方の解釈を保持した節（IndexOrGeneric）を作り、名前解決の後に決める（§2.7）。

## 2.2 完全な文法

以下の EBNF は参照実装の構文解析器（`crates/tsr_syntax/src/parser.rs`）と一致する。`Sep` は改行（§1.7 で残ったもの）または `;` である。`NL` は改行を表す。

### 2.2.1 ファイルと項目
```ebnf
File        = { Sep } { Item { Sep } } EOF ;

Item        = { Attr [ NL ] } [ "pub" ] ItemBody ;
ItemBody    = FnDef
            | "unsafe" FnDef                               (* unsafe fn *)
            | "async" FnDef                                (* §7.13.1 *)
            | "extern" [ StrLit ] FnDef                    (* C から呼べる関数を定義 *)
            | "extern" [ StrLit ] "{" { Sep } { ExternFn { Sep } } "}"
            | StructDef | EnumDef | TraitDef | ImplDef
            | TypeAlias | ConstDef | UseDecl ;

Attr        = "@" Ident [ "(" [ AttrArg { "," AttrArg } ] ")" ] ;
AttrArg     = Ident | "extern" | "unsafe" | StrLit | IntLit ;

FnDef       = "fn" Ident [ Generics ] "(" [ FnParams ] ")" [ "->" Type ] [ WhereClause ] ( Block | (* 本体なし：トレイト・extern *) ) ;
FnParams    = SelfParam [ "," [ ParamList ] ] | ParamList ;
SelfParam   = "self" | "mut" "self" | "&" [ Lifetime ] [ "mut" ] "self" ;
ParamList   = Param { "," Param } [ "," ] [ "..." ] | "..." ;   (* "..." は extern の可変長引数 *)
Param       = PatternNoOr ":" Type ;
ExternFn    = { Attr [ NL ] } [ "pub" ] FnDef ;

Generics    = "[" [ GenericParam { "," GenericParam } [ "," ] ] "]" ;
GenericParam = Lifetime [ ":" LifetimeBounds ]
            | "comptime" Ident ":" Type
            | Ident [ ":" Bounds ] [ "=" Type ] ;
Bounds      = TypePath { "+" TypePath } ;
WhereClause = [ NL ] "where" WherePred { "," { NL } WherePred } [ "," ] [ NL ] ;
                (* "where" は文脈依存の語（識別子として字句解析する）。述語の前と "," の後の改行は無視する *)
WherePred   = { NL } ( Type ":" Bounds | Lifetime ":" LifetimeBounds ) ;
LifetimeBounds = Lifetime { "+" Lifetime } ;   (* 'b: 'a + 'c（§7.8） *)

StructDef   = "struct" Ident [ Generics ] [ WhereClause ] ( NamedFields | TupleFields | (* 単位構造体 *) ) ;
NamedFields = "{" { FieldSep } [ NamedField { FieldSep NamedField } ] { FieldSep } "}" ;
NamedField  = [ "pub" ] Ident ":" Type ;
TupleFields = "(" [ [ "pub" ] Type { "," [ "pub" ] Type } [ "," ] ] ")" ;
FieldSep    = "," | NL ;

EnumDef     = "enum" Ident [ Generics ] [ WhereClause ] "{" { FieldSep } [ Variant { FieldSep Variant } ] { FieldSep } "}" ;
Variant     = Ident [ TupleFields | NamedFields ] [ "=" Expr ] ;   (* 判別値の明示は §3.4.1 *)

TraitDef    = "trait" Ident [ Generics ] [ ":" Bounds ] [ WhereClause ] AssocItems ;
ImplDef     = "impl" [ Generics ] [ TypePath "for" ] Type [ WhereClause ] AssocItems ;
AssocItems  = "{" { Sep } { Item { Sep } } "}" ;

TypeAlias   = "type" Ident [ Generics ] [ ":" Bounds ] [ "=" Type ] ;
                (* トレイトの中では関連型の宣言（右辺なし）、impl の中では関連型の定義 *)
ConstDef    = "const" Ident [ ":" Type ] "=" Expr ;

UseDecl     = "use" UsePath ;
UsePath     = UseSeg { "." UseSeg } [ "as" Ident ]
            | UseSeg { "." UseSeg } "." "{" [ UseName { "," UseName } [ "," ] ] "}"
            | UseSeg { "." UseSeg } "." "*" ;
UseSeg      = Ident | "self" | "Self" ;
UseName     = UseSeg [ "as" Ident ] ;
```

### 2.2.2 型
```ebnf
Type        = "&" [ Lifetime ] [ "mut" ] Type          (* 参照 *)
            | "&&" [ Lifetime ] [ "mut" ] Type         (* & & T *)
            | "*" ( "const" | "mut" ) Type             (* 生ポインタ *)
            | "[" "]" Type                             (* スライス *)
            | "[" Expr "]" Type                        (* 配列：長さはコンパイル時定数 *)
            | "(" ")"                                  (* ユニット *)
            | "(" Type ")"                             (* 括弧 *)
            | "(" Type "," [ Type { "," Type } [ "," ] ] ")"   (* タプル *)
            | "!"                                      (* never *)
            | "_"                                      (* 推論させる *)
            | "fn" "(" [ Type { "," Type } [ "," ] ] ")" [ "->" Type ]
            | "dyn" Bounds
            | "impl" Bounds                            (* 関数の引数・戻り値の型でのみ（§8.13） *)
            | TypePath ;
TypePath    = PathSeg { "." PathSeg } ;
PathSeg     = ( Ident | "Self" ) [ GenericArgs ] ;
GenericArgs = "[" [ GenericArg { "," GenericArg } [ "," ] ] "]" ;
GenericArg  = Lifetime | Type | ConstArg | AssocBinding ;
AssocBinding = Ident "=" Type ;   (* 関連型の束縛。境界（Bounds）の中でのみ意味を持つ（§8.1） *)
ConstArg    = IntLit | "-" Unary | Block ;             (* 値引数：`[4]`、`[{ N + 1 }]` *)
```

### 2.2.3 パターン
```ebnf
Pattern     = PatternNoOr { "|" PatternNoOr } ;
PatternNoOr = "_"
            | ".."                                     (* タプル・タプル構造体・配列のパターンの中でのみ有効（E0015） *)
            | [ "mut" ] Ident "@" PatternNoOr         (* 束縛して照合する。配列のパターンの要素では `name @ ..` も書ける *)
            | "mut" Ident
            | "[" { NL } [ Pattern { "," { NL } Pattern } [ "," ] ] { NL } "]"   (* 配列・スライス *)
            | "&" [ "mut" ] PatternNoOr
            | "&&" [ "mut" ] PatternNoOr
            | "(" [ Pattern { "," Pattern } [ "," ] ] ")"
            | LitPat [ ( ".." | "..=" ) LitPat ]       (* リテラル・範囲 *)
            | TypePath "(" [ PatElem { "," PatElem } [ "," ] ] ")"
            | TypePath "{" { NL } [ FieldPat { "," { NL } FieldPat } ] [ "," ] [ ".." ] { NL } "}"
            | TypePath ;                               (* 1区間の名前なら束縛、それ以外は定数・単位バリアント *)
LitPat      = [ "-" ] ( IntLit | FloatLit | StrLit | CharLit | ByteLit | "true" | "false" ) ;
PatElem     = Pattern | ".." ;
FieldPat    = Ident ":" Pattern | [ "mut" ] Ident ;
```

### 2.2.4 文とブロック
```ebnf
Block       = "{" { Sep } { Stmt } [ Expr ] { Sep } "}" ;
Stmt        = "let" Pattern [ ":" Type ] [ "=" Expr ] StmtEnd
            | "let" Pattern [ ":" Type ] "=" Expr "else" Block StmtEnd   (* let … else、§6.1 *)
            | Item                                     (* ブロックの中の項目（§3.1） *)
            | Expr AssignOp Expr StmtEnd
            | Expr StmtEnd ;
StmtEnd     = ";" | NL | (* 直後が "}" *) ;
AssignOp    = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "^=" | "&=" | "|=" | "<<=" | ">>=" ;
```
ブロックの最後の文が `;` で終わらない式文であれば、それがブロックの値（末尾式）になる。改行で終わる式文は `;` で終わったものとはみなさない。

### 2.2.5 式
```ebnf
Expr        = RangeExpr ;
RangeExpr   = ( ".." | "..=" ) [ BinExpr ]
            | BinExpr [ ( ".." | "..=" ) [ BinExpr ] ] ;   (* 連鎖は E0013 *)
BinExpr     = CastExpr { BinOp CastExpr } ;               (* 優先順位は §2.3 *)
CastExpr    = Unary { "as" Type } ;
Unary       = ( "-" | "!" | "*" | "&" [ "mut" ] | "&&" [ "mut" ] ) Unary | Postfix ;
Postfix     = Primary { PostfixOp } ;
PostfixOp   = "." Ident [ GenericArgs ] "(" [ Args ] ")"   (* メソッド呼出し *)
            | "." Ident                                  (* フィールド *)
            | "." IntLit | "." FloatLit                  (* タプルのフィールド番号 *)
            | "." "await"                                (* async の中だけ。§7.13 *)
            | "(" [ Args ] ")"                           (* 呼出し *)
            | "[" IndexArg { "," IndexArg } [ "," ] "]"  (* 添字 または 型引数 *)
            | "?"
            | StructLit ;                                (* 直前がパスのときのみ、§2.5 *)
Args        = Expr { "," Expr } [ "," ] ;
IndexArg    = Expr | GenericArg ;
StructLit   = "{" { FieldSep } [ FieldInit { FieldSep FieldInit } ] [ FieldSep ] [ ".." Expr ] { FieldSep } "}" ;
FieldInit   = ( Ident | IntLit ) [ ":" Expr ] ;          (* `x` は `x: x` の省略 *)

Primary     = Literal | Ident | "self" | "Self"
            | "(" ")" | "(" Expr ")" | "(" Expr "," [ Args ] ")"
            | "[" [ Args ] "]" | "[" Expr ";" Expr "]"   (* 配列・繰り返し配列 *)
            | Block | "unsafe" Block | "comptime" Block
            | "async" [ "move" ] Block                   (* §7.13.2 *)
            | IfExpr
            | "match" ExprNoStruct "{" { FieldSep } { MatchArm } "}"
            | [ Label ":" ] LoopExpr
            | Label ":" Block                          (* ラベル付きブロック。§5.6.1 *)
            | "return" [ Expr ] | "break" [ Label ] [ Expr ] | "continue" [ Label ]
            | [ "move" ] Closure ;
LoopExpr    = "loop" Block
            | "while" Cond Block
            | "for" Pattern "in" ExprNoStruct Block ;
Label       = Lifetime ;                                 (* 'outer の形。ループとブロックにだけ付けられる（E0010） *)
IfExpr      = "if" Cond Block [ "else" ( IfExpr | Block ) ] ;
Cond        = ExprNoStruct                               (* let を含まない条件 *)
            | CondItem { "&&" CondItem } ;               (* let チェーン（§5.5.3） *)
CondItem    = "let" Pattern "=" ExprAboveAnd | ExprAboveAnd ;  (* ExprAboveAnd は && ・ || より強く結びつく式（構造体リテラルなし） *)
MatchArm    = Pattern [ "if" Expr ] "=>" ArmBody ( "," | NL | (* 直後が "}" *) ) { FieldSep } ;
ArmBody     = Expr [ AssignOp Expr ] ;                   (* 腕の本体には代入も書ける *)
Closure     = ( "|" [ ClosureParam { "," ClosureParam } ] "|" | "||" )
              ( "->" Type Block | ExprOrAssign ) ;
ClosureParam = PatternNoOr [ ":" Type ] ;
```
`ExprNoStruct` は、構造体リテラルを（括弧の外で）含まない `Expr` である（§2.5）。

## 2.3 演算子の優先順位と結合

高いものから順に示す。

| 順位 | 演算子 | 結合 |
|---|---|---|
| 1 | メソッド呼出し・フィールド `.`、呼出し `()`、添字・型引数 `[]`、`?` | 左 |
| 2 | 単項 `-` `!` `*` `&` `&mut` | 右（前置） |
| 3 | `as` | 左 |
| 4 | `*` `/` `%` | 左 |
| 5 | `+` `-` | 左 |
| 6 | `<<` `>>` | 左 |
| 7 | `&`（ビット積） | 左 |
| 8 | `^` | 左 |
| 9 | `\|`（ビット和） | 左 |
| 10 | `==` `!=` `<` `>` `<=` `>=` | **結合しない** |
| 11 | `&&` | 左 |
| 12 | `\|\|` | 左 |
| 13 | `..` `..=` | 結合しない |
| 14 | `=` `+=` など | 文としてのみ（式ではない） |

**条項 2.3.1**：ビット演算子は比較演算子より強く結合する。`x & 1 == 0` は `(x & 1) == 0` である（C と異なる）。

**条項 2.3.2**：比較演算子は連鎖できない。`a < b < c` はエラー（E0014）で、`a < b && b < c` と書く。

**条項 2.3.3**：範囲演算子は連鎖できない（E0013）。範囲の両端は省略できる（`..`、`a..`、`..b`、`..=b`）。

**条項 2.3.4**：単項演算子は `as` より強い。`-x as u8` は `(-x) as u8` である。

## 2.4 代入は文である

代入（`=` と複合代入）は式ではなく文である。値を持たず、`if a = b` のような誤りは構文エラーになる。
例外として、`match` の腕の本体とクロージャの本体には代入を直接書ける（`Some(x) => total += x`）。このとき腕・クロージャの値は `()` である。

## 2.5 構造体リテラルの制限

`if`・`while`・`match` の対象・`for` の反復対象の式では、括弧の外に構造体リテラルを書けない。`{` はブロックの開始と解釈される。

```tsurugi
struct P { x: i32 }
fn main() {
    let p = P { x: 1 }
    if p.x == (P { x: 1 }).x {      // 括弧で囲めば書ける
        println("same")
    }
}
```

## 2.6 タプルのフィールド番号

`t.0` はタプル・タプル構造体の0番目のフィールドである。`t.0.1` は字句上 `t` `.` `0.1` となるが、構文解析器は浮動小数点リテラル `0.1` を2つのフィールド番号 `0`・`1` に分解する。

## 2.7 添字と型引数の曖昧さの解消

`e[args]` は次のように決める。

1. 構文解析では、`args` の各要素を型・式の両方として解析を試み、成功したものを保持する。
2. 名前解決の後、`e` が関数・型・型を含むパスを指せば**型引数**、そうでなければ**添字**とする。定数（`const`）は値なので、`TABLE[i]` は添字である。
3. 型引数の後に `(` が続けば関数呼出し、`.` が続けば関連項目への参照である。

```tsurugi
fn id[T](x: T) -> T { x }
fn main() {
    let v = Vec[i32].new()      // Vec は型 → 型引数
    let a = [10, 20, 30]
    let n = id[usize](1)         // id は関数 → 型引数
    assert(a[n] == 20)           // a は変数 → 添字
    assert(v.len() == 0)
}
```

メソッド呼出しで型引数を指定するときは `x.parse[u32]()` と書く。`.名前[…]` の後に `(` が続かなければ、フィールドへの添字アクセスとみなす。

## 2.8 パス

モジュール・型・関数・列挙子・関連項目の区切りは、すべて `.` に統一する（`::` はない）。

```
std.fmt.Debug          モジュールの中の項目
Vec[i32].new()         型の関連関数
Shape.Circle(1.0)      列挙子
T.Item                 型引数の関連型
Self.Item              自身の関連型
```
式の位置での `a.b` は、`a` がモジュール・型であればパス、値であればフィールドアクセスまたはメソッド呼出しである（名前解決で決める）。

## 2.9 末尾のカンマと区切り

- 引数・型引数・タプル・配列・パターンの並びでは、末尾のカンマを許す。
- 構造体のフィールド・列挙子・構造体リテラル・`match` の腕は、カンマまたは改行で区切る。
- 1要素のタプルは末尾のカンマで表す（`(x,)`、型 `(T,)`）。カンマがなければ括弧は単なるグループ化である。

## 2.10 構文エラーからの回復

構文解析器は最初のエラーで停止しない。エラーを報告した後、次の文の区切り（改行・`;`・`}`）または項目の開始キーワードまで読み飛ばして解析を続ける。そのため、1回のコンパイルで複数の独立した構文エラーが報告される。

1. 構文の誤り（E0xxx）が1つでもあれば、名前解決・型検査・借用検査の誤りと警告は報告しない（v1.157）。回復して読み進めた部分の解析は、読み飛ばした文の影響で誤った結果になりうるため。解析そのものは続けるので、エディタ（LSP）の定義への移動や型の表示は構文の誤りがあっても働く。
2. `}` の後の同じ行に次の文を書いた（`for x in xs { s += x } s`）ときの E0010 には、`;` か改行が要ることを注記し、`}` を `};` にする修正案を付ける。v1.157 より前は、回復した残りの部分の型の誤り（「`i32` が必要ですが `()` があります」）と未使用の警告が E0010 より先に表示されることがあった。
