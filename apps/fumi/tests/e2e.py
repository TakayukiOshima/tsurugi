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
        c.ask("/status", r"\[relay\] (alice|bob): \d+ bytes")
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


SCENARIOS = {"direct": scenario_direct, "relay_mailbox": scenario_relay_and_mailbox, "group": scenario_group, "restore": scenario_restore}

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
