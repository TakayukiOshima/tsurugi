#!/usr/bin/env python3
"""言語仕様の付録を実装から生成する。

  付録C（診断一覧）: コンパイラのソースに現れる (コード, メッセージID) の組と、locales/*.ftl の英日の文面
  付録D（標準ライブラリ API）: library/std の公開項目のシグネチャとドキュメントコメント

使い方: python3 scripts/gen_spec_appendix.py   （docs/spec/appendix-c-diagnostics.md と appendix-d-std-api.md を上書き）
"""
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def parse_ftl(path):
    out, cur, cur_attr = {}, None, None
    for raw in open(path, encoding="utf-8").read().splitlines():
        line = raw.rstrip()
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        indented = line[0] in " \t"
        t = line.lstrip()
        if indented and t.startswith(".") and "=" in t and cur:
            k = cur + t[: t.index("=")].strip()
            out[k] = t[t.index("=") + 1 :].strip()
            cur_attr = k
        elif indented:
            k = cur_attr or cur
            if k:
                out[k] = (out.get(k, "") + " " + t).strip()
        elif "=" in line:
            k = line[: line.index("=")].strip()
            out[k] = line[line.index("=") + 1 :].strip()
            cur, cur_attr = k, None
    return out


def catalog(lang):
    d = {}
    for f in sorted(os.listdir(os.path.join(ROOT, "locales", lang))):
        if f.endswith(".ftl"):
            d.update(parse_ftl(os.path.join(ROOT, "locales", lang, f)))
    return d


CATEGORY = [
    ("E0", "字句・構文"),
    ("E1", "名前解決・モジュール"),
    ("E2", "型検査・トレイト"),
    ("E3", "所有権・借用・初期化・ライフタイム"),
    ("E4", "コンパイル時評価"),
    ("E5", "unsafe・FFI"),
    ("E9", "コンパイラ内部エラー"),
    ("W", "警告"),
]

# 変数経由で渡されるため静的に拾えない組
EXTRA = [
    ("E0003", "syntax-bad-escape"),
    ("E0004", "syntax-bad-number"),
    ("E0010", "syntax-expected"),
    ("E0012", "syntax-expected-trait"),
    ("E0013", "syntax-chained-range"),
    ("E3007", "borrowck-missing-lifetime-ret"),
    ("E3007", "borrowck-missing-lifetime-ret-none"),
    ("E3012", "borrowck-assign-through-shared"),
    ("E3012", "borrowck-borrow-through-shared"),
    ("E3012", "borrowck-assign-through-const-ptr"),
]


def diagnostics():
    pairs = set(EXTRA)
    pat = re.compile(r'"([EW]\d{4})"\s*,\s*(?:if [^"]*\{\s*)?"([a-z0-9-]+)"')
    for d in ["crates/tsr_syntax/src", "crates/tsr_compiler/src", "crates/tsr_compiler/src/typeck", "crates/tsr_driver/src"]:
        for f in os.listdir(os.path.join(ROOT, d)):
            if f.endswith(".rs"):
                for m in pat.finditer(open(os.path.join(ROOT, d, f), encoding="utf-8").read()):
                    pairs.add((m.group(1), m.group(2)))
    return sorted(pairs)


def esc(s):
    return s.replace("|", "\\|").replace("\n", " ")


def gen_diagnostics():
    en, ja = catalog("en"), catalog("ja")
    explain = open(os.path.join(ROOT, "locales/ja/explain.txt"), encoding="utf-8").read()
    explained = set(re.findall(r"^## ([EW]\d{4})", explain, re.M))
    rows = diagnostics()
    out = [
        "# 付録C　診断一覧",
        "",
        "> この付録は `scripts/gen_spec_appendix.py` が実装（コンパイラのソースと `locales/*.ftl`）から生成する。直接編集しないこと。",
        "",
        "診断の構造・表示形式・言語の選び方は [第14章](14-diagnostics.md) を参照。`{ $name }` は差し込まれる値を表す。",
        "「説明」欄に ✓ がある診断は `tsr explain <コード>` で長い説明（原因・誤った例・正しい例）を表示できる。",
        "",
        f"収録数：{len(set(c for c, _ in rows))} コード、{len(rows)} 種類のメッセージ。",
        "",
    ]
    for prefix, title in CATEGORY:
        sel = [(c, m) for c, m in rows if c.startswith(prefix)]
        if not sel:
            continue
        out += [f"## {title}（{prefix}xxx）", "", "| コード | 日本語 | English | 説明 |", "|---|---|---|---|"]
        for c, m in sel:
            out.append(f"| {c} | {esc(ja.get(m, en.get(m, m)))} | {esc(en.get(m, m))} | {'✓' if c in explained else ''} |")
        out.append("")
    return "\n".join(out)


SIG_START = re.compile(r"^\s*(?:@\w+(?:\([^)]*\))?\s*)*pub\s+(?:unsafe\s+)?(fn|struct|enum|trait|type|const|use)\b")


