#!/usr/bin/env python3
"""Fumi のエンドツーエンド試験（フェーズB）。

実際の fumi プロセスを複数起動し、ループバック上の QUIC で通信させる。
IPv6 を無効にしたカーネル（ipv6.disable=1）では msquic がデュアルスタックの
ソケットを作れないため、tests/tools/v4shim.c を LD_PRELOAD で読み込む。

  python3 tests/e2e.py [--bin target/debug/fumi] [scenario ...]
"""
import os, re, subprocess, sys, tempfile, threading, time, queue, shutil

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "debug", "fumi")
SHIM = os.path.join(ROOT, "target", "libv4shim.so")

def ipv6_available():
    return os.path.exists("/proc/net/if_inet6")

class Peer:
    def __init__(self, name, base, env_extra=None):
        self.name = name
        self.home = os.path.join(base, name)
        self.env = dict(os.environ)
        self.env["FUMI_HOME"] = self.home
        self.env["FUMI_STAY"] = "1"
        self.env["FUMI_ARGON2_MEM"] = "8388608"
        self.env["TSR_BACKTRACE"] = "1"
        # mDNS はループバックだけで行い、ポート開放は対応する試験以外では行わない
        self.env["FUMI_SETTINGS"] = "mdns.iface=127.0.0.1;portmap.enabled=off"
        if not ipv6_available():
            self.env["LD_PRELOAD"] = SHIM
        if env_extra:
            self.env.update(env_extra)
        self.proc = None
        self.lines = []
        self.q = queue.Queue()
        self.port = None
        self.idx = 0

    def init(self):
        out = subprocess.run([BIN, "init", "--name", self.name], env=self.env, capture_output=True, text=True, timeout=60)
        assert out.returncode == 0, out.stderr + out.stdout
        m = re.search(r"\[phrase\] (.+)", out.stdout)
        self.phrase = m.group(1) if m else None
        return out.stdout

    def start(self, port=0):
        self.proc = subprocess.Popen([BIN, "run", "--bind", "127.0.0.1", "--port", str(port)], env=self.env,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
        threading.Thread(target=self._reader, daemon=True).start()
        line = self.wait(r"\[ready\] .* port=(\d+)", 30)
        self.port = int(re.search(r"port=(\d+)", line).group(1))
        return self

    def _reader(self):
        for line in self.proc.stdout:
            line = line.rstrip("\n")
            if os.environ.get("E2E_VERBOSE"):
                print(f"  {self.name}| {line}", flush=True)
            self.q.put(line)

    def send(self, cmd):
        if os.environ.get("E2E_VERBOSE"):
            print(f"  {self.name}> {cmd}", flush=True)
        self.proc.stdin.write(cmd + "\n")
        self.proc.stdin.flush()

    def wait(self, pattern, timeout=20):
        """pattern に一致する行を待つ（以前に読んだ行も含めて探す）"""
        rx = re.compile(pattern)
        deadline = time.time() + timeout
        while True:
            while self.idx < len(self.lines):
                l = self.lines[self.idx]
                self.idx += 1
                if rx.search(l):
                    return l
            left = deadline - time.time()
            if left <= 0:
                raise AssertionError(f"{self.name}: timed out waiting for /{pattern}/\n--- last output:\n" + "\n".join(self.lines[-30:]))
            try:
                self.lines.append(self.q.get(timeout=min(left, 0.5)))
            except queue.Empty:
                if self.proc.poll() is not None:
                    raise AssertionError(f"{self.name}: process exited ({self.proc.returncode})\n" + "\n".join(self.lines[-30:]))

    def ask(self, cmd, pattern, timeout=20):
        self.send(cmd)
        return self.wait(pattern, timeout)

    def stop(self):
        if self.proc and self.proc.poll() is None:
            try:
                self.send("/quit")
                self.proc.wait(timeout=10)
            except Exception:
                self.proc.kill()
        self.proc = None


def befriend(a, b):
    """a が招待コードを作り、b が受け入れる"""
    code = a.ask("/invite", r"\[invite\] (fumi:\S+)").split()[-1]
    b.send(f"/accept {code}")
    a.wait(rf"\[contact\] {b.name} を連絡先に追加しました", 30)
    b.wait(rf"\[conn\] {a.name} direct", 30)


def scenario_direct(base):
    """1対1：招待、直接接続、送受信、到達・既読、編集・取り消し、安全番号、再起動後の継続"""
    a = Peer("alice", base); b = Peer("bob", base)
    a.init(); b.init()
    a.start(); b.start()
    try:
        befriend(a, b)
        b.send("/msg alice こんにちは、Fumi です")
        a.wait(r"\[msg\] bob: こんにちは、Fumi です")
        b.wait(r"\[status\] \w+ 到達 delivered")
        sa = a.ask("/safety bob", r"\[safety\] bob ([\d ]+)").split("bob ")[1]
        sb = b.ask("/safety alice", r"\[safety\] alice ([\d ]+)").split("alice ")[1]
        assert sa == sb and len(sa.replace(" ", "")) == 60, (sa, sb)
        a.send("/read bob")
        b.wait(r"\[status\] \w+ 既読 read")
        mid = a.ask("/msg bob 返信します", r"\[sent\] #(\w+)").split("#")[1]
        b.wait(r"\[msg\] alice: 返信します")
        a.send(f"/edit bob {mid} 返信しました")
        b.wait(r"\[edit\] alice \w+: 返信しました")
        a.send(f"/delete bob {mid}")
        b.wait(r"\[delete\] alice")
        b.send("/history alice")
        b.wait(r"\[history\] #\w+ me: こんにちは、Fumi です \[既読 read\]")
        # 再起動しても鍵と履歴が残り、続けて送れる
        b.stop(); b.start()
        b.wait(r"\[conn\] alice direct", 30)
        b.send("/msg alice 再起動しました")
        a.wait(r"\[msg\] bob: 再起動しました")
        a.send("/search 再起動")
        a.wait(r"\[found\] #\w+ 再起動しました")
    finally:
        a.stop(); b.stop()


def scenario_relay_and_mailbox(base):
    """中継（直接つながらない2台）と預かり配送（相手がオフライン）"""
    a = Peer("alice", base); b = Peer("bob", base); c = Peer("carol", base)
    for p in (a, b, c): p.init()
    for p in (a, b, c): p.start()
    try:
        befriend(c, a)
        befriend(c, b)
        befriend(a, b)
        # alice と bob の直接接続を禁止して NAT の内側を模擬する
        a.ask("/set debug.deny_direct bob", r"\[set\]")
        b.ask("/set debug.deny_direct alice", r"\[set\]")
        a.ask("/set test.retry_secs 5", r"\[set\]")
        b.ask("/set test.retry_secs 5", r"\[set\]")
        b.stop(); b.start()
        b.wait(r"\[conn\] carol direct", 30)
        a.wait(r"\[conn\] bob offline", 30)
        a.send("/msg bob 中継で届きますか")
        b.wait(r"\[msg\] alice: 中継で届きますか", 40)
        a.wait(r"\[conn\] bob relayed via carol", 40)
        a.wait(r"\[status\] \w+ 到達 delivered", 40)
        c.ask("/status", r"\[status\] .*reachable=true probes=[1-9]")
        c.wait(r"\[relay\] (alice|bob): \d+ bytes")
        # bob がオフラインの間に送ると carol が預かる
        b.stop()
        a.wait(r"\[conn\] bob offline \(relay closed\)", 20)
        time.sleep(1)
        a.send("/msg bob 預かってください")
        a.wait(r"\[status\] \w+ 預かり中 deposited", 60)
        # 送信者もオフラインにしてから受信者が起動する：carol の預かりから受け取る
        a.stop()
        b.start()
        b.wait(r"\[msg\] alice: 預かってください", 60)
        # 到達確認も預かり配送で送信者へ届く
        time.sleep(2)
        b.stop()
        a.start()
        a.wait(r"\[status\] \w+ 到達 delivered", 60)
        c.ask("/status", r"\[status\]")
    finally:
        for p in (a, b, c): p.stop()


def scenario_group(base):
    """グループ：作成、送受信、メンバーの追加・削除（削除後は読めない）"""
    a = Peer("alice", base); b = Peer("bob", base); c = Peer("carol", base); d = Peer("dave", base)
    for p in (a, b, c, d): p.init()
    for p in (a, b, c, d): p.start()
    try:
        befriend(a, b)
        befriend(a, c)
        befriend(a, d)
        a.send("/group create team bob,carol")
        a.wait(r"\[group\] team を作成しました")
        b.wait(r"\[group\] team に参加しました", 30)
        c.wait(r"\[group\] team に参加しました", 30)
        time.sleep(2)
        a.send("/gmsg team みなさんこんにちは")
        b.wait(r"\[gmsg\] team/alice: みなさんこんにちは", 30)
        c.wait(r"\[gmsg\] team/alice: みなさんこんにちは", 30)
        # 連絡先でないメンバー同士（bob と carol）もグループの中で通信できる
        b.send("/gmsg team bob です")
        c.wait(r"\[gmsg\] team/bob: bob です", 40)
        a.wait(r"\[gmsg\] team/bob: bob です", 40)
        a.send("/group add team dave")
        d.wait(r"\[group\] team に参加しました", 30)
        time.sleep(2)
        a.send("/group remove team carol")
        c.wait(r"\[group\] team から外れました", 30)
        time.sleep(3)
        a.send("/gmsg team carol 抜きで")
        b.wait(r"\[gmsg\] team/alice: carol 抜きで", 30)
        d.wait(r"\[gmsg\] team/alice: carol 抜きで", 30)
        time.sleep(3)
        assert not any("carol 抜きで" in l for l in c.lines + list(c.q.queue)), "removed member must not read new messages"
    finally:
        for p in (a, b, c, d): p.stop()


def scenario_restore(base):
    """復旧フレーズから同じ ID を復元できる"""
    a = Peer("alice", base)
    a.init()
    phrase = a.phrase
    a.start()
    me1 = a.ask("/me", r"\[me\] alice id=(\w+)")
    a.stop()
    r = Peer("restored", base)
    out = subprocess.run([BIN, "init", "--name", "alice2", "--restore"], env=r.env, input=phrase + "\n", capture_output=True, text=True, timeout=60)
    assert out.returncode == 0, out.stdout + out.stderr
    id1 = re.search(r"id=(\w+)", me1).group(1)
    assert id1 in out.stdout, (id1, out.stdout)


def scenario_files(base):
    """ファイル：自動受信（50MB 未満）、承認が必要な大きなファイル、内容の一致、名前の無害化、実行形式の警告"""
    import hashlib
    dl_a = os.path.join(base, "dl-alice"); dl_b = os.path.join(base, "dl-bob")
    a = Peer("alice", base, {"FUMI_DOWNLOADS": dl_a}); b = Peer("bob", base, {"FUMI_DOWNLOADS": dl_b})
    a.init(); b.init(); a.start(); b.start()
    try:
        befriend(a, b)
        small = os.path.join(base, "報告書.pdf")
        with open(small, "wb") as f: f.write(os.urandom(3 * 1048576 + 12345))
        a.send(f"/send bob {small}")
        b.wait(r"\[file\] alice: 報告書.pdf \(3\.0MB\)")
        b.wait(r"\[file\] 報告書.pdf を受信しました", 60)
        a.wait(r"\[file\] 報告書.pdf が bob に届きました", 30)
        got = open(os.path.join(dl_b, "報告書.pdf"), "rb").read()
        assert hashlib.sha256(got).digest() == hashlib.sha256(open(small, "rb").read()).digest()
        # 実行形式は警告する
        exe = os.path.join(base, "setup.jpg.exe")
        with open(exe, "wb") as f: f.write(b"MZ" + os.urandom(1000))
        a.send(f"/send bob {exe}")
        b.wait(r"\[warn\] setup.jpg.exe は実行形式です")
        b.wait(r"\[file\] setup.jpg.exe を受信しました", 30)
        # 50MB 以上は承認を待つ
        big = os.path.join(base, "big.bin")
        with open(big, "wb") as f:
            for _ in range(55): f.write(os.urandom(1048576))
        b.send(f"/send alice {big}")
        line = a.wait(r"/getfile (\w+)", 30)
        fid = re.search(r"/getfile (\w+)", line).group(1)
        time.sleep(1)
        assert not os.path.exists(os.path.join(dl_a, "big.bin"))
        a.send(f"/getfile {fid}")
        # 途中で受信側を止め、再起動後に受信済みの断片から再開する（F-F-02）
        a.wait(r"\[file\] big.bin 10/55", 60)
        a.proc.kill(); a.proc.wait(); a.proc = None
        assert not os.path.exists(os.path.join(dl_a, "big.bin")), "killed too late"
        mark = len(a.lines)
        a.start()
        a.wait(r"\[file\] big.bin を受信しました", 120)
        after = [int(m.group(1)) for m in (re.search(r"big.bin (\d+)/55", l) for l in a.lines[mark:]) if m]
        assert after and after[0] > 10, after
        b.wait(r"\[file\] big.bin が alice に届きました", 30)
        assert hashlib.sha256(open(os.path.join(dl_a, "big.bin"), "rb").read()).digest() == hashlib.sha256(open(big, "rb").read()).digest()
    finally:
        a.stop(); b.stop()


def scenario_recovery(base):
    """端末の紛失→復旧フレーズで復元（連絡先一覧は連絡先が預かる）、履歴の暗号化バックアップ、ID の作り直し"""
    a = Peer("alice", base); b = Peer("bob", base); c = Peer("carol", base)
    for p in (a, b, c): p.init()
    for p in (a, b, c): p.start()
    try:
        befriend(a, b)
        befriend(a, c)
        b.send("/msg alice 紛失前のメッセージ")
        a.wait(r"\[msg\] bob: 紛失前のメッセージ")
        bk = os.path.join(base, "alice.fumibak")
        a.ask(f"/backup export {bk} correct-horse-battery", r"\[backup\] export ok")
        a.ask("/backup contacts", r"\[backup\]")
        time.sleep(3)
        phrase = a.phrase
        a.stop()
        shutil.rmtree(a.home)
        # 新しい端末：復旧フレーズと、知っている端末（bob）のアドレスだけで復元する
        n = Peer("alice", base)
        out = subprocess.run([BIN, "init", "--name", "alice", "--restore", "--peer", f"127.0.0.1:{b.port}"], env=n.env, input=phrase + "\n", capture_output=True, text=True, timeout=60)
        assert out.returncode == 0, out.stdout + out.stderr
        n.start()
        n.wait(r"\[restore\] 連絡先 2 件を復元しました", 90)
        b.wait(r"alice の鍵が変わりました", 60)
        n.ask(f"/backup import {bk} correct-horse-battery", r"\[backup\] import ok")
        n.send("/history bob")
        n.wait(r"\[history\] #\w+ bob: 紛失前のメッセージ")
        n.send("/msg bob 復元しました")
        b.wait(r"\[msg\] alice: 復元しました", 60)
        b.send("/msg alice おかえり")
        n.wait(r"\[msg\] bob: おかえり", 60)
        # ID の作り直し：旧 ID の署名付きで通知され、連絡先は新しい ID でやり取りを続けられる
        c.send("/newid confirm")
        c.wait(r"\[me\] 新しい ID")
        n.wait(r"carol の ID が作り直されました", 60)
        c.send("/msg alice 新しい ID です")
        n.wait(r"\[msg\] carol: 新しい ID です", 60)
    finally:
        for p in (b, c): p.stop()
        try: n.stop()
        except Exception: pass


def scenario_lan(base):
    """同じ LAN での発見（mDNS、ID は載せない）と、近くの端末一覧からの追加（双方の承認）"""
    a = Peer("alice", base); b = Peer("bob", base); c = Peer("carol", base)
    for p in (a, b, c): p.init()
    a.start(); b.start()
    try:
        befriend(a, b)
        b.stop()
        # bob は新しいポートで起動し、自分からは接続しない。alice は mDNS の告知で bob を見つける
        b.env["FUMI_SETTINGS"] += ";debug.no_startup_dial=on"
        b.start()
        # どちらかが相手の告知を先に受け取り、LAN 内で直接接続する
        deadline = time.time() + 30
        found = False
        while time.time() < deadline and not found:
            for p, other in ((a, "bob"), (b, "alice")):
                try:
                    p.wait(rf"\[lan\] {other} を同じ LAN で見つけました", 0.5); found = True; break
                except AssertionError:
                    pass
        assert found, "no LAN discovery"
        time.sleep(1)
        a.ask("/contacts", r"\[contact\] bob \w+.* direct", 10)
        c.start()
        c.ask("/nearby on", r"\[nearby\] on")
        a.wait(r"\[nearby\] carol", 30)
        a.ask("/nearby add carol", r"申し出を送りました")
        c.wait(r"\[nearby\] alice .*が連絡先の追加を求めています", 20)
        c.send("/nearby accept alice")
        c.wait(r"\[contact\] alice を連絡先に追加しました", 30)
        a.send("/msg carol 近くから追加しました")
        c.wait(r"\[msg\] alice: 近くから追加しました", 30)
    finally:
        for p in (a, b, c): p.stop()


def scenario_portmap(base):
    """ルーターのポート開放：UPnP-IGD、PCP、NAT-PMP（模擬ゲートウェイ）"""
    tool = os.path.join(ROOT, "tests", "tools", "fake_gateway.py")
    a = Peer("alice", base)
    a.env["FUMI_SETTINGS"] = "mdns.iface=127.0.0.1;nat.gateway=127.0.0.1;portmap.enabled=on"
    a.init()
    for mode, method, delta in (("upnp", "UPnP-IGD", 0), ("pcp", "PCP", 1000), ("natpmp", "NAT-PMP", 2000)):
        gw = subprocess.Popen([sys.executable, tool, "--mode", mode], stdout=subprocess.PIPE, text=True)
        assert gw.stdout.readline().strip() == "ready"
        try:
            if a.proc is None:
                a.start()
            else:
                a.send("/portmap")
            line = a.wait(rf"\[nat\] .*203\.0\.113\.7:(\d+) \({method}\)", 30)
            port = int(re.search(r"203\.0\.113\.7:(\d+)", line).group(1))
            assert port == a.port + delta, (port, a.port)
            req = gw.stdout.readline()
            assert str(a.port) in req, req
            a.send("/me")
            a.wait(rf"\[me\] .*addrs=203\.0\.113\.7:{port}")
        finally:
            gw.kill(); gw.wait()
    a.stop()


SCENARIOS = {"direct": scenario_direct, "relay_mailbox": scenario_relay_and_mailbox, "group": scenario_group, "files": scenario_files, "restore": scenario_restore, "recovery": scenario_recovery, "lan": scenario_lan, "portmap": scenario_portmap}

def main():
    global BIN
    args = sys.argv[1:]
    if "--bin" in args:
        i = args.index("--bin"); BIN = os.path.abspath(args[i + 1]); del args[i:i + 2]
    names = args or list(SCENARIOS)
    failed = 0
    for n in names:
        base = tempfile.mkdtemp(prefix=f"fumi-e2e-{n}-")
        t = time.time()
        try:
            SCENARIOS[n](base)
            print(f"ok   {n} ({time.time() - t:.1f}s)")
        except Exception as e:
            failed += 1
            print(f"FAIL {n}: {e}")
        finally:
            shutil.rmtree(base, ignore_errors=True)
    sys.exit(1 if failed else 0)

if __name__ == "__main__":
    main()
