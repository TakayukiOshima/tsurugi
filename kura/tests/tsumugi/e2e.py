#!/usr/bin/env python3
"""Tsumugi を Kura の上で動かす結合試験：QEMU の中の Kura の Tsumugi と、Linux の Tsumugi が P2P でつながる。

  python3 kura/tests/tsumugi/e2e.py

必要なもの：kura/tools/kura.py の準備一式（QEMU・OVMF・clang・ld.lld）、apps/tsumugi の Linux 版（tsr build 済み）。
QEMU のユーザーモードネットワークで UDP 47100 番をホストへ転送し、Linux のノードは 127.0.0.1:47100 に接続する。
"""
import os, queue, re, shutil, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
KURA = os.path.dirname(os.path.dirname(HERE))
ROOT = os.path.dirname(KURA)
sys.path.insert(0, os.path.join(KURA, "tools"))
import kura  # noqa: E402

TSR = os.path.join(ROOT, "target", "release", "tsr")
LINUX_EXE = os.path.join(ROOT, "apps", "tsumugi", "target", "debug", "tsumugi")


MEMO_EXTRA = '''
@operation(desc = "メモの件数を返す")
pub fn count_notes() -> u64 {
    load().len() as u64
}
'''


PING_EXTRA = '''
@operation(desc = "外部のサーバに問い合わせる")
pub fn ping(addr: String) -> String {
    match tsumugi_sdk.net.request(addr.as_str(), b"ping", 3000) { Some(b) => String.from_utf8_lossy(b.as_slice()), None => String.from("no-answer") }
}

@operation(desc = "WebSocket で 1 往復する")
pub fn chat(url: String, text: String) -> String {
    let mut ws = match tsumugi_sdk.websocket.connect(url.as_str()) { Ok(w) => w, Err(e) => return format("ws-error:{}", e) }
    if !ws.send_text(text.as_str()) { return String.from("ws-error:send") }
    let reply = match ws.recv(20000) {
        tsumugi_sdk.websocket.WsEvent.Text(t) => t,
        tsumugi_sdk.websocket.WsEvent.Binary(b) => format("binary {} bytes", b.len()),
        tsumugi_sdk.websocket.WsEvent.Closed(c, r) => format("closed {} {}", c, r),
        tsumugi_sdk.websocket.WsEvent.Timeout => String.from("timeout"),
        tsumugi_sdk.websocket.WsEvent.Error(e) => format("ws-error:{}", e),
    }
    ws.close(1000, "bye")
    reply
}

@operation(desc = "HTTP/3（QUIC）で Web のページを取ってくる")
pub fn web3(url: String) -> String {
    match tsumugi_sdk.http.get_http3(url.as_str()) {
        Ok(r) => format("{} {} {}", r.version, r.status, r.text()),
        Err(e) => format("http-error:{}", e),
    }
}

@operation(desc = "Web のページを取ってきて、HTTP の版も返す")
pub fn web2(url: String) -> String {
    match tsumugi_sdk.http.get(url.as_str()) {
        Ok(r) => format("{} {} {}", r.version, r.status, r.text()),
        Err(e) => format("http-error:{}", e),
    }
}

@operation(desc = "Web のページを取ってくる")
pub fn web(url: String) -> String {
    match tsumugi_sdk.http.get(url.as_str()) {
        Ok(r) => format("{} {} {}", r.status, r.url, r.text()),
        Err(e) => format("http-error:{}", e),
    }
}

@operation(desc = "外部のサーバと TLS でやり取りする")
pub fn secure(addr: String) -> String {
    match tsumugi_sdk.net.tls_request(addr.as_str(), b"hello\n", 30000) {
        Ok(b) => String.from_utf8_lossy(b.as_slice()),
        Err(e) => format("tls-error:{}", e),
    }
}

@operation(desc = "外部のサーバと TCP でやり取りする")
pub fn fetch(addr: String) -> String {
    let body = Vec.repeat_value(97u8, 400000)
    match tsumugi_sdk.net.tcp_request(addr.as_str(), body.as_slice(), 60000) {
        Some(b) => format("{} bytes, head={}", b.len(), String.from_utf8_lossy(&b.as_slice()[0..if b.len() < 10 { b.len() } else { 10 }])),
        None => String.from("no-answer"),
    }
}
'''


def udp_echo():
    """ホストの UDP エコー（QEMU の中からは 10.0.2.2 に見える）。ポート番号を返す"""
    import socket
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 0))

    def loop():
        while True:
            data, addr = s.recvfrom(2048)
            s.sendto(b"pong:" + data, addr)
    threading.Thread(target=loop, daemon=True).start()
    return s.getsockname()[1]


