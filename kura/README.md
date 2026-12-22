# Kura（蔵）— Tsurugi で書いたケイパビリティ型マイクロカーネル

「Kura（Tsurugi実装版）要件定義書」「基本設計書」「詳細設計書」に基づく試作版（v0.1）です。
カーネル・ブートローダ・ユーザ空間のサーバ・結合テストのすべてを Tsurugi で書き、QEMU（UEFI / OVMF）上で起動して結合テストに合格します。

```
UEFI ─▶ boot（Tsurugi の UEFI アプリ：Ed25519 署名検証・KASLR・W^X のページテーブル）
        └▶ kernel（特権モード：ケイパビリティ・IPC・スケジューラ・メモリ管理・割込み転送）
             └▶ root task ─ policy.toml に従って配布・起動・監視・再起動
                  ├ audit（ハッシュ鎖の監査ログ・読出し）  ├ fs（読取専用 /srv/www・書込み領域 /tmp）  ├ net（待受権の管理）
                  ├ keys（鍵の代行処理・乱数）     ├ drv（再起動の試験用）    └ ktest（結合テスト）
```

## ビルドと実行

必要なもの：Rust（Tsurugi コンパイラのビルド）、clang・ld.lld・lld-link（LLVM 16 以降）、qemu-system-x86_64、OVMF、Python 3 と `cryptography`（署名）。Secure Boot の試験には `sbsign`（sbsigntool）と `virt-fw-vars`（pip の virt-firmware）。

```bash
cargo build --release
```

```bash
python3 kura/tools/kura.py run
```

```bash
python3 kura/tools/kura.py test
```

```bash
python3 kura/tools/kura.py test-unsigned
```

```bash
python3 kura/tools/kura.py verity
```

```bash
python3 kura/tools/kura.py secureboot
```

```bash
python3 kura/tools/kura.py esp
```

`build` は全パッケージをビルドし、initrd（サーバの ELF・policy.toml・/srv/www）を作り、カーネルと initrd のハッシュに開発用の鍵で
Ed25519 署名した `boot.sig` を付けて `kura/build/esp` に UEFI の起動ディスクを作ります（A 面 `\kura\a\` に置く）。開発用の鍵は初回に `kura/keys/` に作られ、
公開鍵はブートローダに埋め込まれます（鍵はリポジトリに入れません）。`swtpm` があれば QEMU に TPM 2.0（TIS）を付けます（状態は `kura/build/<構成>-tpm`。
`KURA_TPM` で別の場所、`KURA_TPM=0` で付けない）。
ディスクを持つ構成（`smoke`・`tsumugi`）は、`build/esp` の中身を GPT の起動ディスク（virtio-blk、`kura/build/<構成>-disk.img`）の区画 1（ESP、FAT32、64 MiB・128 MiB）に書いて、
そこから起動します。区画 2 が Kura の記録（`DISKS` の大きさ、`KURA_DISK_MIB` で変える）です。ほかの構成は QEMU の `fat:rw` で `build/esp` をそのまま見せます。

**TPM・A/B 面・計測ブート**（`python3 kura/tools/kura.py ab`）：

- ブートローダは UEFI の EFI_TCG2_PROTOCOL で TPM を使います。初めての起動で NV に単調増加カウンターと起動の状態（いつもの面・次回だけ試す面・試した回数）を作り、
  辞書攻撃対策の値（32 回で締め出し、10 秒ごとに 1 回分を忘れる）を設定します。
- 起動する面は起動の状態で決めます。試す面は回数を数えてから使い、3 回起動しても確認されなければ元の面に戻ります。選んだ面が使えなければ（ファイルがない・署名が違う・版が古い）もう一方を試します。
- 起動を許す最小の版は「カウンター − 基準 + 1」です（基準は最初に増やしたときの値）。それより古い版は、署名が正しくても拒否します（巻き戻しの防止）。
- 選んだ面のカーネルと initrd（policy.toml を含む）を PCR 9 に計測します。`ab` は PCR 9 の値がイメージから計算した値と一致することを確かめます。
- ユーザ空間では `kura_rt.tpm` が TPM のレジスタ（物理 0xFED40000 の 4 KiB。カーネルがデバイス Untyped として渡す）を使います。
  デバイスサーバがある構成では、コマンドを共有の領域に置いて頼みます。`tpm.set_trial(面)` で次回からその面を試させ、`tpm.confirm()` で起動の成功を記録します。
  記録すると、試していた面がいつもの面になり、カウンターがいま動いている版まで進みます。環境変数 `KURA_CONFIRM_BOOT=1` のサーバ（Tsumugi）は、初めて入力を待つときに記録します。
- `ab` は新しい TPM とディスクで 7 回起動し、次の 4 つを確かめます。
  - 更新（A 版 1 → B 版 2）とその確認
  - 古い版（A 版 1）の拒否と B 面での起動
  - 確認されない版 3 を 3 回試した後で B 面に戻ること
  - カウンターが版 2 のままであること

**UEFI Secure Boot**（`python3 kura/tools/kura.py secureboot`。`sbsigntool` と `virt-firmware`（pip）が必要）：

- `KURA_SECUREBOOT=1` を付けると、Secure Boot を有効にした OVMF（`OVMF_CODE_4M.secboot.fd`、SMM で変数を守る）で起動します。
  開発用の PK・KEK・db（RSA 2048 の自己署名証明書）を初回に `kura/keys/secureboot/` に作って OVMF の変数に登録し、ローダ（`BOOTX64.EFI`）を db の鍵で署名します（Authenticode、`sbsign`）。
- ファームウェアがローダの署名を検証し、ローダがカーネルと initrd の Ed25519 署名を検証するので、電源を入れてからの全体が署名で守られます。
- ローダは UEFI の変数 `SecureBoot`・`SetupMode` を読み、有効なら起動ログに出して `boot_flags` の `BOOT_SECURE` を立てます（`kura_rt.tpm.booted()` で読める）。
  ファームウェアは Secure Boot の設定を PCR 7 に計測します（UEFI の仕様）。ディスクの鍵はこの PCR 7 に結び付けてあり、Secure Boot の設定が変わると取り出せません。
- `secureboot` は 5 回起動して確かめます：署名したローダは起動して Kura が有効と知る、署名のない・db にない鍵で署名した・署名の後で 1 バイト書き換えたローダは
  ファームウェアが「Access Denied」で読み込まない、Secure Boot なしの起動では Kura が無効と知る。

**OS の更新を ESP に書く**（`python3 kura/tools/kura.py esp`）：

- kura_rt は起動ディスクの GPT（`rt/src/part.tsr`）から ESP を探し、FAT32（`rt/src/fat.tsr`、8.3 の名前、大文字・小文字を区別しない）として `/esp` に見せます（`rt/src/esp.tsr`）。
  書込みは新しいクラスタに中身を書いてから項目を書き換え、古いクラスタを最後に空きに戻すので、途中で止まっても古い中身か新しい中身のどちらかが残ります。FAT は 2 つとも書き、書いた後で flush します。
- ブートローダ（`/esp/EFI`）と、いま動いている面（`/esp/kura/<いまの面>`）には書けません。
- `/sys/kura/boot/state` は起動の状態（`slot`・`version`・`secure`・`trial`・`measured`・`esp`・`esp_free`）を読めるファイルで、`/sys/kura/boot/trial` に `a` か `b` を書くと次の起動からその面を試します（`tpm.set_trial`）。
- Tsumugi の `core.update.Slots` は Kura の上ではこれを使い、署名を確かめた更新（`KURAUPD1` の束：kernel.elf・initrd.img・boot.sig。boot.sig の版とハッシュが合うこと）を使っていない面に書いて試させます。
- `esp` は新しい TPM とディスクで 3 回起動します：A 面（版 1）の Kura が ESP の `stage` に置いた版 2（ダウンロードした更新を模す）を B 面に書いて読み直し、`stage` を消して B を試すよう頼む →
  ESP を書き直さずに起動すると、ブートローダが B 面（版 2）を試し、確認されて B がいつもの面になる → もう一度起動しても B 面。最後に Kura が書いた ESP を `fsck.fat -n` で確かめます。

単体テスト：各パッケージのディレクトリで `../target/release/tsr test`（例：`kura/kernel`、`kura/crypto`、`kura/abi`）。
形式検証：`python3 kura/verify/z3/check.py`、TLA+ は `kura/verify/README.md` を参照。

## 構成

| ディレクトリ | 内容 | 行数（Tsurugi） |
|---|---|---|
| `abi/` | syscall 番号・エラーコード・ラベル・BootInfo・initrd と署名の形式・ELF 読み取り・TPM 2.0 のコマンドと起動の状態の形（カーネル・ブートローダ・ユーザ空間で共有、LR-09） | 865 |
| `kernel/` | カーネル本体（標準ライブラリなし・ヒープなし）。`arch/entry.S` は入口と割込みスタブ | 3,428（うちテスト 250）＋ asm 769 |
| `boot/` | UEFI ブートローダ（A/B 面の選択、TPM のカウンターとの比較、計測ブート） | 812 |
| `crypto/` | SHA-256・SHA-512・HMAC・Ed25519 署名と検証（カーネルには入れない、SR-09） | 735 |
| `libos/` | ユーザ空間ランタイム（syscall・invocation・IPC バッファ・出力） | 455 |
| `root/` | root task（ポリシーの読込み・サーバの構築・監視・再起動） | 659 |
| `servers/` | audit・fs・net・keys・drv | 413 |
| `tests/ktest` | 結合テスト | 340 |
| `verify/` | Z3 の自動検証、TLA+ の仕様とモデル検査 | — |
| `tools/kura.py` | ビルド・イメージ作成・署名・QEMU 実行・テスト判定 | — |

カーネルの特権コードは約 3,200 行（目標 15,000 行以下）。unsafe は 82 箇所すべてに `// SAFETY:` の根拠があり（`tsr audit`）、
`arch/`・`mm/phys` などハードウェアとアセンブリの境界に閉じ込めています（LR-02）。

## 結合テストの結果（詳細設計書 10.3）

QEMU 8（TCG、KVM なし）・OVMF・`-cpu max`・512 MiB で 3 回連続して全件合格。

| ID | 内容 | 結果 |
|---|---|---|
| T-01 | 渡されていない CPtr への invocation | 合格（FailedLookup） |
| T-02 | Read 権のみの Endpoint へ Send | 合格（PermissionDenied、カーネルの監査リング → 監査サーバのハッシュ鎖に記録） |
| T-03 | 同じ Frame を RW と RX でマップ | 合格（2 回目 IllegalOperation。W+X の値は存在せず InvalidArgument） |
| T-04 | 子を持つ Untyped の revoke と再 retype | 合格（Delete は RevokeFirst、再 retype した Frame はすべて 0） |
| T-05 | ドライバの強制終了 | 合格（root task が 約 3 ms で再起動、通信再開まで 約 8〜13 ms。NR-01 の 1 秒以内） |
| T-06 | badge 443 で 80 番ポートを待受 | 合格（PermissionDenied、443 は可） |
| FR-27 | 監査ログの読出し | 合格（読出しの権のない badge は PermissionDenied で、その拒否も記録される。権があれば 8 件と直前の鎖が返り、boot id から鎖を計算し直すと合う） |
| SR-10 | 秘密の Frame | 合格（写して読み書きできる。Copy・Mint・物理アドレスの取得は IllegalOperation、IOSpace への登録・IPC バッファは InvalidCapability、RX の写像は IllegalOperation、2 MiB は作れない。消すと写像が外れ、同じ番地に別の Frame を写せる。消したときの 0 埋めはカーネルの単体試験） |
| T-07 | `../../etc` を含むパス | 合格（PermissionDenied。/srv/www/index.html は読める） |
| FR-24 | 書込み領域 /tmp | 合格（作る・ページをまたいで書く・穴は 0・読み直す・消すと FailedLookup。読むだけの権では作れず書けない（PermissionDenied）、/srv/www は書くために開けない（IllegalOperation）、/tmp の権で /srv/www へは出られない、1 ファイル 256 KiB を超えると NotEnoughMemory） |
| FR-07 | サーバ間の共有リング | 合格（policy の `kind = "ring"` で root が 2 MiB の Frame を ktest と fs に写す。要求 4 つを 1 回の `RING_ENTER` でまとめて処理し、200 KiB を 1 回の要求で /tmp に書いて読み戻す（IPC の経路で読んでも同じ）。DATA の外を指す buf は InvalidArgument、読むだけの badge のリングでの書込み・消す・作るは PermissionDenied、/srv/www のリングで /tmp は開けない、リングでない badge の `RING_ENTER` は IllegalOperation） |
| T-08 | 予算 1 ms / 周期 10 ms の無限ループ（高優先度） | 合格（他スレッドの起床の遅れは最大 約 1 ms） |
| T-09 | 署名されていない root task で起動 | 合格（ブートローダが REFUSED で停止、`test-unsigned`）。ローダ自身も、署名のない・登録していない鍵の・改ざんしたものはファームウェアが実行しない（`secureboot`） |
| T-10 | Call / ReplyRecv の往復 | 合格（20,000 往復が正しい。パッシブサーバへの予算の貸出しを通り、Call と ReplyRecv の両方の fastpath を通る（`SYS_DEBUG_LOCKSTAT` の 6・7 で数え、9 割以上を求める。いまは 20,000 往復すべて））。1 往復 約 5〜14 万サイクルは TCG のエミュレーションでの値で、PR-01（実機で 1,000 サイクル以下）の判定には使えない |
| T-11 | タイムアウト 10 ms の Recv | 合格（約 10.5 ms で Timeout） |
| KPTI | 起動時の自己検査 | 合格（root の VSpace のユーザ用の表に、カーネル本体と物理メモリの写像がなく、トランポリンだけがある） |
| IOMMU | IOSpace への Frame の登録 | 合格（登録できる。同じケイパビリティの二重登録は IllegalOperation、同じ IOVA は DeleteFirst、境界違反は Alignment、登録中は CPU 用に写せない、読取専用のケイパビリティで RW は PermissionDenied、消すと外れて同じ IOVA に登録し直せる） |
| IOMMU-DOM | デバイスごとのドメイン | 合格（既定の IOSpace からデバイスの IOSpace を作れる。デバイスの IOSpace からは作れない（IllegalOperation）。同じ IOVA に、そのデバイスのドメインと既定のドメインへ別々に登録できる。同じデバイスの IOSpace は同じドメイン。Frame を消すとどのドメインからも外れる） |
| T-12 | io_uring を使う nginx | 合格（`kura.py nginx`：公式の nginx 1.27.5 を `-static` でビルドして Linux 互換レイヤで動かす。マスタとワーカの 2 プロセス（fork・socketpair のチャネル・eventfd・epoll・sendfile）が起動し、GET・HEAD・404・keep-alive 300 回・4 本同時に 100 回ずつ・新しい接続 50 回・1 MiB を 8 回がすべて正しく、SIGQUIT でワーカ・マスタの順に終了コード 0 で止まる。TCG の QEMU で keep-alive 約 55 req/s、4 本同時 約 75 req/s、新しい接続 約 35 ms、1 MiB の転送 約 4 MB/s。nginx はイベントに epoll を使うので、io_uring は `lxtest uring`・`uring2` で確かめている） |
| T-13 | 64 コア・2 NUMA ノード | 合格（`KURA_SMP=64 KURA_NUMA=2`。全 64 コアでスレッドが動く、他のコアで動くスレッドと並行に自分の仕事が進む、他のコアで動いているスレッドの停止・再開・移動、コアをまたぐ Call/ReplyRecv、別のコアが読んでいるページを unmap するとすぐにページフォールト（TLB shootdown））。`kura.py test` は既定で 4 コア・2 NUMA ノード |
| T-14 | カーネルのロックを取らない syscall | 合格（他の 3 コアで時刻の syscall を呼び続けるスレッドと同時に、このコアでも呼ぶ。すべて fast path を通り、100 ms で約 2.2〜2.7 万回の呼出しの間にロックを取ったのは約 200 回（タイマ・スケジューラの分）。fast path を止めて比べると、同じ条件で約 3,600 回・ロックの取得 3,775 回（うち待たされた 2,980 回）で、呼出しの数は約 6 倍。TCG のエミュレーションでの値） |
| T-16 | 複数のコアで同時に IPC・Notification | 合格（3 つのコアでそれぞれ同じコアのサーバへの Call/ReplyRecv を、コア 1・2 の間で Notification の受け渡しを同時に続ける。誤りなく進み、100 ms でカーネルのロックを取った約 8,400 回のうち排他は 1 回、ロックを待ったのは数回（細かいロックで待ったのは約 400 回）。すべてを排他で取る（以前のビッグカーネルロックと同じ）ようにして比べると、往復は約 2,800 回から約 780 回に減り、ほぼすべての取得がロックを待った（TCG での値）
| T-15 | 止めたスレッドの文脈をすべて読み書きする（Linux のシグナル） | 合格（汎用レジスタ・rip・rflags・rsp・FPU の内容を読み、書いたものが読み直せる。動いているスレッドへは断り、カーネルの番地の rip・rsp、TF・IOPL などのフラグ、MXCSR の予約ビットは書かせない） |

