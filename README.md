# Tsurugi（剣）

C/C++ 並みの実行速度と、ガベージコレクタなしでのメモリ安全性を両立するプログラミング言語 Tsurugi の参照実装です。
要件定義書・基本設計書・詳細設計書（2026-11-07 版）に基づき、ロードマップの **フェーズ1（プロトタイプ）** の範囲を中心に、フェーズ2〜3 の一部（core/alloc、C FFI、LSP・フォーマッタ、高速バックエンド、パッケージ管理）まで実装しています。

```tsurugi
use std.fmt

@derive(Eq, Debug)
enum ParseError {
    Empty
    OutOfRange(u32)
    Invalid
}

impl From[std.str.ParseIntError] for ParseError {
    fn from(e: std.str.ParseIntError) -> ParseError { ParseError.Invalid }
}

pub fn parse_port(s: &str) -> Result[u16, ParseError] {
    if s.is_empty() { return Err(ParseError.Empty) }
    let n = s.parse[u32]()?
    if n > 65535 { return Err(ParseError.OutOfRange(n)) }
    Ok(n as u16)
}

@test
fn rejects_large_port() {
    assert(parse_port("70000") == Err(ParseError.OutOfRange(70000)))
}
```

## ビルドと使い方

必要なもの：Rust 1.80 以降、clang（LLVM 16 以降、リンカとしても使用）。

```bash
cargo build --release
```

```bash
./target/release/tsr new hello && cd hello && ../target/release/tsr run
```

| コマンド | 内容 |
|---|---|
| `tsr new <名前> [--lib]` / `tsr init` | プロジェクト雛形の作成 |
| `tsr build [--release]` / `tsr run` | ビルド・実行。既定（デバッグ）は Cranelift（Linux の x86_64・AArch64。ほかの対象は LLVM）、`--release` は LLVM -O2 |
| `tsr run --interp` | MIR インタプリタで実行し、未定義動作（範囲外・解放後使用・未初期化読み出し・二重解放）を検出 |
| `tsr check [--json]` | 型検査・借用検査のみ |
| `tsr test [filter]` / `tsr bench` | `@test` / `@bench` 関数を1件ずつ別プロセスで実行（パニックは abort のため） |
| `tsr fmt [--check]` | 公式スタイルで整形（コメントを保持） |
| `tsr lint` | 未使用変数・不要な mut・`# Safety` 節の欠落 |
| `tsr doc` | 公開項目のドキュメントを `target/doc/*.md` に出力 |
| `tsr audit` | unsafe の使用箇所と SAFETY コメントの有無、依存パッケージの検証状態 |
| `tsr bindgen <header.h>` | C ヘッダから extern 宣言を生成 |
| `tsr add` / `update` / `login` / `publish` / `yank` | 依存管理・署名付きレジストリ |
| `tsr explain E3002` | エラーコードの詳しい説明 |
| `tsr lsp` | 言語サーバー（診断・型表示・定義ジャンプ・整形） |

単一ファイルも直接扱えます：`tsr run examples/basics.tsr`。エラーメッセージは `TSR_LANG=ja` / `en` で切り替わります。

```
error[E3002]: `v` は共有借用されているため、可変借用できません
 --> r1.tsr:5:5
  |
4 |     let first = &v[0]
  |                  ---- ここで共有借用されています
5 |     v.push(10)
  |     ^^^^^^^^^^ 可変借用が発生しています
  |
  = 注記: 値をコピーして取り出す（例 `let first = v[0]`）か、共有借用を使い終えてから変更してください
```

## 構成

```
crates/
  tsr_diag      診断（構造化データ、Fluent 形式の日英カタログ、端末・JSON 出力）
  tsr_syntax    字句解析（改行規則）・再帰下降＋Pratt パーサー
  tsr_compiler  名前解決 → HIR → 型推論・トレイト解決・網羅性検査 → MIR → 借用検査（NLL）
                → drop 展開 → 単相化 → LLVM IR / Cranelift、MIR インタプリタ（comptime・UB 検出）
  tsr_fmt       フォーマッタ
  tsr_driver    tsr コマンド、マニフェスト・ロックファイル、レジストリ、LSP
library/std     標準ライブラリ（Tsurugi で記述、約8,000行）
runtime/        C ランタイム（OS とのやり取りのみ）
locales/        日英メッセージカタログ・エラー説明
tests/          適合テスト・借用検査の反例集・UI スナップショット・差分テスト
bench/          C との比較ベンチマーク
docs/spec/      言語仕様 v0.2（全15章＋付録。付録C・D は実装から自動生成）
kura/           Tsurugi で書いたマイクロカーネル Kura（カーネル・UEFI ブートローダ・サーバ・結合テスト・形式検証）
apps/fumi/      Tsurugi で書いたピュアP2Pメッセージアプリ Fumi の通信コア（約8,500行、ゲート G3 の題材）
apps/tsumugi/   Tsurugi で書いた P2P 分散 AI OS Tsumugi の OS 層（試作版、Linux 上で動く）
packages/       p2p-core（Fumi と Tsumugi の共通 P2P 基盤）、tsumugi-sdk（Tsumugi のアプリ用 SDK）
docs/tsumugi/   Tsumugi が Kura に求めるインターフェース
```

