# Tsumugi（紡）— P2P 分散 AI OS（試作版）

Tsumugi は、ピュア P2P で結ばれた PC 群の計算資源で大規模言語モデルを動かし、チャットの指示だけでアプリの操作・改修・生成ができる OS です。
本ディレクトリは、Tsumugi 要件定義書・基本設計書・詳細設計書（2026-11-29〜30 版）に基づき、**カーネル上の OS 層（15 モジュール）を Tsurugi で実装した試作版**です。

- **Linux の上でユーザー空間のプロセスとして**動かすほか、同じソースのまま **Kura の上のサーバとしても動きます**（QEMU、[Kura の上の Tsumugi](../../kura/README.md)）。Kura 上のノードは Linux のノードと P2P でつながってアプリの発見・取得・配布・実行を行い、ビルドと AI 改修は Linux のノードに委譲します（アプリは Kura 用の ELF として受け取り、子プロセスとして動かす）。Tsumugi が Kura に求める機能は `src/core/kura.tsr` に 1 か所に集めています（[Kura に求めるインターフェース](../../docs/tsumugi/kura-interface.md)）。
- P2P 層は Fumi と共通の [`p2p-core`](../../packages/p2p-core/README.md)（Noise XX・UDP 上の信頼性付き転送・Kademlia DHT・NAT 越え・中継）を使います。
- 実装言語は Tsurugi（`src/` 約 7,100 行、`p2p-core`・`tsumugi-sdk` 約 4,000 行）。C のライブラリは libsodium だけを FFI で使い、`unsafe` は `p2p-core` の `crypto`・`platform` に閉じ込めています。

## ビルドと試験

必要なもの：Tsurugi コンパイラ（リポジトリのルートで `cargo build --release`）、clang、libsodium、git（Git との相互運用の試験のみ）。

```bash
sudo apt-get install -y libsodium-dev
```

```bash
cd apps/tsumugi && ../../target/release/tsr build
```

```bash
../../target/release/tsr test
```

```bash
python3 tests/e2e.py
```

| 試験 | 内容 |
|---|---|
| `tsr test`（32 件） | 各モジュールの単体試験と、雛形アプリを実際に `tsr` でビルドして操作する結合試験（`tests/pipeline_e2e.tsr`） |
| `p2p-core` の `tsr test`（40 件）と `tests/tls_interop.py`・`tests/http_interop.py`・`tests/websocket_interop.py`・`tests/h2_interop.py`・`tests/h3_interop.py` | BLAKE2s・HKDF・AES-GCM・SHA-384/512 の公式ベクタ、RSA・ECDSA P-256 の署名の検証、TLS 1.3 の OpenSSL との相互接続（ECDSA・RSA の中間 CA・Ed25519・IP アドレス・AES-128-GCM、名前の違い・信頼されない CA・期限切れの拒否）、HTTP/1.1 の Python との相互接続（chunked・転送・POST・1 MB・HEAD、https）、WebSocket の Python の websockets との相互接続（ws・wss、分割・ping・1 MB・閉じるやり取り）、HTTP/2 の Python の h2 との相互接続（1 MB の受信・500 KB の送信・転送・trailer・CONTINUATION・RST_STREAM、HTTP/1.1 への切り替え）、HTTP/3 の Python の aioquic との相互接続（1 MB の受信・500 KB の送信・転送・trailer・Retry・名前の違いの拒否）、TCP の折り返し、名前の解決、Noise XX の独立実装（Python）との一致、損失のある回線での再送、DHT の 300 台シミュレーション、3 台のノードでの接続・DHT・中継・穴あけ・生存確認 |
| `tests/fuzz.tsr`（`tsr test fuzz`） | 変異による試験：他ノード・ファイル・モデルの出力から来るデータを読む関数（JSON、トークナイザ、重みのチャンク、ステージの計算要求、モデルのマニフェストと配布、zlib、VCS のツリーとコミット、アプリのマニフェスト、スコア記録、ノード評価のスケジューラのメッセージ、アプリの公開情報、AI の出力の解析）に壊した入力を与え、パニックしないこと・上限を守ることを確かめる。反復回数は `P2P_FUZZ_ITERS`（既定 2,000）、種は `P2P_FUZZ_SEED`。GitHub Actions（リポジトリの `.github/workflows/ci.yml`）が変更のたびに p2p-core と Tsumugi の試験を実行する |
| `kura/tests/tsumugi/e2e.py` | QEMU の Kura の上のノードと Linux のノード：接続、AI シェル、発見・取得、ビルドの委譲によるインストール、Kura の上でのアプリの実行、AI 改修の委譲と反映、アプリの作成、同じディスクでの再起動（ノードの ID・アプリ・データが残る） |
| `tests/e2e.py` | 別々のプロセスの 2〜6 台：AI シェル（承認・計画・元に戻す・確認の質問・R2 の拒否）、AI 改修（自動修正→反映→切り戻し、中核の保護）、配布（公開→発見→取得→自分でビルド→レビュー→インストール→操作）、中核の確認コード、ピア情報、ノード評価（短いエポックの 6 台で、スコアの確定・行列積をごまかすノードの信頼係数の低下・再起動後の保持） |