カーネルの単体テスト（ホスト上）：アドレス解決・retype・Copy/Mint/Revoke/Delete・Call/Reply・タイムアウト・スケジューラと予算・Notification など 10 件が合格。

## 要件の実装状況

○ 実装済み、△ 一部、× 未実装。

| 要件 | 状態 | 内容 |
|---|---|---|
| FR-01 | ○ | UEFI から起動し、署名検証済みの root task に全ケイパビリティを渡す。TPM 2.0 で計測ブート（PCR 9）と A/B 面の切り替え。ディスクの鍵は PCR 7 と署名した PCR 9 の承認に結び付けて封印（PolicyAuthorize）。UEFI Secure Boot でファームウェアがローダの署名（Authenticode、db の鍵）を検証し、ローダは Secure Boot の状態を Kura に伝える（`secureboot`） |
| FR-02 | ○ | アドレス空間・スレッドの生成・破棄・一時停止。生成には Untyped が必要 |
| FR-03 | ○ | 256 段の優先度付きプリエンプティブ、コアごとの実行キュー（ビットマップで定数時間）。スレッドは `TCB.SetAffinity` で決めたコアで動き、動いている最中にも移せる |
| FR-04 | ○ | SchedContext の予算と周期（スポラディックサーバ、補充エントリ 8 個） |
| FR-05 | ○ | 4 KiB / 2 MiB ページ、ページテーブル操作、Frame の受け渡しによる共有メモリ、ページフォールトの fault_handler への転送 |
| FR-06 | ○ | カーネルは起動後に動的確保をしない（オブジェクトはすべて Untyped から retype）。言語側で `std = "core"` によりヒープを禁止 |
| FR-07 | ○ | 同期 Call/Reply、非同期 Notification、サーバ間の共有リング（`libos/src/ring.tsr`。policy の caps の `kind = "ring"` で root が 2 MiB の Frame を両方に写し、io_uring に似た要求・完了の 2 本のリングとデータ領域（約 1.9 MiB）を置く。要求をまとめて置いて `kura_abi.RING_ENTER` を 1 回 Call する。ファイルサーバは FS_OPEN・FS_READ・FS_WRITE・FS_STAT・FS_CLOSE・FS_UNLINK をリングで受け、IPC バッファ（928 バイト）を通らずに大きなデータを運ぶ） |
| FR-08 | ○ | 割込み → Notification の転送（IRQControl / IRQHandler、MSI 用ベクタ 0x30〜0xEF）。デバイスサーバ（`apps/devd`）が virtio-net の MSI-X をこれで受ける |
| FR-09 | ○ | TSC デッドライン（なければワンショット）の APIC タイマ、ティックレス、タイムアウト付き IPC |
| FR-10 | ○ | ACPI の MADT から AP を見つけて INIT-SIPI-SIPI で起動（最大 64 コア）。カーネルは読み書きロックで守る：オブジェクトの管理（呼出し）とケイパビリティの受け渡しは排他、IPC・Notification・割込み・スケジューリングは共有で、共有の間は Endpoint・Notification・Reply ごとのロックとコアごとの実行キューのロックで守る（`kernel/src/arch/smp.tsr`）。時刻・コンソール・統計の syscall はロックを取らない fast path で処理する（コンソールは専用のスピンロック）。IPI（ベクタ 0xF0）で他のコアに再スケジュールを促し、TLB の shootdown と、他のコアで動いているスレッドの停止・移動を行う。SRAT からコアとメモリの NUMA ノードを読み、BootInfo の Untyped と各コアにノード番号を書く。コアごとに SchedControl を root に渡す。root はポリシーの `core` のコアでサーバを動かし、サーバのメモリ（`memory_mib`・`spawn_mib`）をそのコアの NUMA ノードから先に切り出す（足りなければほかのノードから）。kura_rt のスレッドは最初のスレッドと同じノードのコアから、子プロセスは親と同じコアに置く（`kura.py test` で drv をノード 1 のコア 3 に置いて確かめる）。負荷を見た配置もある：カーネルはコアごとにアイドルの時間（今続いているアイドルも含む）と実行可能なスレッドの数を数え、ロックを取らない統計の syscall で読める（`STAT_CORE_IDLE`・`STAT_CORE_RUNNABLE`）。`kura_libos.load` は 2 回読んだ差から各コアの使用率を求め、混んだコア（使用率 75% 以上で待っているスレッドがある）から空いたコア（25% 以下で待っているスレッドがない）への移し先を、同じ NUMA ノードを先に選ぶ。root は policy に `balance = true` を書いたサーバを 100 ms ごとに見直し、混んだコアにいれば 1 つずつ移す（移した後は 300 ms 測ってから次を決める）。kura_rt は std.thread のワーカーを、作るときは同じノードのいちばん空いたコアに置き、待っていたワーカーに仕事を渡すときにそのコアをほかのスレッドが使い続けていれば空いたコアへ移す（`kura.py balance`：同じコアに置いた 3 つの計算し続けるサーバが、同じノードのコア 0、埋まればノード 1 へ移って 3 つのコアに分かれ、balance なしと比べて計算量の合計が 2.4 倍） |
| FR-11 | ○ | シリアルコンソール、カーネルのパニック・例外時のレジスタ出力、デバッグ用 syscall（無効化可） |
| FR-21 | △ | ELF のロード、フォールトの検知と再起動 |
| FR-22 | △ | virtio-net・virtio-blk・NVMe のドライバ（ユーザ空間。デバイスサーバ `apps/devd`、または `devices = true` のサーバの中）。NVMe は virtio-blk がないときに使う（`KURA_DISK_IF=nvme` で QEMU のディスクを NVMe にする） |
| FR-23 | ○ | TCP/IP スタックはアプリのサーバの中（kura_rt）：IPv4・IPv6（近隣探索・SLAAC・DAD・RDNSS・DHCPv4・DHCPv6）、UDP、TCP（NewReno・SACK・窓のスケール・タイムスタンプ・遅延 ACK・ペーシング）、IP の断片化と再構成、DNS。デバイスサーバはフレームの出し入れ、net サーバは待受権の管理 |
| FR-24 | ○ | 改ざん検知付きの読取専用ルート FS（署名済み initrd の /srv/www）と、メモリ上の書込み領域（tmpfs の /tmp）。どちらもファイルサーバ（`servers/fs`）が公開し、ディレクトリと権限は Endpoint の badge で渡す（下位 12 ビットがディレクトリ番号：1 = /srv/www、2 = /tmp。ビット 12 が読取、ビット 13 が書込）。/tmp はフラットな名前空間で、開くときのフラグ（`FS_O_CREATE`・`FS_O_TRUNC`・`FS_O_WRITE`）・`FS_WRITE`（途中の穴は 0）・`FS_UNLINK` があり、作る・書く・消すには書込権が要る（ない badge は PermissionDenied で監査に記録）。容量はサーバのメモリの 256 KiB（4 KiB のページ 64 個、ファイル 16 個、1 ファイル 256 KiB まで、超えると NotEnoughMemory）。/srv/www は書くために開けない（IllegalOperation）。/tmp の中身はファイルサーバの再起動・電源断で消える（残すデータは kura_rt の暗号化ストア、FR-19 相当） |
| FR-25 | △ | Linux 互換レイヤ：Linux の静的な ELF（x86-64、glibc の `gcc -static` で確認）を子プロセスとして動かす。Linux の ABI にしたスレッドの syscall をカーネルがフォールトとして親に送り、親（`kura/rt/src/linux.tsr`）が約 90 個の syscall を代わりに行う（ファイル・ディレクトリ・brk・mmap・TLS・時刻・乱数・ソケット・poll・epoll など）。pthread も動く：clone（CLONE_VM \| CLONE_THREAD）でスレッドごとに TCB・SchedContext・Reply を作ってコアに割り振り、futex（WAIT/WAKE・BITSET・REQUEUE、期限つき）は親が待ち行列を持つ。CLONE_CHILD_CLEARTID・set_tid_address・gettid もあり、終わったスレッドの欄は使い直す（1 プロセス 256 スレッドまで。区画と CSpace の欄が足りなければその前に EAGAIN）。シグナルも届く：rt_sigaction・rt_sigprocmask・kill・tgkill・sigaltstack・rt_sigsuspend・alarm・setitimer。syscall の区切りでスレッドを止め、文脈をすべて読んで（カーネルの `L_TCB_READ_CONTEXT`）Linux と同じ形の rt_sigframe を積み、rt_sigreturn で戻す。syscall をせずに計算し続けているスレッドへも、親が poll のたびにスレッドを止めて届ける（setitimer・pthread_kill・SIGTERM・SIGKILL。止めたときに送りかけていた syscall のフォールトは、カーネルの Suspend が syscall 命令の位置に戻すので、handler から戻るとやり直す）。待っている syscall は EINTR か SA_RESTART でやり直し、フォールトは handler があれば SIGSEGV・SIGILL・SIGFPE になる（pthread_cancel・abort・siglongjmp も動く）。子プロセスも起こせる：clone(CLONE_VM \| CLONE_VFORK)・vfork の子は execve まで親の空間で動くスレッドとして扱い（fd の表・シグナルの扱いは自分の写し）、execve で別の区画に新しい Linux のプロセスを起こす（posix_spawn・system・popen の形）。子は親と同じサンドボックスを受け継ぎ、パイプ（pipe・pipe2）はプロセスをまたいで使え、wait4・kill・FD_CLOEXEC もある。ふつうのプロセスの execve は、新しいプロセスが終わるのを待って同じ終了コードで終わる（区画が空いていなければ自分の区画を譲る）。fork もある：空いている区画に子を作り、親が写した Frame（ELF のページ、スタック・ヒープ・mmap の 2 MiB ブロック）はコピーオンライトで分け合う（親の書ける写像を読むだけに写し直し、子には同じ Frame を読むだけで写す。書込みのページフォールトで、書いたプロセスの区画に Frame を作って中身を写し、書けるように写す。組に 1 つしか残っていなければ写さずに書けるようにする。親が代わりに書く read などの結果も先に写す。execve で区画を譲るときは、分け合っている子孫にそれぞれの区画へ写させてから譲る）。呼んだスレッドの文脈を rax = 0 にして子を起こす（fd の表・シグナルの扱い・mask・CLONE_CHILD_SETTID/CLEARTID を受け継ぐ）。fork のあとの execve・waitpid も動く。mprotect はページごとの権限を持つ：brk・mmap・スタックの 2 MiB の Frame は、一部の権限を変えるときに 4 KiB のエントリで写し直し（カーネルの `MAP_SPLIT`・`Frame.Protect`）、R・RW・RX・PROT_NONE にする（W^X。見張りのページ、JIT の RW→RX、読むだけのページ、munmap した範囲は触れると SIGSEGV（SEGV_ACCERR）。親が syscall で書く先も確かめて EFAULT。fork の子も同じ権限で、書けるページはコピーオンライト）。ELF のページも mprotect で変わる。開いたファイルは RAM のファイルシステムを直接読み書きし（開くときに写さない）、ほかの fd・プロセスからすぐ見える（O_TRUNC・O_CREAT もすぐ。記録は close・fsync・終了のとき）。開いたまま消された・上書きされたファイルは中身を持ち続け、名前を変えたファイルは新しい名前で読み書きする。動的リンクのプログラムも動く：PT_INTERP の ld.so をライブラリの領域に読み込んで始め、ld.so が mmap で写す共有ライブラリ（libc.so.6 など、dlopen も）は 4 KiB のページごとに権限（R・RW・RX、PROT_NONE、mprotect で変わる、W^X）を持つ。/lib・/lib64・/usr/lib は読むだけで開ける（kura.py は ld.so・libc.so.6・libm.so.6 を rootfs に置く）。io_uring もある：io_uring_setup がリングと SQE をゲストの無名の写像に取り（FEAT_SINGLE_MMAP）、io_uring_enter で SQE を受け取って、ふだんの syscall の処理で行う（NOP・READ・WRITE・READV・WRITEV・FSYNC・OPENAT・CLOSE・SEND・RECV・ACCEPT・CONNECT・POLL_ADD・POLL_REMOVE・TIMEOUT・TIMEOUT_REMOVE・ASYNC_CANCEL、IOSQE_IO_LINK・HARDLINK）。待つ操作は親が poll のたびに試し直し、完了は非同期に CQ に入る。GETEVENTS・EXT_ARG の期限・CQ があふれたときの取り置きもある。io_uring_register は固定バッファ（REGISTER_BUFFERS、READ_FIXED・WRITE_FIXED は範囲を確かめる）・固定ファイル（REGISTER_FILES・FILES_UPDATE、IOSQE_FIXED_FILE）・その解除・PROBE を受ける。SQPOLL は親の poll ループが SQ を見て受け取り、sq_thread_idle だけ新しい SQE がなければ NEED_WAKEUP を立て、ENTER_SQ_WAKEUP で起きる（カーネルのスレッドは作らない）。nginx（T-12）のために socketpair（パイプの組で作る）・sendmsg・recvmsg（制御データなし）・eventfd・eventfd2（EFD_SEMAPHORE）・sched_getaffinity・prctl・FIOASYNC もあり、fork の子はソケットを受け継ぎ（最後に閉じたプロセスが親のソケットを閉じる）、閉じた fd は epoll の集合から外れる。環境変数 `KURA_LX_TRACE=1` で syscall を 1 つずつ記録できる |
| FR-26 | ○ | RDRAND による乱数（鍵管理サーバ）。時刻は起動時に CMOS RTC から読み、SNTP（RFC 4330）で合わせる（kura_rt。サーバは `KURA_NTP` か DHCPv4・DHCPv6 で受け取ったもの、起動時と 1024 秒ごと。補正は子プロセスが引き継ぐ） |
| FR-27 | ○ | 監査ログの収集・保持・読出し・書出し・検証。監査サーバ（`servers/audit`）は記録（番号・起動からの時刻・送り元・種別・引数 2 つ）をハッシュ鎖でつなぎ（鎖の始まりは起動ごとの乱数の boot id から決める）、直近の 1,023 件を保持する。読み出し（`AUDIT_READ`）は badge に読出しの権（`AUDIT_BADGE_READ`）のある者だけができ（policy の `audit_read = true`、または caps の badge）、権のない読み出しは PermissionDenied として記録する。読む側（`kura_rt.audit`）は鎖を計算し直して確かめ、合わなければ IntegrityError にする。`/sys/kura/audit/log` で今保持している記録を行の形式で読め、`kura_rt.audit.export` は新しい記録だけを永続ストア（暗号化された記録の区画）のファイルに書き足す。書き出したファイルは `kura_rt.audit.verify_text` で起動ごとに鎖を確かめられ、書き換え・削除・差し替えた行が分かる。保持の数を超えて書き出す前に消えた記録は、その位置に `P` 行（直前の鎖）が入る（失われたことが分かる。中身は戻らない） |
| SR-01 | ○ | 全資源をケイパビリティでのみ操作。複製・権限縮小・失効（CDT による revoke） |
| SR-02 | ○ | 各サーバは別アドレス空間・別 CSpace。ドライバの異常終了は他に波及しない（T-05） |
| SR-03 | ○ | IOMMU（Intel VT-d の DMA リマッピング）。デバイスが DMA できるのは IOSpace に登録した Frame だけで、デバイスごとにドメイン（ページ表）を分ける（kura_rt はデバイスごとの IOSpace に DMA の領域を登録する。ディスクはネットワークカードのバッファに DMA できない）。割込みの再割当て：デバイスの MSI のメッセージはカーネルが作り、表の項目ごとに送り元のデバイスを確かめる（ktest の IOMMU・IOMMU-DOM、smoke と multi の否定側の試験） |
| SR-04 | ○ | W^X（カーネル・ユーザとも、検証項目 map_wx）、SMEP / SMAP、KASLR（カーネルの位置と物理メモリの写像の位置を乱数で決める） |
| SR-05 | △ | CET の IBT（間接分岐の追跡）：カーネルと Kura のプログラムはすべて `cf-protection = "branch"` でビルドする（間接分岐の行き先になりうる関数の入口に endbr64、switch の表の飛び先は notrack）。割込み・例外・syscall の入口（entry.S）も endbr64 で始まる。CPU が IBT を持てば、各コアで CR4.CET と IA32_S_CET（ENDBR_EN・NO_TRACK_EN）を立て、ユーザのスレッドは TCB ごとの IA32_U_CET（`L_TCB_SET_CET`、立てるだけで外せない）を持つ。読み込む側（カーネル→root task、root task→サーバ、kura_rt→アプリ）は ELF の `.note.gnu.property` に IBT があるイメージにだけ立て、プロセスの中で作るスレッドは受け継ぐ（同じ VSpace の TCB_CONFIGURE）。コアで動かすスレッドが変わるとき、FPU の状態と一緒に IA32_U_CET（割込みで止まったときの追跡の状態も）を入れ替える。Linux 互換レイヤのスレッドには立てない。#CP（ベクタ 21）は L_FAULT_OTHER（アドレスの欄が 21）で届く。起動ログに `kura: CET:` の行を出す。この環境の QEMU（TCG）は CET を持たないため、MSR を書く経路はホストの単体テスト（`kernel/src/arch/cet.tsr`）で値を確かめ、間接分岐の行き先（入口、再配置・データの関数ポインタ、lea・即値で作る関数のアドレス）がすべて endbr64 で始まることを `tools/ibtcheck.py` がビルドのたびに確かめる（違えば `kura.py build` が止まる。`--selftest` で検査そのものも確かめる）。ユーザのシャドースタック（SHSTK）：Kura のプログラム（カーネル以外）は `cf-protection = "full"` でビルドし（`.note.gnu.property` に IBT と SHSTK）、CPU が持てばスレッドごとに IA32_U_CET の SH_STK_EN と IA32_PL3_SSP を持つ。読み込む側（カーネル→root task、root task→サーバ、kura_rt→アプリ）は、イメージが SHSTK に対応していればスタックの半分の大きさのシャドースタックを `SHSTK_TOP` の下に `MAP_SHSTK`（PTE の R/W = 0・Dirty = 1・NX。書込みの権利のある秘密でない Frame だけ）で写し、`L_TCB_SET_CET` の `CET_SHSTK` で初めの SSP（領域の上端。8 バイト境界のユーザのアドレス）を渡す。SSP は付け替えられない。シャドースタックは TCB_CONFIGURE で受け継がず、kura_rt は std.thread のワーカーごとに別のシャドースタック（64 KiB、`shstk_top(k)` の下）を写して立てる。syscall・割込みでは CPU がユーザの SSP を IA32_PL3_SSP に置き、sysret・iret で戻すので、カーネルはコアで動かすスレッドが変わるときに IA32_U_CET と一緒に入れ替える。CPU の対応は BootInfo・ServerInfo の `cet` で分かる。`ibtcheck.py --shstk` が、Kura のプログラムの注記に SHSTK があることと、シャドースタックと食い違う書き方（push の直後の ret、incssp・wrss などの命令）がないことを確かめる。カーネル自身のシャドースタック（IA32_S_CET の SH_STK_EN）は使わない |
| SR-06 | ○ | KPTI（ユーザ実行中のページ表にはトランポリンしか写さない。PCID があれば使う）、ユーザへ戻る前の verw（CPU バッファの消去）。SPEC_CTRL の IBRS（拡張版があればそれ、なければ常に有効）・STIBP・SSBD（SSB_NO なら書かない）を各コアで設定して読み直す。コアで動かすアドレス空間が変わるたびに IBPB と RSB の埋め直し。割込みの入口の swapgs の後と、カーネル内の割込みの入口に lfence。利用者が決める添字（CNode のスロット・ASID・割込みのベクタ）は範囲の検査のあと分岐なしで補正する（`kernel/src/arch/spec.tsr`）。この環境の QEMU（TCG）は SPEC_CTRL を持たないため、MSR を書く経路はホストの単体テストで判定だけを確かめ、起動ログに一覧を出す（`KURA_CPU` で QEMU の CPU を変えられる） |
| SR-07 | ○ | ローダでカーネルの SHA-256・initrd のハッシュ木の根と Ed25519 署名・版を検証（T-09）。版は TPM の単調増加カウンターと比べ、カーネルと initrd を PCR 9 に計測する |
| SR-08 | ○ | 実行できるのは署名済み initrd のイメージだけ（Execute 権は root task が付ける）。initrd は dm-verity 相当のハッシュ木を持つ（4 KiB のブロックの SHA-256 を 128 個ずつ段に重ね、署名は木の根に付ける。`crypto/src/verity.tsr`）。ローダはヘッダと root task（カーネルが暗号なしで使う部分）だけを確かめ、残りは使う側が読むたびに根からの経路ごと確かめる：root task はポリシーとサーバのイメージ（起動・再起動のたび、合わなければそのサーバを起動しない）、ファイルサーバは開く・読む範囲（合わなければ `IntegrityError`）、kura_rt は `rootfs/`・引数・環境変数・PCR の鍵。起動した後に書き換えられたブロックも次に読むときに見つかる（`kura.py verity`：署名の後でファイルを 1 バイト変えた initrd は起動するが、そのファイルだけが読めない） |
| SR-09 | ○ | カーネルに暗号はなく、`crypto/` をローダとユーザ空間サーバだけが使う |
| SR-10 | ○ | retype 時のゼロクリア（T-04）と、秘密鍵用の領域。カーネルの秘密の Frame（`OBJ_SECRET_FRAME`、4 KiB）は Map・Unmap できるが、複製（Copy・Mint）・IPC での受け渡し・物理アドレスの取得・DMA（IOSpace への登録）・IPC バッファ・実行（RX）での写像はできず（写せるのは持ち主の 1 か所だけ）、実行の権も持たない。消すとき（サーバの Untyped を revoke したときも）写像を外してすぐ 0 で埋め、次の retype を待たない。policy の `secret_pages` の数だけ root task が作ってサーバの `kura_libos.secret.SECRET_VA` に読み書きで写す（前後は写さない）。鍵管理サーバは鍵の元（TPM に封印したもの）と、そこから導いた Ed25519 の署名鍵 4 本と HMAC の鍵 4 本をここに置き、kura_rt は永続ストアのディスクの鍵をここに写して手元の写しを消す（領域がなければヒープ）。カーネルの物理メモリの写像からは外さない（KPTI でユーザからは見えない） |
| SR-11 | ○ | 権限の拒否・付与・失効・フォールトをカーネルが記録し、監査サーバが SHA-256 のハッシュ鎖で追記 |
| SR-12 | ○ | Z3 で 16 性質（うち 4 関数はソースから `tsr verify-ir` で出力した定義を使う）、TLA+ で 2 モデルを検査、Coq で CDT の操作（insert_child・unlink・revoke）の正しさと IPC の fastpath（Call と ReplyRecv）と slowpath の一致を上限なしで証明（`verify/`、`scripts/check_proofs.py`、CI の `proofs`）。Coq のモデルは手で写したもの |
| LR-01〜LR-04、LR-06、LR-07 | ○ | Tsurugi に追加・修正した機能で満たす（下記） |
| LR-05 | ○ | Cap は Copy を持たない型で、欄は `object/types.tsr` の外から読み書きできない。派生は `derive()`（権限を縮める）だけで、カーネルの中で中身を読むときは読取専用の写し `CapView`（Cap に戻せず、スロットに置けない）、スロット間の移動は `Cte.take()`（元を空にする）を使う。書き換えはマップ先・ウォーターマーク・CNode のガード・ページ表の段のための決まった操作だけ。複製の `dup()` はない。違反（語から作る・語を書き換える・値で取り出して複製する・移したものを使う・`CapView` をスロットに置く）がコンパイルで止まることを `verify/lr05/check.py`（CI）で確かめる |
| LR-08 | ○ | async/await と `std.task`（Future・Task・TaskGroup による構造化並行・CancelToken・Supervisor。スレッドの上で動く） |
| LR-11 | ○ | 再現可能ビルド：`scripts/check_repro.py` が深さの違う 2 つのディレクトリ・別の TZ・LANG・SOURCE_DATE_EPOCH・umask で全パッケージを作り、成果物をビット単位で比べる（CI は `--quick`） |
| LR-10 | × | AArch64・RISC-V |
| LR-12 | ○ | 検証用 IR の出力：`tsr verify-ir` が副作用のない関数を SMT-LIB2 に写す。カーネルの plan・pte_flags・resolve_level・Cap.derive の検証（verify/z3）は、手で写した写しではなくソースから出力した定義を使う |
| NR-01 | ○ | 異常終了から 約 3 ms で再起動（T-05） |
| NR-03 | ○ | 単体テスト・QEMU の結合テスト・ネットワークの解析器のファジング（`tsr test fuzz`）・CI（`.github/workflows/ci.yml`） |

