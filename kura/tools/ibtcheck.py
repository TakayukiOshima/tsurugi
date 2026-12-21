#!/usr/bin/env python3
"""IBT（Intel CET の間接分岐の追跡）とシャドースタック（SHSTK）の静的な検査（SR-05）。

CET が有効な CPU では、間接 call・jmp（notrack を除く）と割込み・syscall の行き先が endbr64 でなければ #CP になる。
この環境の QEMU（TCG）は CET を持たないため、ビルドした ELF を調べて、行き先になりうるアドレスがすべて endbr64 で
始まることを確かめる。

調べるもの：
  1. .note.gnu.property（PT_GNU_PROPERTY）の GNU_PROPERTY_X86_FEATURE_1_AND に IBT があること
  2. 入口（e_entry）
  3. R_X86_64_RELATIVE の再配置の値（PIE のカーネルの関数ポインタ・割込みの表）のうち、実行できるセグメントを指すもの
  4. 書込み・読取専用のセグメントにある 8 バイト境界の値のうち、実行できるセクションの記号の先頭に一致するもの
     （静的リンクのプログラムの関数ポインタ・vtable）
  5. コードの中で作るアドレス（`lea sym(%rip)`、位置独立でないコードの即値 `mov $sym`）のうち、関数（STT_FUNC）の先頭を指すもの
  6. notrack の付かない間接 jmp・call の数（参考に表示する。行き先は 3〜5 で調べる）

シャドースタックを使うプログラム（Kura のユーザのプログラム。`--shstk`）では、さらに：
  7. .note.gnu.property に SHSTK があること（リンカはすべての入力が持つビットだけを残すので、対応していない
     オブジェクト・アセンブリが混ざると消える）
  8. シャドースタックと食い違う書き方がないこと：戻り先を積んで ret で飛ぶ（push の直後の ret）、
     シャドースタックを直接操作する命令（incssp・rstorssp・saveprevssp・wrss・setssbsy・clrssbsy。ユーザには
     WRSS を許していないので、使えば #CP・#GP になる）

使い方：ibtcheck.py [--shstk] ELF...（違反があれば終了コード 1）
        ibtcheck.py --selftest（clang で小さなプログラムを作って、検査が違反を見つけることを確かめる）
"""
import os
import re
import struct
import subprocess
import sys
import tempfile

ENDBR64 = b"\xf3\x0f\x1e\xfa"
PT_LOAD = 1
PT_GNU_PROPERTY = 0x6474E553
PF_X = 1
SHF_EXECINSTR = 4
SHT_SYMTAB = 2
SHT_RELA = 4
R_X86_64_RELATIVE = 8
GNU_PROPERTY_X86_FEATURE_1_AND = 0xC0000002
FEATURE_IBT = 1
FEATURE_SHSTK = 2
# 位置独立な実行形式（PIE）では絶対アドレスは再配置（relative_targets）で作るので、命令の即値は関数のアドレスにならない
ET_DYN = 3
SHSTK_OPS = ("incssp", "rstorssp", "saveprevssp", "wrss", "wruss", "setssbsy", "clrssbsy")


