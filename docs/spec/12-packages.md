# 第12章　パッケージとビルド

## 12.1 パッケージ

**パッケージ**は、配布・依存・バージョン管理の単位である。1つのパッケージは1つのライブラリ（`src/lib.tsr`）か1つの実行ファイル（`src/main.tsr`）を作る。

```
myapp/
  Tsurugi.toml        マニフェスト
  Tsurugi.lock        ロックファイル（自動生成）
  src/
    main.tsr          ルートモジュール（実行ファイル）
    net.tsr           モジュール myapp.net
    net/http.tsr      モジュール myapp.net.http
  target/             ビルドの成果物（debug/、release/、doc/）
```
`tsr new <名前>`（`--lib` でライブラリ）と `tsr init` が雛形を作る。`tsr` は現在のディレクトリから上にたどって最初に見つかった `Tsurugi.toml` をパッケージのルートとする。

## 12.2 マニフェスト（Tsurugi.toml）

マニフェストは TOML で書く。

```toml
[package]
name = "myapp"          # 必須。英小文字・数字・`-`・`_`、64 文字以内
version = "0.1.0"       # 必須。セマンティックバージョニング
edition = "2031"        # 必須。言語の版（§12.7）
license = "MIT"         # 任意。SPDX 識別子
std = "full"            # 任意。core | alloc | full（既定 full）
src = "src"             # 任意。ソースのディレクトリ（既定 src）

[dependencies]
tsurugi-json = "1.2"                          # レジストリ：キャレット互換（>=1.2.0, <2.0.0）
mylib = { path = "../mylib" }                 # ローカルのパス
other = { version = "=0.3.1", registry = "internal" }

[profile.debug]
overflow = "trap"       # trap（既定）| wrap

[profile.release]
opt = 2                 # 最適化の段階
overflow = "trap"
debug = false           # デバッグ情報

[comptime]
max_steps = 100000000   # コンパイル時評価の命令数の上限（§10.3）
max_memory = 536870912  # バイト
max_depth = 1024

[native]
link = ["m", "z"]       # リンクする C のライブラリ（-l）
search = ["/opt/lib"]   # ライブラリの検索パス（-L）
```

| 節・キー | 意味 |
|---|---|
| `package.name` | パッケージ名。依存側からは `use 名前.…` で参照する（`-` はそのまま名前の一部） |
| `package.std` | 使う標準ライブラリの層（§13.1、§12.2.1）。`core` は OS とヒープに依存しない層、`alloc` はヒープを使うが OS を使わない層 |
| `package.src` | ソースのディレクトリ（マニフェストのあるディレクトリからの相対パス）。別のパッケージのソースを別の出力向けにビルドするときに使う（例：`kura/apps/tsumugi` は `apps/tsumugi/src` を Kura 向けにビルドする） |
| `dependencies` | 依存関係（§12.3） |
| `profile.debug` / `profile.release` | `tsr build` / `tsr build --release` の設定 |
| `comptime` | コンパイル時評価の上限 |
| `native` | C のライブラリとのリンク |

#### 12.2.1 層の強制

`package.std` は、そのパッケージが使える標準ライブラリの層を決める（core ＜ alloc ＜ full。各層のモジュールは §13.1）。次の 3 つで強制する。

1. **依存**：パッケージは、自分より上の層のパッケージに依存できない（`std = "core"` のパッケージは `alloc`・`full` のパッケージに依存できない）。マニフェストを読むときに誤りにする。`std` に `core`・`alloc`・`full` 以外を書くのも誤りである。
2. **パッケージごとの検査**：`core`・`alloc` のパッケージ（ライブラリを含む）で、関数の本体が上の層の標準ライブラリの関数を直接呼ぶ（値として参照する）こと、関数のシグネチャと構造体・列挙型のフィールドが上の層の型を使うことを、型検査と借用検査の後で拒否する。`core` のパッケージでは E5010、`alloc` のパッケージでは E5012。ジェネリクスの型引数を通した呼出し（利用者の型のトレイト実装など）は、呼び出す側の層で決まるのでここでは見ない。
3. **実行ファイルの推移的な検査**：根のパッケージが `core`・`alloc` の実行ファイルは、単相化の後の呼出しを推移的に調べ、上の層の関数に届けば拒否する（§11.6c）。依存パッケージやトレイトの実装を通した呼出しも見つかる。

| 層 | 使えないもの |
|---|---|
| `core` | alloc 層と std 層：`Vec`・`String`・`Box`・`Rc`・`HashMap` など、書式化（`format`・書式付きの `panic` の書式化）、ヒープの確保（`std.sys.malloc` など）、出力・ファイル・時刻・スレッドなど |
| `alloc` | std 層：出力（`println` など）、`std.fs`・`std.process`・`std.env`・`std.time`・`std.thread`・`std.sync`・`std.task`・`std.sys`（ヒープの確保を除く）・`std.panic` |

