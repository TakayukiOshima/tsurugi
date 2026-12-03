# p2p-core — ピュア P2P の共通基盤

[Fumi](../../apps/fumi)（メッセージアプリ）と [Tsumugi](../../apps/tsumugi)（P2P 分散 AI OS）が同じ版を使う、Tsurugi で書いた P2P の共通基盤です
（Tsumugi 詳細設計書 3 章）。どちらの製品名も含まない中立な名前にしています。

| モジュール | 内容 |
|---|---|
| `cbor` | 決定的 CBOR（RFC 8949 4.2.1、署名の対象）と外部入力の厳格な復号（Fumi から移した） |
| `crypto` | libsodium（Ed25519・X25519・ChaCha20-Poly1305・XChaCha20-Poly1305・SHA-256・HMAC）と、Tsurugi で書いた BLAKE2s（RFC 7693）・Noise の HKDF |
| `identity` | 鍵ペア、NodeId（公開鍵の SHA-256）、用途タグ付きの署名と `SignedRecord` |
| `noise` | Noise_XX_25519_ChaChaPoly_BLAKE2s。独立に書いた参照実装と 1 バイト単位で一致することを試験で確認 |
| `transport` | UDP 上の信頼性付き転送（最大 1,200 B、再送、再生の検出、CUBIC 相当）、チャネルの優先度と最低保証帯域、メッセージの区切り |
| `dht` | Kademlia（k=20、α=3、/24 あたり 2 台、署名付き記録とキーの結び付け、24 時間の有効期限） |
| `endpoint` | ハンドシェイクと身元情報の検証、接続 ID による移動への追従、生存確認（30 秒×3 回）、時刻差の推定、DHT の RPC、ホールパンチング、中継（1 MB/s、中継量の記録）、LAN 内の自動検出 |
| `tls` | TLS 1.3 のクライアント（RFC 8446、Tsurugi で記述。ALPN も）：X25519、TLS_CHACHA20_POLY1305_SHA256・TLS_AES_128_GCM_SHA256、相手の署名は Ed25519・ECDSA P-256・RSA-PSS、証明書（X.509）の連鎖・有効期間・名前（subjectAltName）の確認。AES-GCM・SHA-384/512・RSA（PKCS#1 v1.5・PSS）・P-256 も Tsurugi で書いた。信頼する CA は `TSUMUGI_TLS_CA` の PEM か OS の束。再開・0-RTT・クライアント証明書・HelloRetryRequest は扱わない。`tests/tls_interop.py` が OpenSSL のサーバと相互接続して確かめる |
| `quic`・`qpack` | QUIC v1（RFC 9000・9001・9002）のクライアントと HTTP/3（RFC 9114）、QPACK（RFC 9204：静的表とリテラル、動的表は使わない）。パケットの保護（AES-128-GCM とヘッダの保護）、CRYPTO 枠の TLS 1.3（ALPN h3、転送の約束と接続 ID の確認）、ACK、時間切れの再送、ストリームの組み立て、送受信の流量制御、Retry、PATH_CHALLENGE。`Request.http3()` で使う。1 つの接続で 1 つの要求、輻輳制御は送りっぱなしの量の上限だけ、鍵の更新・接続の移動・0-RTT はしない。`tests/h3_interop.py` が Python の aioquic と相互接続して確かめる |
| `h2`・`hpack` | HTTP/2 のクライアント（RFC 9113）と HPACK（RFC 7541：静的表・動的表・ハフマン符号の復号、リテラルの符号化）。https で TLS の ALPN により h2 が選ばれたときに `http` が使う。流量制御は送受信の両方、CONTINUATION、trailer、SETTINGS・PING・WINDOW_UPDATE・RST_STREAM・GOAWAY に対応。サーバプッシュは使わない。`tests/h2_interop.py` が Python の h2 と相互接続して確かめる |
| `http` | HTTP/1.1 と HTTP/2 のクライアント（http と https。https では ALPN で h2 を申し出る。`Response.version` で分かる）。HTTP/1.1 はContent-Length・chunked・閉じるまでの本文、転送（5 回まで、https から http へは移らない）、ヘッダの改行の注入を防ぐ。圧縮と接続の再利用はしない。`tests/http_interop.py` が Python の http.server と相互接続して確かめる |
| `websocket` | WebSocket のクライアント（RFC 6455）：ws と wss、握手の確認（SHA-1・Base64 も Tsurugi で記述）、マスクした枠、分割されたメッセージの組み立て、ping への自動の応答、閉じるやり取り、テキストの UTF-8 の検査。拡張（圧縮）は使わない。`tests/websocket_interop.py` が Python の websockets と相互接続して確かめる |
| `platform` | OS 依存部分（Linux 版。Kura では kura_rt が同じ関数を用意する）：UDP・TCP（TcpStream・TcpListener）のソケット（P2P の通信は IPv4、アプリ向けの Addr・SocketAddr6 は IPv6 も）、名前の解決（resolve_ipv4・resolve_all・Addr.resolve）、時刻、乱数、鍵の保管、LAN 内の自動検出、標準入力 |

版は「大・中・小」の 3 段で、通信形式を変える変更は「大」を上げます。ハンドシェイクで対応する「大」版を交換し、現行版と直前の版の 2 つに対応します。

Fumi は現在、`cbor` と `dht` の距離計算を使っています。Fumi の通信路（msquic による QUIC）を `transport`・`noise`・`endpoint` に移すのは、Fumi のフェーズC（Windows 版）と合わせて行う予定です（Fumi 側の設計書の更新が必要）。

```bash
cd packages/p2p-core && ../../target/release/tsr test
```