def tcp_server():
    """ホストの TCP サーバ：相手が送り終えるまで読み、「tcp:受け取った長さ:」と 1 MB を返して閉じる"""
    import socket
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 0))
    s.listen(4)

    def serve(c):
        data = b""
        while True:
            b = c.recv(65536)
            if not b:
                break
            data += b
        c.sendall(b"tcp:%d:" % len(data) + b"z" * 1000000)
        c.close()

    def loop():
        while True:
            c, _ = s.accept()
            threading.Thread(target=serve, args=(c,), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return s.getsockname()[1]


DNS_QUERIES = []
TLS_PORTS = [0, 0]
HTTP_PORTS = [0, 0]
WS_PORTS = [0, 0]
H2_PORT = [None]
H3_PORT = [None]


def dns_server():
    """ホストの DNS サーバ（試験用）：*.tsumugi.test を 10.0.2.2（QEMU から見たホスト）に答え、ほかは NXDOMAIN"""
    import socket
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 0))

    def loop():
        while True:
            q, addr = s.recvfrom(512)
            i, labels = 12, []
            while q[i] != 0:
                labels.append(q[i + 1:i + 1 + q[i]].decode())
                i += 1 + q[i]
            name = ".".join(labels).lower()
            DNS_QUESTIONS = q[12:i + 5]
            DNS_QUERIES.append(name)
            if name.endswith(".tsumugi.test"):
                r = q[:2] + b"\x81\x80\x00\x01\x00\x01\x00\x00\x00\x00" + DNS_QUESTIONS + b"\xc0\x0c\x00\x01\x00\x01\x00\x00\x00\x3c\x00\x04" + bytes([10, 0, 2, 2])
            else:
                r = q[:2] + b"\x81\x83\x00\x01\x00\x00\x00\x00\x00\x00" + DNS_QUESTIONS
            s.sendto(r, addr)
    threading.Thread(target=loop, daemon=True).start()
    return s.getsockname()[1]


def tls_servers(d):
    """ホストの TLS 1.3 のサーバ 2 つ：試験用の CA が（中間の CA を経て）発行した echo.tsumugi.test の RSA の証明書のものと、
    信頼されない自己署名のもの。1 行読んで "tls:" をつけて返す。試験用の CA の PEM のパスとポートを返す"""
    import datetime, socket, ssl
    from cryptography import x509
    from cryptography.x509.oid import NameOID
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec, rsa
    now = datetime.datetime.now(datetime.timezone.utc)

    def mk(key, cn, issuer, ikey, ca=False, sans=()):
        b = (x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)]))
             .issuer_name(issuer.subject if issuer else x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)]))
             .public_key(key.public_key()).serial_number(x509.random_serial_number())
             .not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
             .add_extension(x509.BasicConstraints(ca=ca, path_length=None), critical=True))
        if sans:
            b = b.add_extension(x509.SubjectAlternativeName([x509.DNSName(s) for s in sans]), critical=False)
        return b.sign(ikey, hashes.SHA256())

    def pem(c):
        return c.public_bytes(serialization.Encoding.PEM)

    def kpem(k):
        return k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())

    cak = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    ca = mk(cak, "Tsumugi Test CA", None, cak, ca=True)
    ik = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    ic = mk(ik, "Tsumugi Test Intermediate", ca, cak, ca=True)
    lk = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    lc = mk(lk, "echo", ic, ik, sans=["echo.tsumugi.test"])
    sk = ec.generate_private_key(ec.SECP256R1())
    sc = mk(sk, "echo", None, sk, sans=["echo.tsumugi.test"])
    files = {}
    for n, data in [("ca.pem", pem(ca)), ("good.pem", pem(lc) + pem(ic)), ("good.key", kpem(lk)), ("self.pem", pem(sc)), ("self.key", kpem(sk))]:
        files[n] = os.path.join(d, n)
        open(files[n], "wb").write(data)
    ports = []
    for c, k in [("good.pem", "good.key"), ("self.pem", "self.key")]:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_3
        ctx.load_cert_chain(files[c], files[k])
        s = socket.socket()
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s.bind(("127.0.0.1", 0))
        s.listen(4)

        def serve(conn, ctx=ctx):
            try:
                t = ctx.wrap_socket(conn, server_side=True)
                data = b""
                while b"\n" not in data:
                    x = t.recv(4096)
                    if not x:
                        break
                    data += x
                t.sendall(b"tls:" + data)
                t.unwrap()
            except Exception:
                pass
            finally:
                conn.close()

        def loop(s=s, serve=serve):
            while True:
                c2, _ = s.accept()
                threading.Thread(target=serve, args=(c2,), daemon=True).start()
        threading.Thread(target=loop, daemon=True).start()
        ports.append(s.getsockname()[1])
    return files["ca.pem"], ports[0], ports[1]


