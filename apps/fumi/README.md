# Fumi（文）— ピュアP2Pメッセージアプリ（フェーズB：通信コア）

Fumi は開発者が運用するサーバーを一切持たない、端末同士が直接通信するメッセージアプリです。
本ディレクトリは、Fumi 要件定義書・基本設計書・詳細設計書（2026-11-19〜23 版）に基づき、
**Tsurugi で書いた通信コアとコマンドライン版**（ロードマップのフェーズB）を実装したものです。

- 実装言語は Tsurugi（約 8,500 行、`src/`）。C のライブラリ（libsodium・SQLCipher・msquic・OpenSSL）は FFI で使い、
  `unsafe` は `src/base/` の FFI ラッパーだけに閉じ込めています（`tsr audit`：64 箇所すべて `fumi.base`、すべてに SAFETY 根拠）。
- 別々のプロセス（＝別々の端末）の間で、QUIC 上の E2E 暗号化メッセージ・グループ・ファイルが、
  直接接続・中継ピア・預かり配送のいずれでも届くことを、複数プロセスの試験で確認しています。

## ビルド

必要なもの：Tsurugi コンパイラ（リポジトリのルートで `cargo build --release`）、clang、
libsodium（1.0.18 以降）、SQLCipher 4、OpenSSL 3（libcrypto）、msquic 2.6 以降（`libmsquic.so.2`）。

```bash
sudo apt-get install -y libsodium-dev libsqlcipher-dev libssl-dev
```

msquic は Microsoft のパッケージリポジトリの `libmsquic`（Ubuntu 24.04 では 2.6.4 で確認）を使います。

```bash
cd apps/fumi && ../../target/release/tsr build
```

成果物は `target/debug/fumi`（`--release` で LLVM 最適化版）です。

## 使い方

```bash
fumi --home ~/.fumi-alice init --name alice      # ID の生成。24 語の復旧フレーズを表示
fumi --home ~/.fumi-alice run --port 4433        # 待ち受けて、標準入力からコマンドを読む
fumi --home ~/.fumi-alice2 init --name alice --restore   # 復旧フレーズから同じ ID を復元
```

主なコマンド（`/help` で一覧）：

| コマンド | 内容 |
|---|---|
| `/invite` → `/accept <code>` | 招待コード（`fumi:` ＋ Base32）で連絡先を追加 |
| `/msg <名前> <本文>`、`/reply`・`/edit`・`/delete`・`/read`・`/typing` | 1対1のメッセージ |
| `/safety <名前>`・`/verify <名前>` | 60 桁の安全番号の照合 |
| `/group create <名前> <m1,m2>`・`/group add|remove|leave|admin|rename`・`/gmsg` | グループ |
| `/send <名前> <パス>`・`/getfile <id>`・`/files` | ファイル（最大 2GB、50MB 以上は承認制） |
| `/history`・`/search`・`/disappear <名前> <秒>` | 履歴・検索・消えるメッセージ |
| `/status`・`/set <キー> <値>`・`/peer <ip:port>` | 接続状態と中継量・設定・DHT の初期接続先 |

出力は `[msg]`・`[status]`・`[conn]` などの接頭辞付きの1行で、試験スクリプトや画面版から扱いやすくしています。

## 試験

```bash
../../target/release/tsr test                      # 単体試験 32 件（暗号・CBOR・ラチェット・BIP39 公式ベクタ・ファジング等）
python3 tests/e2e.py                               # 複数プロセスの結合試験
```

| e2e シナリオ | 内容 |
|---|---|
| `direct` | 招待、QUIC 直接接続、送受信、到達・既読、編集・取り消し、安全番号の一致、再起動後の継続、全文検索 |
| `relay_mailbox` | 直接つながらない 2 台を共通の連絡先が中継（中継量の記録を含む）／受信者も送信者もオフラインの間に共通の連絡先が預かり、受信者が回収、到達確認も預かり配送で返る／DHT の待ち合わせ記録で新しいアドレスを発見 |
| `group` | 作成・送受信、連絡先でないメンバー同士の接続、追加、削除（削除後の新しいメッセージは読めない） |
| `files` | 自動受信、実行形式の警告、55MB の承認制ファイル、受信中に強制終了→再起動後に受信済みの断片から再開、SHA-256 の一致 |
| `restore` | 復旧フレーズから同じ ID を復元 |

ファジング（N-S-07）は `tsr test fuzz` で、正しい符号化を変異させた入力をすべてのデコーダに与えます（`FUMI_FUZZ_ITERS=20000` で約 200 万回、CI では毎日回数を増やして実行する想定）。

