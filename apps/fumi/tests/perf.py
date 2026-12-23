#!/usr/bin/env python3
"""性能の測定（要件 9.2 の N-P-01〜07、詳細設計書 16 章の仮想ネットワーク試験）。

  sudo python3 tests/perf.py [--messages 100] [--idle 300] [--file-mb 200] [--rate 100] [--json out.json]

tests/natlab.py と同じネットワーク名前空間に、公開アドレスの alice・bob・carol を置き、リリース版（target/release/fumi）で測る。
回線は各ホストの送信側を tc（tbf）で --rate Mbit/s に絞る（家庭の回線を想定）。遅延は加えない（netem が使えない環境があるため）。

  N-P-01 メッセージ到達時間：alice から bob へ --messages 通を 1 通ずつ送り、送信から bob の表示までの 95 パーセンタイル
  N-P-02 接続成立率：tests/natlab.py で測る（ここでは扱わない）
  N-P-03 起動から操作可能まで：コアを起動してから API（conversations.list）が答えるまで
  N-P-04 常駐時のメモリ：受信待ちのコアの RSS（画面を閉じた状態。WebView2 は含まない）
  N-P-05 常駐時の CPU：--idle 秒の受信待ちの間の平均 CPU 使用率
  N-P-06 常駐時の通信量：受信待ちの送受信バイト数を 1 分ごとに数え、起動直後の 1 分を除いた平均を 1 日あたりに換算
         （--idle は 180 秒以上にする。15 分ごとの DHT の経路表の更新と、10 分で接続を閉じた後まで含めるなら 1020 秒以上）
  N-P-07 ファイル転送速度：--file-mb MB の転送の速さを回線の速さと比べる
"""
import argparse, json, os, re, socket, statistics, subprocess, sys, tempfile, threading, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault("FUMI_BIN", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "target", "release", "fumi"))
import e2e  # noqa: E402
import natlab  # noqa: E402

TARGETS = {"N-P-01": "95% ≤ 500 ms", "N-P-03": "≤ 2 s", "N-P-04": "core ≤ 40 MB (all ≤ 150 MB)", "N-P-05": "< 1 %",
           "N-P-06": "≤ 50 MB/day", "N-P-07": "≥ 80 % of link"}


class PerfPeer(natlab.NsPeer):
    """出力の各行に受け取った時刻を付ける"""

    def __init__(self, name, base, ns):
        super().__init__(name, base, ns)
        self.env["FUMI_RPC_ANY_CLIENT"] = "1"
        self.env["FUMI_DOWNLOADS"] = os.path.join(base, f"dl-{name}")
        self.stamps = []

    def _reader(self):
        for line in self.proc.stdout:
            line = line.rstrip("\n")
            self.stamps.append((time.time(), line))
            self.q.put(line)

    def first_after(self, t0, pattern):
        rx = re.compile(pattern)
        return next((t for t, l in list(self.stamps) if t >= t0 and rx.search(l)), None)

    def pid(self):
        return self.proc.pid


def rpc_ready(sock, timeout=10):
    """API が conversations.list に答えるまで待つ"""
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            r = e2e.Rpc(sock)
            r.call("conversations.list")
            return True
        except (OSError, EOFError, AssertionError):
            time.sleep(0.01)
    return False


def proc_stat(pid):
    with open(f"/proc/{pid}/stat") as f:
        parts = f.read().rsplit(")", 1)[1].split()
    return int(parts[11]) + int(parts[12])


def rss_mb(pid):
    with open(f"/proc/{pid}/status") as f:
        for l in f:
            if l.startswith("VmRSS:"):
                return int(l.split()[1]) / 1024
    return 0.0


def link_bytes(ns):
    out = natlab.ns_exec(ns, "cat", "/proc/net/dev").stdout
    for l in out.splitlines():
        if l.strip().startswith("eth0:"):
            f = l.split(":", 1)[1].split()
            return int(f[0]) + int(f[8])
    return 0