性能要件（PR-01〜PR-10）は、この環境に KVM がなく実機・クラウドで測れないため未評価です。

## Kura の上の Tsumugi（`--profile tsumugi`）

Tsumugi（`apps/tsumugi`）の中核を、ソースを変えずに Kura のサーバとして動かします。QEMU の中の Tsumugi は、Linux の上の Tsumugi と
P2P でつながり（Noise XX・DHT）、アプリの検索・取得・配布・実行ができます。Kura の上ではビルドできないため、アプリのビルドと AI 改修は
接続中の Linux のノードに頼みます（下記の「委譲」）。アプリは Kura 用の ELF として受け取り、操作を呼ぶたびに子プロセスとして動かします（下記の「子プロセス」）。

```bash
python3 kura/tools/kura.py run --profile tsumugi
```

```bash
python3 kura/tests/tsumugi/e2e.py
```

```bash
python3 kura/tests/net6/run.py
```

```bash
python3 kura/tools/kura.py persist
```

```bash
python3 kura/tools/kura.py keys
```

```bash
python3 kura/tools/kura.py multi
```

`multi` はデバイスサーバ（`devd`）を 2 つのサーバ（`ua`・`ub`、同じ `apps/rtmulti`）で分け合う構成で、MAC アドレスが利用者ごとに分かれること、
利用者どうしの UDP がデバイスサーバの中で切り替わること、2 つ目の利用者にもゲートウェイからのフレームが届くこと、ディスクと TPM が最初の利用者にしか見えないこと、
送り元の MAC を偽ったフレームをデバイスサーバが捨てること、MTU を超える UDP（6000 バイト）が IPv4・IPv6 とも断片にされて組み立て直されることを確かめます。IOMMU があれば、devd の MSI-X が割込みの再割当てを通ることと、
ベクタを別のデバイスのものとして登録し直すと virtio-net の割込みが止まる（フレームは届くのに割込みが来ない）ことも確かめます（`devd.env` の `KURA_DEVD_IR_PROBE`）。
`smoke` の IOMMU の否定側の試験は、ディスクに virtio-net の DMA の領域へ読み込ませ、デバイスごとのドメインで止まることを確かめます。
`smoke` は、ホストの UDP の折返し（`tools/kura.py` が 127.0.0.1:47123 で動かす）と 6000 バイトのデータグラムを往復させ、QEMU（slirp）の IPv4 の断片化・再構成とも相互に動くことを確かめます。
`smoke` は監査ログ（FR-27）を `kura_rt.audit` で読んで鎖を確かめ、`/sys/kura/audit/log` も確かめ、`/tmp` に 2 回書き出して 2 回目は新しい記録だけが足されること、時刻を 1 桁変えた行が見つかることを確かめます。永続ストアの `/data/persist/audit.log` には起動ごとに書き足し、次の起動でそれまでの起動の分がすべて確かめられることも確かめます（`persist` でも同じ）。
`smoke` は、QEMU（slirp）の DHCP サーバから DHCPv4 でリース（10.0.2.15/24、ルータ 10.0.2.2、DNS 10.0.2.3）を受け取り、サーバへ直接の REQUEST で更新できることも確かめます。
NTP（SNTP）は、`kura.py` がホストに立てる NTP サーバ（127.0.0.1:47124〜47126、ゲストからは 10.0.2.2）で確かめます：起動時に 47124（`KURA_NTP`）に合わせ、問い合わせ直すとずれが 0.5 秒未満になること、100 秒進んだ 47125 のずれを測れること（時計には当てない）、起点時刻を問い合わせと違う値にした 47126 の偽の応答を受け付けないこと、時計の補正を子プロセスが引き継ぐこと。

