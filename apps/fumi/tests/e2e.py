#!/usr/bin/env python3
"""Fumi のエンドツーエンド試験（フェーズB）。

実際の fumi プロセスを複数起動し、ループバック上の QUIC で通信させる。
IPv6 を無効にしたカーネル（ipv6.disable=1）では msquic がデュアルスタックの
ソケットを作れないため、tests/tools/v4shim.c を LD_PRELOAD で読み込む。

  python3 tests/e2e.py [--bin target/debug/fumi] [scenario ...]
"""
import os, re, subprocess, sys, tempfile, threading, time, queue, shutil, socket, json, base64

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.environ.get("FUMI_BIN") or os.path.join(ROOT, "target", "debug", "fumi")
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

    def saw_line(self, pattern):
        """これまでに出た行に pattern があるか（待たない）"""
        while not self.q.empty():
            self.lines.append(self.q.get())
        rx = re.compile(pattern)
        return any(rx.search(l) for l in self.lines)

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


def scenario_group_files(base):
    """グループ：ファイルの送信（連絡先でないメンバーからも）、内容の一致、編集・取消し"""
    import hashlib
    dls = {n: os.path.join(base, "dl-" + n) for n in ("alice", "bob", "carol")}
    a, b, c = (Peer(n, base, {"FUMI_DOWNLOADS": dls[n]}) for n in ("alice", "bob", "carol"))
    for p in (a, b, c): p.init()
    for p in (a, b, c): p.start()
    try:
        befriend(a, b)
        befriend(a, c)
        a.send("/group create team bob,carol")
        a.wait(r"\[group\] team を作成しました")
        b.wait(r"\[group\] team に参加しました", 30)
        c.wait(r"\[group\] team に参加しました", 30)
        time.sleep(2)
        doc = os.path.join(base, "議事録.txt")
        with open(doc, "wb") as f: f.write(os.urandom(700000))
        a.send("/gsend team " + doc)
        a.wait(r"\[sent\] #\w+ \(file\)")
        for p in (b, c):
            p.wait(r"\[file\] team/alice: 議事録.txt", 30)
            p.wait(r"\[file\] 議事録.txt を受信しました", 60)
        a.wait(r"\[file\] 議事録.txt が (bob|carol) に届きました", 30)
        a.wait(r"\[file\] 議事録.txt が (bob|carol) に届きました", 30)
        want = hashlib.sha256(open(doc, "rb").read()).hexdigest()
        for n in ("bob", "carol"):
            assert hashlib.sha256(open(os.path.join(dls[n], "議事録.txt"), "rb").read()).hexdigest() == want, n
        # 連絡先でない bob から carol へ（グループの中だけで知っている相手に直接接続して受け取る）
        pic = os.path.join(base, "photo.bin")
        with open(pic, "wb") as f: f.write(os.urandom(200000))
        b.send("/gsend team " + pic)
        c.wait(r"\[file\] team/bob: photo.bin", 40)
        c.wait(r"\[file\] photo.bin を受信しました", 60)
        assert open(os.path.join(dls["carol"], "photo.bin"), "rb").read() == open(pic, "rb").read()
        # 編集と取消し
        a.send("/gmsg team 明日は 10 時から")
        mid = re.search(r"#(\w+)", a.wait(r"\[sent\] #\w+$")).group(1)
        b.wait(r"\[gmsg\] team/alice: 明日は 10 時から", 30)
        a.send(f"/gedit team {mid} 明日は 11 時から")
        b.wait(rf"\[gedit\] team/alice {mid}: 明日は 11 時から", 30)
        c.wait(rf"\[gedit\] team/alice {mid}: 明日は 11 時から", 30)
        a.send(f"/gdelete team {mid}")
        b.wait(rf"\[gdelete\] team/alice {mid}", 30)
        c.wait(rf"\[gdelete\] team/alice {mid}", 30)
        # 他人のメッセージは編集できない
        b.send(f"/gedit team {mid} 乗っ取り")
        b.wait(r"\[error\] .*not your message", 10)
        time.sleep(2)
        assert not any("乗っ取り" in l for l in c.lines + list(c.q.queue))
    finally:
        for p in (a, b, c): p.stop()


def scenario_responsive(base):
    """大きなファイルを送る準備（断片ハッシュ）の間も、受信と API が止まらない（準備は別のスレッド）"""
    a = Peer("alice", base, {"FUMI_RPC_ANY_CLIENT": "1"}); b = Peer("bob", base)
    a.init(); b.init(); a.start(); b.start()
    try:
        befriend(a, b)
        big = os.path.join(base, "大きなファイル.bin")
        with open(big, "wb") as f:
            f.truncate(1900 * 1048576)
            f.seek(1900 * 1048576 - 1); f.write(b"x")
        sock = os.path.join(a.home, "fumi.sock")
        t0 = time.time()
        a.send("/send bob " + big)
        a.wait(r"\[sent\] #\w+ \(file\)", 10)
        b.send("/msg alice 準備中に届く")
        a.wait(r"\[msg\] bob: 準備中に届く", 10)
        got_msg = time.time() - t0
        worst = 0.0
        while not b.saw_line(r"\[file\] alice: 大きなファイル.bin") and time.time() - t0 < 120:
            t1 = time.time()
            rpc_try(sock, "system.ping", role="guard")
            worst = max(worst, time.time() - t1)
            time.sleep(0.05)
        prepared = time.time() - t0
        assert b.saw_line(r"\[file\] alice: 大きなファイル.bin"), "offer never arrived"
        print(f"  prepare {prepared:.1f}s, message after {got_msg:.1f}s, worst ping {worst * 1000:.0f}ms")
        assert got_msg < prepared, (got_msg, prepared)
        assert worst < 0.5, worst
    finally:
        for p in (a, b): p.stop()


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


