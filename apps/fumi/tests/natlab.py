#!/usr/bin/env python3
"""NAT の実験室：Linux のネットワーク名前空間と iptables で家庭のルーターを模擬し、
NAT の種類の組み合わせごとに、接続の経路（直接・中継）・届いたか・届くまでの時間を測る（要件 6.2、F-N-01〜05）。

  sudo python3 tests/natlab.py [--trials 3] [--json out.json] [組み合わせ ...]   # 例：cone-cone symmetric-symmetric

構成：インターネット役のブリッジ（203.0.113.0/24）に、公開アドレスの仲介役 carol（連絡先・中継）と、
alice・bob のルーター（またはホスト）をつなぐ。ルーターの内側は 10.1.0.0/24（alice）と 10.2.0.0/24（bob）。

NAT の種類（ホストごと）：
  public    ルーターなし（公開アドレス）
  forward   NAT ＋ 待受けのポートの転送（UPnP・PCP・NAT-PMP で開放できた、または手で転送した家庭のルーター）
  cone      NAT（Linux の MASQUERADE：宛先によらない対応付けとポートの保存、宛先ごとの受入れ。多くの家庭のルーター）
  symmetric NAT（MASQUERADE --random-fully：宛先ごとにポートが変わる。携帯回線や一部の企業網）

各試行：alice と bob を連絡先にした状態で起動し直し、alice から bob へ送って、bob に届くまでの時間と alice の表示する経路を記録する。
root と iproute2・iptables・conntrack が要る。
"""
import argparse, itertools, json, os, re, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e  # noqa: E402

PORT = 4433
WAN = "203.0.113"
KINDS = ("public", "forward", "cone", "symmetric")
DEFAULT_PAIRS = ["public-cone", "forward-cone", "cone-cone", "cone-symmetric", "symmetric-symmetric", "forward-symmetric"]
NS_PREFIX = "fumilab-"


def sh(*args, check=True):
    r = subprocess.run(list(args), capture_output=True, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f"{' '.join(args)}: {r.stderr.strip()}")
    return r


def ns_exec(ns, *args, check=True):
    return sh("ip", "netns", "exec", ns, *args, check=check)