**永続ストレージ**：`smoke` と `tsumugi` の構成では、QEMU に virtio-blk のディスク（`kura/build/<構成>-disk.img`。初めて使うときに 0 で埋めて作り、
Kura が初期化する。ビルドし直しても消えない。`KURA_DISK` で別のファイル、`KURA_DISK_MIB` で作るときの大きさ）を付けます。消せば最初の状態から起動します。
`smoke` ではサーバが policy.toml の `devices = true` で virtio-blk を直接使い、`tsumugi` ではデバイスサーバ（`devd`）経由で使います。Tsumugi のノードの鍵・入れたアプリ・アプリのデータは再起動後も残ります。
ディスクの記録の中身（パスとデータ）はディスクの鍵による XChaCha20-Poly1305 で暗号化します。ディスクの鍵は TPM で封印し、取り出すには同じ TPM と
利用者のログイン情報（`KURA_LOGIN`。この試作版では環境変数、なければ空）が要ります。ログイン情報を間違えると TPM の辞書攻撃対策が数えます。
鍵を取り出せなければ、ディスクに触れずに RAM だけで動きます。TPM がなければ鍵をそのまま置き（警告を出す）、後で TPM が付けば封印し直します。

**ディスクの鍵と計測ブート（PCR 7・9、PolicyAuthorize）**：ディスクの鍵は、ログイン情報に加えて、起動したものに結び付けて封印します。

- 封印したオブジェクトの方針は「PolicyAuthorize（承認の鍵）→ PolicyPCR（PCR 7 = 封印したときの値）」です（userWithAuth なし）。
  PCR 7 は Secure Boot の設定（有効か・PK・KEK・db・dbx）で、変われば鍵は出ません。
- 承認の鍵（RSA 2048。`kura/keys/pcr_rsa.pem`、ビルドが初回に作る）は、イメージごとに「PolicyPCR（PCR 9 = そのカーネルと initrd の計測値）→ PolicyPassword」の方針の値に署名します。
  `build` はそれを ESP の `\kura\<面>\pcr.sig` に置き、公開鍵（法）は署名した initrd の `pcrkey.pub` に入れます。
- kura_rt は方針のセッションで PCR 9 → ログイン情報 → 承認（TPM2_VerifySignature の ticket で PolicyAuthorize）→ PCR 7 を満たしてから Unseal します（`rt/src/tpm.tsr` の `unseal_policy`）。
  方針の値の計算は `kura_abi.tpm` と `kura.py` で同じもの（単体テストで照合）です。
- そのため、承認を付けて配った新しいイメージ（A/B の更新。Tsumugi の更新の束にも `pcr.sig` を入れる）では、封印し直さずに鍵が出ます。
  承認のないイメージ・別のイメージ向けの承認・別の鍵で署名した承認・Secure Boot の設定が変わった起動では、TPM が鍵を出しません（記録は鍵が出るまでそのまま残る）。
- 封印するときは、その場で取り出せることを確かめてから鍵の欄に書きます。ログイン情報だけで封印した前の形の鍵は、承認があれば次の起動で方針の封印に移します。
- `persist` はこれらを確かめます：新しい鍵が方針で封印されること、別の承認されたイメージで使えること、承認なし・別のイメージ向け・別の鍵の承認と、Secure Boot を有効にした起動（`sbsign` と `virt-fw-vars` があるとき）で鍵が出ないこと。

**鍵管理サーバの永続鍵**（`python3 kura/tools/kura.py keys`）：鍵管理サーバ（`servers/keys`）の署名鍵 4 本と HMAC の鍵 4 本は、起動をまたいで同じです。

- 鍵はすべて鍵の元（32 バイト）から HMAC-SHA256 で導きます（`kura keys s <番号>` が Ed25519 の種、`kura keys m <番号>` が HMAC の鍵）。鍵の元と導いた鍵は秘密の Frame（SR-10）に置きます。
- 鍵の元は TPM の中に置きます：初めての起動で RDRAND から作り、ディスクの鍵と同じ方針（PolicyAuthorize（承認の鍵）→ PolicyPCR（PCR 7））で封印したオブジェクトを
  所有者の階層の永続ハンドル `0x81004B00`（`kura_abi.tpm.KEYS_HANDLE`、TPM2_EvictControl）に置きます。ディスクは使いません。
- 次の起動からは方針のセッション（PCR 9 → PolicyPassword → 承認 → PCR 7）を満たして Unseal します。承認された新しいイメージ（A/B の更新）でも同じ鍵が出ます。
  承認のない・別のイメージ向けの・別の鍵で署名した承認と、Secure Boot の設定が変わった起動では TPM が出さず、その起動だけの鍵（RDRAND）で動きます。封印したものは消さず、承認された起動で元の鍵に戻ります。
- 鍵管理サーバに渡すのは policy の `tpm = true` で、TPM のレジスタ（4 KiB）だけです（ほかのデバイス・DMA・IOSpace は渡さない）。承認はブートローダが起動した面の
  `pcr.sig` を読んで Handoff・BootInfo で渡し、root task が initrd の `pcrkey.pub` と一緒に ServerInfo に書きます（中身を確かめるのは TPM）。
- 鍵の出どころは `KEYS_STATUS` で分かります（`KEYS_ST_CREATED`・`UNSEALED`・`REFUSED`・`NO_APPROVAL`・`EPHEMERAL`。鍵そのものは出さない）。
- `keys` は新しい TPM で既定の構成（ktest）を起動し、1 回目で鍵の元が作られて封印されること、2 回目と別の承認されたイメージで同じ公開鍵になること、
  承認なし・別のイメージ向け・別の鍵の承認と Secure Boot を有効にした起動では起動ごとの鍵になること、その後の承認された起動で元の鍵に戻ること、別の TPM では違う鍵になることを確かめます。

**回復キー**：TPM の封印が解けなくなったとき（Secure Boot の設定を変えた・TPM を取り替えた・承認のないイメージ・ログイン情報を忘れた）のために、
ディスクの鍵を回復キーでも包んで置きます（`rt/src/store.tsr`）。

- 回復キーは 128 ビットの乱数で、`4 桁の 16 進 × 8 組`（例 `AB01-0203-…`）で表します。鍵の欄を作ったとき（前の版のディスクでは、初めて開けたとき）に
  1 度だけ画面に `recovery key for the persistent store (write it down; it is shown only once): …` と出ます。`KURA_RECOVERY_KEY` があればそれを使い、画面には出しません（組織で預かる場合）。
- 包み方は「HMAC-SHA256（回復キー, 印 ‖ salt 16 バイト）を鍵にした XChaCha20-Poly1305」で、セクタ 4・5 に置きます（TPM は使いません）。回復キーは 128 ビットの乱数なので遅い KDF は使いません。
- 封印が解けない起動では、起動時の入力画面がコンソールで回復キーを尋ねます（`enter the recovery key for the persistent store …`）。
  打った文字は `*` で表示し、空の行で飛ばし、違う回復キー・回復キーでない行は 3 回までやり直せます。`KURA_RECOVERY_WAIT` 秒（既定 60、0 なら尋ねない）なにも打たれなければ、
  ディスクに触れずに RAM だけで動きます。組織で預かる場合などは `KURA_RECOVERY_KEY` に回復キーを与えても同じです。
- 回復キーで開けると、鍵を取り出し、確認の値が鍵の欄と合うことを確かめてから、
  いまの起動（PCR 7・承認の鍵・いまのログイン情報・いまの TPM）に封印し直します。次の起動からは回復キーなしで開きます。違う回復キーでは開かず、ディスクに触れません。
- 回復キーの取り替え：ストアを開いている起動で `/sys/kura/store/recovery` に `rotate`（か `rotate <回復キー>`）を書くと、新しい回復キーでディスクの鍵を包み直して欄を書き直し、
  読み直して確かめます。新しい回復キーは次にそのファイルを読んだとき 1 度だけ返ります（`store=1` と `key=…` の行）。前の回復キーではもう開きません。
  Tsumugi では `/recovery rotate`（中核の操作なので確認コードが要る）で取り替え、新しい回復キーを 1 度だけ表示します。
- `persist` は、最初の起動で回復キーが 1 度だけ出ること、Secure Boot を有効にした起動で違う回復キーが拒まれ、正しい回復キーで開いて封印し直され、次の起動では回復キーが要らないこと、
  Secure Boot を元に戻したときと TPM を取り替えたときも同じように回復でき、書いたものが残っていることを確かめます。
  入力画面は QEMU のシリアルに打ち込んで試します：回復キーでない行と違う回復キーをやり直させ、正しい回復キー（小文字）で開いて封印し直すこと、打った回復キーが画面に出ないこと、
  空の行で飛ばすと開かないこと。続けて `/sys/kura/store/recovery` で回復キーを取り替え、前の回復キーが拒まれ、新しい回復キーを入力画面で打てば開くことを確かめます。
暗号化する前の形のディスクは、最初に読んだときに暗号化した形に書き直します。

`persist` は新しい 8 MiB のディスクと新しい TPM で `rtsmoke` を 3 回起動し、毎回次のことを確かめます。

- 前の起動で書いたものが残ること：書き直したファイル、開いたファイルへの書込み、名前の変更、削除、ディレクトリごとの削除、initrd のファイルの上書きと削除、/tmp から移したもの
- /tmp の下は残らないこと
- 領域の切り替えが起きても残ること

続けて、次のことも確かめます。

- ディスクのイメージに平文（書いた文字列やパス）が残らないこと
- 違うログイン情報では鍵が出ず、ディスクがそのままであること。正しいログイン情報に戻すと続きから使えること
- 別の TPM（状態を消したもの）では鍵を取り出せないこと