class Rpc:
    """コアの JSON-RPC（Unix ドメインソケット、改行区切り）"""
    def __init__(self, path, role="ui", hello=True):
        self.s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.s.connect(path)
        self.s.settimeout(30)
        self.buf = b""
        self.next = 1
        self.events = []
        if hello:
            self.call("session.hello", {"role": role})

    def _line(self):
        while b"\n" not in self.buf:
            d = self.s.recv(65536)
            if not d:
                raise EOFError("rpc connection closed")
            self.buf += d
        line, self.buf = self.buf.split(b"\n", 1)
        return json.loads(line)

    def raw(self, text):
        self.s.sendall(text.encode() + b"\n")
        return self._line()

    def request(self, method, params=None):
        i = self.next; self.next += 1
        self.s.sendall(json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params or {}}).encode() + b"\n")
        while True:
            v = self._line()
            if "method" in v and "id" not in v:
                self.events.append(v); continue
            if v.get("id") == i:
                return v

    def call(self, method, params=None):
        v = self.request(method, params)
        if "error" in v:
            raise AssertionError(f"{method}: {v['error']}")
        return v["result"]

    def error(self, method, params=None):
        v = self.request(method, params)
        assert "error" in v, f"{method} should fail: {v}"
        return v["error"]["code"]

    def event(self, method, pred=lambda p: True, timeout=30):
        deadline = time.time() + timeout
        while True:
            for k, e in enumerate(self.events):
                if e["method"] == method and pred(e["params"]):
                    return self.events.pop(k)["params"]
            left = deadline - time.time()
            if left <= 0:
                raise AssertionError(f"timed out waiting for event {method}; got {[e['method'] for e in self.events]}")
            self.s.settimeout(left)
            try:
                v = self._line()
            except socket.timeout:
                continue
            finally:
                self.s.settimeout(30)
            if "method" in v and "id" not in v:
                self.events.append(v)

    def close(self):
        self.s.close()


def b64d(s):
    return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))


def qr_text(png_b64):
    """QR の PNG を読む（OpenCV があれば）。なければ None"""
    try:
        import cv2, numpy
    except ImportError:
        return None
    img = cv2.imdecode(numpy.frombuffer(b64d(png_b64), numpy.uint8), cv2.IMREAD_GRAYSCALE)
    t, _, _ = cv2.QRCodeDetector().detectAndDecode(img)
    return t