def gen_std_api():
    std = os.path.join(ROOT, "library/std")
    out = [
        "# 付録D　標準ライブラリ API",
        "",
        "> この付録は `scripts/gen_spec_appendix.py` が `library/std` から生成する。直接編集しないこと。",
        "",
        "標準ライブラリの構成と規範的な要件は [第13章](13-stdlib.md) を参照。ここでは各モジュールの公開項目のシグネチャと説明を列挙する。"
        "`impl` ブロックの中の項目は、その `impl` の見出しの下に示す。`prim` モジュールは基本型の実装を一括生成したもので、`i32` の節で代表させる。",
        "",
    ]
    order = ["prelude", "option", "result", "cmp", "clone", "marker", "default", "convert", "ops", "iter", "mem", "ptr",
             "intrinsics", "meta", "fmt", "hash", "slice", "str", "string", "vec", "boxed", "rc", "cell", "collections",
             "error", "panic", "process", "env", "fs", "time", "thread", "sync", "sys", "prim"]
    files = [f[:-4] for f in sorted(os.listdir(std)) if f.endswith(".tsr") and f != "lib.tsr"]
    files = [f for f in order if f in files] + [f for f in files if f not in order]
    for mod in files:
        lines = open(os.path.join(std, mod + ".tsr"), encoding="utf-8").read().splitlines()
        moddoc = [l[3:].strip() for l in lines if l.startswith("//!")]
        out.append(f"## `std.{mod}`")
        out.append("")
        if moddoc:
            out.append(" ".join(moddoc))
            out.append("")
        items = []
        doc = []
        attrs = []
        impl_header = None
        depth = 0
        prim_seen_impls = 0
        for raw in lines:
            s = raw.strip()
            if depth == 0 and s.startswith("impl"):
                impl_header = s.rstrip("{").strip()
                if mod == "prim":
                    m = re.search(r"\bfor (\w+)$|^impl (\w+)$", impl_header)
                    ty = (m.group(1) or m.group(2)) if m else ""
                    if ty not in ("i32", "f64", "bool", "char", "()"):
                        impl_header = "__skip__"
                items.append(("impl", impl_header, []))
            if s.startswith("///"):
                doc.append(s[3:].strip())
            elif s.startswith("@") and not s.startswith("@lang") and depth <= 1:
                attrs.append(s)
            elif SIG_START.match(raw) or (depth == 1 and impl_header and re.match(r"^\s*fn\s|^\s*type\s|^\s*pub\s", raw) and not raw.strip().startswith("pub use")):
                sig = s
                sig = re.sub(r"\s*\{.*$", "", sig) if not sig.startswith("pub use") else sig
                sig = re.sub(r"^@\w+(\([^)]*\))?\s*", "", sig)
                pub_in_trait_impl = depth == 1
                if depth == 0 or pub_in_trait_impl:
                    entry = (sig, " ".join(doc), [a for a in attrs if a.startswith(("@track_caller", "@derive"))])
                    if depth == 0:
                        items.append(("item", entry, []))
                        if re.match(r"pub\s+trait\b", sig) and raw.rstrip().endswith("{"):
                            impl_header = "trait"
                    elif items:
                        items[-1][2].append(entry)
                doc, attrs = [], []
            elif s and not s.startswith("//"):
                if not s.startswith("@"):
                    doc, attrs = [], []
            depth += raw.count("{") - raw.count("}")
            if depth == 0 and impl_header and s.endswith("}") and not s.startswith("impl"):
                impl_header = None
            elif depth == 0 and impl_header and s.startswith("impl") and s.endswith("}"):
                impl_header = None
        i = 0
        while i < len(items):
            kind, a, b = items[i]
            i += 1
            if kind == "item" and a[0].startswith("pub use"):
                uses = [a[0]]
                while i < len(items) and items[i][0] == "item" and items[i][1][0].startswith("pub use"):
                    uses.append(items[i][1][0])
                    i += 1
                out += ["```tsurugi"] + uses + ["```", ""]
            elif kind == "item":
                sig, d, at = a
                out.append("```tsurugi")
                for x in at:
                    out.append(x)
                out.append(sig)
                out.append("```")
                if d:
                    out.append(d)
                out.append("")
                if b:
                    for msig, md, mat in b:
                        pre = (" ".join(mat) + " ") if mat else ""
                        out.append(f"- `{pre}{msig}`" + (f" — {md}" if md else ""))
                    out.append("")
            elif a != "__skip__":
                if not b:
                    out.append(f"- `{a}`")
                    continue
                out.append(f"**`{a}`**")
                out.append("")
                for sig, d, at in b:
                    pre = (" ".join(at) + " ") if at else ""
                    out.append(f"- `{pre}{sig}`" + (f" — {d}" if d else ""))
                out.append("")
        out.append("")
    text = "\n".join(out)
    return re.sub(r"\n{3,}", "\n\n", text)


if __name__ == "__main__":
    d = os.path.join(ROOT, "docs/spec")
    os.makedirs(d, exist_ok=True)
    open(os.path.join(d, "appendix-c-diagnostics.md"), "w", encoding="utf-8").write(gen_diagnostics() + "\n")
    open(os.path.join(d, "appendix-d-std-api.md"), "w", encoding="utf-8").write(gen_std_api() + "\n")
    print("generated docs/spec/appendix-c-diagnostics.md, docs/spec/appendix-d-std-api.md")
