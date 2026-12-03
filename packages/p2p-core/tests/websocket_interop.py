#!/usr/bin/env python3
"""p2p-core の WebSocket のクライアントを Python の websockets（ws と wss）と相互接続して確かめる。

    pip install websockets
    python3 packages/p2p-core/tests/websocket_interop.py
"""
import asyncio, datetime, os, ssl, subprocess, sys, tempfile, threading
import websockets
from cryptography import x509
from cryptography.x509.oid import NameOID
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

HERE = os.path.dirname(os.path.abspath(__file__))
PKG = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(PKG))
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))


async def handler(ws):
    if ws.request.path != "/echo":
        await ws.close(1008, "not here")
        return
    async for m in ws:
        if m == "frag":
            async def parts():
                yield "part1-"
                await ws.ping()
                yield "part2-"
                yield "part3"
            await ws.send(parts())
        elif m == "close":
            await ws.close(4000, "bye")
        elif isinstance(m, bytes):
            await ws.send(m)
        else:
            await ws.send("echo:" + m)


def select(conn, request):
    # 存在しないパスには握手で 404 を返す
    if request.path != "/echo":
        return conn.respond(404, "not found\n")
    return None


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


def run_servers(ports, ready, d):
    async def main():
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_3
        ctx.load_cert_chain(os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key"))
        s1 = await websockets.serve(handler, "127.0.0.1", 0, max_size=4 * 1048576, subprotocols=["chat"], process_request=select)
        s2 = await websockets.serve(handler, "127.0.0.1", 0, max_size=4 * 1048576, ssl=ctx, subprotocols=["chat"], process_request=select)
        ports.append(list(s1.sockets)[0].getsockname()[1])
        ports.append(list(s2.sockets)[0].getsockname()[1])
        ready.set()
        await asyncio.Future()
    asyncio.run(main())


def main():
    d = tempfile.mkdtemp(prefix="ws-interop-")
    certs(d)
    ports, ready = [], threading.Event()
    threading.Thread(target=run_servers, args=(ports, ready, d), daemon=True).start()
    ready.wait(10)
    env = dict(os.environ, WS_TEST_PORT=str(ports[0]), WSS_TEST_PORT=str(ports[1]), TSUMUGI_TLS_CA=os.path.join(d, "ca.pem"))
    r = subprocess.run([TSR, "test", "websocket_interop"], cwd=PKG, env=env, capture_output=True, text=True, timeout=600)
    print(r.stdout[-3000:], r.stderr[-3000:])
    ok = r.returncode == 0 and "1 passed" in r.stdout
    print("p2p-core: WebSocket interop test", "PASSED" if ok else "FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
