#!/usr/bin/env python3
"""LR-05：カーネルのケイパビリティ（Cap）は object/types.tsr の外で作れず・複製できないことを、コンパイラに確かめさせる。

カーネルのソースを一時ディレクトリに写し、types.tsr の外（object/cnode.tsr の末尾）に 1 つずつ違反を足してビルドし、
決まったエラーで止まることを確かめる。何も足さない写しはビルドが通ること（違反だけが理由で止まること）も確かめる。
"""
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
TSR = os.environ.get("TSR") or shutil.which("tsr") or os.path.join(ROOT, "target", "release", "tsr")
KURA = os.path.join(ROOT, "kura")

# (名前, 足すコード, 出るはずのエラーコード)
CASES = [
    ("forge a Cap from words", "pub fn lr05_bad(a: u64) -> Cap { Cap { w0: a, w1: 0 } }", "E1020"),
    ("rewrite the type/rights word", "pub fn lr05_bad(s: u64) { cte(s).cap.w0 = 0xFFFF_FFFF_FFFF_FFFF }", "E1020"),
    ("rewrite the badge word", "pub fn lr05_bad(s: u64) { cte(s).cap.w1 = 7 }", "E1020"),
    ("duplicate by copying out of a slot", "pub fn lr05_bad(s: u64, d: u64) { let c = cte(s).cap\n    cte(d).cap = c }", "E3"),
    ("use a Cap after moving it", "pub fn lr05_bad(d: u64, e: u64) { let c = Cap.null()\n    cte(d).cap = c\n    cte(e).cap = c }", "E3"),
    ("store a read-only view in a slot", "pub fn lr05_bad(s: u64, d: u64) { cte(d).cap = cte(s).cap.view() }", "E2001"),
    ("call the removed dup()", "pub fn lr05_bad(s: u64) -> Cap { cte(s).cap.dup() }", "E2036"),
    ("forge a view from words", "pub fn lr05_bad(a: u64) -> CapView { CapView { w0: a, w1: 0 } }", "E1020"),
]


def build(tmp, extra):
    p = os.path.join(tmp, "kernel", "src", "object", "cnode.tsr")
    with open(p + ".orig") as f:
        src = f.read()
    if "CapView" not in src.split("\n", 12)[-1]:
        src = src.replace("use kura_kernel.object.types.{Cap, ", "use kura_kernel.object.types.{Cap, CapView, ", 1)
    with open(p, "w") as f:
        f.write(src + "\n" + extra + "\n")
    r = subprocess.run([TSR, "build"], cwd=os.path.join(tmp, "kernel"), capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def main():
    tmp = tempfile.mkdtemp(prefix="lr05-")
    try:
        for d in ("kernel", "abi"):
            shutil.copytree(os.path.join(KURA, d), os.path.join(tmp, d), ignore=shutil.ignore_patterns("target", "build"))
        p = os.path.join(tmp, "kernel", "src", "object", "cnode.tsr")
        shutil.copy(p, p + ".orig")
        rc, out = build(tmp, "")
        if rc != 0:
            print(out)
            sys.exit("lr05: the unmodified kernel does not build")
        print("baseline           builds")
        bad = 0
        for name, code, want in CASES:
            rc, out = build(tmp, code)
            errs = sorted({l.split("[", 1)[1].split("]", 1)[0] for l in out.splitlines() if l.startswith("error[")})
            ok = rc != 0 and any(e.startswith(want) for e in errs)
            print(("REJECTED " if ok else "ACCEPTED ") + name + "  " + ",".join(errs))
            if not ok:
                bad += 1
        print("%d cases, %d not rejected" % (len(CASES), bad))
        sys.exit(1 if bad else 0)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
