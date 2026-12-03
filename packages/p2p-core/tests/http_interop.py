#!/usr/bin/env python3
"""p2p-core の HTTP/1.1 のクライアントを Python の http.server（http と https）と相互接続して確かめる。

    python3 packages/p2p-core/tests/http_interop.py
"""
import datetime, os, ssl, subprocess, sys, tempfile, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

HERE = os.path.dirname(os.path.abspath(__file__))
PKG = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(PKG))
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))
PORTS = {}


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def send(self, code, body, ctype="text/plain", extra=()):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in extra:
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        p = self.path
        if p == "/hello":
            self.send(200, b"hello")
        elif p == "/chunked":
            self.send_response(200)
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            for i in range(1000):
                self.wfile.write(b"6\r\nchunk-\r\n")
            self.wfile.write(b"0\r\n\r\n")
        elif p == "/close":
            self.send_response(200)
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(b"until close")
            self.close_connection = True
        elif p == "/big":
            self.send(200, b"b" * 1048576, "application/octet-stream")
        elif p == "/redirect":
            self.send(302, b"", extra=[("Location", "/hello")])
        elif p == "/tohttps":
            self.send(301, b"", extra=[("Location", "https://localhost:%d/hello" % PORTS["https"])])
        elif p == "/tohttp":
            self.send(302, b"", extra=[("Location", "http://127.0.0.1:%d/hello" % PORTS["http"])])
        else:
            self.send(404, b"not found")

    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(n)
        self.send(200, self.headers.get("Content-Type", "").encode() + b" " + body)


def serve(httpd):
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    return httpd.server_address[1]


def main():
    d = tempfile.mkdtemp(prefix="http-interop-")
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
    PORTS["http"] = serve(ThreadingHTTPServer(("127.0.0.1", 0), H))
    s = ThreadingHTTPServer(("127.0.0.1", 0), H)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_cert_chain(os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key"))
    s.socket = ctx.wrap_socket(s.socket, server_side=True)
    PORTS["https"] = serve(s)
    env = dict(os.environ, HTTP_TEST_PORT=str(PORTS["http"]), HTTPS_TEST_PORT=str(PORTS["https"]), TSUMUGI_TLS_CA=os.path.join(d, "ca.pem"))
    r = subprocess.run([TSR, "test", "http_interop"], cwd=PKG, env=env, capture_output=True, text=True, timeout=600)
    print(r.stdout[-3000:], r.stderr[-3000:])
    ok = r.returncode == 0 and "1 passed" in r.stdout
    print("p2p-core: HTTP interop test", "PASSED" if ok else "FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
