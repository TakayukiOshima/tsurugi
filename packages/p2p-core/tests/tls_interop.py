#!/usr/bin/env python3
"""p2p-core の TLS 1.3 クライアントを OpenSSL のサーバと相互接続して確かめる。

    python3 packages/p2p-core/tests/tls_interop.py

試験用の CA（ECDSA P-256 と RSA）と証明書（ECDSA・RSA の中間 CA つき・Ed25519・期限切れ・別の名前）を作り、
Python の ssl（OpenSSL）のサーバと `openssl s_server`（AES-128-GCM だけ）を立てて `tsr test tls_interop` を実行する。
"""
import datetime, ipaddress, os, socket, ssl, subprocess, sys, tempfile, threading, time
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, rsa, ed25519

HERE = os.path.dirname(os.path.abspath(__file__))
PKG = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(PKG))
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))
NOW = datetime.datetime.now(datetime.timezone.utc)


def name(cn):
    return x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)])


def cert(subject_key, cn, issuer_cert, issuer_key, ca=False, sans=(), ips=(), h=hashes.SHA256(), days=(-1, 30)):
    b = (x509.CertificateBuilder().subject_name(name(cn)).issuer_name(issuer_cert.subject if issuer_cert else name(cn))
         .public_key(subject_key.public_key()).serial_number(x509.random_serial_number())
         .not_valid_before(NOW + datetime.timedelta(days=days[0])).not_valid_after(NOW + datetime.timedelta(days=days[1]))
         .add_extension(x509.BasicConstraints(ca=ca, path_length=None), critical=True))
    alt = [x509.DNSName(s) for s in sans] + [x509.IPAddress(ipaddress.ip_address(i)) for i in ips]
    if alt:
        b = b.add_extension(x509.SubjectAlternativeName(alt), critical=False)
    return b.sign(issuer_key, None if isinstance(issuer_key, ed25519.Ed25519PrivateKey) else h)


def pem(c):
    return c.public_bytes(serialization.Encoding.PEM)


def keypem(k):
    return k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())


def write(d, fname, data):
    p = os.path.join(d, fname)
    open(p, "wb").write(data)
    return p


def server(certfile, keyfile):
    """1 行読み、"tls:" をつけて返し、close_notify を送って閉じる（TLS 1.3 だけ）"""
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_cert_chain(certfile, keyfile)
    s = socket.socket()
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 0))
    s.listen(8)

    def serve(c):
        try:
            t = ctx.wrap_socket(c, server_side=True)
            data = b""
            while b"\n" not in data:
                x = t.recv(4096)
                if not x:
                    break
                data += x
            t.sendall(b"tls:" + data)
            try:
                t.unwrap()
            except Exception:
                pass
        except Exception as e:
            sys.stderr.write("server: %s\n" % e)
        finally:
            c.close()

    def loop():
        while True:
            c, _ = s.accept()
            threading.Thread(target=serve, args=(c,), daemon=True).start()
    threading.Thread(target=loop, daemon=True).start()
    return s.getsockname()[1]


def main():
    d = tempfile.mkdtemp(prefix="tls-interop-")
    eck = ec.generate_private_key(ec.SECP256R1())
    ecca = cert(eck, "Test EC CA", None, eck, ca=True)
    rsak = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    rsaca = cert(rsak, "Test RSA CA", None, rsak, ca=True, h=hashes.SHA384())
    write(d, "ca.pem", pem(ecca) + pem(rsaca))
    # ECDSA の相手（localhost と 127.0.0.1）
    k1 = ec.generate_private_key(ec.SECP256R1())
    c1 = cert(k1, "localhost", ecca, eck, sans=["localhost"], ips=["127.0.0.1"])
    # RSA の相手（中間の CA を挟む）
    ik = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    ic = cert(ik, "Test RSA Intermediate", rsaca, rsak, ca=True, h=hashes.SHA384())
    k2 = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    c2 = cert(k2, "echo", ic, ik, sans=["*.tsumugi.test"])
    # Ed25519 の相手
    k3 = ed25519.Ed25519PrivateKey.generate()
    c3 = cert(k3, "localhost", ecca, eck, sans=["localhost"])
    # 期限切れ・別の名前
    k4 = ec.generate_private_key(ec.SECP256R1())
    c4 = cert(k4, "localhost", ecca, eck, sans=["localhost"], days=(-30, -1))
    k5 = ec.generate_private_key(ec.SECP256R1())
    c5 = cert(k5, "other", ecca, eck, sans=["other.test"])
    env = dict(os.environ, TLS_TEST_CA=os.path.join(d, "ca.pem"))
    env["TLS_TEST_EC"] = str(server(write(d, "ec.pem", pem(c1)), write(d, "ec.key", keypem(k1))))
    env["TLS_TEST_RSA"] = str(server(write(d, "rsa.pem", pem(c2) + pem(ic)), write(d, "rsa.key", keypem(k2))))
    env["TLS_TEST_ED"] = str(server(write(d, "ed.pem", pem(c3)), write(d, "ed.key", keypem(k3))))
    env["TLS_TEST_EXPIRED"] = str(server(write(d, "old.pem", pem(c4)), write(d, "old.key", keypem(k4))))
    env["TLS_TEST_WRONG"] = str(server(write(d, "other.pem", pem(c5)), write(d, "other.key", keypem(k5))))
    # AES-128-GCM だけの OpenSSL のサーバ
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    aport = s.getsockname()[1]
    s.close()
    sv = subprocess.Popen(["openssl", "s_server", "-accept", "127.0.0.1:%d" % aport, "-cert", os.path.join(d, "ec.pem"), "-key", os.path.join(d, "ec.key"),
                           "-tls1_3", "-ciphersuites", "TLS_AES_128_GCM_SHA256", "-rev", "-quiet"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    env["TLS_TEST_AES"] = str(aport)
    try:
        r = subprocess.run([TSR, "test", "tls_interop"], cwd=PKG, env=env, capture_output=True, text=True, timeout=600)
        print(r.stdout[-3000:], r.stderr[-3000:])
        ok = r.returncode == 0 and "1 passed" in r.stdout
        print("p2p-core: TLS interop test", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    finally:
        sv.kill()


if __name__ == "__main__":
    main()