## アプリ：Tsumugi

[apps/tsumugi](apps/tsumugi/README.md) は、ピュア P2P で結ばれた PC 群の計算資源で LLM を動かし、チャットの指示だけでアプリを操作・改修・生成できる OS「Tsumugi」の OS 層です（要件定義書・基本設計書・詳細設計書 2026-11-29〜30 版）。
Kura のデスクトップ向け拡張ができるまでは Linux 上のプロセスとして動き、P2P 層は Fumi と共通の [packages/p2p-core](packages/p2p-core/README.md) を使います。
Tsumugi の開発で必要になった言語・標準ライブラリの機能と不具合の修正（アプリのマニフェスト属性 `@app`・`@permission`・`@operation` と `tsr manifest`、
`std.fs.read_dir`・`remove_dir_all`・`current_dir`、`std.process.Command`、浮動小数点の数学関数とビット変換、`Result.unwrap_err`、依存パッケージのネイティブライブラリのリンク、
定数の配列への添字、戻らない関数の呼出しの Cranelift でのコード生成）は本リポジトリで行いました。

## アプリ：Fumi

[apps/fumi](apps/fumi/README.md) は、Tsurugi の実用性を検証する題材（ゲート G3「1万行の実用プログラムが動作」）として開発しているメッセージアプリです。
libsodium・SQLCipher・msquic・OpenSSL を C FFI で使い、QUIC 上の E2E 暗号化（X3DH・二重ラチェット・Sender Keys）、DHT、中継、預かり配送、グループ、ファイル転送を実装しています。
開発中に見つかった言語・標準ライブラリの不具合と不足（部分的なムーブ、二段階借用、drop の漏れ、HashMap の無限ループ、`std.fs` の不足など）は本リポジトリで修正済みです。

コンパイラ本体は約23,500行（Rust）。

## OS：Kura

[kura/](kura/README.md) は、Tsurugi で書いたケイパビリティ型マイクロカーネル Kura と、その UEFI ブートローダ・ユーザ空間のサーバ群です。
QEMU（UEFI）上で起動し、結合テスト（詳細設計書 10.3 の T-01〜T-11）に合格します。Kura のために言語へ次を加えました（Kura 要件定義書 7章）。

| 機能 | 内容 | 要件 |
|---|---|---|
| `static` / `static mut` | 大域変数。`static mut` は unsafe（E5003）、`@align(N)`・`@section`・`@export` | LR-04 |
| `asm("命令", "制約", 入力…)` | インラインアセンブリ（LLVM の制約形式、unsafe のみ、E5005・E5006） | LR-03 |
| volatile・アトミック | `std.intrinsics` の組込み関数と `std.atomic`（`AtomicU64` など、メモリオーダリング指定） | LR-04 |
| `std = "core"` | ヒープ・OS を使う関数をコンパイル時に拒否（E5010）、`@panic_handler`（E5011）、C ランタイムなしの出力 | LR-01、LR-06、LR-07 |
| `[target]` | `kernel`（位置独立 ELF）・`freestanding`・`uefi`（PE/COFF）、リンカスクリプト・アセンブリファイルの指定 | LR-01、LR-03 |

仕様は §3.5a・§11.6a〜c・§12.2a・§13.8a に追記しています。

## テスト

```bash
cargo test --release
```

