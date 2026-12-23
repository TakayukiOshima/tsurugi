# Fumi（文）— ピュアP2Pメッセージアプリ

Fumi は開発者が運用するサーバーを一切持たない、端末同士が直接通信するメッセージアプリです。
本ディレクトリは、Fumi 要件定義書・基本設計書・詳細設計書（2026-11-19〜23 版）に基づく実装で、
**通信コア（フェーズB）と、画面・監視プロセス・JSON-RPC・アップデート（フェーズC のうち OS に依らない部分と Linux 版）** を含みます。

- コアは Tsurugi（約 14,000 行、`src/`）。C のライブラリ（libsodium・SQLCipher・msquic・OpenSSL・libpng・TurboJPEG・libcurl）は FFI で使い、
  `unsafe` は `src/base/` の FFI ラッパーだけに閉じ込めています（`tsr audit`：99 箇所すべて `fumi.base`、すべてに SAFETY 根拠。N-S-06）。
- 画面は TypeScript + Preact（`ui/`）。Windows 版の WebView2 と、Linux 版のブラウザで同じものを使います。
- 別々のプロセス（＝別々の端末）の間で、E2E 暗号化メッセージ・グループ・ファイルが直接接続・中継・預かり配送のいずれでも届くこと、
  画面からの操作・監視プロセスによる再起動と更新の適用までを、複数プロセスの試験とブラウザの試験で確認しています。