def scenario_rpc(base):
    """画面用 JSON-RPC（13章）：認証と役割、会話・メッセージ・イベント、招待と QR、安全番号、再認証、グループ、設定、誤り応答"""
    env = {"FUMI_RPC_ANY_CLIENT": "1"}
    a = Peer("alice", base, env); a.init(); a.start()
    b = Peer("bob", base); b.init(); b.start()
    sock = os.path.join(a.home, "fumi.sock")
    ui = Rpc(sock)
    me = ui.call("me.get")
    assert me["name"] == "alice" and len(b64d(me["id_key"])) == 32
    # 誤り応答（JSON-RPC と 14.2 のコード）
    assert ui.raw("{nope")["error"]["code"] == -32700
    assert ui.error("no.such") == -32601
    assert ui.error("messages.page", {}) == -32602
    r = ui.request("messages.send", {"conv": "AAAA", "text": "x"})
    assert r["error"]["code"] == 1004 and r["error"]["data"]["message_id"] == "error-1004"
    # hello の前は呼べない、監視プロセスは system.* と update.* だけ
    raw = Rpc(sock, hello=False)
    assert raw.error("contacts.list") == 3004
    guard = Rpc(sock, role="guard")
    assert guard.error("contacts.list") == 3004
    assert guard.call("system.ping")["version"]
    assert guard.call("update.status")["current"]
    # 招待（QR 付き）を画面から作り、bob が受け入れる
    inv = ui.call("contacts.invite.create", {"expires_sec": 3600})
    assert inv["code"].startswith("fumi:") and inv["qr_png"]
    q = qr_text(inv["qr_png"])
    # OpenCV の検出器は大きな QR をまれに見つけられない（空を返す）。読めたときは内容が一致すること
    if q:
        assert q == inv["code"].upper(), "QR does not decode to the invite code"
        inv["code"] = q
    b.send(f"/accept {inv['code']}")
    b.wait(r"\[conn\] alice direct", 30)
    contacts = []
    for _ in range(100):
        contacts = ui.call("contacts.list")
        if contacts and contacts[0]["connection"] == "direct":
            break
        time.sleep(0.1)
    assert contacts and contacts[0]["name"] == "bob", contacts
    bob = contacts[0]
    ui.event("connection.status", lambda p: p["id_key"] == bob["id_key"])
    # 受信のイベントと、画面からの送信・状態の変化
    b.send("/msg alice こんにちは from bob")
    ev = ui.event("message.received", lambda p: p["message"]["text"] == "こんにちは from bob")
    assert ev["conv"] == bob["conv"] and not ev["message"]["mine"] and ev["message"]["sender_name"] == "bob"
    # 監視プロセスにも通知用に届く
    guard.event("message.received", lambda p: p["message"]["text"] == "こんにちは from bob")
    sent = ui.call("messages.send", {"conv": bob["conv"], "text": "hi bob, via RPC"})
    b.wait(r"\[msg\] alice: hi bob, via RPC", 20)
    ui.event("message.status", lambda p: p["msg_id"] == sent["msg_id"] and p["status"] == "delivered")
    convs = ui.call("conversations.list")
    assert convs[0]["conv"] == bob["conv"] and convs[0]["last"]["text"] == "hi bob, via RPC" and convs[0]["unread"] == 1, convs
    page = ui.call("messages.page", {"conv": bob["conv"], "limit": 10})
    assert [m["text"] for m in page] == ["hi bob, via RPC", "こんにちは from bob"], page
    older = ui.call("messages.page", {"conv": bob["conv"], "before": page[0]["msg_id"]})
    assert len(older) == 1 and older[0]["text"] == "こんにちは from bob"
    ui.call("messages.markRead", {"conv": bob["conv"]})
    assert ui.call("conversations.list")[0]["unread"] == 0
    b.wait(r"\[status\] .* 既読 read", 20)
    found = ui.call("messages.search", {"query": "via RPC"})
    assert len(found) == 1 and found[0]["msg_id"] == sent["msg_id"]
    ui.call("messages.edit", {"msg_id": sent["msg_id"], "text": "edited via RPC"})
    b.wait(r"\[edit\] alice .*: edited via RPC", 20)
    # 入力中
    b.send("/typing alice on")
    ui.event("typing", lambda p: p["on"] and p["conv"] == bob["conv"])
    # 安全番号（QR 付き）と確認済み
    sn = ui.call("contacts.safetyNumber", {"id_key": bob["id_key"]})
    assert re.fullmatch(r"(\d{5} ){11}\d{5}", sn["number"]), sn["number"]
    q = qr_text(sn["qr_png"])
    if q:
        assert q == "FUMI-SAFETY:" + sn["number"].replace(" ", "")
    ui.call("contacts.setVerified", {"id_key": bob["id_key"], "verified": True})
    assert ui.call("contacts.list")[0]["verified"]
    # 復旧フレーズは再認証の印がなければ拒否（13.2）。印は1回だけ使える
    assert ui.error("security.showRecoveryPhrase", {}) == 3003
    tok = ui.call("security.reauth", {"confirm": True})["reauth_token"]
    words = ui.call("security.showRecoveryPhrase", {"reauth_token": tok})["words"]
    assert len(words) == 24 and " ".join(words) == a.phrase
    assert ui.error("security.showRecoveryPhrase", {"reauth_token": tok}) == 3003
    # 設定
    ui.call("settings.set", {"key": "typing", "value": "off"})
    assert ui.call("settings.get", {"key": "typing"})["value"] == "off"
    assert ui.error("settings.set", {"key": "internal.update.manifest", "value": "x"}) == -32602
    # グループ
    g = ui.call("groups.create", {"name": "rpcgroup", "members": [bob["id_key"]]})
    b.wait(r"\[group\] rpcgroup に参加しました", 30)
    ui.call("messages.send", {"conv": g["group_id"], "text": "hello group"})
    b.wait(r"\[gmsg\] rpcgroup/alice: hello group", 30)
    b.send("/gmsg rpcgroup group reply")
    ev = ui.event("message.received", lambda p: p["message"]["text"] == "group reply")
    assert ev["conv"] == g["group_id"]
    gl = ui.call("groups.list")
    assert gl[0]["name"] == "rpcgroup" and gl[0]["me_admin"] and len(gl[0]["members"]) == 2
    kinds = sorted(c["kind"] for c in ui.call("conversations.list"))
    assert kinds == ["direct", "group"], kinds
    # ファイル（画面から送る）
    path = os.path.join(base, "note.txt")
    with open(path, "w") as f:
        f.write("file via rpc\n")
    fo = ui.call("files.offer", {"conv": bob["conv"], "path": path})
    b.wait(r"\[file\] note.txt を受信しました", 30)
    fl = ui.call("files.list")
    assert any(x["msg_id"] == fo["file_id"] and x["file"]["name"] == "note.txt" for x in fl)
    st = ui.call("status.get")
    assert st["direct"] == 1 and st["online"]
    # ネットワークの変化（F-W-06）の再接続の経路
    b.send("/netchange")
    b.wait(r"\[net\] ネットワークの変化を検出しました", 10)
    # 接続元の検査：Fumi の実行ファイル以外は受け付けない（FUMI_RPC_ANY_CLIENT なしの bob）
    try:
        x = Rpc(os.path.join(b.home, "fumi.sock"))
        rejected = False
    except (EOFError, ConnectionResetError, BrokenPipeError):
        rejected = True
    assert rejected, "a client outside the package must be rejected"
    # fumi rpc（同じ実行ファイルなので受け付けられる）
    out = subprocess.run([BIN, "--home", b.home, "rpc", "me.get"], env=b.env, capture_output=True, text=True, timeout=30)
    assert out.returncode == 0 and json.loads(out.stdout)["name"] == "bob", out.stdout + out.stderr
    # system.shutdown で正常終了する
    guard.call("system.shutdown")
    a.proc.wait(timeout=20)
    assert a.proc.returncode == 0
    for c in (ui, guard, raw):
        c.close()
    b.stop()