- `core` のパッケージの `panic("…")`・`assert`・`unreachable`・`todo` は、`full` の実行ファイルに組み込まれるときも書式化を使わず、書式文字列をそのまま停止理由にする（§11.6c）。
- const・static の初期化式と comptime ブロックはコンパイル時に評価するので検査しない。
- `tsr test` はホストで動かすので検査しない（§11.6c）。

### 12.2a ベアメタル向けの出力（[target]）

```toml
[package]
std = "core"

[target]
kind = "kernel"                 # kernel | freestanding | uefi
linker-script = "kernel.ld"     # リンカスクリプト（LR-03）
asm = ["src/arch/entry.S"]      # 一緒にアセンブルするファイル
entry = "_start"                # 入口の記号
cflags = []                     # コード生成への追加の指定
ldflags = []
cf-protection = "full"          # Intel CET：none（既定）| branch | return | full
```
`cf-protection` は Intel CET（制御フロー保護）向けのコード生成を指定する（`kernel`・`freestanding` のみ）。
`branch` は間接分岐の行き先になりうる関数の入口などに `endbr64` を置き（IBT）、`return` はシャドースタックに対応した生成物とする。
`full` はその両方。LLVM のモジュールフラグ（`cf-protection-branch`・`cf-protection-return`）として IR に書き、生成物には
`.note.gnu.property` の IBT・SHSTK が付く。`asm` のファイルは `-fcf-protection` 付きでアセンブルされ（`__CET__` が定義される）、
入口の `endbr64` と `.note.gnu.property` はアセンブリ側で書く。リンカはすべての入力が持つ性質だけを出力に残すので、性質の注記のないオブジェクトが1つでもあれば出力にも付かない。リンカスクリプトで `.note.*` を捨てるときも `.note.gnu.property` は残し、PT_GNU_PROPERTY（`0x6474e553`）のプログラムヘッダに置く（読み込む側がこれを見て IBT を有効にする。例：`kura/libos/user.ld`）。
| kind | 出力 | 主な指定 |
|---|---|---|
| `kernel` | x86-64 ELF、位置独立（ブートローダが再配置する） | red zone なし、汎用レジスタのみ（SSE を使わない） |
| `freestanding` | x86-64 ELF、静的リンク | OS なしのユーザプログラム |
| `uefi` | PE/COFF の UEFI アプリ（`.efi`） | Microsoft x64 呼出し規約、red zone なし |

`freestanding` では `std` を `alloc` や `full` にしてもよい。その場合、標準ライブラリが使う C の記号（`malloc`・`free`、`tsr_write` などの入出力・時計・ファイル）は
プログラム側（依存するランタイムのパッケージ）が `@export extern "C" fn` で用意する（例：`kura/rt`）。`main` があれば、コンパイラは `main` を呼ぶ `tsr_main` を生成し、
ランタイムの入口（`entry`）がそれを呼ぶ。ヒープの禁止（E5010）は `std = "core"` のときだけ検査する。

`[target]` のあるパッケージの `tsr build` は常に LLVM でコード生成し（インラインアセンブリのため）、`clang` と `ld.lld`（UEFI では `lld-link`）でリンクする。未知のキーは誤りである。

## 12.3 依存関係とバージョン要件

| 書き方 | 意味 |
|---|---|
| `"1.2.3"`・`"^1.2.3"` | キャレット互換：`>=1.2.3, <2.0.0`。主バージョンが 0 なら `>=0.2.3, <0.3.0` |
| `"1.2"` | `>=1.2.0, <2.0.0` |
| `"=1.2.3"` | そのバージョンだけ |
| `"*"` | 任意のバージョン |
| `{ path = "…" }` | ファイルシステム上のパッケージ |

1. 解決は要件を満たす取り下げられていない最新のバージョンを選ぶ。ロックファイルに記録されたバージョンが要件を満たす限り、それを使い続ける。
2. `tsr add <名前>[@要件]` はマニフェストに依存を加える。`tsr update` はロックファイルを要件の範囲で更新する。
3. 依存関係のグラフに循環があってはならない。

## 12.4 ロックファイル（Tsurugi.lock）

**条項 12.4（N-S-04）**：ロックファイルは、依存パッケージごとに正確なバージョン・取得元・内容のハッシュ・署名者を記録する。ビルドは記録と一致する内容でのみ行う。