| スイート | 内容 |
|---|---|
| `tests/conformance` | 言語仕様の条項ごとの適合テスト（`// expect: ok` / `// expect: error E3002`） |
| `tests/borrowck-reject` | 拒否されるべきプログラム 58 件。1件でも通れば失敗 |
| `tests/ui` | 診断メッセージの日英スナップショット（更新は `TSR_BLESS=1`） |
| `tests/run` | 同じプログラムを **Cranelift・LLVM・MIR インタプリタ** で実行し出力を照合する差分テスト |
| tsr_diag | 日本語訳の欠落・未定義のメッセージ ID の検出 |

## 計測結果（Linux x86_64、4コア）

| 要件 | 目標 | 結果 |
|---|---|---|
| N-P-01 実行速度（C clang -O2 比） | 平均1.10倍以内 | `python3 bench/run.py`：幾何平均 1.02〜1.04（fib 1.12〜1.18、sieve 0.99〜1.14、nbody 0.86〜0.87、hashing 0.98〜1.15。実行ごとにばらつく）。fib は「再帰の和の速い版」（検査を溢れの印に変え、累積の末尾呼出しにした版。溢れたら検査のある版で実行し直す）で、fib(42) では C と同じ速さ（約 0.9 秒）。fib(35) は 0.03 秒と短く、起動の時間が比に入る。**達成** |
| N-P-02 検査のオーバーヘッド | 5%以内 | `bench/run.py` の check 列（検査あり / なし）：幾何平均 1.04（fib 1.04〜1.08、sieve 1.00〜1.10、nbody 0.97、hashing 1.07〜1.10。計測のばらつきの範囲を含む）。fib は再帰の和の速い版で約 2 倍から縮んだ |
| N-P-03 メモリ使用量 | C 比1.10倍以内 | 1.00 |
| N-P-04 起動時間 | 1ms 以内 | 0.78ms（プロセス起動込み） |
| N-P-05 フルビルド | 10万行を10秒以内 | 10.4万行の生成コードで `check` 2.3秒、デバッグビルド 2.4秒（単一スレッド） |
| N-P-07 バイナリサイズ | 静的リンク 300KB 以内 | `tsr build --release --static`（musl）：hello 107KB、ベンチマークの 4 本 107〜115KB（strip すれば hello 86KB）。動的リンク 43KB。glibc の静的リンク（`TSR_LIBC=glibc`）では約 980KB |

## 要件の実装状況