def wait_for(fn, timeout=30, what="condition"):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        try:
            last = fn()
            if last:
                return last
        except Exception as e:  # 接続の作り直しの途中など
            last = e
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {what}: {last}")


def rpc_try(sock, method, params=None, role="ui"):
    c = Rpc(sock, role=role)
    try:
        return c.call(method, params)
    finally:
        c.close()


def scenario_update(base):
    """監視プロセスとアップデート（13.2）：GitHub（模擬）からの検知と取得、署名・巻き戻しの検証、
    連絡先からの P2P 取得、通知、承認と適用（実行ファイルの置き換え）、コアの再起動（Supervisor）"""
    import http.server
    rel = os.path.join(base, "release"); os.makedirs(rel)
    keyfile = os.path.join(base, "release.key")
    pub = subprocess.run([BIN, "release", "keygen", keyfile], capture_output=True, text=True, timeout=30).stdout.strip()
    assert len(b64d(pub)) == 32
    # 新しい版のパッケージ（試験では同じ実行ファイル）
    pkg = os.path.join(rel, "fumi-linux-x86_64")
    shutil.copy(BIN, pkg)
    class H(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k): super().__init__(*a, directory=rel, **k)
        def log_message(self, *a): pass
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    port = srv.server_address[1]
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{port}"
    out = subprocess.run([BIN, "release", "sign", keyfile, "0.2.0", pkg, "--notes", "test release", "--critical", "--url-base", url],
                         cwd=rel, capture_output=True, text=True, timeout=60)
    assert out.returncode == 0, out.stdout + out.stderr
    with open(os.path.join(rel, "latest"), "w") as f:
        json.dump({"tag_name": "v0.2.0", "assets": [
            {"name": "fumi-release.json", "browser_download_url": f"{url}/fumi-release.json"},
            {"name": "fumi-release.json.sig", "browser_download_url": f"{url}/fumi-release.json.sig"}]}, f)
    # alice は監視プロセスの下で動く（実行ファイルは置き換えのため別の場所へ写す）
    inst = os.path.join(base, "install"); os.makedirs(inst)
    exe = os.path.join(inst, "fumi"); shutil.copy(BIN, exe)
    notes = os.path.join(base, "notify.log")
    env = {"FUMI_DEBUG_GUARD": "1", "FUMI_UPDATE_TRUST": pub, "FUMI_RPC_ANY_CLIENT": "1", "FUMI_NOTIFY_LOG": notes, "FUMI_UPDATE_CHECK_NOW": "1", "FUMI_NO_AUTOSTART": "1"}
    a = Peer("alice", base, env); a.init()
    a.env["FUMI_SETTINGS"] += f";update.source={url}/latest"
    b = Peer("bob", base, {"FUMI_UPDATE_TRUST": pub}); b.init()
    b.env["FUMI_SETTINGS"] += ";update.github=off"
    guard = subprocess.Popen([exe, "--home", a.home, "guard", "--bind", "127.0.0.1"], env=a.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    glines = []
    threading.Thread(target=lambda: [glines.append(l.rstrip()) for l in guard.stdout], daemon=True).start()
    sock = os.path.join(a.home, "fumi.sock")
    try:
        try:
            st = wait_for(lambda: (lambda s: s if s["available"] and s["available"]["downloaded"] else None)(rpc_try(sock, "update.status", role="guard")), 60, "update from GitHub")
        except AssertionError as e:
            raise AssertionError(f"{e}\n--- guard:\n" + "\n".join(glines[-30:]))
        av = st["available"]
        assert av["version"] == "0.2.0" and av["critical"] and av["notes"] == "test release" and av["source"] == "github", av
        # 巻き戻し（古い版）と改ざんは受け付けない
        out = subprocess.run([BIN, "release", "sign", keyfile, "0.0.9", pkg], cwd=base, capture_output=True, text=True, timeout=60)
        old = open(os.path.join(base, "fumi-release.json"), "rb").read(); oldsig = open(os.path.join(base, "fumi-release.json.sig"), "rb").read()
        g = Rpc(sock, role="guard")
        assert g.call("update.offer", {"manifest": base64.urlsafe_b64encode(old).decode().rstrip("="), "sig": base64.urlsafe_b64encode(oldsig).decode().rstrip("=")})["accepted"] is False
        bad = old.replace(b"0.0.9", b"9.9.9")
        assert g.error("update.offer", {"manifest": base64.urlsafe_b64encode(bad).decode().rstrip("="), "sig": base64.urlsafe_b64encode(oldsig).decode().rstrip("=")}) == 3005
        g.close()
        # bob と連絡先になると、版の交換（VersionInfo）で bob も新版を知り、alice から直接取り寄せる
        b.start()
        inv = rpc_try(sock, "contacts.invite.create")
        b.send(f"/accept {inv['code']}")
        b.wait(r"\[update\] 新しい版 0.2.0 があります", 30)
        b.wait(r"\[update\] 0.2.0 のパッケージを受け取りました", 60)
        # 通知（監視プロセス）
        b.send("/msg alice notify me")
        wait_for(lambda: os.path.exists(notes) and "bob\tnotify me" in open(notes).read(), 30, "notification")
        # Supervisor：コアが異常終了すると再起動する
        pid1 = rpc_try(sock, "system.ping", role="guard")["pid"]
        os.kill(pid1, 9)
        pid2 = wait_for(lambda: (lambda p: p if p != pid1 else None)(rpc_try(sock, "system.ping", role="guard")["pid"]), 30, "core restart")
        assert any("restarted" in l for l in glines), glines
        # 承認すると、監視プロセスが実行ファイルを置き換えて再起動する
        rpc_try(sock, "update.approve", {"version": "0.2.0"})
        try:
            wait_for(lambda: os.path.exists(exe + ".old"), 30, "executable replaced")
        except AssertionError as e:
            raise AssertionError(f"{e}\n--- guard:\n" + "\n".join(glines[-30:]))
        guard.wait(timeout=30)
        pid3 = wait_for(lambda: (lambda p: p if p not in (pid1, pid2) else None)(rpc_try(sock, "system.ping", role="guard")["pid"]), 30, "new core")
        st = rpc_try(sock, "update.status", role="guard")
        assert st["available"] is None, st
        with open(exe, "rb") as f1, open(pkg, "rb") as f2:
            assert f1.read() == f2.read()
        assert "版 0.2.0 に更新しています" in open(notes).read()
        rpc_try(sock, "system.shutdown", role="guard")
        wait_for(lambda: not os.path.exists(sock) or subprocess.run(["pgrep", "-f", f"{a.home} guard"], capture_output=True).returncode != 0, 30, "guard exit")
    finally:
        subprocess.run(["pkill", "-f", f"--home {a.home}"], capture_output=True)
        guard.kill() if guard.poll() is None else None
        srv.shutdown()
        b.stop()


def scenario_passphrase(base):
    """パスフレーズ（N-S-02）：設定（DB の鍵の掛け替え）、鍵の掛かった起動と画面からの解除、変更に再認証"""
    a = Peer("alice", base, {"FUMI_RPC_ANY_CLIENT": "1"}); a.init(); a.start()
    sock = os.path.join(a.home, "fumi.sock")
    ui = Rpc(sock)
    assert ui.error("security.setPassphrase", {"passphrase": "short"}) == 1001
    ui.call("security.setPassphrase", {"passphrase": "correct horse battery"})
    assert ui.call("me.get")["passphrase"]
    # 変更・解除には再認証（パスフレーズ）が要る
    assert ui.error("security.setPassphrase", {"passphrase": ""}) == 3003
    assert ui.error("security.reauth", {"passphrase": "wrong one!!"}) == 3003
    ui.call("system.shutdown") if False else None
    ui.close()
    a.stop()
    # 環境変数なしで起動すると、解除を待つ
    a.proc = subprocess.Popen([BIN, "run", "--bind", "127.0.0.1"], env=a.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    a.lines = []; a.idx = 0; a.q = queue.Queue()
    threading.Thread(target=a._reader, daemon=True).start()
    a.wait(r"\[locked\]", 20)
    lk = Rpc(sock, hello=False)
    assert lk.call("session.hello", {"role": "ui"})["locked"]
    assert lk.error("contacts.list") == 3007
    assert lk.error("security.unlock", {"passphrase": "nope nope"}) == 3003
    lk.call("security.unlock", {"passphrase": "correct horse battery"})
    a.wait(r"\[ready\]", 30)
    ui = wait_for(lambda: Rpc(sock), 10, "reconnect")
    assert ui.call("me.get")["name"] == "alice"
    tok = ui.call("security.reauth", {"passphrase": "correct horse battery"})["reauth_token"]
    ui.call("security.setPassphrase", {"passphrase": "", "reauth_token": tok})
    assert not ui.call("me.get")["passphrase"]
    ui.close()
    a.stop()
    a.start()
    assert rpc_try(sock, "me.get")["name"] == "alice"
    a.stop()


WIN_EXE = os.path.join(ROOT, "target", "x86_64-pc-windows-gnu", "debug", "fumi.exe")


class WinPeer:
    """Windows 版のコア（fumi.exe）を wine で動かす。画面・監視プロセスと同じく JSON-RPC（名前付きパイプ）で操作する"""
    def __init__(self, name, base):
        self.name = name
        self.unix_home = os.path.join(base, name)
        self.home = "Z:" + self.unix_home.replace("/", "\\")
        self.env = dict(os.environ)
        self.env.pop("TMPDIR", None)
        self.env.update({"WINEDEBUG": "-all", "LANG": "C.UTF-8", "FUMI_ARGON2_MEM": "8388608", "FUMI_RPC_ANY_CLIENT": "1",
                         "FUMI_SETTINGS": "mdns.enabled=off;portmap.enabled=off"})
        # IPv6 のないカーネルでは wine の wineserver にもシムを読み込ませる（msquic の Windows 版も AF_INET6 を使う）
        if not ipv6_available():
            self.env["LD_PRELOAD"] = SHIM
        self.proc = None

    def run(self, *args, timeout=120):
        return subprocess.run(["wine", WIN_EXE, "--home", self.home, *args], env=self.env, capture_output=True, text=True, timeout=timeout)

    def init(self):
        out = self.run("init", "--name", self.name)
        assert out.returncode == 0, out.stdout + out.stderr
        return out.stdout

    def start(self):
        self.log = open(os.path.join(os.path.dirname(self.unix_home), self.name + ".log"), "w")
        self.proc = subprocess.Popen(["wine", WIN_EXE, "--home", self.home, "run", "--headless", "--bind", "127.0.0.1"], env=self.env,
                                     stdout=self.log, stderr=subprocess.STDOUT)
        wait_for(lambda: "[ready]" in open(self.log.name).read(), 60, "Windows core ready")
        return self

    def rpc(self, method, params=None):
        args = ["rpc", method] + ([json.dumps(params)] if params is not None else [])
        out = self.run(*args, timeout=60)
        assert out.returncode == 0, f"{method}: {out.stdout}{out.stderr}"
        return json.loads(out.stdout)

    def stop(self):
        if self.proc and self.proc.poll() is None:
            try:
                self.rpc("system.shutdown")
                self.proc.wait(timeout=30)
            except Exception:
                self.proc.kill()
        self.proc = None


def scenario_windows(base):
    """Windows 版のコア（mingw-w64 で組み立て、wine で実行）と Linux 版の相互接続：名前付きパイプの JSON-RPC、
    DPAPI で包んだ DB の鍵（古い形式からの移行）、Windows Hello が使えないときの再認証、
    招待、QUIC の直接接続、E2E 暗号化メッセージの送受信と到達確認、ファイル、画面（窓・WebView2 と、使えないときの橋渡し）、
    監視プロセス（自動起動の登録・通知・一時停止と再開・終了）"""
    if shutil.which("wine") is None or not os.path.exists(WIN_EXE):
        print("skip windows: build with `tsr build --target=windows` (tools/build-winlibs.sh) and install wine")
        return
    subprocess.run(["wineserver", "-k"], capture_output=True)
    for dll in ("msquic.dll", "WebView2Loader.dll"):
        shutil.copy(os.path.join(ROOT, "winlibs", "bin", dll), os.path.dirname(WIN_EXE))
    a = WinPeer("winalice", base)
    # 古い版の dbkey.bin（包んでいない 32 バイト）は、最初に読んだときに DPAPI で包み直す
    os.makedirs(a.unix_home)
    with open(os.path.join(a.unix_home, "dbkey.bin"), "wb") as f:
        f.write(os.urandom(32))
    a.init()
    raw = open(os.path.join(a.unix_home, "dbkey.bin"), "rb").read()
    assert raw.startswith(b"FUMIDP1\0") and len(raw) > 100, raw[:16]
    a.start()
    b = Peer("linbob", base, {"FUMI_DOWNLOADS": os.path.join(base, "dl")}); b.init(); b.start()
    try:
        me = a.rpc("me.get")
        assert me["name"] == "winalice", me
        # Windows Hello（wine には生体認証の機器がない）：使えないときは確認で再認証する
        assert me["windows_hello"] == "device_not_present", me
        r = a.run("rpc", "security.reauth", json.dumps({"windows_hello": True}), timeout=60)
        assert r.returncode != 0 and "3003" in r.stderr + r.stdout, r.stdout + r.stderr
        tok = a.rpc("security.reauth", {"confirm": True})["reauth_token"]
        words = a.rpc("security.showRecoveryPhrase", {"reauth_token": tok})["words"]
        assert len(words) == 24
        inv = a.rpc("contacts.invite.create", {"expires_sec": 3600})
        b.send(f"/accept {inv['code']}")
        b.wait(r"\[conn\] winalice direct", 60)
        b.send("/msg winalice こんにちは、Linux から")
        b.wait(r"\[status\] .* 到達 delivered", 60)
        conv = wait_for(lambda: (lambda c: c[0] if c and c[0]["last"] and c[0]["last"]["text"] == "こんにちは、Linux から" else None)(a.rpc("conversations.list")), 60, "message on Windows")
        assert conv["name"] == "linbob", conv
        r = a.rpc("messages.send", {"conv": conv["conv"], "text": "Windows から返信"})
        assert r["msg_id"]
        b.wait(r"\[msg\] winalice: Windows から返信", 60)
        wait_for(lambda: a.rpc("messages.page", {"conv": conv["conv"], "limit": 1})[0]["status"] in ("delivered", "read"), 60, "delivery receipt on Windows")
        # ファイル（Windows から Linux へ）
        note = os.path.join(base, "from-windows.txt")
        with open(note, "w") as f:
            f.write("sent by the Windows core\n")
        a.rpc("files.offer", {"conv": conv["conv"], "path": "Z:" + note.replace("/", "\\")})
        b.wait(r"\[file\] from-windows\.txt を受信しました", 60)
        st = a.rpc("status.get")
        assert st["direct"] == 1, st
        # 画面（fumi.exe ui）：窓と WebView2 を試し、使えなければ（wine には WebView2 の実行環境がない）ブラウザへ回す。
        # どちらでも橋渡し（127.0.0.1・起動ごとの印）が Windows 版のコアの画面と API を出す
        url_file = os.path.join(base, "win-ui-url")
        uenv = dict(a.env, FUMI_UI_URL_FILE="Z:" + url_file.replace("/", "\\"), FUMI_UI_NO_BROWSER="1",
                    FUMI_UI_DIR="Z:" + os.path.join(ROOT, "ui", "dist").replace("/", "\\"))
        ui = subprocess.Popen(["wine", WIN_EXE, "--home", a.home, "ui", "--no-guard"], env=uenv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        try:
            url = wait_for(lambda: os.path.exists(url_file) and open(url_file).read().strip(), 60, "Windows UI url")
            import urllib.request, urllib.parse
            root = url.split("/?")[0]
            tok = urllib.parse.parse_qs(urllib.parse.urlparse(url).query)["t"][0]
            r = wait_for(lambda: urllib.request.urlopen(root + "/", timeout=5), 30, "Windows UI page")
            assert "script-src 'self'" in r.headers.get("Content-Security-Policy", "") and b"app.js" in r.read()
            req = urllib.request.Request(root + "/rpc", data=json.dumps({"jsonrpc": "2.0", "id": 1, "method": "conversations.list", "params": {}}).encode(),
                                         headers={"X-Fumi-Token": tok, "Content-Type": "application/json"})
            convs = json.loads(urllib.request.urlopen(req, timeout=30).read())["result"]
            assert convs and convs[0]["name"] == "linbob", convs
        finally:
            ui.kill()
            out = ui.communicate()[0]
        assert "WebView2" in out or "窓を作れません" in out, out
        # 監視プロセス（fumi.exe guard）：コアの起動、自動起動の登録（MSIX でないので HKCU の Run キー）、通知、一時停止・再開、終了
        a.stop()
        notes = os.path.join(base, "win-notify.log")
        genv = dict(a.env, FUMI_NOTIFY_LOG="Z:" + notes.replace("/", "\\"), FUMI_NO_UPDATE_CHECK="1")
        subprocess.run(["wine", "reg", "delete", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "Fumi", "/f"], env=a.env, capture_output=True)
        g = subprocess.Popen(["wine", WIN_EXE, "--home", a.home, "guard", "--bind", "127.0.0.1"], env=genv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        try:
            wait_for(lambda: a.run("rpc", "system.ping", timeout=30).returncode == 0, 60, "core under the Windows guard")
            q = wait_for(lambda: (lambda r: r.stdout if "guard" in r.stdout else None)(subprocess.run(["wine", "reg", "query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "Fumi"], env=a.env, capture_output=True, text=True)), 30, "Run key")
            assert "fumi.exe" in q and a.home in q, q
            b.wait(r"\[conn\] winalice direct", 60)
            b.send("/msg winalice 監視プロセスへの通知")
            wait_for(lambda: os.path.exists(notes) and "linbob\t監視プロセスへの通知" in open(notes, encoding="utf-8").read(), 60, "notification from the Windows guard")
            assert a.rpc("system.pause", {"paused": True})["paused"] is True
            st = a.rpc("status.get")
            assert st["paused"] and st["direct"] == 0, st
            assert a.rpc("system.pause", {"paused": False})["paused"] is False
            b.wait(r"\[conn\] winalice direct", 60)
            # ネットワークの変化（NotifyIpInterfaceChange と同じ I/O 完了ポートの経路）を処理する。電源・従量制の判定（F-N-08）
            st = a.rpc("status.get")
            assert st["network_watch"] and st["ac_power"] and not st["metered"], st
            assert a.rpc("system.network_changed")["via_os"] is True
            wait_for(lambda: a.rpc("status.get")["network_changes"] >= 1, 30, "network change on Windows")
            # つながっている相手はそのまま（つながっていない連絡先だけ接続し直す）
            assert a.rpc("status.get")["direct"] >= 1
            a.rpc("system.shutdown")
            g.wait(timeout=30)
        except BaseException as e:
            print(f"windows guard: {e!r}", flush=True)
            raise
        finally:
            if g.poll() is None:
                g.kill()
            try:
                gout = g.communicate(timeout=30)[0]
            except subprocess.TimeoutExpired:
                # wine の監視プロセスを止めても、子のコアが出力をつかんだままのことがある
                subprocess.run(["wineserver", "-k"], capture_output=True)
                gout = g.communicate(timeout=30)[0]
        assert "core exited" in gout, gout
    finally:
        a.stop()
        b.stop()
        subprocess.run(["wineserver", "-k"], capture_output=True)


def scenario_windows_update(base):
    """Windows 版（MSIX でない配置）の更新：署名付きのリリース情報とパッケージを監視プロセスがコアへ渡し、
    承認すると実行ファイルを置き換えて監視プロセスとコアを起動し直す（wine）"""
    if shutil.which("wine") is None or not os.path.exists(WIN_EXE):
        print("skip windows_update: needs wine and fumi.exe")
        return
    subprocess.run(["wineserver", "-k"], capture_output=True)
    keyfile = os.path.join(base, "release.key")
    pub = subprocess.run([BIN, "release", "keygen", keyfile], capture_output=True, text=True, timeout=30).stdout.strip()
    rel = os.path.join(base, "release"); os.makedirs(rel)
    pkg = os.path.join(rel, "fumi-windows-x64.exe")
    shutil.copy(WIN_EXE, pkg)
    out = subprocess.run([BIN, "release", "sign", keyfile, "0.2.0", pkg, "--notes", "windows update"], cwd=rel, capture_output=True, text=True, timeout=60)
    assert out.returncode == 0, out.stdout + out.stderr
    inst = os.path.join(base, "install"); os.makedirs(inst)
    exe = os.path.join(inst, "fumi.exe"); shutil.copy(WIN_EXE, exe)
    for dll in ("msquic.dll", "WebView2Loader.dll"):
        shutil.copy(os.path.join(ROOT, "winlibs", "bin", dll), inst)
    a = WinPeer("winupd", base)
    a.env.update({"FUMI_UPDATE_TRUST": pub, "FUMI_NO_UPDATE_CHECK": "1", "FUMI_NO_AUTOSTART": "1", "FUMI_NO_TRAY": "1"})
    win_exe = "Z:" + exe.replace("/", "\\")
    def wrun(*args, timeout=60):
        return subprocess.run(["wine", exe, "--home", a.home, *args], env=a.env, capture_output=True, text=True, timeout=timeout)
    assert wrun("init", "--name", "winupd").returncode == 0
    g = subprocess.Popen(["wine", exe, "--home", a.home, "guard", "--bind", "127.0.0.1"], env=a.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        try:
            pid1 = wait_for(lambda: (lambda r: json.loads(r.stdout)["pid"] if r.returncode == 0 else None)(wrun("rpc", "system.ping", timeout=20)), 90, "Windows core")
        except AssertionError:
            g.kill()
            raise AssertionError("guard:\n" + g.communicate(timeout=10)[0])
        b64 = lambda path: base64.urlsafe_b64encode(open(path, "rb").read()).decode().rstrip("=")
        # 監視プロセスが GitHub から取ったパッケージを渡すのと同じ（コアは検証してから updates/ へ移す）
        dl = os.path.join(base, "download.exe"); shutil.copy(pkg, dl)
        r = wrun("rpc", "update.offer", json.dumps({"manifest": b64(os.path.join(rel, "fumi-release.json")), "sig": b64(os.path.join(rel, "fumi-release.json.sig")),
                                                     "package_path": "Z:" + dl.replace("/", "\\")}))
        assert r.returncode == 0 and json.loads(r.stdout)["accepted"], r.stdout + r.stderr
        st = json.loads(wrun("rpc", "update.status").stdout)
        assert st["platform"] == "windows-x64" and st["available"]["version"] == "0.2.0" and st["available"]["downloaded"], st
        assert wrun("rpc", "update.approve", json.dumps({"version": "0.2.0"})).returncode == 0
        wait_for(lambda: os.path.exists(exe + ".old"), 60, "executable replaced on Windows")
        g.wait(timeout=60)
        pid2 = wait_for(lambda: (lambda r: json.loads(r.stdout)["pid"] if r.returncode == 0 and json.loads(r.stdout)["pid"] != pid1 else None)(wrun("rpc", "system.ping")), 60, "new Windows core")
        assert json.loads(wrun("rpc", "update.status").stdout)["available"] is None
        assert open(exe, "rb").read() == open(pkg, "rb").read()
        wrun("rpc", "system.shutdown")
    finally:
        if g.poll() is None:
            g.kill()
        time.sleep(3)
        subprocess.run(["wineserver", "-k"], capture_output=True)


def scenario_msix(base):
    """MSIX：組み立て（AppxManifest・ブロックマップ・内容の型）、osslsigncode による署名と検証、改ざんの検出"""
    if shutil.which("osslsigncode") is None or not os.path.exists(WIN_EXE):
        print("skip msix: needs osslsigncode and fumi.exe")
        return
    key, cert = os.path.join(base, "key.pem"), os.path.join(base, "cert.pem")
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", cert, "-days", "1", "-subj", "/CN=Fumi Test",
                    "-addext", "extendedKeyUsage=codeSigning"], capture_output=True, check=True)
    out = os.path.join(base, "Fumi_0.2.0_x64.msix")
    r = subprocess.run([sys.executable, os.path.join(ROOT, "tools", "make-msix.py"), "--version", "0.2.0", "--out", out, "--publisher", "CN=Fumi Test",
                        "--sign-cert", cert, "--sign-key", key], capture_output=True, text=True, timeout=300)
    assert r.returncode == 0, r.stdout + r.stderr
    import zipfile
    with zipfile.ZipFile(out) as z:
        names = z.namelist()
        manifest = z.read("AppxManifest.xml").decode()
    for n in ("fumi.exe", "msquic.dll", "WebView2Loader.dll", "ui/index.html", "AppxBlockMap.xml", "[Content_Types].xml", "AppxSignature.p7x"):
        assert n in names, (n, names)
    assert 'Version="0.2.0.0"' in manifest and 'Publisher="CN=Fumi Test"' in manifest and 'uap10:Parameters="guard"' in manifest
    v = subprocess.run(["osslsigncode", "verify", "-in", out, "-CAfile", cert], capture_output=True, text=True)
    assert v.returncode == 0 and "Succeeded" in v.stdout, v.stdout + v.stderr
    bad = bytearray(open(out, "rb").read())
    i = bad.find(b"This program cannot be run in DOS mode"); bad[i] ^= 1
    open(out + ".bad", "wb").write(bad)
    v = subprocess.run(["osslsigncode", "verify", "-in", out + ".bad", "-CAfile", cert], capture_output=True, text=True)
    assert v.returncode != 0, "tampered package must fail verification"


SCENARIOS = {"direct": scenario_direct, "relay_mailbox": scenario_relay_and_mailbox, "group": scenario_group, "group_files": scenario_group_files, "responsive": scenario_responsive, "files": scenario_files, "restore": scenario_restore, "recovery": scenario_recovery, "lan": scenario_lan, "portmap": scenario_portmap, "rpc": scenario_rpc, "update": scenario_update, "passphrase": scenario_passphrase, "windows": scenario_windows, "windows_update": scenario_windows_update, "msix": scenario_msix}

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