## 使い方

```bash
tsumugi init --home ~/.tsumugi --consent
```

```bash
TSUMUGI_TSR=/path/to/tsr TSUMUGI_SDK=/path/to/tsurugi/packages tsumugi run --home ~/.tsumugi --port 47000 --peer 192.0.2.10:47000
```

ノード評価（`/rank`）：P2P に参加するノード（同意あり・ローカル限定でない）は、エポック（1 時間）ごとに存在を告知し、選ばれた対象に課題を出して計測し、
集計委員として合意に加わります。委員 4 人以上の署名がそろったスコア記録を受け取って保持し（`core/scores.cbor`）、`/rank` で自分と他のノードのスコア・順位帯・信頼係数を、
`/status` の `band=` で自分の順位帯を表示します。観測者・委員になれるのは参加から 7 日以上のノードです。
試験用に `TSUMUGI_RANK_EPOCH_MS`・`TSUMUGI_RANK_MIN_AGE_MS`・`TSUMUGI_RANK_EXCHANGE_MS`・`TSUMUGI_RANK_GIVE_UP_MS`・`TSUMUGI_RANK_ANSWER_MS`・`TSUMUGI_RANK_MEM_BYTES` で時間と申告するメモリ量を変えられます。

`/` で始まらない入力は AI シェルへの指示、`/` で始まる入力は手動操作です（AI が動かないときも使えます。CHAT-05）。`/help` で一覧を表示します。

```
/new kakeibo kakeibo 家計簿              雛形から家計簿アプリを作る（リポジトリ化・初回コミット・ビルド・インストール）
家計簿に昼食代 1200 円を記録して          AI シェル → 計画 → 規則による検査 → 実行
/edit kakeibo カテゴリ別の集計を足して    AI による改修 → 変更確認カード → /apply（反映）→ /rollback（切り戻し）
/apply で衝突したら → /resolve ai|main|change（AI の解消案・現在の版・この変更）、/mergediff で解消案の差分
/publish kakeibo public                  公開（DHT と接続中のピアに公開情報を知らせる）
/publish kakeibo peers 3fa2,9c01         指定したピアだけに公開（ノード ID の先頭。64 桁でも可）
/import ~/src/kakeibo kakeibo            Git（SHA-1 形式）のリポジトリを履歴ごと取り込んでビルド・インストール
/search 家計簿 → /install kakeibo → /approve-install
```

AI の実行先は、取り込んだローカル小型モデル（既定。`--model local`）、`--model tiny`（試験用の重み）、`--script <ファイル>`（台本：試験と動作確認用）、`--model none`（AI なし）から選びます。

### ローカル小型モデル（Qwen3 系）

Hugging Face の形式（`config.json`・`model.safetensors`（分割も可）・`tokenizer.json`）の Qwen3 と Qwen3-MoE を取り込み、Tsurugi 製の推論エンジンで動かします。取込みでは 4 ビット（32 個ごとのグループ量子化）に変換し、層ごとのチャンク・トークナイザのチャンク・ノードの鍵で署名したマニフェストを `{home}/models/` に置きます。ライセンスは MIT と Apache-2.0 だけを受け付けます（LLM-01）。

```bash
tsumugi model import ~/models/Qwen3-0.6B --license Apache-2.0 --home ~/.tsumugi
tsumugi model info --home ~/.tsumugi
tsumugi model generate "The capital of France is" --max 16 --home ~/.tsumugi
tsumugi model generate "日本の首都はどこですか？" --chat --home ~/.tsumugi
```

