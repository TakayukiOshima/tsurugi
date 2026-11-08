#!/usr/bin/env python3
"""標準ベンチマーク：Tsurugi（tsr build --release、LLVM -O2）と C（clang -O2）を比べる（N-P-01〜03）。
ratio = Tsurugi / C の実行時間、check = 検査あり / 検査なし（overflow=wrap）、rss = 最大常駐メモリの比"""
import os, subprocess, sys, time, math
here = os.path.dirname(os.path.abspath(__file__))
os.chdir(here)
tsr = os.environ.get("TSR", "../target/release/tsr")
os.makedirs("out", exist_ok=True)

def build(b):
    subprocess.run(["clang", "-O2", "-o", f"out/{b}.c.exe", f"{b}.c", "-lm"], check=True)
    for tag, env in (("tsr", {}), ("wrap", {"TSR_OVERFLOW": "wrap"})):
        subprocess.run([tsr, "build", "--release", f"{b}.tsr"], check=True, env={**os.environ, **env}, stdout=subprocess.DEVNULL)
        os.replace(b, f"out/{b}.{tag}.exe")

def run(exe, reps=3):
    best, rss, out = 1e9, 0, b""
    for _ in range(reps):
        t = time.perf_counter()
        p = subprocess.Popen([exe], stdout=subprocess.PIPE)
        out = p.stdout.read()
        _, _, ru = os.wait4(p.pid, 0)
        best = min(best, time.perf_counter() - t)
        rss = max(rss, ru.ru_maxrss)
    return best, rss, out

rows = []
print(f"{'bench':10} {'C (s)':>8} {'Tsurugi':>8} {'no-check':>8} {'ratio':>6} {'check':>6} {'rss':>6}")
for b in sys.argv[1:] or ["fib", "sieve", "nbody", "hashing"]:
    build(b)
    c, crss, co = run(f"out/{b}.c.exe")
    s, srss, so = run(f"out/{b}.tsr.exe")
    w, _, _ = run(f"out/{b}.wrap.exe")
    same = co.split()[:1] == so.split()[:1] or co[:10] == so[:10]
    rows.append((s / c, s / w, srss / crss))
    print(f"{b:10} {c:8.3f} {s:8.3f} {w:8.3f} {s/c:6.2f} {s/w:6.2f} {srss/crss:6.2f}" + ("" if same else "  (output differs!)"))
g = lambda i: math.exp(sum(math.log(r[i]) for r in rows) / len(rows))
print(f"{'geomean':10} {'':8} {'':8} {'':8} {g(0):6.2f} {g(1):6.2f} {g(2):6.2f}")
