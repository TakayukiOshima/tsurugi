# packaging

| ファイル | 用途 |
|---|---|
| `windows/AppxManifest.xml` | MSIX（自動起動の StartupTask、トースト通知の登録、ネットワーク機能の宣言）。Windows 版の組み立てで使う |
| `winget/Fumi.Messenger.yaml` | winget のマニフェスト（GitHub Releases の MSIX を参照、N-U-07） |
| `linux/fumi.desktop` | Linux のデスクトップ項目（画面を開く）。自動起動の項目は監視プロセスが `~/.config/autostart/` に作る |

Windows の MSIX は `tools/make-msix.py` で組み立て、`osslsigncode` で署名します（`--sign-cert`・`--sign-key`。Publisher は証明書の主体と同じにする）。

リリースの手順（開発者の手元）：

```bash
fumi release keygen release.key        # 初回だけ。表示された公開鍵を src/app/update.tsr の RELEASE_KEYS に入れる
fumi release sign release.key 0.2.0 fumi-linux-x86_64 fumi-windows-x64.exe Fumi_0.2.0_x64.msix \
     --url-base https://github.com/TakayukiOshima/tsurugi/releases/download/v0.2.0 --notes "…" [--critical]
# 名前で種類を決める：.msix は windows-x64-msix、.exe（または windows を含む名前）は windows-x64、それ以外は linux-x86_64
# できた fumi-release.json と fumi-release.json.sig を、パッケージと一緒に GitHub Releases へ載せる
```

鍵を交換するときは `--next-key new.key` を付けて古い鍵で署名します（アプリは古い鍵で検証できた新しい鍵だけを信頼に加えます）。
