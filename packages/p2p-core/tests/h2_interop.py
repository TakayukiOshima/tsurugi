#!/usr/bin/env python3
"""p2p-core の HTTP/2 のクライアントを Python の h2（hyper-h2）のサーバと相互接続して確かめる。

    pip install h2
    python3 packages/p2p-core/tests/h2_interop.py
"""
import datetime, os, socket, ssl, subprocess, sys, tempfile, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import h2.config, h2.connection, h2.events
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

HERE = os.path.dirname(os.path.abspath(__file__))
PKG = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(PKG))
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))


def certs(d):
    now = datetime.datetime.now(datetime.timezone.utc)
    k = ec.generate_private_key(ec.SECP256R1())
    ca = (x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Test CA")]))
          .issuer_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Test CA")])).public_key(k.public_key())
          .serial_number(1).not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
          .add_extension(x509.BasicConstraints(ca=True, path_length=None), critical=True).sign(k, hashes.SHA256()))
    lk = ec.generate_private_key(ec.SECP256R1())
    leaf = (x509.CertificateBuilder().subject_name(x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "localhost")]))
            .issuer_name(ca.subject).public_key(lk.public_key()).serial_number(2)
            .not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
            .add_extension(x509.SubjectAlternativeName([x509.DNSName("localhost")]), critical=False).sign(k, hashes.SHA256()))
    open(os.path.join(d, "ca.pem"), "wb").write(ca.public_bytes(serialization.Encoding.PEM))
    open(os.path.join(d, "leaf.pem"), "wb").write(leaf.public_bytes(serialization.Encoding.PEM))
    open(os.path.join(d, "leaf.key"), "wb").write(lk.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))


def send_body(conn, sock, sid, data):
    """流量制御の窓に合わせて送る"""
    while data:
        win = conn.local_flow_control_window(sid)
        n = min(win, conn.max_outbound_frame_size, len(data))
        if n <= 0:
            ev = conn.receive_data(sock.recv(65535))
            sock.sendall(conn.data_to_send())
            continue
        conn.send_data(sid, data[:n])
        data = data[n:]
        sock.sendall(conn.data_to_send())


def h2_serve(sock):
    conn = h2.connection.H2Connection(config=h2.config.H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    reqs, bodies = {}, {}
    try:
        while True:
            data = sock.recv(65535)
            if not data:
                return
            for e in conn.receive_data(data):
                if isinstance(e, h2.events.RequestReceived):
                    reqs[e.stream_id] = {k.decode() if isinstance(k, bytes) else k: v.decode() if isinstance(v, bytes) else v for k, v in e.headers}
                    bodies[e.stream_id] = b""
                elif isinstance(e, h2.events.DataReceived):
                    bodies[e.stream_id] += e.data
                    conn.acknowledge_received_data(e.flow_controlled_length, e.stream_id)
                elif isinstance(e, h2.events.StreamEnded):
                    sid, h = e.stream_id, reqs[e.stream_id]
                    path = h[":path"]
                    if path == "/hello":
                        conn.send_headers(sid, [(":status", "200"), ("content-type", "text/plain"), ("content-length", "8")])
                        conn.send_data(sid, b"hello h2", end_stream=True)
                    elif path == "/big":
                        conn.send_headers(sid, [(":status", "200")])
                        sock.sendall(conn.data_to_send())
                        send_body(conn, sock, sid, b"z" * 1048576)
                        conn.end_stream(sid)
                    elif path == "/echo":
                        body = ("len:%d type:%s" % (len(bodies[sid]), h.get("content-type", ""))).encode()
                        conn.send_headers(sid, [(":status", "200")])
                        conn.send_data(sid, body, end_stream=True)
                    elif path == "/redirect":
                        conn.send_headers(sid, [(":status", "302"), ("location", "/hello")], end_stream=True)
                    elif path == "/trailers":
                        conn.send_headers(sid, [(":status", "200")])
                        conn.send_data(sid, b"body")
                        conn.send_headers(sid, [("x-trailer", "yes")], end_stream=True)
                    elif path == "/bigheader":
                        conn.send_headers(sid, [(":status", "200"), ("x-big", "h" * 20000)], end_stream=True)
                    elif path == "/reset":
                        conn.reset_stream(sid, error_code=2)
                    else:
                        conn.send_headers(sid, [(":status", "404")], end_stream=True)
            sock.sendall(conn.data_to_send())
    except Exception as ex:
        sys.stderr.write("h2 server: %r\n" % ex)
    finally:
        sock.close()


class H1(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", "8")
        self.end_headers()
        self.wfile.write(b"hello h1")


def main():
    d = tempfile.mkdtemp(prefix="h2-interop-")
    certs(d)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_cert_chain(os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key"))
    ctx.set_alpn_protocols(["h2"])
    s = socket.socket()
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 0))
    s.listen(8)

    def loop():
        while True:
            c, _ = s.accept()
            try:
                t = ctx.wrap_socket(c, server_side=True)
            except Exception:
                c.close()
                continue
            if t.selected_alpn_protocol() != "h2":
                t.close()
                continue
            threading.Thread(target=h2_serve, args=(t,), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    h1 = ThreadingHTTPServer(("127.0.0.1", 0), H1)
    ctx1 = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx1.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx1.load_cert_chain(os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key"))
    ctx1.set_alpn_protocols(["http/1.1"])
    h1.socket = ctx1.wrap_socket(h1.socket, server_side=True)
    threading.Thread(target=h1.serve_forever, daemon=True).start()
    env = dict(os.environ, H2_TEST_PORT=str(s.getsockname()[1]), H1TLS_TEST_PORT=str(h1.server_address[1]), TSUMUGI_TLS_CA=os.path.join(d, "ca.pem"))
    r = subprocess.run([TSR, "test", "h2_interop"], cwd=PKG, env=env, capture_output=True, text=True, timeout=600)
    print(r.stdout[-3000:], r.stderr[-3000:])
    ok = r.returncode == 0 and "1 passed" in r.stdout
    print("p2p-core: HTTP/2 interop test", "PASSED" if ok else "FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