```toml
# このファイルは tsr が自動生成する。手で編集しないこと。
version = 1

[[package]]
name = "tsurugi-json"
version = "1.2.4"
source = "registry"
sha256 = "9f2c…"
signer = "4be1…"
dependencies = []
```
1. `sha256` はパッケージの内容（`Tsurugi.toml` と `src/` 以下の `.tsr` ファイルを、パスの順に「パスの長さ・パス・内容の長さ・内容」として連結したもの）の SHA-256 である。
2. 取得した内容のハッシュがロックファイル・レジストリの記録と異なれば、ビルドを中止する。
3. 署名者（公開鍵）がロックファイルの記録から変わっていれば、ビルドを中止する。新しい鍵を確認した上で `tsr update --accept-signer` を実行して受け入れる。
4. ロックファイルは内容が変わったときだけ書き直す。リポジトリに含めることを推奨する。

## 12.5 レジストリと署名

1. パッケージの公開（`tsr publish`）は、内容のハッシュ・パッケージ名・バージョンを連結したものに Ed25519 で署名し、レジストリの索引に記録する。
2. 公開済みのバージョンは上書きできない。問題のあるバージョンは `tsr yank <名前> <版>` で取り下げる（新たな解決では選ばれないが、ロックファイルで固定された利用者は引き続き取得できる）。
3. パッケージの最初の公開に使った鍵が、そのパッケージの所有者の鍵になる。異なる鍵での公開は拒否する。
4. 取得時は、索引の署名を公開鍵で検証し、内容のハッシュを照合する。どちらかが失敗すればビルドを中止する。
5. `tsr login` は署名用の鍵の組を作る（既にあれば再利用する）。

> **[v0.1 実装]** レジストリはローカルのディレクトリ（環境変数 `TSR_REGISTRY`、既定 `~/.tsurugi/registry`）で、索引は `index/<名前>.toml`、内容は `pkgs/<名前>/<版>/` に置く。秘密鍵は OS の鍵ストアではなく `~/.tsurugi/credentials/signing.key`（環境変数 `TSR_SIGNING_KEY` で別のファイルを指定できる）に保存する。ネットワーク越しのレジストリは将来の版で提供する。

## 12.6 ビルドの成果物

| コマンド | 成果物 | バックエンド |
|---|---|---|
| `tsr build` | `target/debug/<名前>` | Cranelift（高速なコンパイル） |
| `tsr build --release` | `target/release/<名前>` | LLVM（`clang -O2`） |
| `tsr build --static` | 静的リンクした実行ファイル | 同上 |

> **[v0.1 実装]** `--static` は、musl（`musl-gcc`。環境変数 `TSR_MUSL_GCC` で別のものを指定できる）があれば musl で静的リンクする（N-P-07。glibc の静的リンクの約 1/9 の大きさ）。マニフェストの `[native]` の `link` でシステムのライブラリをリンクするときは、それらが glibc 向けなので glibc で静的リンクする。環境変数 `TSR_LIBC=glibc` で常に glibc に、`TSR_LIBC=musl` で常に musl にする（musl がなければエラー）。

ライブラリのパッケージは、依存する側のビルドの中でソースからコンパイルする（コンパイル済みのライブラリの形式は定めない）。

## 12.7 edition（版）

**条項 12.7（N-Q-04）**：
1. edition は言語の非互換な変更をまとめる単位で、パッケージごとにマニフェストで指定する。
2. 同じ edition のコードは、後のコンパイラでも同じ意味でコンパイルできなければならない。
3. 異なる edition のパッケージを互いに依存させられる。edition の違いはパッケージの境界を越えて影響しない。
4. 最初の edition は `2031` である。

## 12.8 再現可能なビルド

同じソース・同じロックファイル・同じコンパイラからは、同じ成果物を生成することを目標とする（N-S-05）。コンパイル時評価は決定的であり（§10.2）、ビルドの日時やパスを成果物に埋め込まない。

1. コンパイラの内部で、成果物の内容がハッシュ表の反復順序などの実行ごとに変わる値に依存してはならない。
2. デバッグ情報に、ビルドしたディレクトリや一時ディレクトリの絶対パスを書いてはならない（現在のディレクトリは `.`、作業ディレクトリは `/tsr-build` と書く）。
3. 成果物に時刻を書いてはならない（PE/COFF のヘッダの時刻欄は 0 か内容のハッシュにする）。

> **[v1.0 実装]** Linux 向け（デバッグ・リリース、Cranelift・LLVM、glibc の動的リンク・glibc と musl の静的リンク）とベアメタル向け（Kura のカーネル・UEFI ローダ・サーバ）の成果物は、ディレクトリ・環境変数（`TZ`・`LANG`・`SOURCE_DATE_EPOCH`）・umask・時刻を変えてもビット単位で一致する。`cargo test --test suite reproducible` と `python3 scripts/check_repro.py`（リポジトリを深さの異なる2つのディレクトリへ写し、すべてのパッケージの debug・release をビルドして照合する。`--quick` で一部だけ）で確かめる。同じ C コンパイラ・リンカ・C ライブラリを使うことが前提で、`tsr` 自身のビルドの再現性は Rust のツールチェーンに従う（検査の対象外）。