- 生成は貪欲法（同じ入力には同じ出力）。AI シェルでは Qwen3 の対話形式（考える過程は使わない）で動かし、指針・道具一覧など先頭が同じ部分の途中状態（KV キャッシュ）を使い回します
- プロンプトはまとめて計算します（重みを戻すのは 64 トークンに 1 回）。行列の計算は CPU の数だけのスレッドで行います（`TSUMUGI_THREADS` で変更。最後の区間は呼んだスレッドが計算します。Kura では policy の `threads` で作るワーカーを使い、コアの数まで）。`/model bench` で 1 スレッドと複数のスレッドの速さを比べられます
- 4 コアの Linux での目安（Qwen3-0.6B、4 ビット）：取込み 8 秒、メモリ約 0.4 GB、プロンプト 1 トークン約 0.1 秒、生成 1 トークン約 0.15 秒。AI シェルの 1 回の指示（約 500 トークン）は 1 分弱、2 回目以降は差分だけを計算します
- 0.6B は AI シェルの計画の形式（`CALL …`）に従えないことが多く、動作確認用です。設計書の候補（Qwen3.6-35B-A3B など）は同じ取込みと同じエンジンで動きますが、4 ビットでも約 20 GB のメモリが要ります
- 配布（LLM-06）：`/model fetch <ノード ID の先頭> [モデル ID]` で、つながっているノードのローカル小型モデルを取り寄せます。署名者が配布用の鍵（`{home}/core/model-keys` に 16 進で 1 行に 1 つ）でなければ、モデル ID を指定したときだけ受け入れます。チャンクは 512 KiB ずつ受け取り、ハッシュを確かめて保存します。配る側は、マニフェストにあるチャンクだけを渡します
- 照合試験：`tests/llm_check.py`（numpy の基準実装との照合、Hugging Face の tokenizers とのトークン化の照合、2 台のノードでの配布。`TSUMUGI_QWEN_DIR` に実際のモデルを指定すると、その生成も照合）

## 構成（基本設計書 2.2 のモジュールとの対応）

```
src/
  main.tsr            M14 UI シェル（端末版）：チャット、計画・承認・変更確認・インストール確認のカード、手動操作、中核の確認コード
  node.tsr            ノード：モジュールの結合、P2P の出来事の処理、RPC（配布・推論）、保存
  common/err.tsr      共通の型・エラーの分類（詳細設計書 2 章）
  common/json.tsr     JSON の読み取り（config.json・tokenizer.json）
  common/unicode.tsr  Unicode の文字の種類（文字・数字・空白。tools/gen_unicode.py で生成）
  core/   （中核）
    kura.tsr          M01 Kura に求める機能（資源提供の上限、中核だけの確認など）と Linux での代替
    peers.tsr         M03 ピア情報ストア（暗号化、直近 3 件、30/7/90 日、不正の記録、削除依頼）
    consensus.tsr     M03 スコア集計の合意（委員 7 台・4 署名、中央値、突き合わせ）
    perm.tsr          M04 マニフェストの検証、権限の差分、操作計画の検査規則 R1〜R7
    rank.tsr          M05 計測課題（Freivalds 法・メモリ課題）、観測者・委員の選出、スコア、減衰、公平な待ち行列、貢献の受領証
    sched.tsr         M05 ノード評価の定期処理（存在の告知・計測・委員の合意をエポックごとに回す状態機械）
    update.tsr        M15 鍵の階層（ルート・次のルート・用途別）、証明書と失効、A/B 面の更新、ネットワーク設定
  ai/
    engine.tsr        M06 推論エンジン（qwen3：GQA・RoPE・q/k の RMSNorm・SwiGLU・MoE、4 ビットのグループ量子化、bf16、スレッド、まとめた先読み）
    tokenizer.tsr     M06 バイト単位の BPE（Qwen の tokenizer.json、前処理の正規表現、特別なトークン）
    import.tsr        M08 Hugging Face の形式（safetensors・config.json）からの取込みと 4 ビットへの変換
    local.tsr         M06・M08 ローカル小型モデル（置き場所、読み込み、生成、KV キャッシュの使い回し、対話形式）
    share.tsr         M08 ローカル小型モデルの配布（マニフェストとチャンクの取り寄せ、信頼の確かめ）
    router.tsr        M07 経路の動的計画法、7 状態のセッション、切替と再計算、5% の秘密の検証と 3 台目の多数決、引き受け側
    model.tsr         M08 モデルマニフェスト、ライセンスと系統の検査、チャンク、層の保持の割り当て
  shell/
    ai.tsr            M09 AI シェル（入力の区画と無害化、計画の解析、承認、実行、暗号化した操作ログ、元に戻す）
    apps.tsr          M10 アプリ実行環境（サンドボックスのプロセス、呼出しごとの権限確認、異常終了の方針、操作 API の仲介コードの生成）
  vcs/
    object.tsr        M11 Git の SHA-256 オブジェクト（署名ヘッダー tsumugi-sig と Tsumugi- 追記行）
    repo.tsr          M11 参照・ツリー・コミット・ログ・差分・3 方向マージ・タグ・切り戻し（git fsck --strict に通る）
    diff.tsr / zlib.tsr  Myers 差分・diff3、zlib（無圧縮の書き出し、完全な展開器）
  dev/pipeline.tsr    M12 準備→生成→ビルド→テスト→静的解析→自動修正（3 回）→提示→反映→監視、雛形（GEN-06）
  dist/dist.tsr       M13 公開情報・保持者・評価の記録、索引と検索、取得と検証、安全性レビュー、通報の集計
tests/
  pipeline_e2e.tsr    雛形→ビルド→操作→元に戻す
  e2e.py              複数プロセスの結合試験
  llm_check.py        ローカル小型モデルの照合（基準実装・tokenizers・配布）
```

