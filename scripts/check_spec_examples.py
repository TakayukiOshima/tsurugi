#!/usr/bin/env python3
"""言語仕様書（docs/spec/*.md）のコード例を tsr で検査する。

  ```tsurugi で始まり `fn main` を含むブロック        … 完全なプログラム。`tsr run` で実行し、成功することを確かめる
  ```tsurugi の1行目が `// error: E3002` のブロック   … `tsr check` がそのコードのエラーを報告することを確かめる
  それ以外のブロック（省略記号 `…` を含むものを含む）… 断片として扱い、検査しない

使い方: python3 scripts/check_spec_examples.py [tsr のパス]
"""
import glob
import os
import re
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TSR = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target/release/tsr")


def blocks(path):
    text = open(path, encoding="utf-8").read()
    for m in re.finditer(r"^```tsurugi\n(.*?)^```", text, re.M | re.S):
        line = text[: m.start()].count("\n") + 1
        yield line, m.group(1)


def main():
    ok = fail = skipped = 0
    tmp = tempfile.mkdtemp()
    for path in sorted(glob.glob(os.path.join(ROOT, "docs/spec/[0-9]*.md"))):
        for line, code in blocks(path):
            where = f"{os.path.relpath(path, ROOT)}:{line}"
            first = code.split("\n", 1)[0]
            m = re.match(r"//\s*error:\s*([EW]\d{4})", first)
            if not m and ("fn main" not in code or "…" in code):
                skipped += 1
                continue
            src = os.path.join(tmp, "example.tsr")
            open(src, "w", encoding="utf-8").write(code)
            env = dict(os.environ, TSR_LANG="en", NO_COLOR="1")
            if m:
                r = subprocess.run([TSR, "check", src], capture_output=True, text=True, env=env, cwd=tmp)
                good = r.returncode != 0 and f"[{m.group(1)}]" in r.stderr
            else:
                r = subprocess.run([TSR, "run", src], capture_output=True, text=True, env=env, cwd=tmp, timeout=120, stdin=subprocess.DEVNULL)
                good = r.returncode == 0
            if good:
                ok += 1
            else:
                fail += 1
                print(f"FAIL {where}\n{r.stdout}{r.stderr}")
    print(f"{ok} passed, {fail} failed, {skipped} fragments skipped")
    sys.exit(1 if fail else 0)


if __name__ == "__main__":
    main()