def http_servers(d):
    """ホストの HTTP と HTTPS のサーバ（HTTPS の証明書は tls_servers が作った試験用の CA の連鎖）。ポートを返す"""
    import ssl
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    ports = {}

    class H(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *a):
            pass

        def do_GET(self):
            if self.path == "/hello":
                body = b"hello web"
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            elif self.path == "/redirect":
                self.send_response(302)
                self.send_header("Location", "https://echo.tsumugi.test:%d/chunked" % ports["https"])
                self.send_header("Content-Length", "0")
                self.end_headers()
            elif self.path == "/chunked":
                self.send_response(200)
                self.send_header("Transfer-Encoding", "chunked")
                self.end_headers()
                for part in [b"chunked", b"-", b"ok"]:
                    self.wfile.write(b"%x\r\n%s\r\n" % (len(part), part))
                self.wfile.write(b"0\r\n\r\n")
            else:
                self.send_response(404)
                self.send_header("Content-Length", "0")
                self.end_headers()

    h = ThreadingHTTPServer(("127.0.0.1", 0), H)
    s = ThreadingHTTPServer(("127.0.0.1", 0), H)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_cert_chain(os.path.join(d, "good.pem"), os.path.join(d, "good.key"))
    s.socket = ctx.wrap_socket(s.socket, server_side=True)
    for name, srv in [("http", h), ("https", s)]:
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        ports[name] = srv.server_address[1]
    return ports["http"], ports["https"]