| 区分 | 状態 |
|---|---|
| 型システム L-T-01〜07 | 実装済み（静的型・推論、null なし、ADT と網羅性検査、単相化ジェネリクスとトレイト・関連型、不変既定、暗黙変換なし、comptime と `type_info`）。L-T-08 は 1.0 以降 |
| メモリ L-M-01〜09 | 実装済み（所有権・drop フラグ、NLL 借用検査、ライフタイム省略と非公開関数の推論、範囲検査、未初期化検出、オーバーフロー検出（既定 trap）、unsafe 境界、`Rc`・`Weak`、`Cell`・`RefCell` による内部可変性、スレッド間の共有所有 `Arc`）。L-M-09 のアロケータ差し替えも実装済み（`std.alloc` の `Allocator` トレイト・`Layout`・`System`・`Arena`・`Counting`、`@global_allocator` で標準ライブラリのヒープ確保をすべて差し替え） |
| 並行性 L-C-01〜05 | 一部実装（OS スレッド `std.thread`、自動トレイト `Send`・`Share` によるデータ競合の静的な排除、`Arc`・`Mutex`・`RwLock`・`Condvar`・チャネル（容量に上限のある `sync_channel` を含む）、局所変数を借用するスコープ付きスレッド `std.thread.scope`（入れ子可）、§7.12。`async fn`・`async { … }`・`.await` と `std.task` の `spawn`・`join`・`join_all`、取消し `CancelToken`、構造化並行性 `TaskGroup`、§7.13）。`async` の本体は状態機械に変換し（中断点をまたぐ局所変数はヒープ上のフレーム）、1つのスレッドで多数のタスクを切り替える `Executor`・`join_local`・`run_all` とスレッドを止めない `sleep`・`yield_now` を持つ。借用を引数に取る `async fn`（`std.task.Borrowed['a, R]`）、中断中の Future の drop（中断点で生きていた値も drop）、`Waker`（起こされるまで眠る `block_on`・`Executor`）にも対応 |
| エラー L-E-01〜05 | 実装済み（Result と `?`・From 変換、Result の無視はエラー、abort、`context`、パニックフック、`@track_caller`）。L-E-06 Supervisor はプロセス単位（`std.process.Supervisor`）とスレッド単位（`std.task.Supervisor`、OneForOne・OneForAll、§7.13.7）で実装済み |
| 構文・モジュール L-S-01〜06 | 実装済み（文脈自由・改行規則、ファイル＝モジュール、循環インポート禁止、C FFI 双方向・bindgen・構造体の値渡し（System V／AAPCS64／RISC-V LP64D／Windows x64）、マクロなし、edition 欄） |
| ツール T-01〜10 | T-01〜06・08・09 は実装済み（LLVM＋Cranelift、統合コマンド、署名・ロックファイル付きパッケージ管理、LSP、フォーマッタ、テスト）。T-07 は `tsr build --backend=llvm`（デバッグビルド）で DWARF（行情報・関数・引数・局所変数・型：構造体・列挙型・タプル・配列・スライス・参照）を出力し、gdb・lldb で変数を表示できる。Windows 向けは CodeView を出して PDB を作り、Visual Studio・WinDbg・winedbg で関数名（`main::area`）に止めて変数・列挙型・呼出し履歴を見られる（`TSR_DEBUGINFO=0` で外す。既定の Cranelift のデバッグビルドは変数の情報を持たない）。T-10 は MIR インタプリタの UB 検出のみ。T-09 のプロパティベーステスト（`@property`、`std.testing` の `Arbitrary`・反例の縮小・fork による隔離）とドキュメント内テスト（`///`・`//!` のコードブロック、`no_run`・`should_panic`・`ignore`・隠し行）、`@should_panic` も実装済み |
| 安全性 N-S-01〜06 | N-S-02（差分テスト・反例集）、N-S-03（`tsr audit`、std の unsafe 205 箇所すべてに SAFETY 根拠）、N-S-04（Ed25519 署名・SHA-256、上書き不可、署名者変更の拒否）は実装。N-S-01 は Lean 4 で形式証明した（`verify/lean/TsurugiCore.lean`：move・Box・drop を持つ所有権のコア計算体系で progress・preservation・健全性を証明し、型検査を通ったプログラムは use-after-move・use-after-free・二重解放・未初期化読みを起こさない。sorry なし、公理は Lean 標準の propext・Quot.sound だけ。`scripts/check_proofs.py`、CI の `proofs`。借用・トレイト・ジェネリクスはこの計算体系に含まない）。N-S-05 再現可能ビルドは検証済み（ディレクトリ・環境・時刻を変えても全パッケージの debug・release の成果物がビット単位で一致。`scripts/check_repro.py`・`cargo test --test suite reproducible`、CI で実行） |
| 品質 N-Q-01〜05 | Linux の x86_64・AArch64・RISC-V（`--target=aarch64`・`--target=riscv64`、[§15.3](docs/spec/15-implementation.md)。クロスコンパイルした実行ファイルは qemu-user で動かし、`tests/run` の全プログラムと Tsumugi の試験 96 件が x86_64 と同じ結果）、Windows の x86_64（`--target=windows`、§15.3.1。mingw-w64 と lld で PE を作り、ランタイムは Win32 版。wine で動かし、`tests/run` のうち OS に依らない 118 件が Linux と同じ結果）に対応。日英の診断と欠落検出、仕様書（[docs/spec/](docs/spec/README.md)、例は `scripts/check_spec_examples.py` で検査）を用意 |

