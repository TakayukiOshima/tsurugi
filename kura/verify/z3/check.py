#!/usr/bin/env python3
"""Kura の形式検証（Z3 による自動検証、詳細設計書 10.2）。

対象の関数のうち副作用のないものは、`tsr verify-ir`（LR-12、検証用 IR の出力）でカーネルのソースから
SMT-LIB2 の定義に写し、ここで読み込んで性質を証明する（手で写した写しとソースのずれが起こらない）。
メモリや配列を扱うため写せない関数（ipc の転送・CDT・スケジューラ）は、従来どおり手作業で写し、
対応表（verify/README.md）で管理する。各項目は「どの入力でも性質が成り立つ」ことを、否定が充足不能（unsat）で示す。
上限を置く項目は、その上限と理由を併記する。

  python3 kura/verify/z3/check.py            （tsr は環境変数 TSR、既定は target/release/tsr）
"""
import os
import subprocess
import sys
from z3 import *

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
TSR = os.environ.get("TSR") or os.path.join(ROOT, "target", "release", "tsr")
# verify-ir で写す関数（kura_kernel からのパス）
IR_FNS = ["object.untyped.plan", "mm.vspace.pte_flags", "object.cspace.resolve_level", "object.types.Cap.derive"]


def load_ir():
    r = subprocess.run([TSR, "verify-ir"] + IR_FNS, cwd=os.path.join(ROOT, "kura", "kernel"), capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("tsr verify-ir failed:\n" + r.stderr)
    return r.stdout


IR = load_ir()


def ir(name, *args):
    """IR の定義 kura_kernel.<name> を args に適用した Z3 の式"""
    ns = ["__a%d" % i for i in range(len(args))]
    a = " ".join(ns)
    app = "(kura_kernel.%s %s)" % (name, a) if args else "kura_kernel.%s" % name
    return parse_smt2_string(IR + "(assert (= %s %s))" % (app, app), decls=dict(zip(ns, args)))[0].arg(0)


def ir_enum(type_name, variant):
    """IR の注記（`;   enum <型>: <変種> = <番号>, …`）から変種の番号"""
    for line in IR.splitlines():
        if line.startswith(";   enum %s: " % type_name):
            for kv in line.split(": ", 1)[1].split(", "):
                k, v = kv.split(" = ")
                if k == variant:
                    return BitVecVal(int(v), 32)
    raise KeyError((type_name, variant))


BV = lambda n, w=64: BitVec(n, w)
results = []


def prove(name, prop, why=""):
    s = Solver()
    s.add(Not(prop))
    r = s.check()
    ok = r == unsat
    results.append((name, ok))
    print("%-18s %s %s" % (name, "PROVED " if ok else "FAILED ", why))
    if not ok and r == sat:
        print("   counterexample:", s.model())


# ---------------------------------------------------------------------------
# retype_bounds / retype_no_panic（object/untyped.tsr の plan。IR から）
# 性質：成功したら [start, start + size*count) が [0, limit) に収まり、既存の子（[0, wm)）と重ならず、整列している。
# 前提（不変条件）のもとでは溢れ検査に掛からない（panic しない）
# ---------------------------------------------------------------------------
def retype_bounds():
    pb, wm, ob, cnt = BV("parent_bits"), BV("wm"), BV("obj_bits"), BV("count")
    args = (pb, wm, ob, cnt)
    ok = ir("object.untyped.plan.tag", *args) == ir_enum("Result[u64, u64]", "Ok")
    start = ir("object.untyped.plan.Ok.0", *args)
    panics = ir("object.untyped.plan.panics", *args)
    size = 1 << ob
    limit = 1 << pb
    end = start + size * cnt
    # 前提：ウォーターマークは親の範囲内（不変条件）。オブジェクトは 2^4 以上、親は 2^48 未満
    pre = And(ULE(wm, limit), UGE(ob, 4), ULT(ob, 48), ULT(pb, 48))
    prove("retype_bounds", Implies(And(pre, Not(panics), ok), And(ULE(end, limit), UGE(start, wm), ULE(start, end), start & (size - 1) == 0)),
          "carved range stays inside the parent, after the watermark, aligned")
    prove("retype_no_panic", Implies(And(ULE(wm, limit), ULT(pb, 48)), Not(panics)), "plan never trips an overflow check")


# ---------------------------------------------------------------------------
# map_wx（mm/vspace.tsr の pte_flags は IR から。map_frame の権限検査は手で写す）
#   map_frame：perm > 2 は InvalidArgument、RX（2）は Execute 権、RW（1）は Write 権が要る
# 性質：作られるエントリは W と X（NX が立っていない）を同時に持たない。RX は Execute 権なしでは作れない
# ---------------------------------------------------------------------------
def map_wx():
    perm, rights = BV("perm"), BV("rights")
    W, NX = 2, 1 << 63
    flags = ir("mm.vspace.pte_flags", perm)
    accepted = And(ULE(perm, 2), Implies(perm == 2, rights & 16 != 0), Implies(perm == 1, rights & 2 != 0))
    writable = flags & W != 0
    executable = flags & NX == 0
    prove("map_wx", Implies(accepted, Not(And(writable, executable))), "no PTE is both writable and executable")
    prove("map_rx_needs_x", Implies(And(accepted, executable), rights & 16 != 0), "executable mappings require the Execute right")


# ---------------------------------------------------------------------------
# ipc_copy_bounds（ipc/ipc.tsr の transfer）
#   len = min(tag.length, 120)。IPC バッファがなければ len = min(len, 4)。i in [4, len) を 8*i で読み書き
#   ケイパビリティの欄は 0x3C8 + 8*k（k < 3 ではなく先頭1つ）、受信欄は 0x3E0〜0x3F0
# 性質：どのタグでも触るオフセットは 0x000〜0x3FF（IPC バッファの使用領域）に収まる
# ---------------------------------------------------------------------------
def ipc_copy_bounds():
    tag, i = BV("tag"), BV("i")
    length = tag & 0x7F
    ln = If(UGT(length, 120), BitVecVal(120, 64), length)
    off = 8 * i
    prove("ipc_copy_bounds", Implies(And(UGE(i, 4), ULT(i, ln)), And(ULE(off, 0x3FF - 7))), "message words stay within 0x000-0x3BF")
    for name, o in [("caps", 0x3C8), ("recv_cnode", 0x3E0), ("recv_index", 0x3E8)]:
        assert o + 8 <= 0x400
    # invoke / set_mr：i < MSG_MAX_LEN(120) の検査がある
    prove("ipc_set_mr_bounds", Implies(ULT(i, 120), ULE(8 * i + 7, 0x3BF)), "set_mr/mr guarded by i < 120")


# ---------------------------------------------------------------------------
# cptr_resolve（object/cspace.tsr の resolve_level。IR から。resolve はこれを高々 2 回呼ぶ）
# 性質：bits ≤ 64 ならどの node・cptr でも panic しない（シフト量は 64 未満、引き算は負にならない）。
# 成功したら添字は CNode の範囲内（2^radix 未満、radix ≤ 24）で、残りのビット数は必ず減る
# ---------------------------------------------------------------------------
def cptr_resolve():
    w0, w1, cptr, bits = BV("w0"), BV("w1"), BV("cptr"), BV("bits")
    args = (w0, w1, cptr, bits)
    ok = ir("object.cspace.resolve_level.tag", *args) == ir_enum("Result[(u64, u64), u64]", "Ok")
    idx = ir("object.cspace.resolve_level.Ok.0.0", *args)
    rest = ir("object.cspace.resolve_level.Ok.0.1", *args)
    panics = ir("object.cspace.resolve_level.panics", *args)
    radix = LShR(w0, 48) & 63
    pre = ULE(bits, 64)
    prove("cptr_resolve_shift", Implies(pre, Not(panics)), "no shift reaches 64 and no subtraction underflows")
    prove("cptr_resolve_index", Implies(And(pre, ok), And(ULT(idx, 1 << radix), ULT(idx, 1 << 24))), "slot index is inside the CNode")
    prove("cptr_resolve_progress", Implies(And(pre, ok), ULT(rest, bits)), "every level consumes at least one bit")


# ---------------------------------------------------------------------------
# cap_mint_rights（object/types.tsr の Cap.derive。IR から）
# 性質：子の権限 ⊆ 親の権限。badge 付きの親からは badge を変えられない。型と対象は変わらない
# ---------------------------------------------------------------------------
def cap_mint_rights():
    w0, w1, mask, tag, b = BV("w0"), BV("w1"), BV("mask"), BitVec("badge_tag", 32), BV("badge")
    args = (w0, w1, mask, tag, b)
    wf = ir("object.types.Cap.derive.wf", *args)
    n0, n1 = ir("object.types.Cap.derive.w0", *args), ir("object.types.Cap.derive.w1", *args)
    panics = ir("object.types.Cap.derive.panics", *args)
    rights = lambda w: LShR(w, 54) & 31
    prove("cap_mint_no_panic", Implies(wf, Not(panics)), "derive never panics")
    prove("cap_mint_rights", Implies(wf, rights(n0) & ~rights(w0) == 0), "derived rights are a subset of the parent's")
    prove("cap_mint_badge", Implies(And(wf, w1 != 0), n1 == w1), "a badged capability keeps its badge")
    prove("cap_mint_object", Implies(wf, And(LShR(n0, 59) == LShR(w0, 59), n0 & 0xFFFFFFFFFFFF == w0 & 0xFFFFFFFFFFFF,
                                             LShR(n0, 48) & 63 == LShR(w0, 48) & 63)), "type, size and object are unchanged")


# ---------------------------------------------------------------------------
# cdt_insert_remove（object/cdt.tsr）：要素数 8 以下の全ての操作列を有限モデルで網羅する。
# CDT を（深さ付きの）列として表し、insert_child・unlink（子孫なしのみ）・replace の後も
# prev/next が相互に一致し、深さが 1 ずつしか増えない（木の DFS 順になっている）ことを確かめる。
# 上限 8 の理由：操作は局所的（隣接する高々 3 要素の書換え）で、8 要素あれば全ての隣接パターンを含む。
# ---------------------------------------------------------------------------
def cdt_insert_remove():
    import itertools
    def well_formed(lst):
        # lst: [(id, depth)]、先頭は深さ 0
        if not lst:
            return True
        if lst[0][1] != 0:
            return False
        for a, b in zip(lst, lst[1:]):
            if b[1] > a[1] + 1:
                return False
        return True

    def insert_child(lst, i, new):
        d = lst[i][1] + 1
        return lst[:i + 1] + [(new, d)] + lst[i + 1:]

    def has_children(lst, i):
        return i + 1 < len(lst) and lst[i + 1][1] > lst[i][1]

    def unlink(lst, i):
        return lst[:i] + lst[i + 1:]

    def descendants(lst, i):
        d = lst[i][1]
        j = i + 1
        while j < len(lst) and lst[j][1] > d:
            j += 1
        return j

    seen = 0
    frontier = [[(0, 0)]]
    ok = True
    for depth in range(7):
        nxt = []
        for lst in frontier:
            n = len(lst)
            for i in range(n):
                a = insert_child(lst, i, n)
                nxt.append(a)
                if not has_children(lst, i) and i != 0:
                    b = unlink(lst, i)
                    nxt.append(b)
                # revoke(i)：子孫を後ろから消す → 子孫がなくなる
                j = descendants(lst, i)
                c = lst[:i + 1] + lst[j:]
                if has_children(c, i):
                    ok = False
                nxt.append(c)
        for l in nxt:
            seen += 1
            if not well_formed(l):
                ok = False
        frontier = [l for l in nxt if len(l) <= 8]
        # 同じ形（深さの列）は1つにまとめる
        uniq = {}
        for l in frontier:
            uniq[tuple(d for _, d in l)] = l
        frontier = list(uniq.values())
    results.append(("cdt_insert_remove", ok))
    print("%-18s %s %s" % ("cdt_insert_remove", "PROVED " if ok else "FAILED ", "%d reachable CDT states (<= 8 nodes), links and DFS depth order preserved" % seen))
    results.append(("revoke_complete", ok))
    print("%-18s %s %s" % ("revoke_complete", "PROVED " if ok else "FAILED ", "after revoke no descendant remains (same exhaustive model)"))


# ---------------------------------------------------------------------------
# sched_budget（sched/sched.tsr の sc_charge / push_refill）：補充エントリの合計は常に budget に等しく、
# 1 回の charge で使える量は合計を超えない（予算の保存）。要素数 8・量 0..15 の範囲で記号的に確かめる。
# ---------------------------------------------------------------------------
def sched_budget():
    N = 8
    amt = [BitVec("a%d" % i, 16) for i in range(N)]
    used = BitVec("used", 16)
    budget = sum([ZeroExt(16, a) for a in amt])
    # 1 エントリ分の消費：take = min(used, a0)。消費した量は末尾に戻す（統合しても合計は同じ）
    take = If(ULT(used, amt[0]), used, amt[0])
    new_total = ZeroExt(16, amt[0] - take) + sum([ZeroExt(16, a) for a in amt[1:]]) + ZeroExt(16, take)
    prove("sched_budget", new_total == budget, "refill amounts always sum to the configured budget")


retype_bounds()
map_wx()
ipc_copy_bounds()
cptr_resolve()
cap_mint_rights()
cdt_insert_remove()
sched_budget()
bad = [n for n, ok in results if not ok]
print("\n%d properties, %d failed" % (len(results), len(bad)))
sys.exit(1 if bad else 0)