def ws_servers(d):
    """ホストの WebSocket のエコーサーバ（標準ライブラリだけの最小限の実装）。ws と wss（試験用の CA の連鎖の証明書）。ポートを返す"""
    import base64, hashlib, socket, ssl, struct

    def recv_exact(c, n):
        b = b""
        while len(b) < n:
            x = c.recv(n - len(b))
            if not x:
                raise EOFError
            b += x
        return b

    def serve(c):
        try:
            req = b""
            while b"\r\n\r\n" not in req:
                x = c.recv(4096)
                if not x:
                    return
                req += x
            key = [l.split(b":", 1)[1].strip() for l in req.split(b"\r\n") if l.lower().startswith(b"sec-websocket-key:")][0]
            acc = base64.b64encode(hashlib.sha1(key + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest())
            c.sendall(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: " + acc + b"\r\n\r\n")
            while True:
                h = recv_exact(c, 2)
                op, n = h[0] & 15, h[1] & 127
                if n == 126:
                    n = struct.unpack(">H", recv_exact(c, 2))[0]
                elif n == 127:
                    n = struct.unpack(">Q", recv_exact(c, 8))[0]
                mask = recv_exact(c, 4)
                data = bytes(b ^ mask[i % 4] for i, b in enumerate(recv_exact(c, n)))
                if op == 8:
                    c.sendall(bytes([0x88, len(data[:2])]) + data[:2])
                    return
                if op == 1:
                    out = ("echo:" + data.decode()).encode()
                    hdr = bytes([0x81, len(out)]) if len(out) < 126 else bytes([0x81, 126]) + struct.pack(">H", len(out))
                    c.sendall(hdr + out)
        except Exception:
            pass
        finally:
            c.close()

    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_cert_chain(os.path.join(d, "good.pem"), os.path.join(d, "good.key"))
    ports = []
    for tls in (False, True):
        s = socket.socket()
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s.bind(("127.0.0.1", 0))
        s.listen(4)

        def loop(s=s, tls=tls):
            while True:
                c, _ = s.accept()
                if tls:
                    try:
                        c = ctx.wrap_socket(c, server_side=True)
                    except Exception:
                        c.close()
                        continue
                threading.Thread(target=serve, args=(c,), daemon=True).start()
        threading.Thread(target=loop, daemon=True).start()
        ports.append(s.getsockname()[1])
    return ports[0], ports[1]


def h2_server(d):
    """ホストの HTTP/2 のサーバ（TLS、ALPN は h2。p2p-core の tests/h2_interop.py のものを使う）。Python の h2 がなければ None"""
    import socket, ssl
    try:
        sys.path.insert(0, os.path.join(ROOT, "packages", "p2p-core", "tests"))
        import h2_interop
    except ImportError:
        return None
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_cert_chain(os.path.join(d, "good.pem"), os.path.join(d, "good.key"))
    ctx.set_alpn_protocols(["h2"])
    s = socket.socket()
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 0))
    s.listen(4)

    def loop():
        while True:
            c, _ = s.accept()
            try:
                t = ctx.wrap_socket(c, server_side=True)
            except Exception:
                c.close()
                continue
            threading.Thread(target=h2_interop.h2_serve, args=(t,), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return s.getsockname()[1]


def h3_server(d):
    """ホストの HTTP/3 のサーバ（QUIC、UDP。p2p-core の tests/h3_interop.py のものを使う）。Python の aioquic がなければ None"""
    try:
        sys.path.insert(0, os.path.join(ROOT, "packages", "p2p-core", "tests"))
        import h3_interop
    except ImportError:
        return None
    return h3_interop.start(d, cert="good.pem", key="good.key")[0]


def write_script(path, rules):
    with open(path, "w", encoding="utf-8") as f:
        for k, v in rules:
            f.write("%s => %s\n" % (k, v.replace("\\", "\\\\").replace("\n", "\\n")))


AUDIT_TAIL = re.compile(r"audit: #\d+ \S+ \(kernel\) .*chain=[0-9a-f]+$")


# 起動し直した後の VM も含めて集める
CALL_TIMES = []


class Proc:
    def __init__(self, name, cmd, env=None):
        self.name = name
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env)
        self.q = queue.Queue()
        self.lines = []
        # アプリの呼出し（/call）にかかった時間：(秒, 呼出し, 結果の行)。アプリの操作には 10 秒の上限があるので、上限との余裕を見るのに使う
        self.call = None
        threading.Thread(target=self._reader, daemon=True).start()

    def _note(self, text):
        if self.call and (text.startswith("[ok] ") or text.startswith("[err] ")):
            CALL_TIMES.append((time.time() - self.call[1], self.call[0], text[:100]))
            self.call = None

    def slowest_calls(self, n=5):
        return "\n".join("info   %.1f s  %s -> %s" % c for c in sorted(CALL_TIMES, reverse=True)[:n])

    def _reader(self):
        buf = b""
        while True:
            b = self.p.stdout.read1(4096) if hasattr(self.p.stdout, "read1") else self.p.stdout.read(1)
            if not b:
                break
            buf += b
            while b"\n" in buf:
                line, buf = buf.split(b"\n", 1)
                text = line.decode("utf-8", "replace").replace("\r", "").replace("\x1b", "")
                # 監査サーバの行が、ほかの行の途中に割り込むことがある（シリアルを共有している）。割り込んだ部分を除き、続きの行とつなぐ
                m = AUDIT_TAIL.search(text)
                if m and m.start() > 0:
                    self.q.put(text[m.start():])
                    carry = text[:m.start()]
                    if b"\n" in buf:
                        nxt, buf = buf.split(b"\n", 1)
                        text = carry + nxt.decode("utf-8", "replace").replace("\r", "").replace("\x1b", "")
                    else:
                        buf = carry.encode() + buf
                        continue
                self._note(text)
                self.q.put(text)

    def send(self, line, slow=False):
        data = (line + "\n").encode()
        if line.startswith("/call "):
            self.call = (line[6:], time.time())
        if slow:
            # シリアルの受信バッファ（16 バイト）があふれないよう少しずつ送る
            for i in range(0, len(data), 8):
                self.p.stdin.write(data[i:i + 8])
                self.p.stdin.flush()
                time.sleep(0.05)
        else:
            self.p.stdin.write(data)
            self.p.stdin.flush()

    def expect(self, pattern, timeout=120):
        rx = re.compile(pattern)
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.q.get(timeout=0.5)
            except queue.Empty:
                continue
            self.lines.append(line)
            m = rx.search(line)
            if m:
                return m
        raise AssertionError("%s: timed out waiting for /%s/\n--- last output:\n%s" % (self.name, pattern, "\n".join(self.lines[-40:])))

    def dump(self):
        while True:
            try:
                self.lines.append(self.q.get_nowait())
            except queue.Empty:
                break
        sys.stderr.write("--- %s output (last 60 lines):\n%s\n" % (self.name, "\n".join(self.lines[-60:])))

    def close(self):
        try:
            self.p.kill()
        except Exception:
            pass