### 設計書からの主な差異（v0.1 での判断）
- 構文木はロスレス CST ではなく AST。フォーマッタはトークン列（コメント含む）から整形する。
- 増分コンパイルは salsa のようなクエリ単位ではなく、ビルドの指紋と関数単位の機械語のキャッシュで行う（[§15.4.1](docs/spec/15-implementation.md)）。入力が同じならビルドを省き（Tsumugi で 3.5 秒 → 0.006 秒）、変更があれば構文解析からやり直す。そのうえで、Cranelift IR が前回と同じ関数は機械語を使い回し、残りは複数のスレッドで並列にコンパイルする（Tsumugi のデバッグビルドは 8.1 秒 → 3.4 秒。使い回しても成果物はビット単位で同じ）。LLVM（`--release`）は大きなプログラムの IR を分割して並列に最適化し、ThinLTO で関数をまたぐ最適化を保つ（[§15.4.2](docs/spec/15-implementation.md)。Tsumugi のリリースビルドは 34.2 秒 → 21.6 秒。分割の数は IR の大きさだけで決めるので、成果物は CPU の数によらない）。変わらなかった単位は最適化をやり直さない。借用検査も、本体以外の指紋と MIR が前回と同じ関数は省く。型検査と MIR の構築（drop の展開まで）も、本体以外の指紋と関数の文字列が前回と同じ関数は、保存した結果を読み込んで省く（位置は関数の先頭からの相対値で保存するので、前の関数を編集して行がずれても使い回せる。本体だけを変えたときの Tsumugi で 3.5 秒 → 1.6 秒）。注釈・空白の変更や自由関数の追加・シグネチャの変更も、参照する本体だけを作り直す（定義は DefId ではなく、関数を足してもずれない安定な番号で保存する。Tsumugi で約 7 秒 → 1.6 秒）。構文解析・名前解決は毎回行い、型・impl・メソッドのシグネチャを変えればすべてを作り直す。
- `@derive` はコンパイラが Tsurugi ソースを生成して通常の検査に通す方式。
- `as` は Rust と同じ意味（設計書のサンプル `n as u16` と両立させるため）。
- クロージャは外側の変数を捕捉できる（共有参照・可変参照・`move` による値、`Fn`/`FnMut`/`FnOnce`）。受け取る関数は単相化される。`dyn Trait` は vtable による動的ディスパッチで実装した。`dyn Fn`/`dyn FnMut`/`dyn FnOnce` も使え（vtable に呼出し口を置く）、`Box[dyn FnOnce() + Send]` のように自動トレイトを加えた `dyn` でスレッドへ仕事を送れる。上位トレイトへの変換（`Box[dyn Greeter]` → `Box[dyn Named]`）は、vtable に置いた上位トレイトの vtable へのポインタに付け替えて行う。`dyn Trait + 'a` で借用を持つ値もトレイトオブジェクトにできる（省略時は `&'a dyn` なら `'a`、`Box[dyn]` なら `'static`）。
- HashMap・HashSet は SwissTable ではなく開番地法・線形探索（ハッシュは SipHash-1-3）。VecDeque は環状バッファ、BTreeMap・BTreeSet は最小次数 6 の B 木（`range` は `RangeBounds` で範囲を受け取る）、BinaryHeap は2分ヒープ。HashMap・BTreeMap は `entry` API を持ち、Vec・VecDeque・HashMap・HashSet・BTreeMap・BTreeSet は `extract_if` を持ち、Vec は `drain`・`splice`・`dedup`・`resize`・`swap_remove`・`retain_mut` なども持つ。反復子は `collect`（`FromIterator`）・`sum`・`product`・`chain`・`rev`（`DoubleEndedIterator`）・`filter_map`・`flat_map`・`flatten`・`take_while`・`skip_while`・`peekable`・`min`・`max`・`reduce`・`partition`・`unzip`・`scan`・`try_fold`・`by_ref`・`copied`・`cloned`・`cycle`・`eq`・`cmp` などを持ち、スライスは `windows`・`chunks`（両端から反復できる）・`concat`・`join`・`sort_unstable`（作業領域を使わない内省ソート）・`fill`・`rotate_left`・`rotate_right`・`select_nth_unstable`・`binary_search_by`・`partition_point`・`split`・`chunks_exact`・`rchunks`・`chunks_mut`・`split_mut`・`chunk_by`・`split_inclusive`・`rchunks_exact`・`copy_from_slice`・`is_sorted` などを持ち、範囲の添字（`v[2..]`・`v[..=3]`）で可変な部分スライスも得られる。 配列は `std.array.from_fn`・`map`・`each_ref`・`each_mut`・`zip`・値での反復を持ち、スライスの `as_array`・`first_chunk` で配列として見られる。 Option・Result は `map_or`・`or_else`・`is_some_and`・`zip`・`get_or_insert_with`・`copied`・`cloned`・`flatten`・`transpose`・反復子などの組み合わせメソッドを持つ。 文字列の検索・分割は `&str`・`char`・クロージャをパターンに取り（`split`・`rsplit`・`splitn`・`split_once`・`split_whitespace`・`strip_prefix`・`trim_matches`・`matches` など）、`char` は ASCII の判定・変換を持つ。
- レジストリはローカルのディレクトリ（`TSR_REGISTRY`）。秘密鍵は OS の鍵ストアではなく `~/.tsurugi/credentials`。
- comptime では標準ライブラリ内の監査済み unsafe を実行可能とした（利用者コードの unsafe は不可）。

## ライセンス
MIT