class Lab:
    """名前空間の組み立てと後片付け。hosts は {名前: (種類, 番号)}"""

    def __init__(self):
        self.made = []

    def netns(self, name):
        ns = NS_PREFIX + name
        sh("ip", "netns", "del", ns, check=False)
        sh("ip", "netns", "add", ns)
        ns_exec(ns, "ip", "link", "set", "lo", "up")
        self.made.append(ns)
        return ns

    def link(self, ns_a, if_a, ns_b, if_b):
        tmp_a, tmp_b = f"t{len(self.made)}a{os.getpid() % 1000}", f"t{len(self.made)}b{os.getpid() % 1000}"
        sh("ip", "link", "add", tmp_a, "type", "veth", "peer", "name", tmp_b)
        sh("ip", "link", "set", tmp_a, "netns", ns_a)
        sh("ip", "link", "set", tmp_b, "netns", ns_b)
        ns_exec(ns_a, "ip", "link", "set", tmp_a, "name", if_a)
        ns_exec(ns_b, "ip", "link", "set", tmp_b, "name", if_b)
        ns_exec(ns_a, "ip", "link", "set", if_a, "up")
        ns_exec(ns_b, "ip", "link", "set", if_b, "up")

    def build(self, kind_a, kind_b):
        self.wan = self.netns("wan")
        ns_exec(self.wan, "ip", "link", "add", "br0", "type", "bridge")
        ns_exec(self.wan, "ip", "link", "set", "br0", "up")
        n = [0]

        def attach(ns, ifname, ip):
            n[0] += 1
            port = f"p{n[0]}"
            self.link(self.wan, port, ns, ifname)
            ns_exec(self.wan, "ip", "link", "set", port, "master", "br0")
            ns_exec(ns, "ip", "addr", "add", f"{ip}/24", "dev", ifname)

        self.hosts = {}
        m = self.netns("carol")
        attach(m, "eth0", f"{WAN}.10")
        self.hosts["carol"] = m
        for name, kind, idx in (("alice", kind_a, 1), ("bob", kind_b, 2)):
            h = self.netns(name)
            if kind == "public":
                attach(h, "eth0", f"{WAN}.{20 + idx}")
            else:
                r = self.netns(f"r{name}")
                attach(r, "wan", f"{WAN}.{30 + idx}")
                self.link(r, "lan", h, "eth0")
                ns_exec(r, "ip", "addr", "add", f"10.{idx}.0.1/24", "dev", "lan")
                ns_exec(r, "sysctl", "-qw", "net.ipv4.ip_forward=1")
                ns_exec(h, "ip", "addr", "add", f"10.{idx}.0.2/24", "dev", "eth0")
                ns_exec(h, "ip", "route", "add", "default", "via", f"10.{idx}.0.1")
                self.routers = getattr(self, "routers", {})
                self.routers[name] = (r, kind, idx)
            self.hosts[name] = h

    def set_open(self, on):
        """連絡先になる間だけ、どのルーターも待受けのポートを転送する（招待の交換は別の手段で行う前提）"""
        for name, (r, kind, idx) in getattr(self, "routers", {}).items():
            ns_exec(r, "iptables", "-t", "nat", "-F")
            masq = ["iptables", "-t", "nat", "-A", "POSTROUTING", "-o", "wan", "-j", "MASQUERADE"]
            if kind == "symmetric":
                masq.append("--random-fully")
            ns_exec(r, *masq)
            if on or kind == "forward":
                ns_exec(r, "iptables", "-t", "nat", "-A", "PREROUTING", "-i", "wan", "-p", "udp", "--dport", str(PORT),
                        "-j", "DNAT", "--to-destination", f"10.{idx}.0.2:{PORT}")
            ns_exec(r, "conntrack", "-F", check=False)

    def teardown(self):
        for ns in reversed(self.made):
            sh("ip", "netns", "pids", ns, check=False)
            for pid in sh("ip", "netns", "pids", ns, check=False).stdout.split():
                sh("kill", "-9", pid, check=False)
            sh("ip", "netns", "del", ns, check=False)
        self.made = []