def shape(ns, rate):
    """送信側の速さを絞る（tbf）。遅延（netem）はこの試験環境のカーネルにないため加えない"""
    natlab.ns_exec(ns, "tc", "qdisc", "replace", "dev", "eth0", "root", "tbf", "rate", f"{rate}mbit", "burst", "64kb", "latency", "100ms")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--messages", type=int, default=100)
    ap.add_argument("--idle", type=int, default=300)
    ap.add_argument("--file-mb", type=int, default=200)
    ap.add_argument("--rate", type=int, default=100, help="link rate in Mbit/s")
    ap.add_argument("--json")
    args = ap.parse_args()
    if os.geteuid() != 0:
        sys.exit("perf needs root (network namespaces and tc)")
    if not os.path.exists(e2e.BIN):
        sys.exit(f"{e2e.BIN} not found (tsr build --release)")
    base = tempfile.mkdtemp(prefix="fumi-perf-")
    os.chmod(base, 0o755)
    lab = natlab.Lab()
    res = {}
    try:
        lab.build("public", "public")
        a, b, c = (PerfPeer(n, base, lab.hosts[n]) for n in ("alice", "bob", "carol"))
        for p in (a, b, c):
            p.init()
            p.start()
        for ns in (lab.hosts["alice"], lab.hosts["bob"], lab.hosts["carol"]):
            shape(ns, args.rate)
        e2e.befriend(c, a)
        e2e.befriend(c, b)
        e2e.befriend(a, b)
        time.sleep(3)

        # N-P-01：1 通ずつ送り、届くまでの時間
        lat = []
        for i in range(args.messages):
            tag = f"perf-{i}-{os.urandom(2).hex()}"
            t0 = time.time()
            a.send(f"/msg bob {tag}")
            deadline = t0 + 10
            while time.time() < deadline:
                t = b.first_after(t0, re.escape(f"[msg] alice: {tag}"))
                if t:
                    lat.append((t - t0) * 1000)
                    break
                time.sleep(0.002)
            time.sleep(0.05)
        lat.sort()
        p95 = lat[int(len(lat) * 0.95) - 1] if lat else None
        res["N-P-01"] = {"delivered": len(lat), "sent": args.messages, "p50_ms": round(statistics.median(lat), 1) if lat else None,
                         "p95_ms": round(p95, 1) if p95 else None, "ok": bool(lat) and len(lat) == args.messages and p95 <= 500}

        # N-P-07：ファイル転送の速さ
        big = os.path.join(base, "transfer.bin")
        with open(big, "wb") as f:
            f.write(os.urandom(args.file_mb * 1048576))
        t0 = time.time()
        a.send(f"/send bob {big}")
        offer = b.wait(r"\[file\] alice: transfer.bin", 120)
        # 50MB 以上は受信側の承認を待つ（F-F-03）。承認してから届くまでを測る
        fid = re.search(r"#(\w+)", offer).group(1)
        t_offer = time.time()
        b.send(f"/getfile {fid}")
        b.wait(r"\[file\] transfer.bin を受信しました", 300)
        t_done = b.first_after(t0, r"\[file\] transfer.bin を受信しました")
        mbps = args.file_mb * 8 * 1.048576 / (t_done - t_offer)
        res["N-P-07"] = {"mb": args.file_mb, "seconds": round(t_done - t_offer, 1), "mbit_s": round(mbps, 1), "link_mbit_s": args.rate,
                         "ratio": round(mbps / args.rate, 2), "ok": mbps / args.rate >= 0.8}

        # N-P-03：コアを起動し直して、API が答えるまで（履歴のある状態）
        a.stop()
        sock = os.path.join(a.home, "fumi.sock")
        t0 = time.time()
        a.start()
        ok = rpc_ready(sock)
        startup = time.time() - t0
        res["N-P-03"] = {"seconds": round(startup, 2), "ok": ok and startup <= 2}

        # N-P-04〜06：受信待ち（連絡先 2 件と接続中、画面なし）
        a.wait(r"\[conn\] (bob|carol) direct", 30)
        time.sleep(10)
        pid = a.pid()
        cpu0, bytes0, t0 = proc_stat(pid), link_bytes(lab.hosts["alice"]), time.time()
        peak = 0.0
        minutes, last_b, last_t = [], bytes0, t0
        while time.time() - t0 < args.idle:
            time.sleep(1)
            peak = max(peak, rss_mb(pid))
            if time.time() - last_t >= 60:
                nb = link_bytes(lab.hosts["alice"])
                minutes.append(nb - last_b)
                last_b, last_t = nb, time.time()
        cpu1, bytes1, t1 = proc_stat(pid), link_bytes(lab.hosts["alice"]), time.time()
        hz = os.sysconf("SC_CLK_TCK")
        cpu = (cpu1 - cpu0) / hz / (t1 - t0) * 100
        per_day = (bytes1 - bytes0) / (t1 - t0) * 86400 / 1048576
        res["N-P-04"] = {"rss_mb": round(rss_mb(pid), 1), "peak_mb": round(peak, 1), "ok": peak <= 40}
        res["N-P-05"] = {"cpu_percent": round(cpu, 3), "window_s": round(t1 - t0), "ok": cpu < 1}
        # 起動直後の 1 分（預かりの回収・連絡先の控え・DHT の登録）を除いた、定常の 1 分あたりの平均から 1 日分を見積もる。
        # 接続は 10 分やり取りがないと閉じる（基本設計書 7.4）ので、窓には「接続を保つ間」と「閉じた後（DHT だけ）」の両方が入る
        steady = statistics.mean(minutes[1:]) * 1440 / 1048576 if len(minutes) > 1 else per_day
        res["N-P-06"] = {"steady_mb_per_day": round(steady, 2), "window_mb_per_day": round(per_day, 2), "startup_minute_bytes": minutes[0] if minutes else None,
                         "bytes_per_minute": minutes, "ok": steady <= 50}
        # 受信待ちの間の接続の出入り（調査用）
        for p in (a, b, c):
            res.setdefault("conn_log", {})[p.name] = [f"{t - t0:.0f}s {l}" for t, l in p.stamps if t >= t0 and "[conn]" in l]
            p.stop()
    finally:
        lab.teardown()
    for k in sorted(res):
        if k == "conn_log":
            for n, ls in res[k].items():
                for l in ls:
                    print(f"  {n}: {l}")
            continue
        v = dict(res[k])
        ok = v.pop("ok")
        print(f"{k}  {'ok  ' if ok else 'MISS'}  target {TARGETS[k]:<28} {json.dumps(v, ensure_ascii=False)}")
    if args.json:
        with open(args.json, "w") as f:
            json.dump(res, f, indent=2)


if __name__ == "__main__":
    main()