`net6/run.py` は 2 台の Kura を仮想の Ethernet（QEMU の `-netdev socket`）でつなぎ、IPv6 の近隣探索・UDP（グローバルとリンクローカル）・TCP（200 KB の往復）・M フラグのルータ広告からの DHCPv6（片方が試験用の DHCPv6 サーバになる）と、DHCPv6 で受け取った NTP サーバ（相手のリンクローカルの UDP 123。5 秒進んだ時刻を答える）への IPv6 での時刻合わせを確かめます。最後に片方が試験用の DHCPv4 サーバ（リース 8 秒）になり、もう片方が ARP の重複確認と DECLINE・T2 の同報による再束縛・NAK からのやり直し・期限切れでアドレスを手放して受け取り直すこと・RELEASE と INFORM を確かめます。続けて DHCPv6 のサーバ（T1 2 秒・T2 4 秒・有効 8 秒）で、T1 の Renew による更新、Renew に答えないときの T2 の Rebind、Renew への NoBinding からの Solicit のやり直し、黙ったサーバでの有効期間切れと受け取り直し、重複したアドレスの Decline、Release を確かめます
（この環境のホストは IPv6 を使えないため、ホストとの間ではなく Kura どうしで試します）。IPv6 のループバック（`::1`、子プロセスからも）は `smoke` が確かめます。

`run` するとシリアルコンソールが Tsumugi の AI シェルになります（UDP 47100 はホストの 47100 に転送）。
ホストで `tsumugi run --peer 127.0.0.1:47100` とすれば、Linux のノードとつながります。
`e2e.py` は、起動 → 接続 → AI シェル → Linux で作ったアプリの発見・取得 → ビルドの委譲によるインストール → Kura の上での操作の実行 → AI 改修の委譲 → 反映と実行 →
外部通信の権限を足す改修・付与と、Kura の上のアプリが宣言した名前を DNS で引き（試験用の DNS サーバ）、ホストの UDP サーバ・TCP サーバとやり取りする（50 KB 送って 100 KB 受け取る。宣言していない名前は引かず、宣言していない宛先は拒否）、
TLS 1.3 のサーバ（試験用の CA から中間の CA を経た RSA の証明書）とやり取りする（信頼されない証明書は拒否）、
HTTP と HTTPS で Web のページを取る（chunked、http から https への転送。宣言していない名前は拒否）、WebSocket（ws と wss）で 1 往復する、HTTP/2 のサーバ（ALPN で h2）から取る（転送を含む。HTTP/1.1 だけのサーバには HTTP/1.1。ホストに Python の h2 があるとき）、
デバイスサーバが MSI-X を設定して割込みを受けること、試験用に一度わざと落とした（`devd.env` の `KURA_DEVD_CRASH_AFTER`）デバイスサーバを root が作り直し、その後の通信とディスクが続くこと、TCP のフレームを Kura から送るもので 3%、受け取るもので 1% 捨てた（`KURA_DEVD_DROP_TCP_PERMILLE`・`KURA_DEVD_DROP_TCP_RX_PERMILLE`。受け取る側の送り手の QEMU の TCP は古い Reno で、1 つの窓に欠けが 2 つあると 1 秒以上の再送タイマを待つため）中で、アプリが TCP で 400 KB を送り 1 MB を受け取れること（輻輳制御・高速再送・順序の違うセグメントの保持）、HTTP/3 のサーバ（QUIC、UDP）から取る（転送を含む。ホストに Python の aioquic があるとき）→ 新しいアプリの作成と実行 → 同じディスク（virtio-blk）で起動し直し、ノードの ID・入れたアプリ・アプリのデータが残っていることまでを確かめます。

| 層 | 内容 |
|---|---|
| `rt/`（kura_rt） | `std="full"` の Tsurugi プログラムを Kura で動かすランタイム。malloc/free（2 MiB の Frame を並べたヒープ）、シリアルの入出力、時計（起動からの ns と RTC）、initrd の `rootfs/` から作る RAM のファイルシステム（virtio-blk のディスクがあれば変更を記録して再起動後も残す）、引数と環境変数（`<名前>.args`・`<名前>.env`）、libm、POSIX 風の UDP ソケット、libsodium 互換の暗号（`kura/crypto` の純 Tsurugi 実装）。TPM 2.0（`rt/src/tpm.tsr`：TIS のドライバ、鍵の封印と解除、起動の記録、PCR）。std.thread（`rt/src/thread.tsr`）：policy の `threads` のサーバでは、追加のスレッド（ワーカー。TCB・SchedContext・Notification・IPC バッファを持ち、コア 1 番から順に割り振る）で std.thread の関数を動かす。futex は待つスレッドの Notification の表、ヒープは spin lock で守る。CPU の数は `threads + 1` とコアの数の小さい方を答える（`threads` がなければ 1） |
| `apps/devd`・`rt/src/drvserver.tsr` | デバイスサーバ（policy の `driver = true`）。virtio-net を MSI-X の割込み（ベクタ 0x40）で、virtio-blk を利用者の Call で扱う。利用者（4 つまで）とは、利用者ごとに root が渡す 2 MiB の共有の領域（`rt/src/drvshm.tsr`：受信・送信のリング 256 枠ずつとディスクのデータ）と Notification でやり取りする。利用者ごとに MAC アドレスを分け（利用者 0 は virtio-net のもの）、受信したフレームを宛先の MAC で配り（同報は全員）、利用者どうしのフレームは中で切り替え、送り元の MAC を偽ったフレームは捨てる。利用者が 2 つ以上なら、受信リングがいっぱいの利用者の分は捨てる（ほかの利用者を止めない）。ディスクと TPM は利用者 0 だけ。落ちても root が作り直し、リングの続きから動く |
| `rt/src/netclient.tsr` | virtio-net（modern、PCI 0x1AF4:0x1041）のドライバと、Ethernet・ARP・IPv4・IPv6・UDP（IPv4 の同報の送受信と、ARP 表を `/proc/net/arp` の形式で読む `arp_text` を含む）。フレームの出し入れは、デバイスサーバ経由（共有のリング。届くと Notification で起こされる）か、`devices = true` のときは直接（ポーリング）。IPv6 は近隣探索（NS・NA）と ICMPv6 のエコーに答え、アドレスは接頭辞（`KURA_PREFIX6`、既定 fec0::/64）＋ MAC の EUI-64 とリンクローカル（`KURA_IP6`・`KURA_GATEWAY6` で変えられる）。ルータ広告の接頭辞と DNS サーバ（RDNSS）を使い、アドレスは重複アドレス検出（DAD）をしてから確定する。IPv4 のアドレス・マスク・ゲートウェイ・DNS サーバは、`KURA_IP` がなければ（または `dhcp` なら）起動時に DHCPv4 で受け取り（使う前に ARP で重複を確かめる）、T1 でサーバへ直接更新し、T2 からは同報で再束縛する。`KURA_IP` を決めてあっても `KURA_DHCP_INFORM=1` なら INFORM で DNS・NTP のサーバを受け取る。ルータ広告の M フラグで DHCPv6 のアドレスと DNS サーバを、O フラグで DNS サーバだけを受け取る（`rt/src/dhcp.tsr`）。NTP のサーバ（`KURA_NTP`、DHCPv4 の選択肢 42、DHCPv6 の選択肢 31）に起動時と `KURA_NTP_INTERVAL_S`（既定 1024 秒）ごとに SNTP で問い合わせ、時計の補正（`sys.set_clock_offset`）を当てる（`ntp_status`・`ntp_query`）。IP の断片化と再構成（`rt/src/frag.tsr`。IPv4 は MTU 1500、IPv6 は断片ヘッダを付けて 1280 バイト以下に分ける）と、IPv6 の拡張ヘッダ（Hop-by-Hop・宛先オプション・終点の経路ヘッダ・断片ヘッダ）を扱う。IPv4 のヘッダと UDP の検査和を確かめる。ECAM は ACPI の MCFG から探す |
| `rt/src/dhcp.tsr` | DHCPv4（RFC 2131：DISCOVER・REQUEST・DECLINE・RELEASE・INFORM を作り、OFFER・ACK・NAK からアドレス・マスク・ルータ・DNS サーバ・NTP サーバ・リース時間・T1・T2 を読む。試験用のサーバの応答も作れる）と DHCPv6（RFC 8415：Solicit・Request・Renew・Rebind・Release・Decline・Information-Request、Rapid Commit、IA_NA（T1・T2・推奨・有効期間、状態の符号）と DNS サーバ・NTP サーバ（RFC 4075）の選択肢、経過時間、DUID-LL）のメッセージ。試験用の DHCPv6 サーバ（`serve6`・期間と NoBinding を選べる `serve6t`）も含む |
| `rt/src/ntp.tsr` | SNTP（RFC 4330）の問い合わせと応答の解釈：送信時刻の欄に乱数を入れ、応答の起点時刻が一致するものだけを受け付ける。版・モード・階層（0 は KoD）・未同期の LI・往復の遅れ（4 秒まで）を確かめ、ずれ ((T2 − T1) + (T3 − T4)) / 2 を求める。2036 年の桁あふれも扱う。試験用のサーバの応答（`serve`）も含む |
| `rt/src/pci.tsr` | PCI のバス 0 の走査（ECAM は ACPI の MCFG から）と virtio（modern）の capability の解析。4 GiB 未満にない BAR を写せる場所に置き直す。MSI-X の表を写して入口 0 にベクタを設定する。virtio-net と virtio-blk が使う |
| `rt/src/blk.tsr` | ディスクのドライバ。NVMe（PCI のクラス 01:08:02）：管理用の待ち行列で Identify（コントローラ・名前空間 1）をして I/O の待ち行列（1 組、64 個）を作り、Read・Write・Flush を PRP（2 ページを超えるときは PRP の表）で出して完了の位相を見て待つ（ポーリング。1 回の大きさは MDTS まで、512 バイトのブロックの名前空間だけ）。virtio-blk（modern、PCI 0x1AF4:0x1042）のドライバ。512 バイトのセクタ単位の読み書き（1 回の要求で 1 MiB まで。それより大きいものは分ける）と flush（`VIRTIO_BLK_F_FLUSH` があるとき）。1 本の待ち行列で同期して処理する（ポーリング）。デバイスサーバ経由のときは Call で頼み、データは共有の領域で受け渡す（1 回 512 KiB まで） |
| `rt/src/audit.tsr` | 監査ログ（FR-27）：監査サーバからの読出しと鎖の確かめ、行の形式（`B` 起動・`P` 失われた所・`R` 記録）への書出し（新しい記録だけを書き足す）と、書き出したファイルの確かめ。`/sys/kura/audit/log` |
| `rt/src/store.tsr` | 永続化。RAM のファイルシステムの変更（置く・消す・ディレクトリを作る・ディレクトリごと消す・名前の変更）を、ディスクに追記の記録（世代と SHA-256 の検査和付き）として書き、起動のときに initrd の `rootfs/` の上に読み直す。領域が 2 つあり、いっぱいになったら、いまの中身（initrd と違うものだけ。消した initrd のファイルも）をもう一方に書いて flush してから superblock（2 つ）を書き換える。書いている途中で止まっても、最後の不完全な記録が捨てられるだけ。`/tmp` の下は残さない。flush は 32 件ごと・ファイルの sync・切り替えのとき。開いたファイルへの書込みは sync か close のときに記録する。ディスクの鍵は TPM の封印（セクタ 2・3）と回復キーで包んだもの（セクタ 4・5）の 2 通りで置き、封印が解けないときは回復キーで開いていまの起動に封印し直す |
| `rt/src/part.tsr`・`rt/src/fat.tsr`・`rt/src/esp.tsr` | 起動ディスクの GPT（ESP と、種類 `6B757261-7374-6F72-6500-000000000001` の Kura の記録の区画。GPT がなければディスク全体を記録に使う）、FAT32 の読み書き（8.3 の名前。`mkfs` も）、ESP を `/esp` に見せることと `/sys/kura/boot` |
| `rt/src/ip.tsr` | アドレスを IPv4・IPv6 とも 16 バイトで扱う（IPv4 は ::ffff:a.b.c.d）。文字列との変換、UDP・TCP・ICMPv6 の検査和 |
| `rt/src/tcp.tsr`・`rt/src/tcpcc.tsr` | TCP（IPv4・IPv6）：能動・受動のオープン、順序の違うセグメントの保持と組み立て、FIN・RST。輻輳制御は RFC 5681・6582（NewReno：初めの窓 10 セグメント、スロースタート・輻輳回避、重複 ACK 3 つで高速再送と高速回復、部分 ACK で次の欠けを再送）と SACK（RFC 2018。両方が申し出たとき、回復中は SACK で分かった欠けを順に再送）。再送時間は RTT から（RFC 6298、200 ミリ秒〜4 秒。時間切れでは窓を 1 セグメントにして送り直し、2 倍ずつ、8 回で諦める）。窓のスケールとタイムスタンプ（RFC 7323。タイムスタンプで RTT を測り、PAWS で古いセグメントを捨てる）と相手の MSS を使う。遅延 ACK（2 セグメントごとか 40 ms。接続の始めと順序の違うものの後の 16 セグメント・小さなセグメント・FIN はすぐに確認）。スロースタートは 1 つの ACK で 2 セグメントまで広げる（RFC 3465）。ペーシング（RTT を測った後は、新しいデータを輻輳窓 ÷ RTT の 2 倍（スロースタート）・1.2 倍（輻輳回避）の速さに散らして送る）。MSS 1400、送受信のバッファは 256 KiB ずつ。TIME_WAIT は置かない。127.0.0.0/8 と自分のアドレスへは中で折り返す |
| `rt/src/dns.tsr` | 名前の解決（DNS の A・AAAA レコード、UDP、問い合わせ先 1 つなら 3 回・複数なら 2 回ずつ再送、TTL（最大 5 分）のあいだ覚える。両方を引くときは IPv6 を先に）。問い合わせ先は `KURA_DNS`（`a.b.c.d:port` か `[v6]:port`）、指定がなければルータ広告の DNS サーバ（RDNSS）、DHCPv6・DHCPv4 で受け取った DNS サーバ、最後に QEMU の 10.0.2.3:53 の順。`getaddrinfo`・`freeaddrinfo` として使える |
| WebSocket | p2p-core の `websocket`（ws と wss）を、同じく kura_rt の TCP と p2p-core の TLS の上でそのまま使う |
| HTTP | p2p-core の `http`（HTTP/1.1 と HTTP/2。https では ALPN で h2 を申し出る。`.http3()` なら QUIC の HTTP/3 を kura_rt の UDP の上で）を、kura_rt の TCP と p2p-core の TLS の上でそのまま使う。転送先の名前も `KURA_NET` で検査される |
| TLS | p2p-core の `tls`（Tsurugi で書いた TLS 1.3 のクライアント）を、kura_rt の TCP の上でそのまま使う。アプリには Tsumugi が CA の束（`TSUMUGI_TLS_CA`、Kura の像では `/etc/ssl/certs/ca-certificates.crt`。ビルドしたホストの束を入れる）を読むだけのファイルとして渡す |
| `rt/src/sock.tsr` | POSIX のソケット（AF_INET・AF_INET6、SOCK_DGRAM・SOCK_STREAM。AF_INET6 のソケットは IPv4 にも使える）：socket・bind・listen・accept・connect（非ブロッキングも）・send・recv・sendto・recvfrom・shutdown・getsockname・getpeername・fcntl（O_NONBLOCK）・poll（POLLIN・POLLOUT） |
| `crypto/` | Ed25519（署名・検証）・X25519・ChaCha20-Poly1305・XChaCha20-Poly1305・BLAKE2b・SHA-256/512・HMAC。libsodium のテストベクタと一致 |
| `apps/tsumugi` | `apps/tsumugi/src` をそのままビルドする Kura 用のパッケージ（`[package] src` でソースの場所を指す） |
| `apps/rtmulti`・`profiles/multi/` | デバイスサーバを 2 つのサーバで分け合う試験（`tools/kura.py multi`） |
| `profiles/tsumugi/` | policy.toml（デバイスサーバ `devd` と、それを `kind = "driver"` で使う `tsumugi`。`heap_mib`・`stack_mib`）、引数・環境変数、台本 |

