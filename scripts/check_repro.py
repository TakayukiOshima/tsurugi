#!/usr/bin/env python3
"""再現可能なビルド（N-S-05）の検証。

リポジトリの作業ツリー（git が追跡するファイルと、追跡していない無視されないファイル）を、深さの異なる2つの
一時ディレクトリへ写し、同じ `tsr` でそれぞれビルドして、成果物がビット単位で一致することを確かめる。
2回目のビルドは環境（TZ・LANG・SOURCE_DATE_EPOCH・umask・時刻）も変える。

  python3 scripts/check_repro.py [--tsr PATH] [--quick] [--keep]

  --quick  単一ファイルの例と小さなパッケージだけ（数分）。既定ではパッケージをすべてビルドする
  --keep   一時ディレクトリを消さない（不一致を調べるとき）

検査するもの：
  - tests/run の単一ファイルのプログラム（デバッグ・リリース・Cranelift・LLVM・静的リンク）
  - すべてのパッケージ（Tsurugi.toml）の debug と release のビルド。Kura のカーネル・UEFI ローダ・サーバ、Tsumugi を含む
"""
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# 単一ファイルのビルドの組合せ（tsr build の引数）
SINGLE_MODES = [[], ["--release"], ["--backend=fast"], ["--backend=llvm"], ["--static"], ["--static", "--release"]]
SINGLE_FILES = ["async_basic.tsr", "threads.tsr", "process_supervisor.tsr", "task_group.tsr"]
QUICK_PACKAGES = ["kura/kernel", "kura/boot", "apps/fumi"]
# git が追跡しないが、ビルドの入力になる生成物（kura.py が開発用の鍵から作る公開鍵）。
# 手元になければ（CI など）固定の内容を置く
GENERATED_INPUTS = {
    "kura/boot/src/pubkey.tsr": "//! 再現性の検査用の公開鍵（scripts/check_repro.py）\npub const PUBKEY: [32]u8 = [" + ", ".join(["0x00"] * 32) + "]\n",
}


def files_to_copy():
    out = subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "-z"], cwd=ROOT, capture_output=True, check=True).stdout
    return [p for p in out.decode().split("\0") if p]


def make_tree(base, depth):
    d = os.path.join(base, *["d%d" % i for i in range(depth)], "tsurugi")
    for rel in files_to_copy():
        src = os.path.join(ROOT, rel)
        if not os.path.isfile(src):
            continue
        dst = os.path.join(d, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(src, dst)
    for rel, fallback in GENERATED_INPUTS.items():
        dst = os.path.join(d, rel)
        src = os.path.join(ROOT, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        if os.path.exists(src):
            shutil.copy2(src, dst)
        else:
            open(dst, "w").write(fallback)
    return d


def env_variant(i):
    e = dict(os.environ)
    e.pop("TSR_LANG", None)
    if i == 1:
        e.update(TZ="Asia/Tokyo", LANG="ja_JP.UTF-8", LC_ALL="C.UTF-8", SOURCE_DATE_EPOCH="1")
    else:
        e.update(TZ="UTC", LANG="C", LC_ALL="C", SOURCE_DATE_EPOCH=str(int(time.time())))
    return e


def run(cmd, cwd, env):
    r = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)
    return r.returncode == 0, r.stdout + r.stderr


def digest_dir(d):
    """ディレクトリの中の通常のファイル（相対パス → SHA-256）"""
    out = {}
    for root, _, names in os.walk(d):
        for n in names:
            p = os.path.join(root, n)
            if os.path.isfile(p) and not os.path.islink(p):
                out[os.path.relpath(p, d)] = hashlib.sha256(open(p, "rb").read()).hexdigest()
    return out


def packages(tree, quick):
    if quick:
        return QUICK_PACKAGES
    out = subprocess.run(["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split()
    pkgs = sorted(os.path.dirname(p) for p in out if p.endswith("Tsurugi.toml") and os.path.dirname(p))
    # ライブラリだけのパッケージ（src/lib.tsr があり src/main.tsr がない）は、依存する側のビルドで検査される
    def is_lib(p):
        return os.path.exists(os.path.join(tree, p, "src", "lib.tsr")) and not os.path.exists(os.path.join(tree, p, "src", "main.tsr"))
    # tests/ffi のパッケージは、suite の試験が先に作る C のライブラリ（c/）をリンクするので、単独ではビルドできない
    return [p for p in pkgs if not is_lib(p) and not p.startswith("tests/ffi/")]


def build_all(tree, i, tsr, quick, log):
    """tree の中でビルドし、{成果物の名前: SHA-256} を返す"""
    env = env_variant(i)
    os.umask(0o022 if i == 0 else 0o077)
    res = {}
    run_dir = os.path.join(tree, "tests", "run")
    for f in SINGLE_FILES:
        for m in SINGLE_MODES:
            ok, out = run([tsr, "build"] + m + [f], run_dir, env)
            exe = os.path.join(run_dir, f[:-4])
            key = "tests/run/%s %s" % (f, " ".join(m) or "(debug)")
            if not ok:
                log.append("build failed: %s\n%s" % (key, out))
                res[key] = "FAILED"
                continue
            res[key] = hashlib.sha256(open(exe, "rb").read()).hexdigest()
            os.remove(exe)
    for pkg in packages(tree, quick):
        d = os.path.join(tree, pkg)
        for prof in (["--release"], []):
            ok, out = run([tsr, "build"] + prof, d, env)
            name = "release" if prof else "debug"
            if not ok:
                log.append("build failed: %s %s\n%s" % (pkg, name, out[-2000:]))
                res["%s [%s]" % (pkg, name)] = "FAILED"
                continue
            tgt = os.path.join(d, "target", name)
            for rel, h in digest_dir(tgt).items():
                # 増分コンパイルの記録（指紋・キャッシュ）は、ビルドしたディレクトリとファイルの更新時刻を含むので比べない
                # （§15.4.1。成果物は使い回しても同じになる）
                if rel.split(os.sep)[0] == "incremental" or rel.endswith(".key") or os.sep + "thinlto-cache" + os.sep in os.sep + rel:
                    continue
                res["%s/target/%s/%s" % (pkg, name, rel)] = h
    return res


def main():
    args = sys.argv[1:]
    tsr = os.path.join(ROOT, "target", "release", "tsr")
    if "--tsr" in args:
        tsr = os.path.abspath(args[args.index("--tsr") + 1])
    quick = "--quick" in args
    keep = "--keep" in args
    base = tempfile.mkdtemp(prefix="tsr-repro-")
    log = []
    results = []
    try:
        for i, depth in enumerate((1, 4)):
            tree = make_tree(os.path.join(base, "t%d" % i), depth)
            t0 = time.time()
            results.append(build_all(tree, i, tsr, quick, log))
            print("tree %d (%s): %d artifacts in %.0f s" % (i, tree, len(results[-1]), time.time() - t0))
        a, b = results
        diff = sorted(k for k in set(a) | set(b) if a.get(k) != b.get(k))
        failed = sorted(k for k in a if a[k] == "FAILED")
        for l in log:
            print(l)
        for k in diff:
            print("DIFFERS %s\n  %s\n  %s" % (k, a.get(k, "(missing)"), b.get(k, "(missing)")))
        same = len([k for k in a if k in b and a[k] == b[k] and a[k] != "FAILED"])
        print("%d identical, %d differ, %d failed to build" % (same, len(diff), len(failed)))
        sys.exit(1 if diff or failed else 0)
    finally:
        if keep:
            print("kept %s" % base)
        else:
            shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