def main():
    kura.PROFILE = "tsumugi"
    # 名前の解決は試験用の DNS サーバに問い合わせる（環境変数 KURA_DNS を足した tsumugi.env で作る）
    dport = dns_server()
    progs, extra, mem, qargs = kura.PROFILES["tsumugi"]
    envf = os.path.join(tempfile.mkdtemp(prefix="tsumugi-env-"), "tsumugi.env")
    with open(envf, "w") as f:
        f.write(open(os.path.join(KURA, "profiles", "tsumugi", "tsumugi.env")).read().rstrip("\n") + "\nKURA_DNS=10.0.2.2:%d\n" % dport)
    # TLS：信頼する CA は試験用の CA だけ（Kura の /etc/ssl/certs/ca-certificates.crt に入れる）
    ca_pem, TLS_PORTS[0], TLS_PORTS[1] = tls_servers(os.path.dirname(envf))
    HTTP_PORTS[0], HTTP_PORTS[1] = http_servers(os.path.dirname(envf))
    WS_PORTS[0], WS_PORTS[1] = ws_servers(os.path.dirname(envf))
    H2_PORT[0] = h2_server(os.path.dirname(envf))
    H3_PORT[0] = h3_server(os.path.dirname(envf))
    extra = [(n, p) for n, p in extra if n != "rootfs/etc/ssl/certs/ca-certificates.crt"] + [("rootfs/etc/ssl/certs/ca-certificates.crt", ca_pem)]
    # デバイスサーバを一度わざと落とす（受信 10 フレームの後）。それより後の試験は作り直したデバイスサーバの上で動く
    devd_env = os.path.join(os.path.dirname(envf), "devd.env")
    with open(devd_env, "w") as f:
        f.write("KURA_DEVD_CRASH_AFTER=10\n")
        # TCP のフレームを、Kura から送るものは 3%、受け取るものは 1% 捨てる（TCP の輻輳制御・高速再送・順序の違うセグメントの保持の試験）。
        # 受け取る側の送り手は QEMU の user ネットワークの TCP（古い Reno：部分 ACK で送り直さない）で、1 つの窓に欠けが 2 つできるたびに
        # 1 秒以上の再送タイマを待ち、送り直しも失われると倍々に延びる。3% では 1 MB の受け取りが 10 秒（アプリの操作の上限）を超えることがある
        f.write("KURA_DEVD_DROP_TCP_PERMILLE=30\nKURA_DEVD_DROP_TCP_RX_PERMILLE=10\n")
    extra = extra + [("devd.env", devd_env)]
    kura.PROFILES["tsumugi"] = (progs, [(n, envf if n == "tsumugi.env" else p) for n, p in extra], mem, qargs)
    kura.build()
    if not os.path.exists(LINUX_EXE):
        subprocess.run([TSR, "build"], cwd=os.path.join(ROOT, "apps", "tsumugi"), check=True)
    tmp = tempfile.mkdtemp(prefix="tsumugi-kura-")
    # 永続ディスクは新しく作る（最後に同じディスクで起動し直し、残っていることを確かめる）
    os.environ["KURA_DISK"] = os.path.join(tmp, "disk.img")
    # TPM（swtpm があれば）も新しくする：ディスクの鍵を封印し、起動を記録する
    os.environ["KURA_TPM"] = os.path.join(tmp, "tpm")
    tpm = kura.tpm_dir() is not None
    vm = Proc("kura", kura.qemu_cmd())
    lin = None
    try:
        # ネットワークとディスクはデバイスサーバ（devd）が MSI-X の割込みで扱い、Tsumugi は共有の領域でやり取りする
        vm.expect(r"devd: virtio-net up, mac \S+ \(MSI-X vector 0x40\)", 600)
        vm.expect(r"kura_rt: network via device server", 60)
        vm.expect(r"kura_rt: disk via device server", 60)
        if tpm:
            vm.expect(r"kura_rt: new disk key sealed by the TPM", 120)
            vm.expect(r"kura_rt: formatted persistent store \(encrypted\)", 60)
        m = vm.expect(r"\[ready\] id=(\w+) port=47100", 600)
        kura_id = m.group(1)
        print("ok   boot: Tsumugi on Kura is ready (id %s)" % kura_id, flush=True)
        if tpm:
            # 入力を待つようになったら、起動がうまくいったと TPM に記録する（KURA_CONFIRM_BOOT=1）
            vm.expect(r"kura_rt: boot confirmed \(slot A, minimum image version 1\)", 120)
            print("ok   tpm: disk key sealed by the TPM (device server), boot recorded in the TPM", flush=True)
        env = dict(os.environ, TSUMUGI_TSR=TSR, TSUMUGI_SDK=os.path.join(ROOT, "packages"), NO_COLOR="1", TSUMUGI_LAN_PORT="0")
        home = os.path.join(tmp, "linux")
        script = os.path.join(tmp, "script.txt")
        write_script(script, [("x", "SAY x")])
        subprocess.run([LINUX_EXE, "init", "--home", home, "--consent"], env=env, check=True, capture_output=True)
        lin = Proc("linux", [LINUX_EXE, "run", "--home", home, "--port", "0", "--script", script, "--peer", "127.0.0.1:47100"], env=env)
        lin_id = lin.expect(r"\[ready\] id=(\w+)").group(1)
        # 接続（Noise XX の相互認証）
        lin.expect(r"\[conn\] %s 127\.0\.0\.1:47100 tsumugi" % kura_id, 180)
        vm.expect(r"\[conn\] %s 10\.0\.2\.2:\d+ tsumugi" % lin_id, 180)
        if not any("devd: first interrupt from virtio-net" in l for l in vm.lines):
            vm.expect(r"devd: first interrupt from virtio-net", 60)
        if not any("root: restarted devd" in l for l in vm.lines):
            vm.expect(r"root: restarted devd", 120)
        # 作り直したデバイスサーバの起動の表示が終わるまで待つ（シリアルを共有しているので、チャットの返事と混ざらないように）
        if sum("devd: virtio-net up" in l for l in vm.lines) < 2:
            vm.expect(r"devd: virtio-net up", 120)
        print("ok   devd: the device server crashed on purpose and was restarted; the network and disk keep working", flush=True)
        print("ok   connect: Linux <-> Kura (Noise XX over virtio-net and UDP/IP; device server, interrupt-driven)", flush=True)
        # Kura のチャット（AI シェル）
        vm.send("こんにちは", slow=True)
        vm.expect(r"\[chat\] こんにちは。Kura の上の Tsumugi です", 120)
        print("ok   chat: AI shell on Kura", flush=True)
        # 推論の行列計算は std.thread のワーカー（追加の TCB）で複数のコアに分ける
        vm.send("/model bench", slow=True)
        m = vm.expect(r"\[model\] 行列計算 .*?：1 スレッド (\d+) ms、(\d+) スレッド (\d+) ms（結果は(\S+)）", 600)
        one, nthr, many, same = int(m.group(1)), int(m.group(2)), int(m.group(3)), m.group(4)
        cores = int(os.environ.get("KURA_SMP", "2"))
        assert nthr == min(cores, 16) and same == "同じ" and (nthr == 1 or many < one), m.group(0)
        print("ok   threads: inference matvec on %d cores (%d ms -> %d ms, same result)" % (nthr, one, many), flush=True)
        # Linux で作ったアプリが Kura に知らされ、Kura が検索してソースごと取得する
        lin.send("/new memo memo メモ")
        lin.expect(r"\[ok\] メモ（memo）を作成しました", 600)
        lin.send("/publish memo public")
        lin.expect(r"\[ok\] 公開しました")
        vm.expect(r"\[app\] メモ を見つけました（memo）", 180)
        vm.send("/search メモ", slow=True)
        vm.expect(r"\[search\] memo メモ v0\.1\.0 作成者=%s" % lin_id, 60)
        print("ok   discover: app announced over P2P and found by search on Kura", flush=True)
        vm.send("/install memo", slow=True)
        vm.expect(r"\[card\] ┌ インストールの確認: メモ", 600)
        print("ok   fetch: repository fetched over P2P and verified on Kura", flush=True)
        vm.send("/approve-install", slow=True)
        vm.expect(r"\[ok\] メモ をインストールしました", 120)
        print("ok   install: build delegated to the Linux node, app installed on Kura", flush=True)
        # アプリの実行：Kura 用の ELF を子プロセスとして動かす
        vm.send('/call memo.add_note(text="Kura で書いたメモ")', slow=True)
        vm.expect(r"\[ok\] memo\.add_note\(.*\) => 1", 120)
        vm.send("/call memo.list_notes()", slow=True)
        vm.expect(r"\[ok\] memo\.list_notes\(\) => .*Kura で書いたメモ", 120)
        print("ok   run: app operations run as a child process on Kura", flush=True)
        # 改修の委譲：Kura が指示を出し、Linux のノードが AI 改修とビルドをして、Kura がコミットを取り寄せて確かめる
        main = open(os.path.join(home, "apps", "memo", "src", "main.tsr"), encoding="utf-8").read()
        write_script(script, [("件数", "=== FILE src/main.tsr\n" + main + MEMO_EXTRA + "=== END"), ("x", "SAY x")])
        vm.send("/edit memo メモの件数を返す操作を足して", slow=True)
        vm.expect(r"\[card\] ┌ 変更確認 .*（1 回目で成功=true）", 900)
        vm.expect(r"\[card\] │ M src/main.tsr", 30)
        vm.send("/apply", slow=True)
        vm.expect(r"\[ok\] .* を反映しました（切り戻し用のタグ pre-", 900)
        vm.send("/apps", slow=True)
        vm.expect(r"\[app\] memo メモ v0\.1\.0 ops=5", 60)
        vm.send("/call memo.count_notes()", slow=True)
        vm.expect(r"\[ok\] memo\.count_notes\(\) => 1", 120)
        # 外部通信：net 権限（宛先 10.0.2.2）を足す改修 → 中核の確認 → 権限の付与 → Kura の上のアプリから外へ送る
        port = udp_echo()
        net_main = (main + MEMO_EXTRA).replace("@permission(notify)\n", "@permission(notify)\n@permission(net(host = \"echo.tsumugi.test\"))\n") + PING_EXTRA
        write_script(script, [("外部", "=== FILE src/main.tsr\n" + net_main + "=== END"), ("x", "SAY x")])
        vm.send("/edit memo 外部のサーバに問い合わせる操作を足して", slow=True)
        vm.expect(r"\[card\] │ 権限の追加: net\(host=echo\.tsumugi\.test\)", 900)
        vm.send("/apply", slow=True)
        code = vm.expect(r"確認コードを入力してください: (\w+)", 60).group(1)
        vm.send(code, slow=True)
        vm.expect(r"\[ok\] .* を反映しました", 900)
        vm.send('/call memo.ping(addr="echo.tsumugi.test:%d")' % port, slow=True)
        vm.expect(r"\[err\] .*not-granted:net", 60)
        vm.send("/grant memo net", slow=True)
        code = vm.expect(r"確認コードを入力してください: (\w+)", 60).group(1)
        vm.send(code, slow=True)
        vm.expect(r"\[ok\] 権限 net を付与しました", 60)
        vm.send('/call memo.ping(addr="echo.tsumugi.test:%d")' % port, slow=True)
        vm.expect(r"\[ok\] memo\.ping\(.*\) => .*pong:ping", 120)
        vm.send('/call memo.ping(addr="other.tsumugi.test:%d")' % port, slow=True)
        vm.expect(r"\[ok\] memo\.ping\(.*\) => .*no-answer", 120)
        tport = tcp_server()
        vm.send('/call memo.fetch(addr="echo.tsumugi.test:%d")' % tport, slow=True)
        t_fetch = time.time()
        vm.expect(r"\[ok\] memo\.fetch\(.*\) => .*1000011 bytes, head=tcp:400000", 300)
        print("info TCP 400 KB up and 1 MB down from a Kura app with 3%% of sent and 1%% of received TCP frames dropped: %.1f s" % (time.time() - t_fetch), flush=True)
        if not any("devd: test loss: dropped" in l for l in vm.lines):
            vm.expect(r"devd: test loss: dropped", 30)
        vm.send('/call memo.fetch(addr="10.0.2.3:%d")' % tport, slow=True)
        vm.expect(r"\[ok\] memo\.fetch\(.*\) => .*no-answer", 180)
        vm.send('/call memo.secure(addr="echo.tsumugi.test:%d")' % TLS_PORTS[0], slow=True)
        vm.expect(r"\[ok\] memo\.secure\(.*\) => .*tls:hello", 300)
        vm.send('/call memo.secure(addr="echo.tsumugi.test:%d")' % TLS_PORTS[1], slow=True)
        vm.expect(r"\[ok\] memo\.secure\(.*\) => .*tls-error:certificate:untrusted-issuer", 300)
        print("ok   tls: TLS 1.3 from a Kura app (RSA chain verified against the CA bundle); an untrusted certificate is refused", flush=True)
        vm.send('/call memo.web(url="http://echo.tsumugi.test:%d/hello")' % HTTP_PORTS[0], slow=True)
        vm.expect(r"\[ok\] memo\.web\(.*\) => .*200 http://echo\.tsumugi\.test:%d/hello hello web" % HTTP_PORTS[0], 300)
        vm.send('/call memo.web(url="http://echo.tsumugi.test:%d/redirect")' % HTTP_PORTS[0], slow=True)
        vm.expect(r"\[ok\] memo\.web\(.*\) => .*200 https://echo\.tsumugi\.test:%d/chunked chunked-ok" % HTTP_PORTS[1], 300)
        vm.send('/call memo.web(url="http://other.tsumugi.test:%d/hello")' % HTTP_PORTS[0], slow=True)
        vm.expect(r"\[ok\] memo\.web\(.*\) => .*http-error:cannot-resolve", 120)
        print("ok   http: HTTP and HTTPS (chunked, redirect from http to https) from a Kura app; undeclared hosts are refused", flush=True)
        vm.send('/call memo.chat(url="ws://echo.tsumugi.test:%d/", text="やあ")' % WS_PORTS[0], slow=True)
        vm.expect(r"\[ok\] memo\.chat\(.*\) => .*echo:やあ", 300)
        vm.send('/call memo.chat(url="wss://echo.tsumugi.test:%d/chat", text="secure")' % WS_PORTS[1], slow=True)
        vm.expect(r"\[ok\] memo\.chat\(.*\) => .*echo:secure", 300)
        vm.send('/call memo.chat(url="ws://other.tsumugi.test:%d/", text="x")' % WS_PORTS[0], slow=True)
        vm.expect(r"\[ok\] memo\.chat\(.*\) => .*ws-error:cannot-resolve", 120)
        print("ok   websocket: ws and wss from a Kura app; undeclared hosts are refused", flush=True)
        if H2_PORT[0] is None:
            print("skip http2: Python's h2 is not installed (pip install h2)", flush=True)
        else:
            vm.send('/call memo.web2(url="https://echo.tsumugi.test:%d/hello")' % H2_PORT[0], slow=True)
            vm.expect(r"\[ok\] memo\.web2\(.*\) => .*HTTP/2 200 hello h2", 300)
            vm.send('/call memo.web2(url="https://echo.tsumugi.test:%d/redirect")' % H2_PORT[0], slow=True)
            vm.expect(r"\[ok\] memo\.web2\(.*\) => .*HTTP/2 200 hello h2", 300)
            vm.send('/call memo.web2(url="https://echo.tsumugi.test:%d/hello")' % HTTP_PORTS[1], slow=True)
            vm.expect(r"\[ok\] memo\.web2\(.*\) => .*HTTP/1\.1 200 hello web", 300)
            print("ok   http2: HTTP/2 over TLS (ALPN h2) from a Kura app, with redirect; HTTP/1.1 fallback", flush=True)
        if H3_PORT[0] is None:
            print("skip http3: Python's aioquic is not installed (pip install aioquic)", flush=True)
        else:
            vm.send('/call memo.web3(url="https://echo.tsumugi.test:%d/hello")' % H3_PORT[0], slow=True)
            vm.expect(r"\[ok\] memo\.web3\(.*\) => .*HTTP/3 200 hello h3", 300)
            vm.send('/call memo.web3(url="https://echo.tsumugi.test:%d/redirect")' % H3_PORT[0], slow=True)
            vm.expect(r"\[ok\] memo\.web3\(.*\) => .*HTTP/3 200 hello h3", 300)
            vm.send('/call memo.web3(url="https://other.tsumugi.test:%d/hello")' % H3_PORT[0], slow=True)
            vm.expect(r"\[ok\] memo\.web3\(.*\) => .*http-error:cannot-resolve", 120)
            print("ok   http3: HTTP/3 over QUIC (UDP) from a Kura app, with redirect; undeclared hosts are refused", flush=True)
        assert "echo.tsumugi.test" in DNS_QUERIES and "other.tsumugi.test" not in DNS_QUERIES, DNS_QUERIES
        print("ok   net: app with the net permission resolves its declared name over DNS and talks UDP and TCP to it; other names and hosts are refused", flush=True)
        print("ok   edit: AI change delegated to Linux, commit fetched and verified, applied and run on Kura", flush=True)
        # 新しいアプリの作成（ひな形からのコミットは Kura で作り、ビルドだけを頼む）
        vm.send("/new memo note ノート", slow=True)
        vm.expect(r"\[ok\] ノート（note）を作成しました", 900)
        vm.send('/call note.add_note(text="x")', slow=True)
        vm.expect(r"\[ok\] note\.add_note\(.*\) => 1", 120)
        print("ok   create: new app on Kura, build delegated, runs on Kura", flush=True)
        vm.send("/status", slow=True)
        vm.expect(r"\[status\] id=\w+ .* peers=1", 60)
        # 起動し直す（同じディスク）：ノードの鍵・入れたアプリ・アプリのデータが残っている
        vm.close()
        vm.p.wait()
        lin.close()
        lin = None
        vm = Proc("kura", kura.qemu_cmd())
        vm.expect(r"kura_rt: persistent store loaded \(\d+ records", 600)
        if tpm:
            assert not any("could not unseal" in l or "store locked" in l for l in vm.lines)
        vm.expect(r"\[ready\] id=%s port=47100" % kura_id, 600)
        vm.send("/call memo.count_notes()", slow=True)
        vm.expect(r"\[ok\] memo\.count_notes\(\) => 1", 120)
        vm.send('/call note.add_note(text="y")', slow=True)
        vm.expect(r"\[ok\] note\.add_note\(.*\) => 2", 120)
        print("ok   persist: after a reboot on the same virtio-blk disk, the node keeps its id, installed apps and their data", flush=True)
        print("info slowest app calls on Kura (the limit is 10 s):\n" + vm.slowest_calls(), flush=True)
        print("PASSED", flush=True)
    except BaseException:
        if CALL_TIMES:
            sys.stderr.write("slowest app calls on Kura (the limit is 10 s):\n%s\n" % vm.slowest_calls())
        vm.dump()
        if lin:
            lin.dump()
        raise
    finally:
        vm.close()
        if lin:
            lin.close()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
