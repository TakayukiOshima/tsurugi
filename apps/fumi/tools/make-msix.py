#!/usr/bin/env python3
"""Windows 版の MSIX パッケージを Linux 上で組み立てる（基本設計書 13.1・13.2、N-U-03）。

  tools/make-msix.py --version 0.2.0 --out Fumi_0.2.0_x64.msix [--publisher "CN=…"] \
      [--sign-cert cert.pem --sign-key key.pem]   # 署名（osslsigncode）。省略すると署名しない

中身：fumi.exe（target/x86_64-pc-windows-gnu/release、なければ debug）、msquic.dll・WebView2Loader.dll（winlibs/bin）、
ui/dist（画面）、packaging/windows/AppxManifest.xml（{Version} と Publisher を置き換える）、ロゴ（仮の単色の PNG）。

MSIX は ZIP に AppxManifest.xml・AppxBlockMap.xml（各ファイルの 64KB ごとの SHA-256）・[Content_Types].xml を入れたもの。
ファイルは無圧縮で入れる（ブロックの圧縮後の大きさを書かなくてよい）。署名は osslsigncode が AppxSignature.p7x を加える。
Windows はインストール時にこの署名（コード署名）を検証し、更新ではさらに監視プロセスが WinVerifyTrust で確かめる。
"""
import argparse, base64, hashlib, os, struct, subprocess, sys, zipfile, zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BLOCK = 65536

CONTENT_TYPES = {
    "exe": "application/x-msdownload", "dll": "application/x-msdownload", "html": "text/html", "js": "application/javascript",
    "css": "text/css", "png": "image/png", "json": "application/json", "txt": "text/plain",
}


def png(w, h, rgb):
    """単色の PNG"""
    raw = b"".join(b"\0" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def block_map(files):
    """AppxBlockMap.xml。files は (パッケージ内の名前, データ)。LfhSize はローカルファイルヘッダーの大きさ（30 + 名前の長さ）"""
    out = ['<?xml version="1.0" encoding="UTF-8"?>',
           '<BlockMap xmlns="http://schemas.microsoft.com/appx/2010/blockmap" HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">']
    for name, data in files:
        out.append(f'<File Name="{name.replace("/", chr(92))}" Size="{len(data)}" LfhSize="{30 + len(name.encode())}">')
        for i in range(0, max(len(data), 1), BLOCK):
            h = base64.b64encode(hashlib.sha256(data[i:i + BLOCK]).digest()).decode()
            out.append(f'<Block Hash="{h}"/>')
        out.append('</File>')
    out.append('</BlockMap>')
    return "\n".join(out).encode()


def content_types(files):
    exts = sorted({n.rsplit(".", 1)[-1].lower() for n, _ in files if "." in n})
    out = ['<?xml version="1.0" encoding="UTF-8"?>', '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">']
    for e in exts:
        if e == "xml":
            continue
        out.append(f'<Default Extension="{e}" ContentType="{CONTENT_TYPES.get(e, "application/octet-stream")}"/>')
    out.append('<Override PartName="/AppxManifest.xml" ContentType="application/vnd.ms-appx.manifest+xml"/>')
    out.append('<Override PartName="/AppxBlockMap.xml" ContentType="application/vnd.ms-appx.blockmap+xml"/>')
    out.append('</Types>')
    return "\n".join(out).encode()


def collect(args):
    exe = args.exe or next((p for p in (os.path.join(ROOT, "target", "x86_64-pc-windows-gnu", d, "fumi.exe") for d in ("release", "debug")) if os.path.exists(p)), None)
    if not exe:
        sys.exit("fumi.exe not found (tsr build --release --target=windows)")
    files = [("fumi.exe", open(exe, "rb").read())]
    for dll in ("msquic.dll", "WebView2Loader.dll"):
        p = os.path.join(ROOT, "winlibs", "bin", dll)
        if not os.path.exists(p):
            sys.exit(f"{p} not found (tools/build-winlibs.sh)")
        files.append((dll, open(p, "rb").read()))
    dist = os.path.join(ROOT, "ui", "dist")
    for name in sorted(os.listdir(dist)):
        files.append((f"ui/{name}", open(os.path.join(dist, name), "rb").read()))
    files.append(("assets/StoreLogo.png", png(50, 50, (45, 91, 215))))
    files.append(("assets/Square150x150Logo.png", png(150, 150, (45, 91, 215))))
    files.append(("assets/Square44x44Logo.png", png(44, 44, (45, 91, 215))))
    manifest = open(os.path.join(ROOT, "packaging", "windows", "AppxManifest.xml"), encoding="utf-8").read()
    v = args.version
    if v.count(".") == 2:
        v += ".0"
    manifest = manifest.replace('Version="{Version}.0"', f'Version="{v}"').replace("{Version}", args.version)
    if args.publisher:
        manifest = manifest.replace('Publisher="CN=Fumi Release"', f'Publisher="{args.publisher}"')
    files.append(("AppxManifest.xml", manifest.encode()))
    return files


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--exe")
    ap.add_argument("--publisher")
    ap.add_argument("--sign-cert")
    ap.add_argument("--sign-key")
    a = ap.parse_args()
    files = collect(a)
    unsigned = a.out + ".unsigned" if a.sign_cert else a.out
    with zipfile.ZipFile(unsigned, "w", zipfile.ZIP_STORED) as z:
        for name, data in files:
            z.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), data)
        z.writestr(zipfile.ZipInfo("AppxBlockMap.xml", (1980, 1, 1, 0, 0, 0)), block_map(files))
        z.writestr(zipfile.ZipInfo("[Content_Types].xml", (1980, 1, 1, 0, 0, 0)), content_types(files))
    if a.sign_cert:
        r = subprocess.run(["osslsigncode", "sign", "-certs", a.sign_cert, "-key", a.sign_key, "-h", "sha256", "-in", unsigned, "-out", a.out],
                           capture_output=True, text=True)
        os.remove(unsigned)
        if r.returncode != 0:
            sys.exit(r.stdout + r.stderr)
    print(f"wrote {a.out} ({len(files)} files{', signed' if a.sign_cert else ''})")


if __name__ == "__main__":
    main()