アプリの SDK は [`packages/tsumugi-sdk`](../../packages/tsumugi-sdk)。アプリはマニフェストと操作 API をソースに属性で書きます（Tsurugi 言語仕様 §3.1.2）：

```tsurugi
@app(name = "家計簿", version = "0.1.0", license = "MIT")
@permission(notify)
fn main() {
    if kakeibo.tsumugi_ops.serve() { return }
    …
}

@operation(desc = "支出を1件追加し、番号を返す", undo = remove_expense)
pub fn add_expense(date: String, amount: i64, category: String) -> Result[u64, String] { … }
```

`tsr build` が属性を検査して `manifest.cbor` を出力し、Tsumugi がそこから操作 API の仲介コード `src/tsumugi_ops.tsr` を生成します（GEN-05）。

## 要件の実装状況

| 区分 | 状態 |
|---|---|
| NET-01〜07 | 01（Ed25519、NodeId = 公開鍵の SHA-256）、02（Kademlia、k=20・α=3、/24 あたり 2 台、署名付き記録のみ）、03（過去の接続履歴・LAN 内の自動検出・招待コード・`--peer`）、04（仲介によるホールパンチングと一般ノードの中継）、05（Noise XX による相互認証と全通信の暗号化）、06（30 秒×3 回の生存確認）は実装。07 は LAN 内のピアだけでも動く |
| AI-01〜09 | 01（層単位のパイプライン並列）、02（遅延・負荷・スコアの経路コスト）、03（予備への切替と再計算、経路の組み直し、ローカルへの切替）、04（チャンクとハッシュ検証）、06（5% の秘密の検証、3 台目の多数決、不正の根拠）、08（ローカル限定モード）は実装と試験。05 は実装（Qwen3・Qwen3-MoE の取込み・変換、トークナイザ、AI シェルでの利用。Qwen3-0.6B で基準実装と一致を確認）。07 は実装（他ノードに頼まれたビルド・改修を、上限の CPU・メモリと低優先度で動かし、利用者の操作中は CPU をさらに 1/4 に絞る。Kura では帯域も。時間帯の判定）。テンソル並列（AI-01 の LAN 内）・09（複数モデルの使い分け）は未実装 |
| LLM-01〜06 | 01（MIT・Apache-2.0 以外は拒否）、03（大型／小型の区別）、05（qwen3 系：Qwen3 と Qwen3-MoE）、06（マニフェストの差し替え、ローカル小型モデルのノード間の配布）は実装。02・04 は選定基準のため実装対象外。大型モデルの層の P2P 配布は、層の保持の割り当てまで |
| CHAT-01〜07 | 01〜06 は実装（操作 API、計画の提示、要承認、暗号化した履歴と操作ログ、手動操作、元に戻す）。07（音声）は将来 |
| EDIT-01〜07 | 01〜06 は実装（ソース同梱、差分生成、作業ブランチとサンドボックスでのビルド・テスト・静的解析、変更確認カード、即時の切り戻し、中核の保護と開発者モード）。07（ホットリロード）は将来 |
| VCS-01〜08 | 01〜06 は実装（Git SHA-256 形式、署名、作成者種別・指示文・モデル、P2P の取得、フォーク元の参照）。07 は実装（反映の前に main が進んでいて衝突したら、AI が両方の意図を生かした解消案を作り、ビルド・テストを通るまで直す。利用者は `/resolve ai`（AI の解消案）・`main`（現在の版を優先）・`change`（この変更を優先）から選ぶ）。08 は実装（形式が Git の SHA-256 と同じため git でそのまま読める。SHA-1 形式の Git のリポジトリは `/import` で履歴ごと SHA-256 形式に書き直して取り込む） |
| GEN-01〜06 | 雛形（メモ・家計簿）からの生成、確認の質問（ASK）、権限の宣言、リポジトリ化と初回コミット、操作 API の自動付与は実装。**自由な要望からの設計・コード生成は、AI の出力形式（=== FILE）と自動修正の流れまでで、実際のモデルの品質には依存** |
| DIST-01〜08 | 01（非公開・全体・指定ピアのみ：`/publish <アプリ> peers <ID の先頭>,…`）、02〜06、08（1 ノード 1 票、通報多数の判定）は実装。07 はライセンスの表示まで |
| RANK-01〜12 | 計測課題・選出・スコア式・減衰・仮スコア・信頼係数・委員の合意・公平な待ち行列・受領証と残高を実装し、1,000 台のシミュレーションで確認。ノード間で計測と合意を定期的に回すスケジューラ（`core/sched.tsr`）も実装：エポックごとに存在の告知、観測者による課題（稼働・往復時間・行列積・メモリ）、委員への計測記録の送付、突き合わせ・計算・署名の交換、4 署名での確定と配布を行い、`/rank` と `/status` で順位帯を表示する（仮想ネットワークの 8〜12 台と、実プロセスの 6 台で確認）。公平な待ち行列を推論の要求の処理順に使うこと・受領証の集計への反映は未接続。12 は将来 |
| PEER-01〜06 | 実装（MAC は Linux のユーザー空間では実測できないため、記録の形式と期限の規則のみ） |
| 非機能 | 4.3 の署名とハッシュの検証、外部入力への耐性（変異による試験と上限。他ノードから受け取ったツリーの `.git`・`..` の拒否と入れ子の上限、重みの形の確認、計算要求のセッション数の上限、委譲ビルドの成果物の大きさの上限。通信路は p2p-core の README を参照）、プロンプトインジェクション対策（区画・無害化・規則）、A/B 更新は実装。サンドボックスは Linux 版では環境変数・作業ディレクトリ・ネットワーク名前空間（使える場合）・時間の上限による代替 |