カーネルと root task に足したもの：

| 追加 | 内容 |
|---|---|
| `SYS_DEBUG_GETC`（0xFF03）・`SYS_DEBUG_WALLCLOCK`（0xFF04） | シリアル（COM1）からの 1 文字の読取り、RTC の UNIX 時刻 |
| `Untyped.RetypeAt`（0x02） | デバイス Untyped の指定位置から Frame を切り出す（PCI の設定空間・BAR を写すため） |
| `Frame.GetAddress`（0x44） | Frame の物理アドレス（DMA の宛先をデバイスに教えるため） |
| `Frame.Map` の `MAP_SPLIT`（0x100）・`Frame.Protect`（0x45） | 2 MiB の Frame を、その番地の PageTable の 512 個の 4 KiB のエントリで写し（エントリが空いていること）、`Protect`（MR0 = 最初のページ、MR1 = 数、MR2 = `MAP_R`・`MAP_RW`・`MAP_RX`・`MAP_NONE`）でページごとに権限を変える。権利の検査は Map と同じで、W と X を同時に持つエントリは作らない。`MAP_NONE` は P を 0 にして物理アドレスを残し、ほかの Frame が上書きしたエントリには触れない。Unmap はこの Frame を指すエントリだけを消し（PageTable は残る）、TLB は範囲のページを消す（Linux 互換レイヤの mprotect） |
| `TCB.Suspend` | Linux の ABI のスレッドが送りかけていた（まだ受け取られていない）syscall のフォールトを取り消すとき、rip を syscall 命令に、rax を番号に戻す（再開するとやり直す。Linux 互換レイヤが計算中のスレッドにシグナルを届けるため） |
| `IOSpace.MapDMA`（0x60）・`UnmapDMA`（0x61） | Frame をデバイスの DMA の範囲（IOVA）に写す・外す。Frame のケイパビリティ 1 つにつき 1 か所で、写している間は CPU 用に写せず、Unmap・Delete・Revoke で IOMMU の表からも外れる（どのドメインからも）。IOMMU がなければ IllegalOperation |
| `IOSpace.Device`（0x62） | 既定の IOSpace から、デバイス（MR0 = リクエスタ ID）だけのドメインの IOSpace を作る（MR1 = 宛先のスロット、追加の CNode）。そのデバイスは自分のドメインの IOSpace に写した Frame にしか DMA できなくなる。同じデバイスなら同じドメイン（16 個まで）。デバイスの IOSpace からは作れない |
| `IRQHandler.Msi`（0x53） | デバイス（MR0 = リクエスタ ID）がこのベクタの割込みを出すための MSI のメッセージ（返事の MR0 = アドレス、MR1 = データ）。割込みの再割当てがあれば、カーネルが表の項目（ベクタ・宛先・送り元のリクエスタ ID の確認）を書き、再割当て形式のメッセージを返す。なければ互換形式 |
| VSpace の大きさ | 4 KiB から 8 KiB に（KPTI：後ろの 4 KiB がユーザ実行中の最上位表） |
| `TCB.SetAffinity` | 動いている最中・待ちの最中のスレッドも移せる（他のコアで動いていれば IPI で止めてから移す）。補充とタイムアウトの待ち行列も新しいコアに移す |
| BootInfo の `core_count`・SchedControl | 起動したコアの数と、コアごとの SchedControl（`w1` がコア番号） |
| BootInfo の `pcie_ecam` | ACPI の MCFG から得た ECAM の物理アドレス |
| デバイス Untyped の範囲 | 4 GiB 未満の RAM の上端から 0xFEC0_0000 まで（固定値をやめた） |
| policy の `heap_mib`・`stack_mib` | ヒープ（`HEAP_VA` に 2 MiB の Frame を並べる）とスタックの大きさ |
| policy の `spawn_mib` | 子プロセス用の Untyped（root が持つ親から同じ大きさの子を作って `S_SPAWN_UNTYPED` に移す）と、自分の TCB・SchedControl・VSpace を渡す |
| policy の `balance` | `true` なら root が負荷を見て最初のスレッドのコアを変える（`kura_libos.load`。メモリは `core` のノードのまま）。何も渡さない |
| policy の `threads` | std.thread で使える追加のスレッドの数（0〜16）。自分の TCB（優先度の権限）・SchedControl・VSpace・8 MiB の Untyped（スレッドの TCB・SchedContext・Notification・IPC バッファを作る）と、root へのフォールトの Endpoint（`S_THREAD_FAULT`。最初のスレッドと同じ badge なので、どのスレッドが落ちてもサーバを再起動する）を渡す。ServerInfo の `cores`・`threads` に書く。スレッド k の IPC バッファは `ipc_buffer_va(k)` で、libos はスタックの位置から今のスレッドを見分けて使い分ける |
| 同じ大きさの子 Untyped | Untyped から同じ大きさの Untyped を作れるようにした（親の revoke でまとめて回収するため） |
| サーバの CNode | 8 ビットから 12 ビットに（子プロセスのオブジェクトを置くため） |
| policy の `tpm` | TPM のレジスタ（TIS、4 KiB）の Frame だけを `TPM_VA` に写し、起動した面の承認（`pcr.sig`）と承認する鍵（`pcrkey.pub`）を ServerInfo に書く（鍵管理サーバ）。持てるのは 1 サーバだけで、`devices` とは一緒に持てない。このサーバがあれば `devices` のサーバには TPM のデバイス Untyped を渡さない。root は起動時に TPM の Frame を 1 つ作って持ち続け、再起動しても同じものを渡す |
| Handoff・BootInfo の `pcr_sig` | ブートローダが起動した面の `pcr.sig`（296 バイト）を読んで渡す（Handoff の版 3、BootInfo の版 2） |
| policy の `devices` | 自分の VSpace・8 MiB の Untyped（DMA とページ表）・デバイス Untyped（`S_DEVICE_UNTYPED` から）・IOSpace（`S_IO_SPACE`）を渡す。持てるのは 1 サーバだけ。kura_rt は DMA の領域（2 MiB）を IOVA = 物理アドレスで IOSpace に登録し、virtio の ACCESS_PLATFORM を受け入れる |
| root の CNode | 12 ビットから 15 ビットに（サーバごとのスロットを 2048 に） |
| policy の `driver` と caps の `kind = "driver"` | デバイスサーバ（`devices = true` が要る。1 つまで）と利用者（`MAX_DRV_CLIENTS` = 4 つまで。ポリシーに書いた順に 0 から番号が付く）。root は起動時にデバイスサーバの Notification・IRQHandler（ベクタ 0x40。Notification を badge 1 で鳴らす）と、利用者ごとの共有の領域（2 MiB）・Notification を作って持ち続ける。利用者 c には自分の領域を `DRV_SHARED_VA` に、デバイスサーバには全員の領域を `DRV_SHARED_VA + c × 2 MiB` に写す。デバイスサーバには自分の Notification（スレッドに結び付ける）・利用者 c への合図（`S_DRV_PEERS + c`）・IRQHandler を、利用者には自分の Notification・デバイスサーバへの合図（badge 2 << c）・ディスクの要求の Endpoint（badge `DRV_BADGE_CLIENT + c`）を渡す（`S_DRV_NTFN`・`S_DRV_PEER`・`S_DRV_EP`・`S_IRQ_HANDLER`）。起動情報には利用者の数（`drv_clients`）と自分の番号（`drv_client`）が入る |
| caps の `kind = "ring"` | サーバ間の共有リング（`libos/src/ring.tsr`）。root は起動時にリングごとに 2 MiB の Frame を作って持ち続け（サーバの再起動をまたいで同じもの）、利用者には caps の位置 k に合わせて `RING_VA + k × 2 MiB` に、宛先のサーバには自分に向いたリングの通し番号 r に合わせて `SERVER_RING_VA + r × 2 MiB` に写す。caps の位置には宛先の Endpoint を badge `policy の badge | RING_BADGE | r << RING_SHIFT` で置く（policy の badge は `RING_BADGE` より小さいこと。宛先は自分以外のサーバ。1 つのサーバに向くリングは 8 つまで）。起動情報には `ring_count`（自分に向いたリングの数）と `ring_va`（自分の caps の位置ごとの番地）が入る。サーバは要求の欄を 1 度だけ読んで写し、データの範囲を確かめる |
| デバイスを持つサーバの再起動 | 移して渡したデバイス Untyped を、消す前にサーバの CNode から root に戻して revoke する（切り出し位置が戻り、作り直したサーバがまたデバイスを写せる）。以前は再起動するとデバイスを失っていた |
| `sys.wait_timeout` | タイムアウト付きの Notification の待ち（カーネルは SYS_RECV の R13 をそのまま使う） |

ブートローダの ACPI 2.0 の GUID の誤り（末尾 2 バイト）も直しました。

### 委譲（Kura の上ではビルドしない）

Tsumugi は起動時に `tsr` と同梱の SDK が使えるかを調べ、使えなければビルドと AI 改修を接続中のノードに頼みます（配布チャネルの `D_BUILD`・`D_EDIT`）。

1. 頼む側は、リポジトリを一時的な ID で相手だけに見せ（`Visibility.Peers`）、要求を送る
2. 頼まれた側は、そのリポジトリのオブジェクトを取り寄せ（ハッシュを確かめる）、ビルド（または AI 改修とビルド）をして、結果（成否・テスト・警告・マニフェスト）を返す
3. AI 改修では、頼んだ側が新しいコミットを取り寄せてハッシュと親子関係を確かめ、差分と権限の増減を自分で計算して変更確認カードを出す。反映（`/apply`）は手元でマージし、もう一度ビルドを頼む

ビルド結果（マニフェスト・テスト結果）は頼まれたノードの申告で、手元では検証できません。カードには頼んだ先を表示します。

### 子プロセス（`kura/rt/src/spawn.tsr`）

`spawn_mib` を持つサーバでは、`std.process.Command.output()` が Kura の ELF を子プロセスとして動かします（RAM のファイルシステムにある ELF）。
`Command.start()` は待たずに起動し、`Process.poll()` で終わったかを見ます。親は poll の中で子のソケットの操作を代わりに行うので、子が動いている間も親（Tsumugi のノード）は
自分の通信を処理し続けられます。子は同時に最大 4 つ動かせます：子プロセス用の Untyped を最初に同じ大きさの区画（1 つ 64 MiB 以上。`spawn_mib` が 64 なら 1 つ、128 なら 2 つ、256 以上なら 4 つ）に分け、
子ごとに空いている区画を 1 つ使います。子のケイパビリティを置く CNode の欄（1024〜4095）は共通の空き欄から取り、共有領域は区画ごとに親の空間の別の位置に写します。
空いている区画がなければ `StartError.Busy` を返します（呼出し側が順番待ちにする）。子のヒープは区画に収まる大きさまでに減らします。

（環境変数の値が RAM のファイルシステムのファイルなら、そのファイルだけを読むだけの形で渡し、書き戻さない。CA の束など）

1. 子の CNode・VSpace・TCB・SchedContext・ELF のページ・スタック・ヒープ（32 MiB）を子プロセス用の Untyped から作る（W^X を守る）
2. 親と子の両方に写す共有領域（8 MiB）に、引数・環境変数・作業ディレクトリ・標準入力と、共有するディレクトリ（作業ディレクトリと、環境変数で渡したディレクトリ）の中身を書く
3. 子の kura_rt はそれを読んで動き、終わると終了コード・標準出力・標準エラー出力・共有ディレクトリの中身を書いて、親への Endpoint で知らせる。パニックは終了コード 101、フォールトは 139、時間切れは timed_out
4. 親は共有ディレクトリの中身を子の結果で置き換え、その子の区画の Untyped を revoke してすべてを回収する（ウォーターマークが戻り、次の子が使い直す。ほかの区画の子はそのまま動く）

