#!/usr/bin/env python3
"""検証用 IR（LR-12、`tsr verify-ir`）の差分検査。

tests/verify/*.tsr を実行した出力（「関数名 引数… = 結果…」）と、同じファイルから出力した SMT-LIB2 の定義を
Z3 で評価した値を突き合わせる。どの行でも結果の葉が一致し、`.panics` が偽であること（実行は停止しなかった）を確かめる。
加えて、各ファイルの `// panics:` 行に書いた入力で `.panics` が真になることを確かめる。

  python3 scripts/check_verify_ir.py            （Z3 の Python 束縛 z3-solver が要る）
"""
import os
import re
import subprocess
import sys

try:
    from z3 import parse_smt2_string, simplify, is_true
except ImportError:
    sys.exit("check_verify_ir: z3 is not installed (python3 -m pip install z3-solver)")

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))


def headers(smt):
    """関数ごとの（引数の葉, 結果の葉, 列挙型）"""
    fns = {}
    cur = None
    for line in smt.splitlines():
        m = re.match(r"^; fn (\S+)$", line)
        if m:
            cur = fns.setdefault(m.group(1), {"params": [], "results": [], "enums": {}})
            continue
        if cur is None:
            continue
        m = re.match(r"^;   params: (.*)$", line)
        if m and m.group(1) != "(none)":
            cur["params"] = [tuple(p.split(": ", 1)) for p in m.group(1).split(", ")]
        m = re.match(r"^;   results: (.*)$", line)
        if m:
            cur["results"] = [tuple(p.split(" : ", 1)) for p in m.group(1).split(", ")]
        m = re.match(r"^;   enum (.*): (.*)$", line)
        if m:
            for kv in m.group(2).split(", "):
                k, v = kv.split(" = ")
                cur["enums"][k] = int(v)
    return fns


def lit(tok, sort, enums):
    """出力の字句を SMT の定数に（_ は 0）"""
    if sort == "Bool":
        return {"0": "false", "1": "true", "_": "false"}[tok]
    w = int(re.match(r"\(_ BitVec (\d+)\)", sort).group(1))
    if tok == "_":
        v = 0
    elif tok in enums:
        v = enums[tok]
    else:
        v = int(tok)
    return "(_ bv%d %d)" % (v % (1 << w), w)


def check_file(path):
    base = os.path.splitext(os.path.basename(path))[0]
    run = subprocess.run([TSR, "run", path], capture_output=True, text=True)
    if run.returncode != 0:
        return ["%s: run failed:\n%s%s" % (path, run.stdout, run.stderr)]
    ir = subprocess.run([TSR, "verify-ir", path], capture_output=True, text=True)
    if ir.returncode != 0:
        return ["%s: verify-ir failed:\n%s" % (path, ir.stderr)]
    smt = ir.stdout
    fns = headers(smt)
    asserts, what = [], []
    for line in run.stdout.splitlines():
        lhs, _, rhs = line.partition(" = ")
        toks = lhs.split()
        fname = "%s.%s" % (base, toks[0])
        f = fns.get(fname)
        if f is None:
            return ["%s: %s was not translated" % (path, fname)]
        args, res = toks[1:], rhs.split()
        if len(args) != len(f["params"]) or len(res) != len(f["results"]):
            return ["%s: line does not match the signature of %s: %s" % (path, fname, line)]
        call = " ".join(lit(t, s, f["enums"]) for t, (_, s) in zip(args, f["params"]))
        app = lambda n: "(%s %s)" % (n, call) if call else n
        for tok, (leaf, sort) in zip(res, f["results"]):
            if tok == "_":
                continue
            asserts.append("(assert (= %s %s))" % (app(leaf), lit(tok, sort, f["enums"])))
            what.append("%s: %s (leaf %s)" % (path, line, leaf))
        asserts.append("(assert (not %s))" % app(fname + ".panics"))
        what.append("%s: %s (panics should be false)" % (path, line))
    # `// panics: 関数 引数…` の入力では停止する
    for m in re.finditer(r"^// panics: (\S+) (.*)$", open(path).read(), re.M):
        fname = "%s.%s" % (base, m.group(1))
        f = fns[fname]
        call = " ".join(lit(t, s, f["enums"]) for t, (_, s) in zip(m.group(2).split(), f["params"]))
        asserts.append("(assert (%s.panics %s))" % (fname, call))
        what.append("%s: %s %s (panics should be true)" % (path, m.group(1), m.group(2)))
    vs = parse_smt2_string(smt + "\n".join(asserts))
    fails = [what[i] for i in range(len(vs)) if not is_true(simplify(vs[i]))]
    print("%s: %d checks, %d failed" % (os.path.relpath(path, ROOT), len(what), len(fails)))
    return fails


def main():
    d = os.path.join(ROOT, "tests", "verify")
    fails = []
    for n in sorted(os.listdir(d)):
        if n.endswith(".tsr"):
            fails += check_file(os.path.join(d, n))
    for f in fails:
        print("FAIL", f)
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