> **IPv6 のない環境での試験**：msquic の Linux 版は常に IPv6 のデュアルスタックソケットを作るため、
> カーネルで IPv6 を無効にした CI コンテナ（`ipv6.disable=1`）では待ち受けられません。`tests/e2e.py` はその場合だけ、
> AF_INET6 のソケットを AF_INET に置き換える試験用の `tests/tools/v4shim.c` を `LD_PRELOAD` で読み込みます
> （`cc -shared -fPIC tests/tools/v4shim.c -o target/libv4shim.so -ldl`）。製品のコードには含みません。

## P2P 共通基盤（p2p-core）

Tsumugi 詳細設計書 3.1 の決定により、P2P の共通部分は独立パッケージ [p2p-core](../../packages/p2p-core/README.md) にまとめ、Fumi と Tsumugi が同じ版を使います。
現在 Fumi は、決定的 CBOR（`p2p_core.cbor`、旧 `fumi.proto.cbor`）と Kademlia の距離計算（`p2p_core.dht`）を使っています。
通信路を msquic から p2p-core の Noise・UDP 転送に移すかは、Fumi の設計書（基本設計書 8 章・詳細設計書 5〜7 章）の更新とあわせて決めます。

## 構成（詳細設計書 15.3 との対応）

```
src/
  main.tsr        コマンドライン版（フェーズB）。フェーズCで core/guard/ui の3プロセスに分ける
  base/           基盤層（unsafe はここだけ）：crypto（libsodium）、db（SQLCipher）、quic（msquic）、cert（OpenSSL）、sys（epoll 等）、enc
  proto/          通信メッセージ（3章）、fuzz（変異試験）。CBOR は p2p-core のものを使う
  session/        X3DH、二重ラチェット、Sender Keys、メンバー記録（GroupOp）、安全番号、BIP39、日ごとの導出値
  net/            peer（接続・Hello による認証・ストリーム）、dht（Kademlia）
  app/            node（イベントループ・接続方針）、messaging、mailbox、relay、groups、files、rendezvous、identity、contacts、store、cli
tests/            e2e.py、tools/v4shim.c
```

ネットワーク層（`net/`）は暗号文（Envelope のバイト列）と制御フレームだけを扱い、平文に触れません。

## 要件の実装状況（フェーズB）

| 区分 | 状態 |
|---|---|
| メッセージ F-M-01〜07 | 実装（10,000 字、送信状態 6 種、既読の有効・無効、入力中、返信・編集・取り消し、消えるメッセージ、通番と重複排除）。F-M-07 の欠落検出で ResendRequest を送るが、送信側の再送処理は未実装 |
| グループ F-G-01〜06 | 実装（最大 50 人、管理者の署名付きメンバー記録の連なり、分岐はハッシュの小さい方を正、メンバー変更・100 通／7 日での送信鍵の作り直し、送信者が全員へ直接送る＋メンバー同士の補い合い GroupSync） |
| ファイル F-F-01〜04 | 実装（1MiB 断片、マークル木、再開、50MB 以上は承認、名前の無害化、実行形式の警告、Windows では Mark of the Web）。縮小画像は未生成。中継経由の転送は行わず直接接続を待つ |
| 履歴 F-H-01〜03 | F-H-01（SQLCipher）・F-H-02（全文検索：FTS5 trigram、FTS5 のない SQLCipher では部分一致）は実装。F-H-03 バックアップの書出し・読込みは未実装 |
| ピア発見 F-D-01〜05 | F-D-01・02（Kademlia、待ち合わせキーと暗号化・署名付きの値）、F-D-04・05（招待のアドレス・手入力・既知ピア表）は実装。F-D-03 mDNS は未実装 |
| 接続 F-N-01〜10 | QUIC＋証明書の紐付けによるピア認証、直接接続、穴あけの仲介、中継（連絡先のためだけ・既定オン、2 Mbps・月間 5GB の上限、中継量と相手の表示）は実装。F-N-03 UPnP/PCP は未実装。F-N-02 は IPv4 のみ（IPv6 アドレスの公開は未実装） |
| 預かり配送 F-O-01〜05 | 実装（預け先候補の指名と同意、最大 3 台、7 日・100MB、郵便受け ID は宛先も分からない日ごとの値、共通の連絡先がいなければ再送を続ける） |
| ID・鍵 F-K-01〜07 | F-K-01・03・05〜07 は実装（復旧フレーズからの ID 鍵の導出、デバイス鍵の分離、デバイス一覧）。F-K-02 は Linux では所有者のみ読める dbkey.bin＋任意のパスフレーズ（Argon2id）で、DPAPI・Windows Hello はフェーズC。F-K-04 ID の作り直しは未実装 |
| 連絡先 F-C-01〜05 | F-C-01・03・04・05 と 1 日の招待上限は実装。F-C-02（LAN 内の近くの端末一覧）は未実装 |
| UI・Windows F-U・F-W、更新 N-U | フェーズC（WebView2 画面、JSON-RPC、トースト・トレイ・自動起動、MSIX と更新）。本フェーズでは未実装 |
| セキュリティ N-S | N-S-01〜03 は設計どおりの方式、N-S-04 テレメトリなし、N-S-05 暗号は libsodium のみ、N-S-06 `tsr audit` で確認、N-S-07 変異試験。N-S-08 は フェーズD |