class NsPeer(e2e.Peer):
    """名前空間の中で動かす Fumi"""

    def __init__(self, name, base, ns):
        super().__init__(name, base, {"FUMI_SETTINGS": "mdns.enabled=off;portmap.enabled=off"})
        self.ns = ns

    def start(self, port=PORT):
        import threading
        self.lines, self.idx = [], 0
        self.q = __import__("queue").Queue()
        self.proc = subprocess.Popen(["ip", "netns", "exec", self.ns, e2e.BIN, "run", "--bind", "0.0.0.0", "--port", str(port)], env=self.env,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
        threading.Thread(target=self._reader, daemon=True).start()
        self.wait(r"\[ready\] .* port=(\d+)", 30)
        self.port = port
        return self

    def saw(self, pattern):
        rx = re.compile(pattern)
        while not self.q.empty():
            self.lines.append(self.q.get())
        return next((l for l in self.lines if rx.search(l)), None)


def trial(lab, peers, n, timeout):
    """1 回の試行：alice と bob を起動し直して、alice から bob へ送る"""
    a, b, c = peers["alice"], peers["bob"], peers["carol"]
    for p in (a, b):
        if p.proc and p.proc.poll() is None:
            p.stop()
    lab.set_open(False)
    b.start()
    b.wait(r"\[conn\] carol direct", 30)
    a.start()
    a.wait(r"\[conn\] carol direct", 30)
    text = f"natlab-{n}-{os.urandom(3).hex()}"
    t0 = time.time()
    a.send(f"/msg bob {text}")
    delivered, path = None, None
    while time.time() - t0 < timeout:
        if delivered is None and b.saw(re.escape(f"[msg] alice: {text}")):
            delivered = time.time() - t0
        line = a.saw(r"\[conn\] bob (direct|relayed via carol)")
        if line and path is None:
            path = "direct" if " direct" in line else "relay"
        if delivered is not None and path is None and a.saw(r"預かり中 deposited"):
            path = "mailbox"
        if delivered is not None and path is not None:
            break
        time.sleep(0.1)
    # 中継で届いたら、直接の接続に移るか（中継でつながった後も直接を試し直す）を少し待って確かめる
    upgraded = False
    if path == "relay":
        t1 = time.time()
        while time.time() - t1 < 25:
            if a.saw(r"\[conn\] bob direct"):
                upgraded = True
                break
            time.sleep(0.2)
    return {"delivered": delivered is not None, "seconds": round(delivered, 1) if delivered is not None else None, "path": path or "none", "upgraded": upgraded}


def run_pair(pair, trials, timeout, base, relay=True):
    kind_a, kind_b = pair.split("-")
    lab = Lab()
    try:
        lab.build(kind_a, kind_b)
        peers = {n: NsPeer(n, base, lab.hosts[n]) for n in ("carol", "alice", "bob")}
        for p in peers.values():
            p.init()
        lab.set_open(True)
        for p in peers.values():
            p.start()
        e2e.befriend(peers["carol"], peers["alice"])
        e2e.befriend(peers["carol"], peers["bob"])
        e2e.befriend(peers["alice"], peers["bob"])
        for p in ("alice", "bob"):
            peers[p].ask("/set test.retry_secs 5", r"\[set\]")
        # 中継役は到達可能と判定されてから中継を引き受ける
        peers["carol"].ask("/status", r"\[status\] .*reachable=true", 60)
        if not relay:
            # 中継をしない仲介役：預かり配送だけで届くか（接続中の受信者へは預かった時点で渡す）
            peers["carol"].ask("/set relay.contacts off", r"\[set\]")
        results = []
        for i in range(trials):
            results.append(trial(lab, peers, i, timeout))
        for p in peers.values():
            p.stop()
        return results
    finally:
        lab.teardown()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("pairs", nargs="*", default=DEFAULT_PAIRS)
    ap.add_argument("--trials", type=int, default=3)
    ap.add_argument("--timeout", type=float, default=60)
    ap.add_argument("--json")
    ap.add_argument("--no-relay", action="store_true", help="carol does not relay (mailbox only)")
    args = ap.parse_args()
    if os.geteuid() != 0:
        sys.exit("natlab needs root (network namespaces and iptables)")
    for p in args.pairs:
        a, _, b = p.partition("-")
        if a not in KINDS or b not in KINDS:
            sys.exit(f"bad pair {p}; kinds are {', '.join(KINDS)}")
    out = {}
    base = tempfile.mkdtemp(prefix="fumi-natlab-")
    os.chmod(base, 0o755)
    print(f"{'alice-bob':<22}{'delivered':>10}{'direct':>8}{'relay':>7}{'mailbox':>9}{'median s':>10}{'→direct':>9}")
    for pair in args.pairs:
        try:
            rs = run_pair(pair, args.trials, args.timeout, os.path.join(base, pair), relay=not args.no_relay)
        except Exception as e:  # noqa: BLE001
            print(f"{pair:<22} error: {e}")
            out[pair] = {"error": str(e)}
            continue
        ok = [r for r in rs if r["delivered"]]
        secs = sorted(r["seconds"] for r in ok)
        med = secs[len(secs) // 2] if secs else None
        print(f"{pair:<22}{len(ok):>6}/{len(rs):<3}{sum(r['path'] == 'direct' for r in rs):>8}{sum(r['path'] == 'relay' for r in rs):>7}{sum(r['path'] == 'mailbox' for r in rs):>9}{med if med is not None else '-':>10}{sum(1 for r in rs if r.get('upgraded')):>9}")
        out[pair] = rs
    if args.json:
        with open(args.json, "w") as f:
            json.dump(out, f, indent=2)


if __name__ == "__main__":
    main()