子が見られるのは共有したディレクトリだけです（Tsumugi のアプリは作業ディレクトリが専用領域）。

**外部通信**：呼出し側が環境変数 `KURA_NET`（許す宛先のカンマ区切り。`IPv4`・`IPv4:ポート`・`[IPv6]`・`[IPv6]:ポート`・`名前`・`名前:ポート`、`*` ならどこへでも）を付けたときだけ、
子はソケット（UDP と TCP）を使えます。子の kura_rt はソケットの操作（socket・bind・listen・accept・connect・send・recv・sendto・recvfrom・shutdown・close・poll など）を IPC で親に頼み、
データとアドレス（16 バイト）は共有領域の末尾（128 KiB）で受け渡します。親は自分のネットワーク（virtio-net のドライバ）で代わりに行い、そのときに
宛先を検査します：許した宛先以外への送信と接続、親自身のソケット（Tsumugi の P2P のポートなど）への送信と接続は拒みます（ループバックは子自身のソケットだけ）。
**名前の解決**：子は DNS に直接は問い合わせられず（DNS サーバも許された宛先ではない）、`getaddrinfo` を親に頼みます。親は `KURA_NET` に書かれた名前
（`*` なら何でも）だけを引き、分かったアドレスを、その名前に書いたポートで送れる宛先に加えます。書かれていない名前は、問い合わせもしません。
親の側の操作は待たないもの（送信列に入るだけ入れる・届いているものだけ受け取る）で、待つのは子の側です（親に poll を頼んで待つ）。
子のソケットは 16 個まで、終われば親が閉じます。`KURA_NET` のない子は socket が失敗します。名前の解決（DNS）はありません。
Tsumugi は `net` 権限（`@permission(net(host = "…"))`）を宣言し、付与されたアプリにだけ、`host` の値を `KURA_NET` で渡します。
**資源の上限**：`Command.limits(std.process.Limits { cpu_pct, memory_mib, net_kbps, low_priority })` を付けると、子の SchedContext の予算を周期の `cpu_pct`%（親の予算以下）、
ヒープを `memory_mib`（2 MiB 単位、1〜16 枚）、優先度を親より 20 下げ（`low_priority`）、親が代わりに行うソケットの操作を送り・受けそれぞれ `net_kbps` に絞ります
（トークンバケット、0.25 秒分までためられる。TCP の送信は受け付けるバイト数を減らし、受信は「まだない」と答え、UDP は超えた分を捨て、poll は使い切った向きを知らせない）。
付けなければ、子の優先度と CPU 予算は親と同じで、ヒープは 32 MiB です。一度に動かせる子は 1 つです。`tools/kura.py smoke` が `apps/rtchild` を使って確かめます（外部通信と資源の上限も含む）。

**スレッド**：policy に `threads = N`（最大 16）を書いたサーバでは、`std.thread.spawn`・`std.thread.scope`・`std.sync.Mutex`・`Arc`・`sleep_ms` が使えます。
kura_rt は spawn のたびに空いているワーカー（追加のスレッド）に仕事を渡し、なければ N 個まで作ります。ワーカーは TCB・SchedContext（最初のスレッドと同じ優先度・予算）・
Notification・IPC バッファを `S_UNTYPED` から、256 KiB のスタックをヒープから取り、コア 1 番から順に割り振ります。join と futex は Notification で待ち、ヒープは spin lock で守ります。
`std.thread.available_parallelism()` は `N + 1` とコアの数の小さい方です。ワーカーがパニックすると、root がサーバごと作り直します。
`tools/kura.py smoke` が確かめます（スコープ付きスレッドの計算を 20 回、仕事の表の使い回し、Mutex、スレッドの中のメモリ確保、別のコアで同時に動いていること、sleep）。
Tsumugi の構成は `threads = 15` で、推論エンジンの行列計算をコアの数だけのスレッドに分けます（`/model bench`。Kura の e2e が結果が同じで速くなることを確かめます）。

Tsumugi は `KURA_SPAWN=1`（kura_rt が渡す）を見て、ビルドを頼むときに Kura 用の ELF も作ってもらいます。頼まれた Linux のノードは、
通常のビルドと試験のあとで、同じソースに `[target] kind = "freestanding"` と `kura_rt` への依存を足して Kura 用にビルドし（`TSUMUGI_KURA`、
既定は SDK の隣の `kura/`）、ELF を一時的な ID で渡します。Kura のノードは少しずつ取り寄せ、SHA-256 を確かめてから保存します。

### Linux のプログラム（`kura/rt/src/linux.tsr`、FR-25）

子プロセスとして起動する ELF が Linux のもの（PT_GNU_STACK・PT_NOTE・PT_TLS などを持つ。Kura の ELF は PT_LOAD だけ）なら、`spawn.start` は Linux のプログラムとして動かします。
`std.process.Command` の使い方（引数・環境変数・作業ディレクトリ・標準入力・`KURA_NET`・資源の上限・終了コード・出力）は Kura の子と同じです。

1. カーネル：スレッドに `TCB.SetABI(ABI_LINUX)` を設定すると、そのスレッドの `syscall` 命令を Kura の syscall として解釈せず、
   `L_FAULT_LINUX_SYSCALL` のフォールト（番号・6 つの引数・rip・rsp）として fault_handler に送ります。返信の MR0 が rax になり、ほかのレジスタは変わりません。
   `TCB.SetFSBase` で FS の基底（TLS）を設定し、カーネルはスレッドを切り替えるたびに FS_BASE の MSR を書きます（ユーザ空間の上限より上は拒む）
2. 親（kura_rt）：ELF の LOAD を 4 KiB の Frame でページごとの権限（W と X の両方は拒む）で写し、PIE は 0x5555_5555_0000 に置きます（PT_INTERP の ld.so はライブラリの領域に読み込む）。
   スタック（8 MiB）に引数・環境変数・補助ベクタ（AT_PHDR・AT_ENTRY・AT_RANDOM・AT_PAGESZ など）を Linux と同じ形で置きます。
   子のページはすべて親の空間にも写し（区画ごとに 2 TiB の窓）、syscall の引数のポインタは写した範囲の中かを確かめてから読み書きします（外なら -EFAULT）
3. brk と mmap（無名・ファイルの写し、MAP_FIXED は自分が取った範囲の中だけ）は 2 MiB の Frame を必要になったときに区画から足し、munmap した範囲は使い直します。
   mprotect・PROT_NONE で一部の権限を変えた 2 MiB の Frame は、PageTable を 1 つ使って 4 KiB のエントリで写し（`MAP_SPLIT`）、ページごとに `Frame.Protect` で権限を変えます
4. ファイルは親の RAM のファイルシステムで、読み書きできるのは作業ディレクトリと環境変数で渡したディレクトリの下、読むだけなのは環境変数で渡したファイルです（Kura の子と同じ）。
   read・write は RAM のファイルシステムの中身を直接読み書きし（ほかの fd・親からすぐ見える）、書いたファイルは close・fsync・終了のときにディスクへ記録します。`/dev/null`・`/dev/urandom`・`/proc/self/exe`（readlink）があります
5. ソケット（TCP・UDP、IPv4・IPv6）は親のソケットを使い、`KURA_NET` で許した宛先だけに送れます（Kura の子と同じ検査）。待つ syscall（ブロックするソケットの読み書き・accept、
   poll・ppoll・epoll_wait・nanosleep）は返信を遅らせ、親が poll のたびに試し直します（その間も親は自分の通信を処理する）。O_NONBLOCK・MSG_DONTWAIT なら EAGAIN を返します
6. 知らない syscall は一度だけ記録して -ENOSYS を返します。ページフォールトなどは Kura の子と同じく終了コード 139 です

`tools/kura.py smoke` は gcc があれば `kura/tests/linux/lxtest.c` を `gcc -static` でビルドして initrd の `/bin/lxtest` に入れ、
引数・環境変数・標準入力・ファイル（作成・改名・削除・stat・getdents）・サンドボックスの外が見えないこと・brk と mmap（24 MiB）・TLS（`__thread`）・getrandom・時刻・
nanosleep・ループバックの TCP（poll と非ブロッキングの送受信、200 KB）・`KURA_NET` のないときの拒否・NULL への書込み（139）を確かめます。
`lxtest limits` は、syscall をしないループへの SIGALRM・計算中のスレッドへの pthread_kill（handler はそのスレッドで動く）・write を続けるスレッドへの 20 回のシグナル（write が失われも重なりもしない）・
計算し続ける子プロセスの SIGTERM、mprotect（見張りのページ・読むだけのページと EFAULT・書いた機械語を RX にして呼ぶ・W^X・munmap・fork の子の権限）、
100 本のスレッドが同時にいること、開いたファイルの共有（ほかの fd からすぐ見える・改名・開いたままの unlink・4 MiB・ftruncate・O_TRUNC）を確かめます。

### 制限

- Linux のプログラムのスレッド（pthread）は 1 プロセス 256 本までです（スレッドごとに区画から TCB・SchedContext・Reply、親の CSpace の欄を 4 つ使い、同時に動く子プロセスと欄を分け合う）。syscall をせずに計算し続けているスレッドへのシグナルは、親の poll（子の syscall に答える間）の区切りで届くので、親が別の子を長く待っている間は遅れます。キューに積むリアルタイムシグナル（同じ番号を複数回）・SIGSTOP による停止・プロセスを越えるシグナルはありません。/proc の大半がありません。io_uring は IOPOLL・SQE128/CQE32・登録した eventfd・バッファのリング（provided buffers）がなく、操作は親が順に行います（並列にはならない）。共有ライブラリのページは 1 枚ごとに CSpace の欄を使い（書けるページは 2 つ）、munmap しても区画のメモリはプロセスが終わるまで戻りません（dlopen・dlclose を繰り返すと減る）。fork のコピーオンライトは Frame の大きさ（ヒープなどは 2 MiB）で写し、親が書いたときも親の区画に新しい Frame を作るので、区画には親が使う分の余裕が要ります（作れなければ親は SIGKILL 相当で終わります）。ライブラリの領域（ld.so が写す共有ライブラリ）のページは fork のときに写します。MAP_SHARED の無名の写像も親子で共有されません。fork の子には呼んだスレッドだけが写り、ソケット・epoll の fd は渡りません。同時に動かせるプロセスは区画の数（spawn_mib に応じて 1〜4）までで、子プロセスもそれを使います（空きがなければ fork・vfork の子の execve が EAGAIN。ふつうのプロセスの execve は自分の区画を譲るので動く）。子の終わりは wait4 では終了コードとして返り、シグナルで終わったかは区別しません。execve できるのは読めるファイルと /bin の下の Linux の ELF だけです（#! のスクリプトは ENOEXEC）。
  メモリの権限は W^X で、書けて実行できる写像（PROT_WRITE | PROT_EXEC）は EACCES です（Linux は許す。JIT は RW で書いてから RX にする）。PROT_NONE で取った範囲は裏付けないので、触れれば SIGSEGV ですが si_code は SEGV_MAPERR のことがあります（裏付けたブロックの中なら SEGV_ACCERR）。munmap した範囲は触れないようにするだけで、区画のメモリは使い直すまで（プロセスが終わるまで）戻りません。ページの権限を変えている間にほかのスレッドが同じブロックに触れると、フォールトを受けてやり直させます（そのスレッドが少し待つ）。
  ファイルの写像（mmap）は写した時点の中身の写しで、MAP_SHARED でもファイルとは結び付きません。ディスクへの記録はファイル全体を close・fsync・終了のときに行います（大きなファイルを少しずつ書いて fsync を繰り返すと遅い）。ほかのプロセスが消したファイルを開いたままのプロセスは、次の読み書きで空のファイルとして扱います