## 設計からの詳細化・差異（実装時の判断）

1. **単一スレッドのイベントループ**：Tsurugi α版相当（スレッド・非同期なし）のため、msquic の「実行コンテキスト」API（`ExecutionCreate`/`ExecutionPoll`、プレビュー機能）で
   msquic をアプリの epoll ループから駆動します。詳細設計書 15.1 の「OS スレッド＋チャネル」の代わりで、コールバックはイベントを積むだけにして再入を避けています。
2. **中継の転送単位**：msquic には任意の経路上で QUIC 接続を張る API がないため、中継ピアは A–B 間の QUIC パケットではなく、
   セッション層で暗号化済みの Envelope を制御フレーム（RelayData）で転送します（基本設計書 8.2 の「暗号文をそのまま転送」と同じ安全性）。
3. **穴あけ**：仲介（PunchCoordinate）と同時接続の試行は実装しましたが、msquic のクライアント接続は待ち受けと別の UDP ポートを使うため、実際の NAT ではほとんど効きません。
   対称型 NAT と同じく中継で補います（詳細設計書 7.1 の判断と同じ方向）。
4. **X3DH の識別鍵**：デバイス鍵（Ed25519）を libsodium の変換関数で X25519 にして使います。初回メッセージは X3DH の見出し（一時鍵・事前鍵の番号）を相手から返信が届くまで付けます。
5. **郵便受け ID**：S は両方向で同じなので、受信者の ID 鍵を加えて向きを区別しています（`BLAKE2b(S, "fumi-mailbox-v1" || 日付 || 受信者の ID 鍵)`）。
6. **グループの Add 記録**：連絡先でないメンバー同士が1対1セッションを張れるよう、Add 記録に追加するメンバーの鍵一式（デバイス一覧・署名付き事前鍵・アドレス）を入れます。
7. **HKDF**：libsodium 1.0.18 には HKDF がないため、`crypto_auth_hmacsha256` から RFC 5869 どおりに組み立てています（公式ベクタで確認）。
8. **DB の鍵**：Linux では DPAPI の代わりに 0600 の `dbkey.bin`。Windows 版で DPAPI に置き換えます。

## Tsurugi への還元

Fumi を書く中で見つかった言語・標準ライブラリの不足と不具合は、要件定義書 10 章の方針どおりアプリ側で回避せず、Tsurugi 側で修正しました
（`tests/run/partial_moves`・`two_phase_format`・`hashmap_churn`、`tests/borrowck-reject/two_phase_arg_borrow` を追加）。

- 構文：`extern "C" fn(…)` の関数ポインタ型（仕様 11.5.3 にあるが解析できなかった）
- 借用検査：構造体・列挙子の別々のフィールドの部分的なムーブ、フィールドへの代入後の全体の再利用、`self.f(format("{}", self.x))` の二段階借用（複数ブロックにまたがる引数）、
  入れ物の drop が要素の借用を延ばさない（may_dangle 相当）
- drop：部分的にムーブされた値の残りのフィールドが解放されず漏れていた不具合
- std：HashMap の挿入が削除を繰り返すと無限ループになる不具合、`std.fs`（バイト列・ディレクトリ・位置指定の `File`）、
  `std.time.SystemTime`、`str.from_utf8`、`sort_by`（安定なマージソート）、配列・タプル・Option の Clone/Eq/Ord/Hash/Copy ほか

未解決のまま記録する課題：スレッド・非同期（L-C、フェーズ3）、値を捕捉するクロージャ、`String == &str` の比較、行頭の二項演算子（`&&` で始まる行）が書けない点。
