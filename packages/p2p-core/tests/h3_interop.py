#!/usr/bin/env python3
"""p2p-core の HTTP/3（QUIC）のクライアントを Python の aioquic のサーバと相互接続して確かめる。

    pip install aioquic
    python3 packages/p2p-core/tests/h3_interop.py
"""
import asyncio, datetime, os, subprocess, sys, tempfile, threading
from aioquic.asyncio import serve
from aioquic.asyncio.protocol import QuicConnectionProtocol
from aioquic.h3.connection import H3_ALPN, H3Connection
from aioquic.h3.events import HeadersReceived, DataReceived
from aioquic.quic.configuration import QuicConfiguration
from aioquic.quic.events import ProtocolNegotiated
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

HERE = os.path.dirname(os.path.abspath(__file__))
PKG = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(PKG))
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))


def certs(d, names=("localhost",)):
    now = datetime.datetime.now(datetime.timezone.utc)
    k = ec.generate_private_key(ec.SECP256R1())
    ca = (x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Test CA")]))
          .issuer_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Test CA")])).public_key(k.public_key())
          .serial_number(1).not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
          .add_extension(x509.BasicConstraints(ca=True, path_length=None), critical=True).sign(k, hashes.SHA256()))
    lk = ec.generate_private_key(ec.SECP256R1())
    leaf = (x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, names[0])]))
            .issuer_name(ca.subject).public_key(lk.public_key()).serial_number(2)
            .not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
            .add_extension(x509.SubjectAlternativeName([x509.DNSName(n) for n in names]), critical=False).sign(k, hashes.SHA256()))
    open(os.path.join(d, "ca.pem"), "wb").write(ca.public_bytes(serialization.Encoding.PEM))
    open(os.path.join(d, "leaf.pem"), "wb").write(leaf.public_bytes(serialization.Encoding.PEM))
    open(os.path.join(d, "leaf.key"), "wb").write(lk.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))


class H3Server(QuicConnectionProtocol):
    def __init__(self, *a, **k):
        super().__init__(*a, **k)
        self.h3 = None
        self.reqs = {}

    def quic_event_received(self, event):
        if isinstance(event, ProtocolNegotiated):
            self.h3 = H3Connection(self._quic)
        if self.h3 is None:
            return
        for e in self.h3.handle_event(event):
            if isinstance(e, HeadersReceived):
                self.reqs[e.stream_id] = [dict((k.decode(), v.decode()) for k, v in e.headers), b""]
                if e.stream_ended:
                    self.respond(e.stream_id)
            elif isinstance(e, DataReceived):
                self.reqs[e.stream_id][1] += e.data
                if e.stream_ended:
                    self.respond(e.stream_id)

    def respond(self, sid):
        h, body = self.reqs.pop(sid)
        path = h.get(":path")
        if path == "/hello":
            self.h3.send_headers(sid, [(b":status", b"200"), (b"content-type", b"text/plain")])
            self.h3.send_data(sid, b"hello h3", end_stream=True)
        elif path == "/big":
            self.h3.send_headers(sid, [(b":status", b"200")])
            self.h3.send_data(sid, b"z" * 1048576, end_stream=True)
        elif path == "/echo":
            self.h3.send_headers(sid, [(b":status", b"200")])
            self.h3.send_data(sid, ("len:%d type:%s" % (len(body), h.get("content-type", ""))).encode(), end_stream=True)
        elif path == "/alt":
            self.h3.send_headers(sid, [(b":status", b"200")])
            self.h3.send_data(sid, b"hello h3 alt", end_stream=True)
        elif path == "/redirect":
            self.h3.send_headers(sid, [(b":status", b"302"), (b"location", b"/hello")], end_stream=True)
        elif path == "/trailers":
            self.h3.send_headers(sid, [(b":status", b"200")])
            self.h3.send_data(sid, b"body", end_stream=False)
            self.h3.send_headers(sid, [(b"x-trailer", b"yes")], end_stream=True)
        else:
            self.h3.send_headers(sid, [(b":status", b"404")], end_stream=True)
        self.transmit()


def start(d, host="127.0.0.1", cert="leaf.pem", key="leaf.key"):
    """HTTP/3 のサーバ（通常のものと、Retry を求めるもの）を別のスレッドで動かし、ポートを返す"""
    ports, ready = [], threading.Event()

    def run():
        async def main():
            for retry in (False, True):
                cfg = QuicConfiguration(is_client=False, alpn_protocols=H3_ALPN, max_datagram_frame_size=None)
                cfg.load_cert_chain(os.path.join(d, cert), os.path.join(d, key))
                srv = await serve(host, 0, configuration=cfg, create_protocol=H3Server, retry=retry)
                ports.append(srv._transport.get_extra_info("sockname")[1])
            ready.set()
            await asyncio.Future()
        asyncio.run(main())
    threading.Thread(target=run, daemon=True).start()
    ready.wait(10)
    return ports


def tls_alt_server(d, h3_port, dead_port):
    """HTTPS（TCP）のサーバ：応答の Alt-Svc で HTTP/3 の代替を知らせる（h3_port が 0 なら、誰もいないポート dead_port）"""
    import http.server, socket, ssl

    class H(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def do_GET(self):
            port = h3_port if h3_port else dead_port
            body = b"hello tcp" if h3_port else b"dead tcp"
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Alt-Svc", 'h3=":%d"; ma=600' % port)
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *a):
            pass
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key"))
    ctx.set_alpn_protocols(["http/1.1"])
    srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv.server_address[1]


def free_udp_port():
    import socket
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def lossy_relay(server_port, rate=0.03, seed=7):
    """UDP の中継：クライアント→サーバ・サーバ→クライアントの両方向で、決まった割合のデータグラムを捨てる（輻輳制御・損失の検出の試験）"""
    import random, socket
    rnd = random.Random(seed)
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 0))
    up = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    up.connect(("127.0.0.1", server_port))
    client = [None]
    stats = {"up": 0, "down": 0, "dropped": 0}

    def c2s():
        while True:
            d, a = s.recvfrom(65536)
            client[0] = a
            stats["up"] += 1
            if rnd.random() < rate:
                stats["dropped"] += 1
                continue
            up.send(d)

    def s2c():
        while True:
            d = up.recv(65536)
            stats["down"] += 1
            if client[0] is None or rnd.random() < rate:
                stats["dropped"] += 1
                continue
            s.sendto(d, client[0])
    threading.Thread(target=c2s, daemon=True).start()
    threading.Thread(target=s2c, daemon=True).start()
    return s.getsockname()[1], stats


def main():
    d = tempfile.mkdtemp(prefix="h3-interop-")
    certs(d)
    ports = start(d)
    lossy, stats = lossy_relay(ports[0])
    alt = tls_alt_server(d, ports[0], 0)
    dead = tls_alt_server(d, 0, free_udp_port())
    env = dict(os.environ, H3_TEST_PORT=str(ports[0]), H3_RETRY_PORT=str(ports[1]), H3_LOSSY_PORT=str(lossy), H3_ALT_PORT=str(alt), H3_ALT_DEAD_PORT=str(dead),
               TSUMUGI_TLS_CA=os.path.join(d, "ca.pem"))
    r = subprocess.run([TSR, "test", "h3_interop"], cwd=PKG, env=env, capture_output=True, text=True, timeout=600)
    print(r.stdout[-3000:], r.stderr[-3000:])
    print("lossy relay: %d datagrams up, %d down, %d dropped" % (stats["up"], stats["down"], stats["dropped"]))
    ok = r.returncode == 0 and "1 passed" in r.stdout
    print("p2p-core: HTTP/3 interop test", "PASSED" if ok else "FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
