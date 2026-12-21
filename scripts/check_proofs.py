#!/usr/bin/env python3
"""形式証明の検査（N-S-01・SR-12）。

- verify/lean/*.lean      : Lean 4（Mathlib なし）。Tsurugi の所有権コア計算体系の型安全性＝記憶安全性
- kura/verify/coq/*.v     : Coq。Kura の CDT（上限なし）と IPC fastpath/slowpath の一致

証明が通ること、sorry・Admitted・独自の公理がないこと（Lean は #print axioms、Coq は Print Assumptions）を確かめる。
ツールがなければその証明を飛ばして知らせる（--require を付けると失敗にする）。
Lean は環境変数 LEAN、PATH の lean、/opt/lean/*/bin/lean の順に探す。
"""
import glob
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REQUIRE = "--require" in sys.argv

# Coq：検査する主な定理（ファイル名, 定理名）
COQ_THEOREMS = [
    ("Cdt", "insert_child_wf"), ("Cdt", "unlink_wf"), ("Cdt", "revoke_wf"),
    ("Cdt", "revoke_complete"), ("Cdt", "revoke_removes_only_descendants"),
    ("Cdt", "revoke_idempotent"), ("Cdt", "descendants_closed"),
    ("Fastpath", "fastpath_equiv_strict"), ("Fastpath", "fastpath_equiv"),
    ("Fastpath", "replyrecv_fastpath_equiv_strict"), ("Fastpath", "replyrecv_fastpath_equiv"),
]
# Lean で許す公理（Lean の標準のもの。sorryAx は不可）
LEAN_AXIOMS = {"propext", "Quot.sound", "Classical.choice"}

FORBIDDEN = re.compile(r"\b(sorry|admit|Admitted|Axiom|axiom)\b")


def find_lean():
    if os.environ.get("LEAN"):
        return os.environ["LEAN"]
    p = shutil.which("lean")
    if p:
        return p
    cands = sorted(glob.glob("/opt/lean/*/bin/lean"))
    return cands[-1] if cands else None


def forbidden(path):
    """コメントを除いたコードに sorry・Admitted・独自の公理がないか（コメントは入れ子にしない前提）"""
    with open(path, encoding="utf-8") as f:
        text = f.read()
    if path.endswith(".lean"):
        text = re.sub(r"/-.*?-/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
        text = re.sub(r"--[^\n]*", "", text)
    else:
        text = re.sub(r"\(\*.*?\*\)", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    bad = []
    for i, line in enumerate(text.split("\n"), 1):
        if FORBIDDEN.search(line):
            bad.append(f"{os.path.relpath(path, ROOT)}:{i}: {line.strip()}")
    return bad


def skip(what):
    print(f"skip {what}")
    if REQUIRE:
        sys.exit(1)


def check_lean():
    files = sorted(glob.glob(os.path.join(ROOT, "verify", "lean", "*.lean")))
    lean = find_lean()
    if not lean:
        return skip("lean（lean が見つからない）")
    ok = True
    for f in files:
        bad = forbidden(f)
        if bad:
            print("\n".join(bad))
            ok = False
            continue
        r = subprocess.run([lean, f], capture_output=True, text=True, timeout=1200)
        out = r.stdout + r.stderr
        axioms = re.findall(r"depends on axioms: \[([^\]]*)\]", out)
        extra = set()
        for a in axioms:
            extra |= {x.strip() for x in a.split(",") if x.strip()} - LEAN_AXIOMS
        if r.returncode != 0 or "error" in out or not axioms or extra:
            print(out)
            print(f"FAIL {os.path.relpath(f, ROOT)}" + (f"（公理 {sorted(extra)}）" if extra else ""))
            ok = False
        else:
            print(f"ok   {os.path.relpath(f, ROOT)}（公理：{axioms[0] or 'なし'}）")
    return ok


def check_coq():
    src = os.path.join(ROOT, "kura", "verify", "coq")
    files = sorted(glob.glob(os.path.join(src, "*.v")))
    if not shutil.which("coqc"):
        return skip("coq（coqc が見つからない）")
    ok = True
    for f in files:
        bad = forbidden(f)
        if bad:
            print("\n".join(bad))
            ok = False
    if not ok:
        return False
    with tempfile.TemporaryDirectory() as tmp:
        for f in files:
            shutil.copy(f, tmp)
        for f in files:
            name = os.path.basename(f)
            r = subprocess.run(["coqc", "-Q", ".", "KuraVerify", name], cwd=tmp,
                               capture_output=True, text=True, timeout=1200)
            if r.returncode != 0:
                print(r.stdout + r.stderr)
                print(f"FAIL kura/verify/coq/{name}")
                return False
            print(f"ok   kura/verify/coq/{name}")
        mods = sorted({m for m, _ in COQ_THEOREMS})
        lines = [f"From KuraVerify Require {' '.join(mods)}."]
        lines += [f"Print Assumptions {m}.{t}." for m, t in COQ_THEOREMS]
        with open(os.path.join(tmp, "Check.v"), "w") as fh:
            fh.write("\n".join(lines) + "\n")
        r = subprocess.run(["coqc", "-Q", ".", "KuraVerify", "Check.v"], cwd=tmp,
                           capture_output=True, text=True, timeout=600)
        out = r.stdout + r.stderr
        closed = out.count("Closed under the global context")
        if r.returncode != 0 or closed != len(COQ_THEOREMS):
            print(out)
            print(f"FAIL Coq の定理が公理に依存している（閉じている定理 {closed}/{len(COQ_THEOREMS)}）")
            return False
        print(f"ok   Coq の定理 {closed} 個は公理なし（Closed under the global context）")
    return ok


def main():
    ok = check_lean() is not False
    ok = (check_coq() is not False) and ok
    if not ok:
        sys.exit(1)
    print("proofs ok")


if __name__ == "__main__":
    main()
