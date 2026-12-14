# Tsumugi が Kura に求めるインターフェース

Tsumugi 詳細設計書 13.2 で「Kura 側の設計書に反映する」とした項目を、実装に合わせて具体化したものです。
Tsumugi の試作版はこれらを Linux 上で代替しています（`apps/tsumugi/src/core/kura.tsr`）。

Tsumugi の中核は Kura の上でも動きます（`kura/README.md` の「Kura の上の Tsumugi」）。そこで実装済みのものを下の表の最後の列に書きます。

| 機能 | Tsumugi の利用箇所 | 必要な振る舞い | Linux での代替（試作版） | Kura での実装（試作版） |
|---|---|---|---|---|
| ケーパビリティの作成・譲渡・失効 | M04・M10（詳細設計書 6.3） | アプリの起動時に、承認済みの権限に対応する口（専用ディレクトリ、利用者が選んだフォルダ、宣言した宛先だけの通信口、同じ AppId 宛てのアプリチャネル、通知口、推論の要求口）だけを渡す。権限の剥奪で即時に失効する | 子プロセスの環境変数・作業ディレクトリ、外部通信の権限がなければネットワーク名前空間（`unshare -rn`）を分ける | 子プロセス（`kura/rt/src/spawn.tsr`）：子プロセス用の Untyped を区画に分けて子ごとに 1 つ使い（同時に最大 4 つ）、CNode・VSpace・TCB を作り、作業ディレクトリ（専用領域）と利用者のフォルダだけを渡す。外部通信は `net` 権限のあるアプリだけで、ソケットの操作を親が代わりに行い、宣言した宛先（`host`。名前なら、親が引いたアドレス）だけに送らせる。終われば revoke で回収 |
| サンドボックスごとの資源の上限 | M06・M07（基本設計書 4.7）、M12 のビルド | CPU 時間の割合・メモリ・帯域の上限、優先度（利用者の操作中は他ノード向けの計算を下げる） | `std.process.Limits`（`Command.limits`）：CPU の割合は親が子のプロセスグループの CPU 時間を 10 ms ごとに見て SIGSTOP・SIGCONT で収め（1 秒の窓）、メモリは `RLIMIT_DATA`、低優先度は nice 10。帯域は強制しない。アプリの呼出しはメモリ 1 GiB、他ノードに頼まれたビルド・改修は `ResourceLimits` の CPU・メモリと低優先度で、利用者の操作中（最後の入力から 5 秒）は CPU を 1/4 に絞る | 同じ `Limits` を子プロセスに当てる：CPU は子の SchedContext の予算（周期の cpu_pct%）、メモリは子のヒープ（2 MiB 単位、最大 32 MiB）、低優先度は子の TCB の優先度を 20 下げる、帯域は親が代わりに行うソケットの操作をトークンバケット（送り・受けそれぞれ）で絞る。サーバ自体は policy の budget_us/period_us と memory_mib・heap_mib |
| TPM の鍵の封印と解除 | p2p-core の KeyStore、保存データの暗号化（詳細設計書 2.2） | マスター鍵を TPM で封印し、利用者のログイン情報と組み合わせて解除する | 所有者だけが読めるマスター鍵ファイル（0600）。各鍵は HKDF で用途別に導出し XChaCha20-Poly1305 で保存 | ディスクの鍵（乱数 32 バイト）を TPM 2.0 で封印し（所有者の階層の ECC 主鍵の下、userAuth は利用者のログイン情報 `KURA_LOGIN` から作る。間違えると辞書攻撃対策が数える）、virtio-blk のディスクの記録をすべて XChaCha20-Poly1305 で暗号化する。マスター鍵ファイルはこの暗号化したストレージに置く（`kura/rt/src/store.tsr`・`tpm.tsr`） |
| TPM の単調増加カウンター | M15（詳細設計書 10.3） | OS 更新で入れた最新の版を記録し、戻せない | ファイル（`core.update.Slots`） | TPM の NV のカウンター（TPM_NT_COUNTER）。ブートローダは「カウンター − 基準 + 1」より古い版を起動しない。起動を記録する（`kura_rt.tpm.confirm`、Tsumugi は `KURA_CONFIRM_BOOT=1` で初めて入力を待つとき）と、いま動いている版まで進む |
| A 面・B 面の起動切り替え | M15 | 「次回だけ新しい面で起動」の印、起動失敗回数の記録、3 回で元の面に戻す | ファイル（同上） | ESP の `\kura\a\`・`\kura\b\` と TPM の NV の起動の状態。`kura_rt.tpm.set_trial` で次回から試す面を決め、ブートローダが回数を数え、3 回確認されなければ元の面に戻る。更新したイメージを ESP に書く処理はまだない |
| 起動するもの全体の署名の検証 | M15 の OS 更新、改ざん検知（基本設計書 4.7） | 電源を入れてから中核が動くまで、署名のないものを実行しない | Linux の起動の仕組み（ディストリビューションの Secure Boot）に任せる | UEFI Secure Boot：ファームウェアがローダの署名（Authenticode、db に登録した鍵）を検証し、ローダがカーネルと initrd の Ed25519 署名を検証する。ローダは Secure Boot の状態を `boot_flags`（`BOOT_SECURE`）で伝え、中核は `kura_rt.tpm.booted()` で読める（`kura/boot/src/main.tsr`、`kura/tools/kura.py secureboot`）。試験は開発用の鍵で、本番の鍵の管理（shim・dbx）はまだない |
| UDP ソケット | p2p-core の platform | 非ブロッキングの送受信、待ち合わせ（poll 相当） | POSIX のソケット | kura_rt の POSIX 風ソケット（IPv4・IPv6、UDP・TCP（NewReno と SACK）、DNS（ルータ広告の RDNSS も使う）。IPv6 のアドレスは重複アドレス検出（DAD）をする。virtio-net はデバイスサーバ devd が MSI-X の割込みで扱い、フレームは共有のリングで受け渡す）。TLS 1.3・HTTP/1.1・HTTP/2・HTTP/3（QUIC）・WebSocket は p2p-core（Tsurugi で記述）で、CA の束はアプリに読むだけで渡す |
| LAN 内の自動検出 | p2p-core の LanDiscovery | 同報（ブロードキャスト）の送受信 | UDP ブロードキャスト（ポート 47800）。Tsumugi は同意ファイルがあれば既定で使う（`TSUMUGI_LAN_PORT` で変える、0 で使わない） | UDP の同報（255.255.255.255 と自分の /24 の .255）を Ethernet の同報で送り、同報宛ての UDP を受け取る（`kura/rt/src/netclient.tsr`。2 台の Kura の試験 `kura/tests/net6/run.py` で確認） |
| 中核だけが描画できる画面領域 | M14（詳細設計書 11.2） | 権限の承認・開発者モード・更新の適用の画面は、アプリも AI シェルも描画できず、入力の合成もできない領域に出す | 端末に乱数の確認コードを出し、利用者に打ち込ませる | シリアルコンソール（確認コードの方式のまま） |
| ベクトル命令（AVX2・AVX-512）、将来は GPU | M06 | 利用できる命令の情報とスレッド | スカラー実装（Tsurugi のコンパイラの最適化に任せる）。行列計算は CPU の数だけのスレッドに分ける | スカラー実装。行列計算は std.thread で複数のコアに分ける（policy の `threads = 15`。kura_rt のワーカー（追加の TCB）をコア 1 番から順に割り振り、CPU の数は `threads + 1` とコアの数の小さい方） |
| 同一 LAN の MAC アドレスの実測 | M03 のピア情報（PEER-06） | 近隣表（ARP）の読み取り（中核のみ） | `/proc/net/arp` を読み、接続したピアがプライベートアドレスなら MAC を記録する（`p2p_core.platform.neighbor_mac`） | 中核（ネットワークを持つサーバ）の ARP 表を `/proc/net/arp` と同じ形式で読める（`kura_rt.netclient.arp_text`）。子プロセスからは読めない（空） |
| 投機実行による漏えいへの対策 | M04・M10 のアプリの分離、他ノードの推論を動かすサンドボックス（基本設計書 4.7） | 別のサンドボックス（他のアプリ・他ノードの計算）から、投機実行の副作用を使ってカーネルや他のアプリのデータを読ませない | Linux カーネルの対策（KPTI・IBRS・IBPB・STIBP・SSBD・RSB の埋め直しなど。`/sys/devices/system/cpu/vulnerabilities` で確認） | KPTI（PCID）、ユーザへ戻る前の verw、SPEC_CTRL の IBRS・STIBP・SSBD を各コアで設定、アドレス空間を切り替えるたびに IBPB と RSB の埋め直し、swapgs の後の lfence、利用者が決める添字の分岐なしの補正（tsurugi の `kura/kernel/src/arch/spec.tsr`。起動時に `kura: speculation controls:` で一覧を出す）。CET はまだない |
| Linux のプログラムの実行 | M06 のアプリ実行（基本設計書の Linux 互換、FR-25） | 既存の Linux 向けのプログラムを、ほかのアプリと同じサンドボックス（専用領域・宣言した宛先だけの通信）で動かす | そのまま子プロセスとして動かす | Linux の静的な ELF を子プロセスとして動かす：Linux の ABI にしたスレッドの syscall をカーネルがフォールトとして親に送り、親（`kura/rt/src/linux.tsr`）がファイル（専用領域と渡したフォルダだけ）・メモリ・TLS・時刻・乱数・ソケット（`KURA_NET` の宛先だけ）・poll・epoll などを代わりに行う。スレッド・シグナル・fork/exec・動的リンク・io_uring はない |

Kura の上ではビルドできない（`tsr` がない）ため、アプリのビルドと AI 改修は接続中の Linux のノードに委譲します（配布チャネルの `D_BUILD`・`D_EDIT`、`apps/tsumugi/src/node.tsr`）。
ビルドを頼むときは Kura 用の ELF も作ってもらい（`D_GET_FILE` で取り寄せ、SHA-256 を確かめる）、操作の呼出しはその ELF を子プロセスとして動かします。