class Elf:
    def __init__(self, data):
        self.d = data
        if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
            raise ValueError("not an ELF64 little-endian file")
        self.etype = struct.unpack_from("<H", data, 16)[0]
        (self.entry, phoff, shoff) = struct.unpack_from("<QQQ", data, 24)
        (phentsize, phnum, shentsize, shnum, shstrndx) = struct.unpack_from("<HHHHH", data, 54)
        self.phdrs = []
        for i in range(phnum):
            t, fl, off, va, _pa, fsz, msz, _al = struct.unpack_from("<IIQQQQQQ", data, phoff + i * phentsize)
            self.phdrs.append((t, fl, off, va, fsz, msz))
        self.shdrs = []
        for i in range(shnum):
            nm, t, fl, addr, off, size, link, info, _al, ent = struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * shentsize)
            self.shdrs.append(dict(name=nm, type=t, flags=fl, addr=addr, off=off, size=size, link=link, entsize=ent))
        if shstrndx < len(self.shdrs):
            s = self.shdrs[shstrndx]
            for h in self.shdrs:
                h["name"] = self.cstr(s["off"] + h["name"])

    def cstr(self, off):
        e = self.d.index(b"\0", off)
        return self.d[off:e].decode("latin-1")

    def exec_ranges(self):
        return [(va, va + msz) for (t, fl, off, va, fsz, msz) in self.phdrs if t == PT_LOAD and fl & PF_X]

    def is_exec(self, a):
        return any(lo <= a < hi for lo, hi in self.exec_ranges())

    def read(self, va, n):
        for (t, fl, off, pva, fsz, msz) in self.phdrs:
            if t == PT_LOAD and pva <= va and va + n <= pva + fsz:
                return self.d[off + va - pva: off + va - pva + n]
        return None

    def x86_features(self):
        for (t, fl, off, va, fsz, msz) in self.phdrs:
            if t != PT_GNU_PROPERTY:
                continue
            o, end = off, off + fsz
            while o + 16 <= end:
                namesz, descsz, typ = struct.unpack_from("<III", self.d, o)
                desc = o + 12 + ((namesz + 3) & ~3)
                if typ == 5 and self.d[o + 12:o + 16] == b"GNU\0":
                    q = desc
                    while q + 8 <= desc + descsz:
                        pt, sz = struct.unpack_from("<II", self.d, q)
                        if pt == GNU_PROPERTY_X86_FEATURE_1_AND and sz >= 4:
                            return struct.unpack_from("<I", self.d, q + 8)[0]
                        q += 8 + ((sz + 7) & ~7)
                o = desc + ((descsz + 7) & ~7)
        return 0

    def symbols(self):
        """(名前, 値, 種類) の一覧（実行できるセクションにあるもの）"""
        out = []
        for s in self.shdrs:
            if s["type"] != SHT_SYMTAB:
                continue
            strtab = self.shdrs[s["link"]]
            for i in range(s["size"] // 24):
                nm, info, _other, shndx, val, _sz = struct.unpack_from("<IBBHQQ", self.d, s["off"] + i * 24)
                typ = info & 15
                if typ not in (0, 2) or shndx == 0 or shndx >= len(self.shdrs):
                    continue
                if not self.shdrs[shndx]["flags"] & SHF_EXECINSTR:
                    continue
                name = self.cstr(strtab["off"] + nm)
                if not name or name.startswith(".L") or name == "$x":
                    continue
                out.append((name, val, typ))
        return out

    def relative_targets(self):
        out = []
        for s in self.shdrs:
            if s["type"] != SHT_RELA:
                continue
            for i in range(s["size"] // 24):
                off, info, add = struct.unpack_from("<QQq", self.d, s["off"] + i * 24)
                if info & 0xFFFFFFFF == R_X86_64_RELATIVE and self.is_exec(add):
                    out.append((add, "relocation at 0x%x" % off))
        return out

    def data_pointer_targets(self, syms):
        starts = {}
        for name, val, typ in syms:
            starts.setdefault(val, name)
        out = []
        for (t, fl, off, va, fsz, msz) in self.phdrs:
            if t != PT_LOAD or fl & PF_X:
                continue
            a = (va + 7) & ~7
            while a + 8 <= va + fsz:
                v = struct.unpack_from("<Q", self.d, off + a - va)[0]
                if v in starts:
                    out.append((v, "pointer to %s at 0x%x" % (starts[v], a)))
                a += 8
        return out


def objdump_lines(path):
    r = subprocess.run(["objdump", "-d", "--no-show-raw-insn", "-M", "att", path], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(r.stderr)
    return r.stdout.splitlines()


def lea_targets(lines, funcs):
    out = []
    pat = re.compile(r"^\s*([0-9a-f]+):\s+lea\S*\s+.*\(%rip\).*#\s*([0-9a-f]+)\s*<([^>+]+)>")
    for l in lines:
        m = pat.match(l)
        if m:
            tgt = int(m.group(2), 16)
            if tgt in funcs:
                out.append((tgt, "lea of %s at 0x%s" % (m.group(3), m.group(1))))
    return out


def immediate_targets(lines, funcs):
    """位置独立でないコードは関数のアドレスを即値で作る（`mov $0x401230,%eax` など）。
    アドレスを値として作れるのは mov・movabs・push の即値だけなので、ほかの命令（test・imul・and など）の即値は
    たまたま関数の先頭と同じ値でも数えない（例：CR0 の WP ビット 0x10000、1 日の秒数 0x15180）"""
    out = []
    pat = re.compile(r"\$0x([0-9a-f]+)")
    op = re.compile(r"^\s*[0-9a-f]+:\s+(mov[a-z]*|push[a-z]*)\s")
    for l in lines:
        if "$0x" not in l or not op.match(l):
            continue
        for m in pat.finditer(l):
            v = int(m.group(1), 16)
            if v in funcs:
                out.append((v, "immediate at 0x%s" % l.split(":")[0].strip()))
    return out


def tracked_indirect_branches(lines):
    n = 0
    for l in lines:
        if re.search(r"\s(jmp|call)q?\s+\*", l) and "notrack" not in l:
            n += 1
    return n


def shstk_errors(lines):
    """シャドースタックと食い違う命令の並び（8）"""
    errors = []
    prev = ""
    for l in lines:
        m = re.match(r"^\s*[0-9a-f]+:\s+(\S.*)$", l)
        ins = m.group(1).strip() if m else ""
        # notrack・bnd などの前置きを飛ばした命令の名前
        words = [w for w in ins.split() if w not in ("notrack", "bnd", "lock", "rep", "repz", "repnz")]
        op = words[0] if words else ""
        if op.rstrip("qd") in SHSTK_OPS or op in SHSTK_OPS:
            errors.append("shadow-stack instruction: %s" % l.strip())
        if op in ("ret", "retq") and prev.startswith("push"):
            errors.append("ret used as a jump after push: %s" % l.strip())
        if ins:
            prev = op
    return errors


def check(path, quiet=False, shstk=False):
    data = open(path, "rb").read()
    e = Elf(data)
    errors = []
    if not e.x86_features() & FEATURE_IBT:
        errors.append("no IBT in .note.gnu.property (PT_GNU_PROPERTY)")
    if shstk and not e.x86_features() & FEATURE_SHSTK:
        errors.append("no SHSTK in .note.gnu.property (PT_GNU_PROPERTY)")
    syms = e.symbols()
    funcs = {val for _n, val, typ in syms if typ == 2}
    lines = objdump_lines(path)
    if shstk:
        errors += shstk_errors(lines)
    targets = [(e.entry, "entry point")] + e.relative_targets() + e.data_pointer_targets(syms) + lea_targets(lines, funcs) + (immediate_targets(lines, funcs) if e.etype != ET_DYN else [])
    seen = set()
    for addr, why in targets:
        if addr in seen:
            continue
        seen.add(addr)
        if not e.is_exec(addr):
            if why == "entry point":
                errors.append("entry point 0x%x is not executable" % addr)
            continue
        if e.read(addr, 4) != ENDBR64:
            errors.append("0x%x does not start with endbr64 (%s)" % (addr, why))
    if not quiet:
        status = "ok" if not errors else "FAILED"
        print("ibtcheck: %s: %s (%d indirect-branch targets, %d tracked indirect jmp/call%s)" % (os.path.basename(path), status, len(seen), tracked_indirect_branches(lines), ", shadow stack" if shstk else ""))
        for x in errors[:20]:
            print("  " + x)
        if len(errors) > 20:
            print("  ... and %d more" % (len(errors) - 20))
    return errors


SELFTEST_C = r"""
typedef int (*fp)(int);
static int twice(int x) { return 2 * x; }
static int thrice(int x) { return 3 * x; }
fp table[2] = { twice, thrice };
__attribute__((noinline)) int apply(fp f, int x) { return f(x); }
static int quad(int x) { return 4 * x; }
fp slot;
void _start(void) {
    slot = quad;
    volatile int r = apply(table[1], 7) + apply(twice, 1) + apply(slot, 2);
    (void)r;
    for (;;) {}
}
"""

# 間接分岐の行き先なのに endbr64 のない入口（データの表から指す）と、IBT の性質の注記
SELFTEST_ASM = r"""
    .text
    .globl stub
    .type stub, @function
stub:
    ret
    .data
    .p2align 3
    .quad stub
    .section .note.gnu.property, "a"
    .p2align 3
    .long 4
    .long 16
    .long 5
    .asciz "GNU"
    .long 0xc0000002
    .long 4
    .long 1
    .long 0
"""

# シャドースタックと食い違う書き方：戻り先を積んで ret で飛ぶ（SHSTK の性質の注記は付けてある）
SELFTEST_PUSHRET = r"""
    .text
    .globl jumper
    .type jumper, @function
jumper:
    endbr64
    pushq %rdi
    ret
    .section .note.gnu.property, "a"
    .p2align 3
    .long 4
    .long 16
    .long 5
    .asciz "GNU"
    .long 0xc0000002
    .long 4
    .long 3
    .long 0
"""


def selftest():
    with tempfile.TemporaryDirectory() as d:
        c = os.path.join(d, "t.c")
        open(c, "w").write(SELFTEST_C)
        def link(out, cflags, extra=()):
            subprocess.run(["clang", "--target=x86_64-unknown-none-elf", "-O1", "-ffreestanding", "-fno-pic", "-nostdlib", "-static",
                            "-fuse-ld=lld", "-Wl,-e,_start"] + cflags + [c] + list(extra) + ["-o", out], check=True)
        good = os.path.join(d, "good")
        link(good, ["-fcf-protection=branch"])
        assert check(good) == [], "IBT build should pass"
        bad = os.path.join(d, "bad")
        link(bad, ["-fcf-protection=none"])
        errs = check(bad)
        assert any("note.gnu.property" in x for x in errs), errs
        assert any("endbr64" in x for x in errs), errs
        assert any("immediate" in x for x in errs), errs
        # 性質の注記は付いているが、データから指す入口に endbr64 がない（アセンブリの書き忘れ）
        s = os.path.join(d, "stub.s")
        open(s, "w").write(SELFTEST_ASM)
        mixed = os.path.join(d, "mixed")
        link(mixed, ["-fcf-protection=branch"], [s])
        errs = check(mixed)
        assert any("pointer to stub" in x for x in errs) and not any("note.gnu.property" in x for x in errs), errs
        # シャドースタック：full で作れば通る。branch だけなら注記に SHSTK がない
        full = os.path.join(d, "full")
        link(full, ["-fcf-protection=full"])
        assert check(full, shstk=True) == [], "full build should pass the shadow-stack check"
        errs = check(good, shstk=True)
        assert any("no SHSTK" in x for x in errs), errs
        # push の直後の ret（戻り先を積んで飛ぶ）は見つける
        s2 = os.path.join(d, "pushret.s")
        open(s2, "w").write(SELFTEST_PUSHRET)
        pr = os.path.join(d, "pushret")
        link(pr, ["-fcf-protection=full"], [s2])
        errs = check(pr, shstk=True)
        assert any("ret used as a jump" in x for x in errs) and not any("no SHSTK" in x for x in errs), errs
    print("ibtcheck: selftest passed")


def main():
    args = sys.argv[1:]
    if args == ["--selftest"]:
        selftest()
        return
    if not args:
        print(__doc__)
        sys.exit(2)
    shstk = "--shstk" in args
    bad = 0
    for p in [a for a in args if a != "--shstk"]:
        if check(p, shstk=shstk):
            bad += 1
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