## 設計からの詳細化・差異（実装時の判断）

1. **カーネル**：Kura のデスクトップ向け拡張がないため、Linux 上のユーザー空間で動かす。ケーパビリティは子プロセスに渡す環境変数・作業ディレクトリ・ネットワーク名前空間で、TPM は 0600 のマスター鍵ファイルとカウンターファイルで、中核だけが描画できる画面領域は端末での確認コードで代替する。
2. **マニフェストの属性**：Tsurugi にはモジュール宣言（`mod`）がないため、`@app`・`@permission` は入口の `main` に付ける。属性の検査と抽出は Tsurugi のコンパイラに追加した（`tsr manifest`）。
3. **操作 API の呼出し**：アプリは呼出しごとに別プロセスで起動し、引数を `TSUMUGI_ARGS`（CBOR）で渡し、結果を標準出力の 1 行で受け取る。
   呼出しは待たずに進める（`Runtime.start`・`poll`・`take`）：メインループは通信と他ノードの要求を処理し続けながら、終わった呼出しの結果を受け取る。
   別のアプリの呼出しは同時に動かし（最大 8）、同じアプリの呼出しはデータ領域を共有するため順に 1 つずつ動かす。OS が今は起動できないとき（Kura は子プロセスを 1 つずつ動かす）は順番待ちにする。
   AI シェルの計画は手順ごとに進める状態機械で（`Shell.advance`）、取り消し（/undo）も同じく待たない。入力は順に処理し、状態を見る命令（/status・/peers・/apps など）と
   手動の呼出し（/call）は実行中でもすぐ処理する。AI シェルへの指示や、アプリの入れ替えに関わる命令は、実行中の操作が終わるまで待たせる。
   ビルド（サンドボックスの `tsr build`・`tsr test`）と AI の文章の生成もノードを止めない：長い処理は `&mut dyn Pump` を受け取り、子プロセスの完了を待つ間と、
   推論の層・語ごとにノードへ処理を返す（`Node` が `Pump` を実装し、通信・DHT・他ノードの要求・入力を処理する）。長い処理の間は `/status` に `busy=` と処理名を出し、
   状態を見る命令はすぐ答え、それ以外の入力は「[wait] …の途中です」と知らせて終わってから順に実行する。他ノードからのビルド・AI 改修の依頼も同じく後に回す。