- 開発は [Tsurugi のリポジトリ](https://github.com/TakayukiOshima/tsurugi)の `apps/fumi` で行い、その `main` に入った変更は
  [独立リポジトリ](https://github.com/TakayukiOshima/Fumi)へ自動で反映します（Tsurugi の `scripts/sync_fumi.py` と `fumi-sync` ワークフロー）。
  独立リポジトリで直接変えたファイルは、次の反映で上書きされます（`LICENSE` を除く）。

## 3つのプロセス（基本設計書 2章）

```
fumi guard ──起動・見張り（Supervisor）──▶ fumi run --headless（コア）◀──JSON-RPC──▶ fumi ui（画面の橋渡し）◀──HTTP/SSE──▶ ブラウザ（ui/dist）
     ▲                                          │  Unix ドメインソケット <home>/fumi.sock（Windows は名前付きパイプ）
     └────────── JSON-RPC（guard の役割：system.* と update.*）、通知・更新の適用
```

| プロセス | 役割 |
|---|---|
| コア `fumi run` | 通信・暗号・DB のすべて。画面・監視プロセスには JSON-RPC 2.0（13章）で機能を出す。パスフレーズで保護したプロファイルは、画面から `security.unlock` を受けるまで DB を開かない |
| 監視 `fumi guard` | コアの起動と再起動（10 分間に 5 回を超えて落ちたら諦めて通知）、新着の通知（Linux は `notify-send`）、自動起動（XDG autostart）、1日1回の GitHub Releases の確認と取得、承認された更新の適用 |
| 画面 `fumi ui` | 127.0.0.1 だけで待ち受ける HTTP サーバー。起動ごとの印（token）と Host ヘッダーを検査し、`POST /rpc`・`GET /events`（Server-Sent Events）・`POST /upload` で画面とコアをつなぐ。CSP は自分の生成元だけ |

## ビルド

必要なもの：Tsurugi コンパイラ（リポジトリのルートで `cargo build --release`）、clang、
libsodium（1.0.18 以降）、SQLCipher 4、OpenSSL 3、msquic 2.6 以降（`libmsquic.so.2`）、libpng、TurboJPEG、libcurl。

```bash
sudo apt-get install -y libsodium-dev libsqlcipher-dev libssl-dev libpng-dev libturbojpeg0-dev libcurl4-openssl-dev
```

msquic は Microsoft のパッケージリポジトリの `libmsquic`（Ubuntu 24.04 では 2.6.4 で確認）を使います。

```bash
cd apps/fumi && ../../target/release/tsr build
```

```bash
cd apps/fumi/ui && npm ci && npm run build
```

成果物は `target/debug/fumi`（`--release` で LLVM 最適化版）と `ui/dist/`（組み立て済みのものをリポジトリに含めています）です。

## 使い方

```bash
fumi --home ~/.fumi init --name alice          # ID の生成。24 語の復旧フレーズを表示
fumi --home ~/.fumi ui --open                  # 画面を開く（コアが動いていなければ監視プロセスを起こす）
fumi --home ~/.fumi guard                      # 監視プロセス（コアを起動する）。自動起動の項目もこれが作る
fumi --home ~/.fumi run --port 4433            # コアをコマンドライン版として動かす（標準入力からコマンド。/help）
fumi --home ~/.fumi rpc conversations.list     # API を1回呼ぶ（診断・スクリプト用）
fumi --home ~/.fumi2 init --name alice --restore   # 復旧フレーズから同じ ID を復元（連絡先一覧は連絡先から戻る）
```

コマンドライン版の主なコマンド：

| コマンド | 内容 |
|---|---|
| `/invite` → `/accept <code>` | 招待コード（`fumi:` ＋ Base32。QR は英数字モードのため大文字）で連絡先を追加 |
| `/msg <名前> <本文>`、`/reply`・`/edit`・`/delete`・`/read`・`/typing` | 1対1のメッセージ |
| `/safety <名前>`・`/verify <名前>` | 60 桁の安全番号の照合 |
| `/group create <名前> <m1,m2>`・`/group add|remove|leave|admin|rename`・`/gmsg`・`/gsend`・`/gedit`・`/gdelete` | グループ（メッセージ・ファイル・編集・取消し） |
| `/send <名前> <パス>`・`/getfile <id>`・`/files` | ファイル（最大 2GB、50MB 以上は承認制） |
| `/history`・`/search`・`/disappear <名前> <秒>` | 履歴・検索・消えるメッセージ |
| `/nearby on`・`/nearby add <名前>`・`/nearby accept <名前>` | 同じ LAN の近くの端末から追加（双方の承認） |
| `/backup export|import <パス> <パスフレーズ>`・`/newid confirm`・`/phrase` | 履歴のバックアップ・ID の作り直し・復旧フレーズ |
| `/status`・`/set <キー> <値>`・`/peer <ip:port>`・`/portmap`・`/netchange` | 接続状態・設定・DHT の初期接続先・ポート開放・再接続 |

## JSON-RPC API（詳細設計書 13章）

改行区切りの JSON-RPC 2.0。最初に `session.hello {role: "ui"|"guard"}` を送ります。バイナリ値（鍵・ID）は Base64url。
誤りは `error.code` に 14.2 のコード（JSON-RPC 標準の -32700〜-32602 も使う）、`error.data.message_id` に画面の表示文のキー（Fluent）。

| 種類 | メソッド |
|---|---|
| 会話・メッセージ | `conversations.list` `messages.page` `messages.send` `messages.edit` `messages.delete` `messages.markRead` `messages.search` `messages.typing` `messages.setDisappear` |
| ファイル | `files.offer` `files.accept` `files.cancel` `files.open`（実行形式は `confirm` が要る） `files.list` |
| 連絡先 | `contacts.list` `contacts.invite.create`（`qr_png`）`contacts.invite.accept` `contacts.safetyNumber`（`qr_png`）`contacts.setVerified` `contacts.block` `contacts.rename` `contacts.nearby` |
| グループ | `groups.create` `groups.add` `groups.remove` `groups.leave` `groups.setAdmin` `groups.rename` `groups.list` |
| 設定・安全 | `settings.get` `settings.set` `security.reauth` `security.showRecoveryPhrase`（60 秒・1回限りの再認証の印が要る）`security.setPassphrase` `security.unlock` `backup.export` `backup.import` `backup.contacts` `identity.recreate` `me.get` `status.get` |
| 監視プロセス | `system.ping` `system.status` `system.config` `system.pause` `system.shutdown` `update.status` `update.offer` `update.checked` `update.manifest` `update.approve` `update.applied` |

イベント（13.3）：`message.received` `message.status` `message.updated` `typing` `contact.keyChanged` `connection.status` `file.progress` `update.available`（と `update.approved`）。
監視プロセスへは通知に使うものだけを送り、「通知に本文を出す」がオフなら本文を除きます。

接続元の検査（13.1）：ソケットは所有者だけが読み書きでき（0600）、`SO_PEERCRED` で同じ利用者か、接続元の実行ファイルが Fumi と同じディレクトリかを確かめます。

## アップデート（要件 9.5、基本設計書 13.2）

リリースは `fumi-release.json`（版・重要度・パッケージごとの大きさと BLAKE2b-256）と、その Ed25519 署名 `fumi-release.json.sig` で配ります
（作り方は [packaging/README.md](packaging/README.md)）。

1. **検知**：監視プロセスが1日1回 GitHub Releases の最新版情報を取得してコアへ渡す（`User-Agent: fumi-update` のみ、Cookie なし。N-U-01）。
   連絡先と直接つながったときは制御フレーム VersionInfo で互いの最新のリリース情報を交換する
2. **取得**：GitHub（監視プロセス）、または新版を持つ連絡先から**直接接続のときだけ**ファイル転送の仕組みで取り寄せる（N-U-02）
3. **検証**：リリース用署名、パッケージの BLAKE2b-256、版が現在・適用済み・既知の版より新しいこと（巻き戻し防止、N-U-04）。監視プロセスも適用前に検証し直す
4. **承認**：画面に版・重要度・内容を出し、`update.approve` を待つ（N-U-05）
5. **適用**：Linux と MSIX でない Windows は実行ファイルを置き換え（古い版は `.old`）、新しい監視プロセスがコアを起動し直す。MSIX は署名を確かめて `PackageManager.AddPackageAsync`

設定 `update.github` をオフにすると GitHub へは問い合わせず、連絡先との交換だけで新版を知ります（N-U-06）。
鍵の交換は、古い鍵で署名した `next_key` を検証できたときだけ新しい鍵を信頼に加えます。

## 試験

```bash
../../target/release/tsr test         # 単体試験 55 件（暗号・CBOR・ラチェット・BIP39 公式ベクタ・JSON・QR・リリース署名・ログ・ファジング等）
python3 tests/e2e.py                  # 複数プロセスの結合試験
cd ui && npm test                     # 画面の試験（Playwright。実際のコア2つと fumi ui）
```

| e2e シナリオ | 内容 |
|---|---|
| `direct` | 招待、QUIC 直接接続、送受信、到達・既読、編集・取り消し、安全番号の一致、再起動後の継続、全文検索 |
| `relay_mailbox` | 直接つながらない 2 台を共通の連絡先が中継／オフラインの間に共通の連絡先が預かり、受信者が回収／DHT の待ち合わせ記録で新しいアドレスを発見 |
| `group` | 作成・送受信、連絡先でないメンバー同士の接続、追加、削除（削除後の新しいメッセージは読めない） |
| `group_files` | グループへのファイルの送信（連絡先でないメンバーからも）と内容の一致、グループのメッセージの編集・取り消し、他人のメッセージは編集できない |
| `responsive` | 1.9GB のファイルを送る準備（断片ハッシュ）の間も、受信と API が止まらない（準備中にメッセージが届き、`system.ping` の最悪の応答時間が 0.5 秒未満） |
| `files` | 自動受信、実行形式の警告、承認制の大きなファイル、強制終了からの再開、内容の一致 |
| `restore`・`recovery` | 復旧フレーズからの復元、連絡先が預かった連絡先一覧の回収、履歴の暗号化バックアップ、ID の作り直し |
| `lan`・`portmap` | mDNS の発見と近くの端末からの追加／UPnP-IGD・PCP・NAT-PMP（模擬ゲートウェイ） |
| `rpc` | 役割と認証、誤り応答、イベント、招待と QR（OpenCV で読取り）、会話・ページ送り・検索・既読・編集・入力中、安全番号、再認証、設定、グループ、ファイル、接続元の検査、`fumi rpc`、`system.shutdown` |
| `update` | GitHub（模擬サーバー）からの検知と取得、巻き戻し・改ざんの拒否、VersionInfo と連絡先からの P2P 取得、監視プロセスの通知、コアの強制終了からの再起動、承認と実行ファイルの置き換え |
| `passphrase` | パスフレーズの設定（DB の鍵の掛け替え）、鍵の掛かった起動と解除、変更・解除に再認証 |

画面の試験（`ui/tests/ui.test.cjs`）は、印のない要求の拒否と CSP、招待の作成と QR、受信・未読・既読・到達、入力中、ファイルの送受信（縮小画像）、
検索、安全番号、QR 画像からの招待の読取り、Esc での操作、グループ、復旧フレーズ（再認証）、設定と表示の言語を確かめます。

### ファジング（`src/proto/fuzz.tsr`、要件 N-S-07・詳細設計書 16.1）

相手・LAN・ゲートウェイ・GitHub から届くものを読むすべての関数、27 の対象に、正しい入力を壊したものを与え、
パニックせずに拒否する（または正しく読む）ことを確かめます。

| 区分 | 対象 |
|---|---|
| proto | 招待（CBOR・コードの文字列）、Hello、封筒、本文、制御フレーム、デバイス一覧、鍵の束 |
| session | グループの操作、送信鍵の配布・本文（受け手の送信鍵での復号まで）、ラチェットの本文（受け手のラチェットでの復号まで）、保存された状態 |
| net・LAN | DHT の要求・応答、mDNS のメッセージと告知の TXT |
| ゲートウェイ | PCP・NAT-PMP の応答、SSDP・UPnP の機器記述と SOAP の応答 |
| その他 | JSON（画面の API）、GitHub のリリース情報、署名を通った後のリリース情報の解析、ファイル名の無害化、復旧フレーズ、画像（PNG・JPEG・縮小） |

- CBOR を読む対象は、バイト列の変異に加えて、正しい入力を値の木に戻して壊します（構造を理解する入力生成、p2p-core の `fuzz.run_cbor`）。
  型の入れ替え・境界の値・欄の削除と複製・入れ子を深くするなど、型の形を保ったまま壊すので、最初の数バイトで弾かれずにデコーダの奥まで届きます
- 回数は `P2P_FUZZ_ITERS`（既定 2000）、秒数は `P2P_FUZZ_SECONDS`（対象ごと）、種は `P2P_FUZZ_SEED`。失敗すると対象・回数・入力（16 進）が表示され、同じ種で再現できます
- CI（`.github/workflows/fumi-fuzz.yml`）は、変更のたびに 5 分（対象ごと 11 秒）、毎日 8 時間（対象ごと 530 秒 × 種を変えた 2 本）回します
- 1 秒あたりの入力の数は、署名の検証を含む Hello・招待・リリース情報で 6,000〜9,000、それ以外は 1 万〜60 万です

```bash
P2P_FUZZ_SECONDS=60 P2P_FUZZ_SEED=7 ../../target/release/tsr test fuzz_
```

### NAT の実験室（`tests/natlab.py`）

Linux のネットワーク名前空間と iptables で家庭のルーターを模擬し、NAT の種類の組み合わせごとに、
alice から bob へのメッセージが届くか・経路・届くまでの時間を測ります（root と iproute2・iptables・conntrack が要る）。
公開アドレスの仲介役 carol が両方の連絡先です。各試行で alice と bob を起動し直し、NAT の対応表を消します。

```bash
sudo python3 tests/natlab.py --trials 5            # 既定の 6 通り
sudo python3 tests/natlab.py cone-cone --no-relay   # 中継なし（預かり配送だけ）
```

種類：`public`（公開アドレス）、`forward`（NAT＋待受けのポートの転送。UPnP 等で開放できたルーター）、
`cone`（Linux の MASQUERADE。宛先によらない対応付けとポートの保存。多くの家庭のルーター）、`symmetric`（`--random-fully`。宛先ごとにポートが変わる）。

測定の結果（各 5 回。秒は送信から届くまでの中央値。「→直接」は中継で届いた後に直接の接続へ移った回数）：

| alice-bob | 届いた | 経路 | 秒 | →直接 | 改修前（各 3 回） |
|---|---|---|---|---|---|
| public-cone | 5/5 | 中継 | 0.7 | 5 | 3/3 直接 0.8 秒 |
| forward-cone | 5/5 | 中継 | 0.7 | 5 | 3/3 直接 0.8 秒 |
| cone-cone | 5/5 | 中継 | 0.8 | 0 | 1/3（2 回は 60 秒以内に届かない） |
| cone-symmetric | 5/5 | 中継 | 0.9 | 0 | 1/3 |
| symmetric-symmetric | 5/5 | 中継 | 0.7 | 0 | 1/3 |
| forward-symmetric | 5/5 | 中継 | 0.8 | 5 | 3/3 直接 0.8 秒 |
| cone-cone（中継なし） | 3/3 | 預かり配送 | 30.5 | — | — |

分かったこと・直したこと：

- **両方が NAT の内側だと、穴あけは一度も成功しない**。msquic は外向きの接続に待受けの UDP ポートを共有させない
  （待受けのバインドはサーバー専用で、クライアント接続と共有できない）ため、仲介役が伝えるアドレスへ届く穴が開かない。
  そこで中継の依頼を穴あけと同時に（接続を始めて 2 秒後に）出し、中継でつながった相手へは 15 秒ごとに直接の接続を試し直して、
  つながれば直接に移る（片方が公開アドレス・ポートの転送なら直接になる）
- **中継役が自分を「到達できない」と誤って判断し、中継を断っていた**。到達性の確認を頼んだ相手がみな NAT の内側だと
  依頼自体が届かず、その時間切れを失敗と数えていた。確認役が「折り返しに失敗した」と答えたときだけ数えるようにした
- **受信者が接続中でも、預かったメッセージを次の接続まで渡さなかった**。預け先は、受信者が問い合わせた郵便受け ID を
  その接続の間だけ覚え、新しい預かりがあればすぐに渡す（問い合わせで知っている以上のことは知らない）

### 性能の測定（`tests/perf.py`、要件 9.2）

NAT の実験室と同じネットワーク名前空間に公開アドレスの 3 台（alice・bob・carol、互いに連絡先）を置き、リリース版で
N-P-01・03〜07 を測ります（N-P-02 の接続成立率は上の NAT の実験室）。各ホストの送信は `tc`（tbf）で 100Mbit/s に絞ります。

```
sudo python3 tests/perf.py --messages 100 --idle 1020 --file-mb 200 --json perf.json
```

| 要件 | 目標 | 測り方 | 結果 |
|---|---|---|---|
| N-P-01 到達時間 | 95% が 500ms 以内 | 100 通を 1 通ずつ送り、送信から相手の表示まで | 中央値 4.8ms、95% 5.9ms（100/100 通） |
| N-P-03 起動 | 2 秒以内 | 履歴のあるコアを起動してから API（`conversations.list`）が答えるまで | 0.3 秒 |
| N-P-04 メモリ | コア 40MB 以下（画面込み 150MB） | 受信待ちのコアの RSS の最大 | 20.4MB |
| N-P-05 CPU | 平均 1% 未満 | 17 分の受信待ちの CPU 時間 | 0.06% |
| N-P-06 通信量 | 1 日 50MB 以内 | 受信待ちの送受信を 1 分ごとに数え、起動直後の 1 分を除いた平均を 1 日に換算 | 8.2MB/日 |
| N-P-07 転送速度 | 回線の 80% 以上 | 200MB を承認してから受信し終えるまで | 94.1Mbit/s（94%） |

- 受信待ちの通信量は、接続を保つ間（25 秒ごとの QUIC の PING と DHT）が 1 分あたり 7〜11KB、
  10 分やり取りがなく接続を閉じた後（基本設計書 7.4）はほぼ 0 です。起動直後の 1 分は、預かりの回収・連絡先の控え・DHT の登録で約 150KB です
- 試験環境のカーネルに `netem` がないため、回線の遅延は加えていません（N-P-01 は同じ速さの回線での処理時間です）。
  実ネットワークでの測定はフェーズD の限定配布で行います
- 72 時間の長時間試験（詳細設計書 16 章）は `--idle 259200` で同じ手順を流します

> **IPv6 のない環境での試験**：msquic の Linux 版は常に IPv6 のデュアルスタックソケットを作るため、
> カーネルで IPv6 を無効にした CI コンテナ（`ipv6.disable=1`）では待ち受けられません。試験はその場合だけ、
> AF_INET6 のソケットを AF_INET に置き換える試験用の `tests/tools/v4shim.c` を `LD_PRELOAD` で読み込みます
> （`cc -shared -fPIC tests/tools/v4shim.c -o target/libv4shim.so -ldl`）。製品のコードには含みません。

## P2P 共通基盤（p2p-core）

Tsumugi 詳細設計書 3.1 の決定により、P2P の共通部分は独立パッケージ [p2p-core](../../packages/p2p-core/README.md) にまとめ、Fumi と Tsumugi が同じ版を使います。
現在 Fumi は、決定的 CBOR（`p2p_core.cbor`、旧 `fumi.proto.cbor`）と Kademlia の距離計算（`p2p_core.dht`）を使っています。
通信路を msquic から p2p-core の Noise・UDP 転送に移すかは、Fumi の設計書（基本設計書 8 章・詳細設計書 5〜7 章）の更新とあわせて決めます。

## 構成（詳細設計書 15.3 との対応）

```
src/
  main.tsr        起動（init / run / guard / ui / rpc / release）
  base/           基盤層（unsafe はここだけ）：crypto、db（SQLCipher）、quic（msquic）、cert、sys（epoll・netlink）、enc、
                  json、qr（QR 符号化・PNG）、ipc（Unix ドメインソケット）、http（libcurl）、image（縮小画像）、udp（mDNS・ポート開放・TCP）
  proto/          通信メッセージ（3章）、dns、fuzz。CBOR は p2p-core のものを使う
  session/        X3DH、二重ラチェット、Sender Keys、メンバー記録（GroupOp）、安全番号、BIP39、日ごとの導出値
  net/            peer（接続・Hello による認証・ストリーム）、dht（Kademlia）
  app/            node（イベントループ・接続方針）、messaging、mailbox、relay、groups、files、rendezvous、recovery、lan、portmap、
                  identity、contacts、store、cli、rpc（13章）、locked、update、guard、ui、release、log、platform
ui/               画面（src/：transport・i18n・app、locales/ja.ftl・en.ftl、tests/ui.test.cjs、dist/）
packaging/        MSIX のマニフェスト、winget、Linux のデスクトップ項目
tests/            e2e.py、tools/v4shim.c・fake_gateway.py
```

ネットワーク層（`net/`）は暗号文（Envelope のバイト列）と制御フレームだけを扱い、平文に触れません。

## 要件の実装状況

| 区分 | 状態 |
|---|---|
| メッセージ F-M-01〜07 | 実装（10,000 字、送信状態 6 種、既読の有効・無効、入力中、返信・編集・取り消し、消えるメッセージ、通番と重複排除、欠落の再送要求と再送） |
| グループ F-G-01〜06 | 実装（最大 50 人、管理者の署名付きメンバー記録の連なり、分岐の解消、送信鍵の作り直し、送信者が全員へ直接送る＋メンバー同士の補い合い。グループへのファイルの送信（申し出はグループの送信鍵、本体は各メンバーが送り主から直接受け取る。送り主は要求の時点のメンバーにだけ送る）、自分のメッセージの編集・取り消し） |
| ファイル F-F-01〜04 | 実装（1MiB 断片、マークル木、再開、50MB 以上は承認、名前の無害化、実行形式の警告と開く前の確認、縮小画像、Windows では Mark of the Web） |
| 履歴 F-H-01〜03 | 実装（SQLCipher、全文検索、Argon2id で守るバックアップの書出し・読込み） |
| ピア発見 F-D-01〜05 | 実装（Kademlia と待ち合わせキー、mDNS（ID を載せない）、招待のアドレス・手入力・既知ピア表） |
| 接続 F-N-01〜10 | 実装（QUIC＋証明書の紐付け、IPv4・IPv6 の直接接続、UPnP-IGD・PCP・NAT-PMP、穴あけの仲介、連絡先のための中継と上限・表示、電源・従量制による中継の制限） |
| 預かり配送 F-O-01〜05 | 実装 |
| ID・鍵 F-K-01〜07 | 実装（復旧フレーズからの導出と復元、ID の作り直しと連絡先への通知、デバイス鍵の分離）。F-K-02 の DB の鍵は Linux では 0600 の `dbkey.bin`、Windows では DPAPI で包んだ `dbkey.bin`。どちらも任意のパスフレーズ（Argon2id）と組み合わせられる。再認証は Windows Hello・パスフレーズ・（どちらもなければ）画面での確認 |
| 連絡先 F-C-01〜05 | 実装（招待と QR の表示・画像やカメラからの読取り、近くの端末からの追加、安全番号と QR、鍵の変化の警告、1 日の招待上限） |
| 画面 F-U-01〜05 | 実装（会話一覧・会話・連絡先・グループ設定・アプリ設定・招待、ライト／ダーク（OS に追従）、日本語・英語、キーボード操作と ARIA、接続状態の表示） |
| OS 連携 F-W-01〜06 | 実装（Windows 版は下の「Windows 版」）：通知（本文の表示の有無を設定可）、画面を閉じてもコアと監視プロセスが受信・預かり・中継を続ける、ログイン時の自動起動（既定オン）、ドラッグ＆ドロップと画像の貼付け、ファイアウォールの案内、netlink によるネットワーク変化の検出と再接続。タスクトレイ（Windows）。一時停止は API の `system.pause` |
| 更新 N-U-01〜07 | 実装（上記）。N-U-03 の MSIX のコード署名は Windows 版の監視プロセスが WinVerifyTrust で確かめる。N-U-07 の winget はマニフェストの雛形（`packaging/winget`） |
| 性能 N-P-01〜07 | 測定（`tests/perf.py` と `tests/natlab.py`、上の「性能の測定」）。仮想ネットワーク上ではすべて目標内 |
| エラー・ログ 14章 | 14.2 のエラーコードを API の応答に使う。ログは `<home>/logs/fumi.log`（10MB×5 世代、時刻・種類・コードだけ） |
| セキュリティ N-S | N-S-01〜03 は設計どおり、N-S-04 外部への通信はピアと GitHub の版確認（オフ可）だけ、N-S-05 暗号は libsodium のみ、N-S-06 `tsr audit`、N-S-07 変異試験（27 の対象、CI で毎回 5 分・毎日 8 時間。上の「ファジング」）。N-S-08 は フェーズD |

### Windows 版

**コア（`fumi.exe run`）・監視プロセス（`fumi.exe guard`、タスクトレイ・通知・自動起動）・画面（`fumi.exe ui`、WebView2）・`fumi.exe rpc` は Windows 向けに組み立てて動きます。**
Linux 上で mingw-w64 によりクロスコンパイルし、wine で Linux 版との相互接続（招待・QUIC の直接接続・E2E 暗号化メッセージ・到達確認・ファイル）を
e2e の `windows` シナリオで確かめています。OS ごとの層は条件付きコンパイル `@cfg(windows)`・`@cfg(unix)`（Tsurugi 言語仕様 §3.12）で切り替えます。

```bash
sudo apt-get install -y mingw-w64 cmake ninja-build autoconf automake libtool tcl wine64
tools/build-winlibs.sh                  # C のライブラリを winlibs/ に（msquic は NuGet の公式パッケージ、他はソースから静的ライブラリ）
$TSR build --target=windows             # target/x86_64-pc-windows-gnu/debug/fumi.exe（winlibs/bin の msquic.dll・WebView2Loader.dll を隣に置く）
python3 tests/e2e.py windows windows_update msix   # wine で Windows 版と Linux 版をつなぐ・Windows 版の更新・MSIX の署名
tools/make-msix.py --version 0.2.0 --out Fumi_0.2.0_x64.msix --publisher "CN=…" --sign-cert cert.pem --sign-key key.pem
```

| 部分 | Windows 版 | 状態 |
|---|---|---|
| イベントループ | msquic の実行コンテキストの待ち行列を I/O 完了ポートにし、他のソケット・パイプは待たずに確かめる | 実装 |
| プロセス間通信 | 名前付きパイプ（ACL は作成者と SYSTEM、リモートの接続は拒否、GetNamedPipeClientProcessId と QueryFullProcessImageNameW で接続元を確かめる） | 実装 |
| ソケット（mDNS・ポート開放・`fumi ui`） | Winsock（WSAPoll、ioctlsocket） | 実装（Windows での mDNS・ポート開放の動作は未確認） |
| 自分のアドレス | 外への経路で使うアドレス（UDP の connect と getsockname） | 実装 |
| パッケージの種類・Mark of the Web・ファイルを開く | `@cfg(windows)`（Zone.Identifier、エクスプローラー） | 実装 |
| 画面の窓 | `fumi.exe ui`：Win32 の窓に WebView2 を埋め込み、`fumi ui` と同じ橋渡し（127.0.0.1・起動ごとの印・CSP）の画面を開く。開発者ツール・既定の右クリックメニュー・状態バーは切る。WebView2 の実行環境がない・窓を作れないときは既定のブラウザで開く | 実装（wine では窓の作成と WebView2Loader の読込み、実行環境がないときのブラウザへの切替えと橋渡しを確かめた。実機の WebView2 での表示は未確認） |
| DB の鍵・再認証 | DPAPI（`dbkey.bin` を CryptProtectData で包む。古い形式は最初に読んだときに包み直す）、Windows Hello（WinRT の UserConsentVerifier を COM で呼ぶ。`security.reauth {windows_hello: true, hwnd?}`） | 実装（wine では DPAPI と「Hello が使えないときの代わりの確認」を確かめた。実機の Hello の確認画面は未確認） |
| 通知・トレイ・自動起動 | タスクトレイ（Shell_NotifyIconW。右クリックで「開く・一時停止／再開・終了」、ダブルクリックで開く）、通知はトレイのアイコンの吹出し（Windows 10 以降はトースト。押すと画面を開く）、自動起動は MSIX では StartupTask、MSIX でない配置では HKCU の Run キー | 実装（wine ではトレイのアイコンの追加・Run キーの登録・通知・一時停止と再開・終了を確かめた。実機のトーストの見た目とメニューの操作は未確認） |
| ネットワークの変化・中継の条件 | NotifyIpInterfaceChange とスリープからの復帰（PowerRegisterSuspendResumeNotification）を I/O 完了ポートで受け、Linux の netlink と同じく接続し直す。中継の条件（F-N-08）の電源は GetSystemPowerStatus、従量制は WinRT の NetworkInformation の接続の費用 | 実装（wine で知らせの経路・電源・従量制の判定を確かめた。実機での Wi-Fi の切替え・スリープからの復帰は未確認） |
| 更新の適用 | MSIX で入れたもの：WinVerifyTrust でコード署名を確かめ、コアを止めて PackageManager.AddPackageAsync（ForceApplicationShutdown）。止められた監視プロセスは RegisterApplicationRestart で起動し直す。MSIX でないもの：Linux と同じく実行ファイルを置き換える。パッケージの種類は `windows-x64-msix` と `windows-x64` | 実装（wine で MSIX でない配置の更新を一通り確かめ、MSIX は組み立て・署名・改ざんの検出を確かめた。実機での AddPackageAsync と WinVerifyTrust は未確認） |
| 標準入力のコマンド | — | Windows 版は `--headless` と同じ（操作は JSON-RPC） |

wine で試すときの注意（製品のコードには影響しない）：IPv6 のないカーネルでは wineserver にも `tests/tools/v4shim.c` を読み込ませる。
wine 9.0 は Windows のポート予約（`SIO_ACQUIRE_PORT_RESERVATION`）を持たないため、wine では待受けのポートを指定せず（0）に動かす。

## 設計からの詳細化・差異（実装時の判断）

1. **単一スレッドのイベントループ**：Tsurugi にスレッド・非同期がないため、msquic の「実行コンテキスト」API で msquic をアプリの epoll ループから駆動します。
   JSON-RPC の待受け・接続・netlink も同じ epoll に載せています。
2. **中継の転送単位**：中継ピアは QUIC パケットではなく、暗号化済みの Envelope を制御フレームで転送します（基本設計書 8.2 と同じ安全性）。
3. **穴あけ**：msquic のクライアント接続は待ち受けと別の UDP ポートを使い、待受けのバインドを共有できないため、両方が NAT の内側だと穴あけは成功しません（`tests/natlab.py` で測定）。中継の依頼を穴あけと同時に出し、中継でつながった後も直接の接続を試し直します。
4. **X3DH の識別鍵**：デバイス鍵（Ed25519）を X25519 に変換して使います。
5. **郵便受け ID**：受信者の ID 鍵を加えて向きを区別しています。
6. **グループの Add 記録**：追加するメンバーの鍵一式を入れ、連絡先でないメンバー同士が1対1セッションを張れるようにしています。
7. **HKDF**：libsodium 1.0.18 の HMAC から RFC 5869 どおりに組み立てています。
8. **Windows の受信の DSCP**：msquic の大域の設定 `QUIC_PARAM_GLOBAL_DATAPATH_DSCP_RECV_ENABLED` を有効にして、ECN を `IP_RECVTOS`・`IPV6_RECVTCLASS` で受け取ります（`IP_ECN`・`IPV6_ECN` を持たない古い Windows と wine でも待ち受けられる）。
9. **Windows の画面と中継**：設計では fumi-ui.exe が WebView2 の postMessage を名前付きパイプへ中継するとしていましたが、Linux 版と同じ橋渡し（127.0.0.1 の HTTP・起動ごとの印・Host の検査・CSP）を WebView2 に開かせ、画面のコードと中継を両 OS で 1 つにしました（`fumi.exe ui` が窓と橋渡しを 1 つのスレッドで動かす）。`WebViewTransport` は postMessage で中継する将来の形のために残しています。
10. **Windows の通知**：設計の ToastNotificationManager ではなく、タスクトレイのアイコンの吹出し（Shell_NotifyIconW の NIF_INFO）を使います。Windows 10 以降はトーストとして表示され、MSIX でない配置でもアプリ ID（AUMID）の登録が要りません。
11. **GitHub への問い合わせは監視プロセス**：13.2 の表では検知・取得はコアの担当ですが、HTTPS の待ち時間でコアのイベントループを止めないよう、
   取得は監視プロセスが行い、検証と記録はコアが行います（監視プロセスも適用前に検証し直します）。
12. **連絡先からの更新パッケージ**：ファイル転送（断片・マークル木・直接接続のみ）の仕組みで送り、会話には出しません。
13. **鍵の掛かったプロファイル**：DB の鍵の元は、Windows では DPAPI により利用者のログオンで、Linux では 0600 のファイルで守るので、通常は起動時に何も入力しません。パスフレーズを設定したプロファイルは、どちらの OS でもパスフレーズを画面から `security.unlock` で渡すまで DB を開きません（Windows Hello は起動時の解除ではなく、復旧フレーズの表示などの再認証に使います）。
14. **リリース用公開鍵**：`src/app/update.tsr` の `RELEASE_KEYS` は配布前に置き換える仮の値です（どの署名も通りません）。試験では `FUMI_UPDATE_TRUST` で鍵を加えます。
15. **重い処理は別のスレッド**：ファイルを送るときの断片ハッシュ（最大 2GB を読む）と縮小画像は別のスレッドで作り、イベントループは受信・中継・API を続けます。`files.offer` はファイル ID をすぐに返し、準備が終わると会話に加わります（`message.received`）。送信中の断片の証明に使う木は転送ごとに一度だけ作ります。Argon2id（パスフレーズ・バックアップ）は API の応答として待つ操作なので、その場で計算します。

## Tsurugi への還元

Fumi を書く中で見つかった言語・標準ライブラリの不足と不具合は、要件定義書 10 章の方針どおりアプリ側で回避せず、Tsurugi 側で修正しました。

- 構文：`extern "C" fn(…)` の関数ポインタ型
- 条件付きコンパイル：`@cfg(windows)` などで対象の OS ごとに項目を切り替える（言語仕様 §3.12、`std.target`。`tests/run/cfg_target`）
- マニフェスト：`[native.<OS>]` で対象の OS ごとにリンクするライブラリを足す（言語仕様 §12.2。Fumi の msquic は Linux と Windows で名前が違う）
- 名前解決：定数の配列への添字 `TABLE[i]` を型引数と取り違えていた（`tests/run/const_array_index`）
- 型検査：可変長引数（`...`）に渡した関数の名前が関数ポインタにならず、libcurl の書込み関数が渡らなかった（`tests/run/variadic_fn_pointer`）
- 借用検査：部分的なムーブ、フィールドへの代入後の再利用、複数ブロックにまたがる二段階借用、入れ物の drop が要素の借用を延ばさない
- drop：部分的にムーブされた値の残りのフィールドが解放されず漏れていた
- std：`std.process`（`Command`・`Child`・`Supervisor`、L-E-06 をプロセス単位で提供。`tests/run/process_supervisor`）、`str.replace`、
  HashMap の無限ループ、`std.fs`、`std.time.SystemTime`、`str.from_utf8`、`sort_by`、配列・タプル（4 要素まで）・Option の Clone/Eq/Ord/Hash/Copy ほか

Tsurugi はその後スレッド・async・値を捕捉するクロージャにも対応しました。Fumi はイベントループを単一スレッドのまま保ち、重い処理だけを `std.thread.spawn` で別のスレッドへ出して、`JoinHandle.is_finished` で終わりを拾います（ファイルの送信の準備）。
未解決のまま記録する課題：`String == &str` の比較、行頭の二項演算子（`&&` で始まる行）が書けない点、`関数名 as fn(…)` の明示的な変換（型注釈による変換はできる）。
