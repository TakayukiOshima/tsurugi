#!/usr/bin/env python3
"""Tsurugi の apps/fumi を、独立リポジトリ TakayukiOshima/Fumi へ反映する。

  python3 scripts/sync_fumi.py --fumi <Fumi リポジトリの作業ツリー> [--commit] [--check]

- apps/fumi の Git で管理しているファイルを写し、独立リポジトリで動くように次の箇所だけ書き換える
  （書き換えがひとつでも当てはまらなければ止まる。README などを直したら、この表も直す）
    Tsurugi.toml  p2p-core の場所を ../tsurugi/packages/p2p-core に
    README.md     ビルドの手順と p2p-core へのリンク
    .gitignore    Tsurugi.lock を管理しない（tsr が手元の絶対パスで書くため）
- Tsurugi.lock は写さない。Fumi のリポジトリにだけあるファイル（LICENSE）は残す。apps/fumi で消えたファイルは消す
- --commit：変更があれば、取り込んだ Tsurugi の版（Tsurugi-Commit:）と、前回からの apps/fumi の変更の一覧を書いて
  コミットする（押し出しは呼び出し側）。前回の版は Fumi の履歴の Tsurugi-Commit: から探す
- --check：Fumi の作業ツリーが、いまの apps/fumi から作ったものと一致するかだけを確かめる（一致しなければ終了コード 1）
"""
import argparse
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PREFIX = "apps/fumi/"
# Fumi のリポジトリにだけあるもの（写さず、消さない）
FUMI_ONLY = {"LICENSE"}
# 写さないもの
SKIP = {"Tsurugi.lock"}

EDITS = {
    "Tsurugi.toml": [
        ('p2p-core = { path = "../../packages/p2p-core" }',
         '# Tsurugi のリポジトリを ../tsurugi に置く（README「ビルド」）\np2p-core = { path = "../tsurugi/packages/p2p-core" }'),
    ],
    "README.md": [
        ("本ディレクトリは、", "このリポジトリは、"),
        ("必要なもの：Tsurugi コンパイラ（リポジトリのルートで `cargo build --release`）、",
         "必要なもの：Tsurugi コンパイラ（[TakayukiOshima/tsurugi](https://github.com/TakayukiOshima/tsurugi) を `../tsurugi` に取得し、"
         "そのルートで `cargo build --release`。P2P の共通基盤 p2p-core もこのリポジトリの `packages/p2p-core` を使います）、"),
        ("cd apps/fumi && ../../target/release/tsr build",
         "git clone https://github.com/TakayukiOshima/tsurugi ../tsurugi\n(cd ../tsurugi && cargo build --release)\n"
         "export TSR=$PWD/../tsurugi/target/release/tsr\n$TSR build"),
        ("cd apps/fumi/ui && npm ci", "cd ui && npm ci"),
        ("[p2p-core](../../packages/p2p-core/README.md)",
         "[p2p-core](https://github.com/TakayukiOshima/tsurugi/blob/main/packages/p2p-core/README.md)"),
    ],
    ".gitignore": [
        ("/winlibs\n", "/winlibs\n# tsr が手元の絶対パスで書くため、このリポジトリでは管理しない\nTsurugi.lock\n"),
    ],
}


def git(cwd, *args, check=True):
    r = subprocess.run(["git", *args], cwd=cwd, capture_output=True)
    if check and r.returncode != 0:
        sys.exit(f"git {' '.join(args)}: {r.stderr.decode(errors='replace').strip()}")
    return r.stdout


def exported():
    """apps/fumi の管理下のファイル → Fumi での内容"""
    out = {}
    for path in git(ROOT, "ls-files", "-z", PREFIX).decode().split("\0"):
        if not path:
            continue
        rel = path[len(PREFIX):]
        if rel in SKIP:
            continue
        data = git(ROOT, "show", f"HEAD:{path}")
        if rel in EDITS:
            text = data.decode()
            for old, new in EDITS[rel]:
                n = text.count(old)
                if n != 1:
                    sys.exit(f"sync_fumi: {rel}: expected exactly one {old!r}, found {n} (update EDITS in scripts/sync_fumi.py)")
                text = text.replace(old, new)
            data = text.encode()
        mode = git(ROOT, "ls-files", "-s", path).decode().split()[0]
        out[rel] = (data, mode == "100755")
    for rel in EDITS:
        if rel not in out:
            sys.exit(f"sync_fumi: {rel} is missing from {PREFIX}")
    return out


def tracked(fumi):
    return {p for p in git(fumi, "ls-files", "-z").decode().split("\0") if p}


def differences(fumi, files):
    """(書く・変えるファイル, 消すファイル)"""
    changed = []
    for rel, (data, exe) in sorted(files.items()):
        p = os.path.join(fumi, rel)
        if not os.path.isfile(p) or open(p, "rb").read() != data or bool(os.stat(p).st_mode & 0o111) != exe:
            changed.append(rel)
    removed = sorted(p for p in tracked(fumi) if p not in files and p not in FUMI_ONLY and not p.startswith(".github/"))
    return changed, removed


def last_synced(fumi):
    """Fumi の履歴で最後に取り込んだ Tsurugi の版"""
    log = git(fumi, "log", "-200", "--format=%(trailers:key=Tsurugi-Commit,valueonly)").decode().split()
    for sha in log:
        if subprocess.run(["git", "cat-file", "-e", f"{sha}^{{commit}}"], cwd=ROOT, capture_output=True).returncode == 0:
            return sha
    return None


def message(fumi, head):
    since = last_synced(fumi)
    rng = f"{since}..{head}" if since else f"-1 {head}"
    subjects = git(ROOT, "log", "--no-merges", "--format=- %s (%h)", *rng.split(), "--", PREFIX).decode().strip()
    title = f"Tsurugi の main の apps/fumi を取り込む（{head[:7]}）"
    body = subjects or "- （apps/fumi の変更の一覧はありません）"
    return f"{title}\n\n{body}\n\nTsurugi-Commit: {head}\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--fumi", required=True, help="Fumi リポジトリの作業ツリー")
    ap.add_argument("--commit", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--trailer", action="append", default=[], help="コミットに足す行（Co-Authored-By など）")
    a = ap.parse_args()
    fumi = os.path.abspath(a.fumi)
    files = exported()
    changed, removed = differences(fumi, files)
    for r in changed:
        print(f"update {r}")
    for r in removed:
        print(f"delete {r}")
    if a.check:
        sys.exit(1 if changed or removed else 0)
    if not changed and not removed:
        print("Fumi is up to date")
        return
    for rel in changed:
        data, exe = files[rel]
        p = os.path.join(fumi, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(data)
        os.chmod(p, 0o755 if exe else 0o644)
    for rel in removed:
        git(fumi, "rm", "-q", "--", rel)
    if a.commit:
        head = git(ROOT, "rev-parse", "HEAD").decode().strip()
        if changed:
            git(fumi, "add", "--", *changed)
        msg = message(fumi, head)
        if a.trailer:
            msg = msg + "".join(t + "\n" for t in a.trailer)
        r = subprocess.run(["git", "commit", "-q", "-F", "-"], cwd=fumi, input=msg.encode(), capture_output=True)
        if r.returncode != 0 and b"nothing to commit" not in r.stdout + r.stderr:
            sys.exit(f"git commit: {(r.stdout + r.stderr).decode(errors='replace').strip()}")
        print(git(fumi, "log", "-1", "--format=%h %s").decode().strip())


if __name__ == "__main__":
    main()