- 子プロセスは同時に最大 4 つです（区画が空くまで Busy。Tsumugi は順番待ちにする）。親は子のソケットの操作を poll の中で代わりに行うので、1 つの子を長く待つ poll の間はほかの子の通信が進みません。名前の解決は /etc/hosts（RAM のファイルシステムにあれば）を先に見ます。検索ドメインはありません
- IPv6 のアドレスはルータ広告（SLAAC：/64 の接頭辞＋EUI-64、ゲートウェイは広告の送り元）で決め、届くまでは既定の接頭辞（KURA_PREFIX6）を使います。使う前に重複アドレス検出（DAD）をします（RFC 4862。待つ 1 秒の間もアドレスは使い、重複と分かったら使わない。リンクローカルの重複は記録に残すだけ）。ルータ広告の DNS サーバ（RDNSS、RFC 8106）を覚え、KURA_DNS の指定がなければ先に問い合わせます（最後に 10.0.2.3）。
- DHCPv4（RFC 2131）は起動時に DISCOVER・REQUEST をそれぞれ 4 回まで（1・2・3・4 秒待つ）送り、答えがなければ 10.0.2.15/24 を使います（起動時に NAK を受けたときも同じ）。ACK を受けたら、使う前に送り元 0.0.0.0 の ARP で 0.4 秒だけ重複を確かめ（RFC 5227 の 1〜2 秒より短い）、答えがあれば DECLINE を送って 10 秒後にやり直します。リースは T1 にサーバへ直接 REQUEST を送って更新し、T2 からは同報で再束縛します（再送は残りの半分、ただし 60 秒以上空ける）。期限が切れるか NAK を受けたらアドレスを手放して DISCOVER からやり直します（2・4・8…64 秒ごとに再送し続ける）。`dhcp_release` で RELEASE を、`dhcp_inform` で INFORM を送れます。リレー・選択肢の上書き（選択肢 52）・FQDN・認証はなく、起動時と再取得では前のアドレスを覚えておいて INIT-REBOOT をすることもしません。DHCPv6（RFC 8415）はルータ広告の M フラグで Solicit（Rapid Commit 付き）を送り、Advertise なら Request を送ります（1・2・4・8・16 秒で 5 回まで）。O フラグだけなら Information-Request で DNS サーバだけを受け取ります。受け取ったアドレスは DAD をしてから使い、SLAAC のアドレスより優先します（`KURA_IP6` の指定があれば使わない）。受け取ったアドレスは T1 に受け取ったサーバへ Renew で、T2 からはどのサーバへも Rebind で延ばします（T1・T2 が 0 なら推奨期間の 0.5・0.8 倍。再送は 1・2・4…秒、最大 512 秒で、T2・有効期間の終わりを越えて待たない）。有効期間が切れるか、Renew・Rebind に NoBinding が返るか、アドレスを取り上げられたら、アドレスを手放して Solicit からやり直します。DAD で重複が分かった（か、重複と分かっているアドレスを渡された）ときは Decline を送って別のアドレスを求め、`dhcp6_release` で Release を送ってアドレスを返せます（Release・Decline は 1・2・4・8 秒で 4 回まで）。`dhcp6_status` で状態と回数が分かります。接頭辞の委任（IA_PD）・Reconfigure・認証はありません。
- 時刻合わせは SNTP（RFC 4330）で、NTP の完全な実装（RFC 5905 の時計の選別・フィルタ・周波数の補正）ではありません。結果は一度に当て（ゆっくり近づけない）、UTC が戻ることがあります（単調な時計は変えません）。サーバは順に 1 台ずつ使い（1 秒待って 3 回ずつ、全部が答えなければ 1 分後にやり直す）、NTS（RFC 8915）などの認証はありません。偽の応答は、問い合わせの送信時刻に入れた乱数と起点時刻の一致だけで防ぎます。子プロセスには起動時の補正を引き継ぎ、その後の補正は届きません。
- IP の断片（IPv4・IPv6）は組み立て直します。重なる断片が届いたらそのデータグラムを捨て（RFC 5722）、30 秒で揃わなければ捨てます。同時に組み立てるのは 16 個・合わせて 256 KiB までです。送るときは IPv4 はリンクの MTU（1500）で、IPv6 は 1280 バイト以下に分けます。経路の MTU は調べません（ICMP の Packet Too Big・Fragmentation Needed は使わず、TCP は MSS 1400 で DF を立てて送ります）。IPv6 の拡張ヘッダの選択肢は読まずに飛ばし、中継を求める経路ヘッダ・2 つ目の Hop-by-Hop・断片にされた近隣探索は捨てます
- TCP の SACK（RFC 2018）は、回復中に届いた ACK 1 つにつき SACK で分かった欠けを 1 つ送り直す、RFC 6675 を簡略にした形です（相手が SACK を申し出なければ NewReno で、部分 ACK ごとに 1 つずつ送り直します）。2 台の Kura の試験（セグメントの 1/6 を捨てて 200 KB）では、SACK なしは 1.3 秒前後・時間切れ 2〜3 回、SACK ありは 1.0〜1.5 秒・時間切れ 1〜3 回でした（実行ごとにばらつく）（ペーシングを入れる前の SACK なしは 2.1 秒・時間切れ 7 回）。
- TCP のタイムスタンプ（RFC 7323）は両方が SYN で申し出たときに使い、1 ms 単位の時計の値を全セグメントに付けます。RTT は再送していないセグメントを送った時刻から ns 単位で測り、送り直した後（Karn のアルゴリズムで送った時刻からは測れないとき）と 4 ms 以上の経路では、返ってきたタイムスタンプからも測ります、相手の値が前より古いセグメントは PAWS で捨てます（24 日より古い値とは比べない）。遅延 ACK は順序どおりのほぼ満杯のセグメントだけを遅らせ、2 セグメントごとか 40 ms 後に確認します（データを送るときはそれに乗せる）。接続の始めと、順序の違うものが届いた後の 16 セグメントはすぐに確認し、相手のスロースタートと回復を遅らせません。順序の違うものを取っておいている間は、確認の位置が同じなら窓を広げずに知らせます（重複 ACK を相手が数えられるように）。受信の窓の更新は、知らせた窓が受信の列の半分より狭く、2 セグメント以上広がったときだけ送ります。2 台の Kura の試験（損失なしの 200 KB）では、受け取ったデータのセグメント 143 に対し ACK だけのセグメントは 81 でした。
- TCP のペーシングは、RTT を測った後の新しいデータに使います（送り直し・同じサーバの中の折り返しは散らしません）。送ってよい時刻を 1 セグメント先まで前倒しし、送るのが遅れた分は 1 ms まで（時計を見る間隔）ためておけます。時間は kura_rt が通信を待つたびに（約 1 ms ごとに）見るため、それより細かい間隔では数セグメントずつまとまって出ます。損失のない短い経路では輻輳窓のほうが先に効くので、ペーシングで待つのは主に損失から回復した後です
- ファイルシステムは RAM の上にあり、ディスクには変更の記録を書きます（全体がメモリに収まる大きさまで）
- 回復キーは、Secure Boot の設定を変える前に新しい PCR 7 の値へ封印し直しておく形ではなく、変えた後の最初の起動で回復キーを入れる形です（新しい設定の PCR 7 の値は、その設定で起動するまで分からないため）。
  回復キーは画面に 1 度出すだけで、入れ方はこの試作版では環境変数（`KURA_RECOVERY_KEY`）です。回復キーを取り替える操作はまだありません。
  承認の鍵は開発用で、承認の失効（古いイメージの承認を無効にする）は TPM のカウンターによる版の下限に任せています。記録の種類と長さは暗号化しません。ログイン情報は環境変数で渡し、ログインの画面はまだありません
- 所有者・lockout の階層の認証は空のままです（TPM のレジスタを写せるのはデバイスを扱うサーバだけ、というケイパビリティで守る）。
  ESP の FAT32 は 8.3 の名前だけを作り（長い名前の項目は読むときに飛ばす）、FAT 全体をメモリに読み込みます。更新の取得（P2P の配布）から ESP への書込みまでを通した試験は、まだ Tsumugi の単体テスト（仮の `/sys`・`/esp`）と `kura.py esp` に分かれています
- ディスクへの書込みは 1 つずつ同期して行い、flush するまではホストのキャッシュにあります（flush の前に電源が切れると、最後の数件の変更は失われることがあります）
- コンソールはデバッグ用の syscall です。IP から上（TCP/IP）は Tsumugi のサーバの中（kura_rt）で動き、デバイスサーバが扱うのはフレームとディスクのブロックだけです
- デバイスサーバは 1 つ、利用者は 4 つまでです。ディスクと TPM は最初の利用者だけが使え、ほかの利用者はネットワークだけです（ディスクを区画で分けて渡すことはしていません）。割込みは virtio-net の受信・送信だけで、virtio-blk は要求ごとに完了を見に行きます（ポーリング）
- `devices = true` で直接扱う構成（`smoke`・`net6`）は、割込みを使わずポーリングで待ちます
- IOMMU は最初の DMA リマッピング装置（DRHD）だけを使います。デバイスごとのドメインは 16 個までで、作ったドメインとページ表はカーネルの静的な領域（1 MiB）から作り、解放しません（デバイスサーバが作り直されても同じドメインを使います）。kura_rt はバス 0 のデバイスだけを扱います
- 割込みの再割当ては、ECAP に QI と IR がある IOMMU で使います（無効化はすべて待ち行列で行います）。表は 256 項目で項目の番号がベクタ、宛先は BSP だけ、xAPIC の形式です（x2APIC・EIM は使いません）。互換形式の割込みは通さない設定（CFI を立てない）ですが、QEMU 8.2 の intel-iommu は CFI を実装しておらず互換形式を通すため、`multi` の試験では結果を表示するだけにしています
- 試験は QEMU の intel-iommu（`iommu_platform=on` の virtio、`intremap=on`）で行っています。`KURA_IOMMU=0` で IOMMU なし、`KURA_IOMMU_AW=39` で 3 段の表、`KURA_INTREMAP=0` で割込みの再割当てなしを試せます
- IPC・Notification・割込み・スケジューリングは複数のコアで同時に動きますが、オブジェクトの管理（ケイパビリティの操作・Untyped・VSpace・TCB・SchedContext・IRQ などの呼出し）と、IPC でのケイパビリティの受け渡しは排他で、その間は 1 つのコアしかカーネルを動かしません。共有で始めて排他が要ると分かった syscall は、何も変えていない区切りでロックを放して排他で取り直すので、その間に他のコアの操作が先に入ることがあります（その間にスレッドが止められたら、その syscall は行わず Preempted を返します）。貸した SchedContext がさらに別のスレッドに貸されている返信と、貸した SchedContext のある返信待ちのタイムアウトも排他で行います。細かいロックはスピンロックで、オブジェクトのロックは番地から選ぶ 256 個の表なので、別のオブジェクトが同じロックを使うことがあります（正しさは変わらず、待つことがあるだけです）。メモリ管理（VSpace の写像）を並行にすることはしていません。アイドルのコアはロックを外して `hlt` で待ちます
- ロックを取らないのは、今のコアで動いているスレッドのレジスタとコンソールにしか触れない syscall（`SYS_DEBUG_PUTC`・`TIME`・`GETC`・`WALLCLOCK`・`LOCKSTAT`）だけです。スケジューラを通らずに同じスレッドへ戻り、予算は次にロックを取って入ったときにまとめて消費します。そのコアへの同期の要求（TLB shootdown・停止・移動）が来ていれば使いません。デバイスのポーリング（`time_ns`）とコンソールの出力が他のコアの IPC と競らなくなります。ロックの統計は `SYS_DEBUG_LOCKSTAT`（`kura_libos.sys.lock_stat`。0 fast path、1 取った回数、2 待った回数、3 待った刻み、4 排他で取った回数、5 細かいロックで待った回数）で読めます
- root task はコア 0 で動きます。サーバの最初のスレッドは policy の `core`（既定 0）で動き（`balance = true` なら root が負荷を見て移す）、std.thread のワーカーは同じ NUMA ノードのほかのコアのうち空いたものから割り振ります（負荷がまだ分からなければ順に）
- std.thread のワーカーは一度作ると消さず、次の仕事を待ちます（最大 `threads` 個。それより多く同時に spawn すると、待ち行列に入って空いたワーカーが順に動かします）。ワーカーのスタックは 256 KiB です
- kura_rt のファイル・ソケット・標準入出力の表はロックで守っていないため、std.thread のスレッドの中では計算とメモリの確保・解放だけを行います（入出力は最初のスレッドから）
- 負荷を見た配置で動かすのはスレッドだけで、メモリはノード間で動かしません（ほかのノードへ移したサーバは、遠いメモリを使って動く）。root が見直すのはサーバの最初のスレッドだけで（ワーカーは kura_rt が見る）、移した後もサーバの起動情報の `core` は policy の値のままです。コアごとの負荷は誰でも読めます（数 ns ずれうる、ロックを取らない読み出し）。kura_rt のワーカーを移す処理は単体テストと `smoke` の動作だけで確かめ、移す場面そのものの結合テストはまだありません。サーバの中の DMA 用の領域やカーネルのオブジェクトもサーバのメモリから作るので同じノードになりますが、root 自身のもの（共有する領域など）はノードを選びません
- KPTI のトランポリン（入口のコード・GDT・TSS・IDT・コアごとの領域）の位置はユーザ実行中も TLB に載るため、カーネルの位置（KASLR）の手がかりになります（Linux の cpu_entry_area と同じ）。PCID は TCG にないため、PCID を使う経路は QEMU では試せていません

## 詳細設計書との違い

| 項目 | 設計書 | この実装 | 理由 |
|---|---|---|---|
| CDT の下位ビット | prev の bit0 revocable、next の bit0 first_badged | prev・next の下位 5 ビットずつに CDT 上の深さ（10 ビット） | 深さがあれば子孫の範囲が「直後の、深さが大きい並び」で決まり、revoke と検証（cdt_insert_remove）が単純になる。追加メモリなしは同じ |
| 子孫のある Delete | （記載なし） | RevokeFirst を返す | 「最後の参照」の判定を局所的にし、ゾンビ状態を作らない |
| Frame Map の権限 | すべて Write | R は Read、RW は Write、RX は Execute | 読取専用で渡した Frame を受け手がマップできるようにする（基本設計書 5.4） |
| ケイパビリティの転送 | 最大 3 | 1 通に 1 つ | 受信スロットの指定が1つのため |
| NBRecv で相手がいない | 即復帰 | Timeout を返して即復帰 | 戻り値で区別するため |
| 監査イベント | カーネルが発行 | カーネルは 1 ページのリングに書き、監査サーバが読む | カーネルからユーザ空間への IPC を作らない |
| サーバ間のデータ | 共有 Frame（リング） | 共有 Frame のリング（`kind = "ring"`）。使っているのはファイルサーバと ktest で、ほかのサーバの間（net・keys など）は小さなデータを IPC バッファ（最大 928 バイト）で運ぶ | 試作版の簡略化 |
| 鍵管理の Sign | 署名 | 鍵ごとの Ed25519（RFC 8032）。公開鍵は KEYS_PUBLIC で渡し、HMAC-SHA256 は別の鍵で KEYS_MAC として残す。鍵は TPM に封印した鍵の元から導き、起動をまたいで同じ | 承認された起動でだけ同じ鍵になる（そうでない起動は起動ごとの鍵） |

## 今後の作業

本番用の Secure Boot の鍵の管理（Microsoft の鍵による shim 経由の起動、dbx の更新）、カーネルのソースと Coq のモデルの対応の機械的な検査（いまは手で写している）、実機での性能測定。