4. **待ち行列の最低枠**：最低枠と順位枠の 20:80 は、処理した計算量の比で保つ。
5. **DHT の記録**：本体のキー 99 に DHT のキーを入れて、別のキーへの流用を防ぐ。
6. **ノード間の往復時間**：経路のコストの d(a, b) は、互いの値を知らないため自ノードとの往復時間の平均で近似する。
7. **推論の要求**：他ノードの計算は、同じプロセスの中の、利用者のデータに触れない構造体（StageServer）で行う（Kura では専用のサンドボックス）。
8. **SDK の場所**：ビルド時にノードに同梱の SDK を `.sdk/` に置き、アプリの `Tsurugi.toml` はそこを参照する（リポジトリの内容は変えない）。
9. **ビルドと改修の委譲**：`tsr` と SDK が使えないノード（Kura の上など）は、ビルド（`D_BUILD`）と AI 改修（`D_EDIT`）を接続中のノードに頼む。リポジトリは一時的な ID で相手だけに見せ、相手が作ったコミットはハッシュと親子関係を確かめてから取り込み、差分と権限の増減は手元で計算する。ビルド結果は頼んだ先の申告として扱い、カードに頼んだ先を表示する。
10. **標準入力**：行がそろってから UTF-8 として読む（シリアルのように文字の途中で区切られて届いても壊れない）。
11. **Kura 用のビルド**：Kura の上のノード（`KURA_SPAWN=1`）に頼まれたビルドでは、通常のビルドと試験のあとで、同じソースを `kura_rt` をランタイムにした freestanding の ELF としてもビルドして渡す（`TSUMUGI_KURA` で Kura のパッケージの場所を指定。既定は SDK の隣の `kura/`）。
12. **外部通信**：アプリは `tsumugi_sdk.http`（get・post・request・get_http3、http と https。https では HTTP/2 も、`.http3()` で HTTP/3 も）、`tsumugi_sdk.websocket`（ws と wss）と `tsumugi_sdk.net`（UDP の request・send、TCP の tcp_request・tcp_connect、TLS 1.3 の tls_request・tls_connect。宛先は「名前:ポート」「IPv4:ポート」「[IPv6]:ポート」で、名前は DNS（A・AAAA）で引く）を使い、`@permission(net(host = "…"))` で宛先（名前・IPv4・IPv6）を宣言する。Kura では宣言した宛先を `KURA_NET` で渡し、親（Tsumugi のサーバ）がその宛先だけに送らせる。Linux では外部通信の権限がないアプリをネットワーク名前空間で切り離す（宛先までは制限しない）。
13. **TLS**：アプリの TLS は p2p-core の TLS 1.3 のクライアント（Tsurugi で記述）を使う。Tsumugi は net 権限のあるアプリに、信頼する CA の束（`TSUMUGI_TLS_CA`、なければ OS の束）のパスを渡す（Kura ではそのファイルだけが読める形で渡る）。
14. **ノード評価のスケジューラ**：候補の一覧は、各ノードがエポックごとに署名して送り、受け取った側が中継する存在の告知（参加時刻・申告するメモリ量）から作る。
   参加時刻は今のところ自己申告で（未来の時刻は拒否する）、DHT 上の最初の記録との照合は今後。観測者と委員はエポックの始まりの時点の候補から選び、計測の時刻はエポックの前半に散らす。
   委員どうしで同じ集計になるように、計算には前のエポックまでに確定した記録（対象の過去の値と、パーセンタイルの標本）だけを使い、時刻にはエポックの終わりを使う。
   信頼係数の元（合格数と総数）は集計記録に入れて次のエポックの委員が引き継ぐ。候補の見え方が委員の間で違うと、そのエポックは確定せず前の値を使い続ける（設計どおりの失敗時の動き）。
   計測の値は、稼働が応答の有無（1 か 0）、通信が 1000 ÷ 往復時間（ミリ秒）、速度が行列積の GFLOPS（往復時間を除く）、資源が確かめられた申告メモリ量（GiB）。
   対象は誰の課題にも答えるが、1 つの相手から 1 エポックに 16 個まで。貢献量（提供・利用の CU）は受領証の集計が未接続のため 0 として記録する。
