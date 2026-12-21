#!/usr/bin/env python3
"""Kura のビルド・イメージ作成・QEMU 実行（tools/kura.py）

  python3 kura/tools/kura.py build            # 全パッケージをビルドし、署名付きの起動イメージ（build/esp）を作る
  python3 kura/tools/kura.py run              # QEMU（OVMF）で起動し、シリアル出力を表示する
  python3 kura/tools/kura.py test             # 結合テスト（ktest）を QEMU で実行し、結果を判定する
  python3 kura/tools/kura.py test-unsigned    # 改ざんした initrd で起動し、ブートローダが拒否することを確かめる（T-09）
  python3 kura/tools/kura.py verity           # initrd のファイルを署名の後で書き換え、読むときにハッシュ木で見つかることを確かめる（SR-08）
  python3 kura/tools/kura.py smoke            # kura_rt（標準ライブラリのランタイム）と p2p-core の動作確認
  python3 kura/tools/kura.py balance          # 同じコアに置いた CPU を使い続けるサーバを、root が負荷を見て空いたコアへ移す（NUMA ノードを考える）
  python3 kura/tools/kura.py nginx            # Linux の nginx（静的リンク、マスタとワーカ）を動かし、ホストから HTTP で確かめて測る（T-12）
  python3 kura/tools/kura.py esp              # OS の更新を ESP に書く：A 面の Kura が B 面に版 2 を書き、次の起動で B 面が動く
  python3 kura/tools/kura.py persist          # 永続ストレージ（virtio-blk、暗号化）：小さなディスクで起動を繰り返して確かめる
  python3 kura/tools/kura.py keys             # 鍵管理サーバの永続鍵：TPM に封印した鍵の元から、起動をまたいで同じ鍵になる。承認のない起動では出ない
  python3 kura/tools/kura.py ab               # TPM（swtpm）：A 面・B 面の更新、巻き戻しの拒否、確認されない更新からの復帰、計測ブート
  python3 kura/tools/kura.py secureboot       # UEFI Secure Boot：署名したローダは起動し、署名のない・別の鍵の・改ざんしたローダは拒否される
  python3 kura/tools/kura.py --profile tsumugi run   # Tsumugi（P2P 分散 AI OS）を起動する

署名鍵（開発用）は kura/keys/dev_ed25519.pem に作る（リポジトリには入れない）。公開鍵はブートローダに埋め込む。
KURA_SECUREBOOT=1 なら UEFI Secure Boot で起動する：開発用の PK・KEK・db（RSA 2048、kura/keys/secureboot/）を作って OVMF の
変数に登録し（virt-fw-vars、pip の virt-firmware）、ローダを db の鍵で署名する（sbsign、sbsigntool）。
"""
import hashlib, os, re, socket, struct, subprocess, sys, shutil, time, uuid, zlib

KURA = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(KURA)
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))
BUILD = os.path.join(KURA, "build")
KEY = os.path.join(KURA, "keys", "dev_ed25519.pem")
IMAGE_VERSION = 1
# initrd に入れるもの：(initrd 内の名前, パッケージのディレクトリ)
PROGRAMS = [("root.elf", "root"), ("audit.elf", "servers/audit"), ("drv.elf", "servers/drv"), ("fs.elf", "servers/fs"),
            ("net.elf", "servers/net"), ("keys.elf", "servers/keys"), ("ktest.elf", "tests/ktest"),
            ("hog.elf", "tests/hog")]
EXTRA = [("policy.toml", "policy.toml"), ("www/index.html", "rootfs/www/index.html"), ("www/verity.txt", "rootfs/www/verity.txt")]  # (initrd 内の名前, ファイル)
BASE = [p for p in PROGRAMS if p[0] not in ("ktest.elf", "hog.elf")]
# virtio の PCI デバイスの指定。iommu_platform=on で、デバイスの DMA も IOMMU（intel-iommu）を通す
VIRTIO = "disable-legacy=on,iommu_platform=on"
# 構成（--profile）：(initrd に入れるプログラム, その他のファイル [(名前, パス)], メモリ（MiB）, QEMU への追加の指定)
PROFILES = {
    "test": (PROGRAMS, EXTRA, 512, []),
    # kura_rt（標準ライブラリのランタイム）の動作確認
    # Tsumugi（P2P 分散 AI OS）。シリアルコンソールがチャットの画面になる
    # virtio-net・virtio-blk はデバイスサーバ（devd、MSI-X の割込み）が扱い、Tsumugi とは共有の領域でやり取りする
    "tsumugi": (BASE + [("devd.elf", "apps/devd"), ("tsumugi.elf", "apps/tsumugi")],
                [("policy.toml", "profiles/tsumugi/policy.toml"), ("tsumugi.args", "profiles/tsumugi/tsumugi.args"),
                 ("tsumugi.env", "profiles/tsumugi/tsumugi.env"), ("rootfs/tsumugi/core/consent", "profiles/tsumugi/consent"),
                 ("rootfs/tsumugi/script.txt", "profiles/tsumugi/script.txt")]
                + ([("rootfs/etc/ssl/certs/ca-certificates.crt", "/etc/ssl/certs/ca-certificates.crt")] if os.path.exists("/etc/ssl/certs/ca-certificates.crt") else []), 1024,
                ["-netdev", "user,id=n0,hostfwd=udp::47100-:47100", "-device", "virtio-net-pci,netdev=n0," + VIRTIO]),
    # IPv6 の試験（tests/net6/run.py が 2 台を仮想の Ethernet でつないで起動する）
    "net6": (BASE + [("rtnet6.elf", "apps/rtnet6")], [("policy.toml", "profiles/net6/policy.toml"), ("rtnet6.env", "profiles/net6/rtnet6.env")], 512, []),
    # デバイスサーバを 2 つのサーバ（ua・ub、同じ rtmulti.elf）で分け合う（tools/kura.py multi）
    "multi": (BASE + [("devd.elf", "apps/devd"), ("rtmulti.elf", "apps/rtmulti")],
              [("policy.toml", "profiles/multi/policy.toml"), ("ua.env", "profiles/multi/ua.env"), ("ub.env", "profiles/multi/ub.env"),
               ("devd.env", "profiles/multi/devd.env")], 512,
              ["-netdev", "user,id=n0", "-device", "virtio-net-pci,netdev=n0," + VIRTIO]),
    "smoke": (BASE + [("rtsmoke.elf", "apps/rtsmoke"), ("rootfs/bin/rtchild", "apps/rtchild")],
              [("policy.toml", "profiles/smoke/policy.toml"), ("rtsmoke.args", "profiles/smoke/rtsmoke.args"), ("rtsmoke.env", "profiles/smoke/rtsmoke.env"),
               ("rootfs/etc/hello.txt", "profiles/smoke/hello.txt"), ("rootfs/etc/delete-me.txt", "profiles/smoke/hello.txt"),
               ("rootfs/etc/hosts", "profiles/smoke/hosts")], 1024,
              # virtio-net と virtio-blk を両方付ける（DMA の領域と子プロセスのページ表が同じ Untyped から取れることも確かめる）
              # IPv6 の接頭辞はルータ広告（RA）で届く（既定の fec0:: と違うものにして、RA で決まったことを確かめる）
              ["-netdev", "user,id=n0,ipv6-prefix=fd00:6b75:7261::,ipv6-prefixlen=64", "-device", "virtio-net-pci,netdev=n0," + VIRTIO]),
    # nginx（T-12）：Linux の nginx（静的リンク）をマスタとワーカで動かし、ホストから QEMU の転送（127.0.0.1:18080 → 8080）で要求する
    # 負荷を見た配置の試験（balance_test が policy.toml を作る）
    "balance": (BASE + [("hog.elf", "tests/hog")], [("policy.toml", "profiles/balance/policy.toml")], 512, None),
    "nginx": (BASE + [("rtsmoke.elf", "apps/rtsmoke")],
              [("policy.toml", "profiles/nginx/policy.toml"), ("rtsmoke.env", "profiles/nginx/rtsmoke.env"), ("rootfs/etc/nginx.conf", "profiles/nginx/nginx.conf")], 1024,
              ["-netdev", "user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080,hostfwd=tcp:127.0.0.1:18081-:8081", "-device", "virtio-net-pci,netdev=n0," + VIRTIO]),
}
PROFILE = "test"
# Linux 互換レイヤ（FR-25）の試験用の Linux の静的な ELF（tests/linux/*.c を gcc -static でビルドする。gcc がなければ入れない）
LINUX_TESTS = ["lxtest"]
# 動的リンクの Linux のプログラムが使う ld.so と共有ライブラリ（x86-64 の Debian・Ubuntu の配置）
LINUX_LIBS = ["/lib64/ld-linux-x86-64.so.2", "/lib/x86_64-linux-gnu/libc.so.6", "/lib/x86_64-linux-gnu/libm.so.6"]


# nginx（T-12）：GitHub の公式の鏡から取り、静的にリンクしてビルドする（rewrite・gzip・PCRE なし）
NGINX_TAG = "release-1.27.5"


HOG = """
[[server]]
name = "%s"
image = "hog.elf"
priority = 10
budget_us = 10000
period_us = 10000
memory_mib = 2
core = 1
balance = %s
caps = []
"""


def balance_run(on):
    """コア 1 に 3 つの hog を置いて起動し、3 つが計算を終えるまで待つ。(移した記録, hog ごとの計算量, 出力) を返す"""
    pol = os.path.join(BUILD, "balance-policy.toml")
    with open(os.path.join(KURA, "profiles", "balance", "policy.toml")) as f:
        text = f.read()
    for k in (1, 2, 3):
        text += HOG % ("hog%d" % k, "true" if on else "false")
    with open(pol, "w") as f:
        f.write(text)
    progs, _, mem, net = PROFILES["balance"]
    PROFILES["balance"] = (progs, [("policy.toml", pol)], mem, net)
    build()
    rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "300")), until=lambda o: len(re.findall(rb"spun for \d+ ms \(\d+ rounds", o)) >= 3)
    plain = re.sub(r"audit: #\d+[^\n]*\n?", "", out)
    moves = re.findall(r"root: balance: (hog\d) moved from core (\d+) \(busy (\d+)%, (\d+) runnable\) to core (\d+) \(NUMA node (\d+)", plain)
    rounds = {k: int(v) for k, v in re.findall(r"(hog\d): spun for \d+ ms \((\d+) rounds", plain)}
    return moves, rounds, plain


def balance_test():
    """負荷を見た配置（policy の balance）：4 コア・2 NUMA ノードで、CPU を 4 秒使い続ける 3 つのサーバを同じコア 1 に置く。
    root は混んだコアの hog を空いたコアへ移す（同じノードのコア 0 を先に、埋まればノード 1 へ）。
    balance = false と比べて、3 つの計算量の合計が増えることも確かめる"""
    os.environ["KURA_SMP"] = "4"
    os.environ["KURA_NUMA"] = "2"
    results = []
    def check(name, cond):
        results.append((name, cond))
        print("kura: balance %s %s" % ("PASS" if cond else "FAIL", name), flush=True)
    moves, rounds, plain = balance_run(True)
    where = {"hog1": 1, "hog2": 1, "hog3": 1}
    for name, frm, busy, run, to, node in moves:
        where[name] = int(to)
        print("kura: balance: %s core %s (busy %s%%, %s runnable) -> core %s (node %s)" % (name, frm, busy, run, to, node))
    check("all 3 hogs finished", len(rounds) == 3)
    check("the 3 hogs end up on 3 different cores %s" % sorted(where.values()), len(set(where.values())) == 3)
    check("the first move stays on NUMA node 0 (core 0)", len(moves) >= 1 and moves[0][4] == "0")
    check("a later move goes to NUMA node 1 once node 0 is busy", any(m[5] == "1" for m in moves[1:]))
    check("no more than 4 moves", len(moves) <= 4)
    base_moves, base, _ = balance_run(False)
    check("without balance the hogs stay on core 1", len(base) == 3 and not base_moves)
    on, off = sum(rounds.values()), sum(base.values())
    print("kura: balance measured: rounds per hog with balance %s (total %d), without %s (total %d), %.2fx" %
          (rounds, on, base, off, on / off if off else 0), flush=True)
    check("balancing increases the total work at least 1.5x", off > 0 and on >= 1.5 * off)
    ok = all(c for _, c in results)
    print("\nkura: balance test", "PASSED" if ok else "FAILED")
    return ok


def nginx_bin():
    dst = os.path.join(BUILD, "nginx-" + NGINX_TAG)
    if os.path.exists(dst):
        return dst
    src = os.path.join(BUILD, "nginx-src")
    if not os.path.exists(os.path.join(src, "auto", "configure")):
        shutil.rmtree(src, ignore_errors=True)
        sh(["git", "clone", "-q", "--depth", "1", "-b", NGINX_TAG, "https://github.com/nginx/nginx", src])
    sh(["./auto/configure", "--prefix=/lx/ngx", "--without-http_rewrite_module", "--without-http_gzip_module", "--without-pcre",
        "--with-cc-opt=-O2 -static", "--with-ld-opt=-static"], cwd=src, quiet=True)
    sh(["make", "-j8"], cwd=src, quiet=True)
    shutil.copy(os.path.join(src, "objs", "nginx"), dst)
    return dst


def nginx_test():
    """nginx（T-12）を Kura で動かし、ホストから HTTP/1.1 で確かめて測る。(合否, 出力)"""
    import http.client
    import threading
    p = subprocess.Popen(qemu_cmd(), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    out = bytearray()

    def reader():
        while True:
            b = p.stdout.read1(4096)
            if not b:
                break
            out.extend(b)
            sys.stdout.write(b.decode("utf-8", "replace").replace("\x1b", ""))
            sys.stdout.flush()
    t = threading.Thread(target=reader, daemon=True)
    t.start()
    results = []

    def check(name, ok):
        results.append(ok)
        print("\nkura: nginx %s %s" % ("PASS" if ok else "FAIL", name), flush=True)

    def get(conn, path, method="GET"):
        conn.request(method, path)
        r = conn.getresponse()
        return r.status, dict(r.getheaders()), r.read()
    big = bytes(((i * 7 + 3) & 255) for i in range(1048576))
    page = b"<h1>nginx on Kura</h1>\n"
    try:
        t0 = time.time()
        while b"RTSMOKE: nginx running" not in out and time.time() - t0 < 300 and p.poll() is None:
            time.sleep(0.5)
        check("master and worker processes started", b"RTSMOKE: nginx running with 2 processes" in out)
        c = None
        for _ in range(60):
            try:
                c = http.client.HTTPConnection("127.0.0.1", 18080, timeout=20)
                st, hd, body = get(c, "/index.html")
                break
            except Exception:
                c = None
                time.sleep(1)
        if c is None:
            check("first request", False)
            return False, out.decode("utf-8", "replace")
        check("GET /index.html", st == 200 and body == page and hd.get("Server", "").startswith("nginx"))
        st, hd, body = get(c, "/big.bin")
        check("GET /big.bin (1 MiB, sendfile)", st == 200 and body == big)
        st, hd, body = get(c, "/big.bin", "HEAD")
        check("HEAD /big.bin", st == 200 and hd.get("Content-Length") == "1048576" and body == b"")
        st, _, _ = get(c, "/missing")
        check("GET /missing is 404", st == 404)
        # 1 つの接続で続けて要求する（keep-alive）
        n = 300
        t1 = time.time()
        ok = True
        for _ in range(n):
            st, _, body = get(c, "/index.html")
            ok = ok and st == 200 and body == page
        rps1 = n / (time.time() - t1)
        check("%d keep-alive requests" % n, ok)
        # 4 つの接続で並行に
        errs = []

        def worker(k):
            try:
                cc = http.client.HTTPConnection("127.0.0.1", 18080, timeout=30)
                for _ in range(100):
                    s2, _, b2 = get(cc, "/index.html")
                    if s2 != 200 or b2 != page:
                        errs.append(k)
                cc.close()
            except Exception as e:
                errs.append(str(e))
        t2 = time.time()
        ths = [threading.Thread(target=worker, args=(k,)) for k in range(4)]
        for x in ths:
            x.start()
        for x in ths:
            x.join()
        rps4 = 400 / (time.time() - t2)
        check("4 concurrent connections x 100 requests%s" % ("" if not errs else " (%s)" % errs[:3]), not errs)
        # 接続ごとに 1 要求（accept の繰り返し）
        t3 = time.time()
        ok = True
        for _ in range(50):
            cc = http.client.HTTPConnection("127.0.0.1", 18080, timeout=20)
            s3, _, _ = get(cc, "/index.html")
            ok = ok and s3 == 200
            cc.close()
        per = (time.time() - t3) / 50 * 1000
        check("50 new connections", ok)
        # 大きなファイルの転送
        t4 = time.time()
        ok = True
        for _ in range(8):
            s4, _, b4 = get(c, "/big.bin")
            ok = ok and s4 == 200 and b4 == big
        mbs = 8 * 1.048576 / (time.time() - t4)
        check("8 x 1 MiB transfers", ok)
        c.close()
        print("\nkura: nginx T-12 measured: keep-alive %.0f req/s, 4 connections %.0f req/s, new connection %.1f ms each, 1 MiB transfers %.1f MB/s" %
              (rps1, rps4, per, mbs), flush=True)
    except Exception as e:
        check("requests (%s)" % e, False)
    finally:
        # 止める：rtsmoke の 8081 に接続すると、マスタに SIGQUIT を送る（ワーカへはチャネルで伝わり、両方が終わる）
        if p.poll() is None and b"RTSMOKE: nginx running" in out:
            try:
                socket.create_connection(("127.0.0.1", 18081), timeout=10).close()
            except Exception:
                pass
            t5 = time.time()
            while b"RTSMOKE: DONE" not in out and time.time() - t5 < 60:
                time.sleep(0.5)
            # 監査の行がコンソールの途中に割り込むことがあるので、取り除いてから探す
            txt = re.sub(r"audit: #\d+[^\n]*\n?", "", out.decode("utf-8", "replace"))
            check("SIGQUIT stops the master and the worker", "RTSMOKE: nginx exited with status 0" in txt and "RTSMOKE: nginx processes left 0" in txt)
        p.kill()
        p.wait()
        t.join(timeout=5)
    text = re.sub(r"audit: #\d+[^\n]*\n", "", out.decode("utf-8", "replace"))
    unsupported = "kura_rt: linux: unsupported syscall" in text
    if unsupported:
        print("kura: nginx used an unsupported syscall")
    return bool(results) and all(results) and not unsupported, text


def linux_test_bins():
    out = []
    if not shutil.which("gcc"):
        print("kura: gcc not found, skipping the Linux test programs")
        return out
    os.makedirs(BUILD, exist_ok=True)
    for n in LINUX_TESTS:
        src = os.path.join(KURA, "tests", "linux", n + ".c")
        dst = os.path.join(BUILD, "linux-" + n)
        if not os.path.exists(dst) or os.path.getmtime(dst) < os.path.getmtime(src):
            sh(["gcc", "-static", "-O2", "-o", dst, src])
        out.append(("rootfs/bin/" + n, dst))
    # 動的リンクの試験（ld.so と共有ライブラリは、ビルドした計算機のものを rootfs の同じ場所に置く）
    src = os.path.join(KURA, "tests", "linux", "lxdyn.c")
    dst = os.path.join(BUILD, "linux-lxdyn")
    if not os.path.exists(dst) or os.path.getmtime(dst) < os.path.getmtime(src):
        sh(["gcc", "-O2", "-o", dst, src])
    out.append(("rootfs/bin/lxdyn", dst))
    for lib in LINUX_LIBS:
        if os.path.exists(lib):
            out.append(("rootfs" + lib, os.path.realpath(lib)))
    return out
# 起動ディスク（virtio-blk、GPT）を付ける構成と、Kura の記録の区画の大きさ（MiB、KURA_DISK_MIB で変える）。
# build/<構成>-disk.img に作り、配置が変わらなければ作り直さない（KURA_DISK で別のファイル）。区画 1 は ESP（FAT32、ESP_MIB）で、
# 起動のたびに build/esp の中身で書き直す（SYNC_ESP = False なら、Kura が ESP に書いたものを残す）。ディスクのない構成は
# QEMU の fat:rw（build/esp をそのまま見せる）から起動する
DISKS = {"smoke": 64, "tsumugi": 256, "multi": 16}
ESP_MIB = {"smoke": 64, "tsumugi": 128, "multi": 64}
SYNC_ESP = True


def sh(cmd, cwd=None, quiet=False):
    r = subprocess.run(cmd, cwd=cwd, stdout=subprocess.DEVNULL if quiet else None, stderr=subprocess.DEVNULL if quiet else None)
    if r.returncode != 0:
        sys.exit("command failed: " + " ".join(cmd))


def key():
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    from cryptography.hazmat.primitives import serialization
    if not os.path.exists(KEY):
        os.makedirs(os.path.dirname(KEY), exist_ok=True)
        k = Ed25519PrivateKey.generate()
        with open(KEY, "wb") as f:
            f.write(k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        os.chmod(KEY, 0o600)
    with open(KEY, "rb") as f:
        k = serialization.load_pem_private_key(f.read(), None)
    pub = k.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    src = "//! ブートローダに埋め込む署名検証用の公開鍵（tools/kura.py が生成する。手で編集しない）\npub const PUBKEY: [32]u8 = [" + ", ".join("0x%02x" % b for b in pub) + "]\n"
    p = os.path.join(KURA, "boot", "src", "pubkey.tsr")
    if not os.path.exists(p) or open(p).read() != src:
        with open(p, "w") as f:
            f.write(src)
    return k


PCR_KEY = os.path.join(KURA, "keys", "pcr_rsa.pem")


def pcr_key():
    """PCR の方針を承認する鍵（RSA 2048。TPM2_VerifySignature が扱える形）。公開鍵の法は initrd の pcrkey.pub に入れる"""
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.hazmat.primitives import serialization
    if not os.path.exists(PCR_KEY):
        os.makedirs(os.path.dirname(PCR_KEY), exist_ok=True)
        k = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        with open(PCR_KEY, "wb") as f:
            f.write(k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        os.chmod(PCR_KEY, 0o600)
    with open(PCR_KEY, "rb") as f:
        return serialization.load_pem_private_key(f.read(), None)


def pcr_selection(n):
    b = bytearray([0, 0, 0, 1, 0, 0x0B, 3, 0, 0, 0])
    b[7 + n // 8] |= 1 << (n % 8)
    return bytes(b)


def approved_policy(pcr9):
    """承認する方針の値：PolicyPCR(PCR 9) → PolicyPassword（kura_abi.tpm.approved_policy と同じ）"""
    h = lambda b: hashlib.sha256(b).digest()
    d = h(b"\0" * 32 + struct.pack(">I", 0x17F) + pcr_selection(9) + h(pcr9))
    return h(d + struct.pack(">I", 0x16B))


def pcr_approval(kimg, initrd):
    """ESP の pcr.sig："KURAPCR1"・承認した方針・その署名（RSASSA-PKCS1-v1_5、SHA-256）。
    KURA_PCR_SIG=other なら別のイメージ向けの承認、forged なら別の鍵の署名、none なら付けない（試験用）"""
    from cryptography.hazmat.primitives.asymmetric import padding
    from cryptography.hazmat.primitives import hashes
    pcr9 = pcr_extend(pcr_extend(b"\0" * 32, kimg), initrd)
    if os.environ.get("KURA_PCR_SIG") == "other":
        pcr9 = pcr_extend(pcr9, b"another image")
    ap = approved_policy(pcr9)
    signer = pcr_key()
    if os.environ.get("KURA_PCR_SIG") == "forged":
        # 正しいイメージの方針を、承認の鍵ではない鍵で署名する
        from cryptography.hazmat.primitives.asymmetric import rsa
        signer = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    return b"KURAPCR1" + ap + signer.sign(ap, padding.PKCS1v15(), hashes.SHA256())


def build_pkg(d, release=True):
    sh([TSR, "build"] + (["--release"] if release else []), cwd=os.path.join(KURA, d))
    prof = "release" if release else "debug"
    return os.path.join(KURA, d, "target", prof)


def verity_tree(data):
    """データ（4 KiB の倍数）の後ろに置くハッシュ木と根（SR-08、kura/crypto/src/verity.tsr と同じ形）"""
    h = lambda b: hashlib.sha256(b).digest()
    blocks = len(data) // 4096
    hashes = [h(data[i * 4096:(i + 1) * 4096]) for i in range(blocks)]
    tree = b""
    while True:
        pages = [b"".join(hashes[i:i + 128]).ljust(4096, b"\0") for i in range(0, len(hashes), 128)]
        tree += b"".join(pages)
        if len(pages) == 1:
            return tree, h(b"KURAVRT1" + struct.pack("<Q", blocks) + pages[0])
        hashes = [h(p) for p in pages]


def mkinitrd(files):
    """files: [(名前, 内容)]。各ファイルを 4 KiB 境界に置き、後ろにハッシュ木を足す。(イメージ, 木の根, {名前: (先頭, 長さ)})"""
    n = len(files)
    hdr = 16 + 64 * n
    off = (hdr + 4095) & ~4095
    entries, blobs = [], []
    for name, data in files:
        nb = name.encode()
        assert len(nb) < 48
        entries.append(nb.ljust(48, b"\0") + struct.pack("<QQ", off, len(data)))
        blobs.append((off, data))
        off = (off + len(data) + 4095) & ~4095
    out = bytearray(off)
    out[0:16] = struct.pack("<QII", 0x44524E494152554B, n, off // 4096)
    for i, e in enumerate(entries):
        out[16 + 64 * i:16 + 64 * (i + 1)] = e
    for o, d in blobs:
        out[o:o + len(d)] = d
    tree, root = verity_tree(bytes(out))
    where = {name: (o, len(d)) for (name, d), (o, _) in zip(files, blobs)}
    return bytes(out) + tree, root, where


def build(tamper=False, version=None, slot="a", env=None, fresh=True, tamper_file=None):
    """起動イメージを作り、ESP の面（slot = "a" か "b"、\\kura\\<slot>\\）に置く。fresh なら ESP を作り直す（もう一方の面は消える）。
    tamper_file：署名した後でそのファイルの中身を 1 バイト書き換える（ハッシュ木の試験、SR-08）
    env：プロファイルの *.env に足す行（A/B の試験で面ごとに振る舞いを変える）"""
    programs, extra, _, _ = PROFILES[PROFILE]
    if env is None and os.environ.get("KURA_ENV"):
        env = os.environ["KURA_ENV"].split(";")
    k = key()
    kernel = os.path.join(build_pkg("kernel"), "kura_kernel")
    loader = os.path.join(build_pkg("boot"), "kura_boot.efi")
    files = []
    elves = [kernel]
    for name, d in programs:
        out = build_pkg(d)
        binary = os.path.join(out, "kura_" + os.path.basename(d))
        if not os.path.exists(binary):
            binary = os.path.join(out, os.path.basename(d))
        elves.append(binary)
        files.append((name, open(binary, "rb").read()))
    # 制御フロー保護（SR-05）：カーネルと Kura のプログラムの間接分岐の行き先がすべて endbr64 で始まること。
    # Kura のプログラム（カーネル以外）はシャドースタックにも対応していること
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import ibtcheck
    bad = [p for p in elves if ibtcheck.check(p, quiet=True, shstk=p != kernel)]
    for p in bad:
        ibtcheck.check(p, shstk=p != kernel)
    if bad:
        raise SystemExit("kura: CET check failed (SR-05)")
    if PROFILE == "smoke":
        extra = list(extra) + linux_test_bins()
    if PROFILE == "nginx":
        files.append(("rootfs/bin/nginx", open(nginx_bin(), "rb").read()))
    files.append(("pcrkey.pub", pcr_key().public_key().public_numbers().n.to_bytes(256, "big")))
    if os.environ.get("KURA_INITRD_NOTE"):
        # 試験用：initrd を変える（PCR 9 が変わる。承認はそのイメージ向けに作り直す）
        files.append(("note.txt", os.environ["KURA_INITRD_NOTE"].encode()))
    for name, p in extra:
        data = open(os.path.join(KURA, p), "rb").read()
        if name.endswith(".env"):
            # 試験は対話しない：封印が解けなくても回復キーの入力を待たない（env が先に値を書けばそれが優先する）
            data = data.rstrip(b"\n") + b"\n" + "".join(l + "\n" for l in (env or []) + ["KURA_RECOVERY_WAIT=0"]).encode()
        files.append((name, data))
    initrd, root, where = mkinitrd(files)
    kimg = open(kernel, "rb").read()
    signed = struct.pack("<QQ", 0x314749534152554B, IMAGE_VERSION if version is None else version) + hashlib.sha256(kimg).digest() + root
    sig = signed + k.sign(signed)
    assert len(sig) == 144
    approval = pcr_approval(kimg, initrd)
    if tamper:
        # 署名した後で root task のイメージを1バイト書き換える（未署名の root task を模す）
        b = bytearray(initrd)
        b[-1] ^= 0xFF
        b[4096 + 100] ^= 0x01
        initrd = bytes(b)
    if tamper_file:
        b = bytearray(initrd)
        o, n = where[tamper_file]
        b[o + n // 2] ^= 0x01
        initrd = bytes(b)
    esp = os.path.join(BUILD, "esp")
    if fresh:
        shutil.rmtree(esp, ignore_errors=True)
    os.makedirs(os.path.join(esp, "EFI", "BOOT"), exist_ok=True)
    d = os.path.join(esp, "kura", slot)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    shutil.copy(loader, os.path.join(esp, "EFI", "BOOT", "BOOTX64.EFI"))
    if secure_boot():
        sb_tools()
        sign_loader(os.path.join(esp, "EFI", "BOOT", "BOOTX64.EFI"))
    shutil.copy(kernel, os.path.join(d, "kernel.elf"))
    open(os.path.join(d, "initrd.img"), "wb").write(initrd)
    open(os.path.join(d, "boot.sig"), "wb").write(sig)
    if os.environ.get("KURA_PCR_SIG") != "none":
        open(os.path.join(d, "pcr.sig"), "wb").write(approval)
    print("kura: image ready in slot %s: kernel %d bytes, initrd %d bytes (%d files), version %d" % (slot.upper(), len(kimg), len(initrd), len(files), IMAGE_VERSION if version is None else version))
    return kimg, initrd




SB_DIR = os.path.join(KURA, "keys", "secureboot")
# 登録する証明書の所有者の GUID（開発用の固定値）
SB_OWNER = "215f3002-3dd7-5c74-ab09-f09c2fea9a3a"


def secure_boot():
    return os.environ.get("KURA_SECUREBOOT") == "1"


def sb_key(name, d=SB_DIR):
    """Secure Boot の開発用の鍵と証明書（なければ作る）：(鍵, 証明書)"""
    os.makedirs(d, exist_ok=True)
    key, crt = os.path.join(d, name + ".key"), os.path.join(d, name + ".crt")
    if not os.path.exists(key):
        sh(["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "36500",
            "-subj", "/CN=Kura development %s/" % name, "-keyout", key, "-out", crt])
    return key, crt


def sb_tools():
    missing = [t for t in ("sbsign", "virt-fw-vars", "openssl") if not shutil.which(t)]
    if missing:
        sys.exit("kura: Secure Boot needs %s (apt install sbsigntool; pip install virt-firmware)" % ", ".join(missing))


def sign_loader(path, name="db", d=SB_DIR):
    """UEFI のローダ（PE）を Authenticode で署名する"""
    key, crt = sb_key(name, d)
    sh(["sbsign", "--key", key, "--cert", crt, "--output", path + ".signed", path])
    os.replace(path + ".signed", path)


def sb_vars(out):
    """PK・KEK・db を登録し、Secure Boot を有効にした OVMF の変数（毎回作り直す）"""
    certs = [sb_key(n)[1] for n in ("PK", "KEK", "db")]
    sh(["virt-fw-vars", "--input", "/usr/share/OVMF/OVMF_VARS_4M.fd", "--output", out, "--set-pk", SB_OWNER, certs[0],
        "--add-kek", SB_OWNER, certs[1], "--add-db", SB_OWNER, certs[2], "--secure-boot"], quiet=True)


def iommu_args():
    """IOMMU（VT-d）。他の PCI デバイスより先に指定する。KURA_IOMMU=0 で付けない（比較のため）"""
    if os.environ.get("KURA_IOMMU", "1") == "0":
        return []
    # 割込みの再割当て（intremap=on）も付ける（KURA_INTREMAP=0 で付けない）
    ir = "on" if os.environ.get("KURA_INTREMAP", "1") != "0" else "off"
    return ["-device", "intel-iommu,intremap=%s,aw-bits=%s" % (ir, os.environ.get("KURA_IOMMU_AW", "48"))]


def smp_args(mem):
    """コアの数（KURA_SMP、既定 2）と NUMA ノードの数（KURA_NUMA、既定 1）。ノードにはコアとメモリを等分する"""
    n = int(os.environ.get("KURA_SMP", "2"))
    nodes = int(os.environ.get("KURA_NUMA", "1"))
    if n <= 1:
        return []
    args = ["-smp", str(n)]
    if nodes > 1:
        per_cpu = max(1, n // nodes)
        per_mem = mem // nodes
        for i in range(nodes):
            lo = i * per_cpu
            hi = n - 1 if i == nodes - 1 else lo + per_cpu - 1
            size = mem - per_mem * (nodes - 1) if i == nodes - 1 else per_mem
            args += ["-object", "memory-backend-ram,id=mem%d,size=%dM" % (i, size),
                     "-numa", "node,nodeid=%d,cpus=%d-%d,memdev=mem%d" % (i, lo, hi, i)]
    return args


def qemu_cmd(extra=()):
    vars_fd = os.path.join(BUILD, "OVMF_VARS.fd")
    code = "/usr/share/OVMF/OVMF_CODE_4M.fd"
    machine = ["-machine", "q35"]
    if secure_boot():
        # Secure Boot の OVMF は SMM で変数を守る（OS から db などを書き換えられない）
        sb_tools()
        sb_vars(vars_fd)
        code = "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd"
        machine = ["-machine", "q35,smm=on", "-global", "driver=cfi.pflash01,property=secure,value=on"]
    else:
        shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", vars_fd)
    _, _, mem, net = PROFILES[PROFILE]
    if net:
        extra = list(net) + list(extra)
    cmd = ["qemu-system-x86_64"] + machine + ["-cpu", os.environ.get("KURA_CPU", "max")] + iommu_args() + ["-m", str(mem)] + smp_args(mem) + ["-nographic", "-no-reboot",
           "-drive", "if=pflash,format=raw,readonly=on,file=" + code,
           "-drive", "if=pflash,format=raw,file=" + vars_fd,
           "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04", "-serial", "mon:stdio"] + (["-net", "none"] if not net else []) + list(extra)
    if os.environ.get("KURA_QEMU_EXTRA"):
        cmd += os.environ["KURA_QEMU_EXTRA"].split()
    img = disk_image()
    if img:
        # OVMF は virtio-blk（KURA_DISK_IF=nvme なら NVMe）の ESP から \EFI\BOOT\BOOTX64.EFI を起動する
        cmd += ["-drive", "file=%s,format=raw,if=none,id=d0" % img]
        if os.environ.get("KURA_DISK_IF") == "nvme":
            cmd += ["-device", "nvme,serial=kura0,drive=d0,bootindex=0"]
        else:
            cmd += ["-device", "virtio-blk-pci,drive=d0,bootindex=0," + VIRTIO]
    else:
        cmd += ["-drive", "format=raw,file=fat:rw:" + os.path.join(BUILD, "esp")]
    global TPM_PROC
    TPM_PROC, targs = start_tpm()
    cmd += targs
    if os.path.exists("/dev/kvm"):
        cmd[1:1] = ["-enable-kvm"]
    return cmd


GPT_ESP = uuid.UUID("C12A7328-F81F-11D2-BA4B-00A0C93EC93B")
GPT_STORE = uuid.UUID("6B757261-7374-6F72-6500-000000000001")  # kura_rt/part.tsr の STORE_TYPE


def disk_layout():
    """(ESP の先頭 LBA, セクタ数, 記録の先頭 LBA, セクタ数, ディスクのセクタ数)。区画は 1 MiB 境界に置く"""
    esp = ESP_MIB[PROFILE] * 2048
    store = int(os.environ.get("KURA_DISK_MIB", DISKS[PROFILE])) * 2048
    return 2048, esp, 2048 + esp, store, 2048 + esp + store + 2048


def write_gpt(f, total, parts):
    """保護 MBR・GPT（先頭と末尾）を書く。parts：[(種類, 名前, 先頭の LBA, セクタ数)]"""
    ents = bytearray(128 * 128)
    for i, (ty, name, first, count) in enumerate(parts):
        uid = uuid.uuid5(GPT_STORE, "%s-%d" % (name, i))
        ents[i * 128:(i + 1) * 128] = ty.bytes_le + uid.bytes_le + struct.pack("<QQQ", first, first + count - 1, 0) + name.encode("utf-16-le").ljust(72, b"\0")
    ecrc = zlib.crc32(bytes(ents))
    disk = uuid.uuid5(GPT_STORE, "disk")

    def header(cur, other, elba):
        h = struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x10000, 92, 0, 0, cur, other, 34, total - 34, disk.bytes_le, elba, 128, 128, ecrc)
        return (h[:16] + struct.pack("<I", zlib.crc32(h)) + h[20:]).ljust(512, b"\0")
    mbr = bytearray(512)
    mbr[446:462] = bytes([0, 0, 2, 0, 0xEE, 0xFF, 0xFF, 0xFF]) + struct.pack("<II", 1, min(total - 1, 0xFFFFFFFF))
    mbr[510:512] = b"\x55\xaa"
    for lba, data in ((0, bytes(mbr)), (1, header(1, total - 1, 2)), (2, bytes(ents)), (total - 33, bytes(ents)), (total - 1, header(total - 1, 1, total - 33))):
        f.seek(lba * 512)
        f.write(data)


def fat_name(n):
    """8.3 の名前（11 バイト）と、小文字の印（kura_rt/fat.tsr の short_name と同じ）"""
    base, _, ext = n.rpartition(".") if "." in n else (n, "", "")
    assert 0 < len(base) <= 8 and len(ext) <= 3, "ESP: not an 8.3 name: " + n
    flags = 0
    for part, bit in ((base, 0x08), (ext, 0x10)):
        assert part == part.lower() or part == part.upper(), "ESP: mixed-case name: " + n
        if part != part.upper():
            flags |= bit
    return (base.upper().ljust(8) + ext.upper().ljust(3)).encode("ascii"), flags


def fat32_image(src, sectors, hidden):
    """ディレクトリ src の中身を入れた FAT32（クラスタ 1 セクタ、kura_rt/fat.tsr の mkfs と同じ形）"""
    reserved, fs = 32, 1
    while True:
        need = ((sectors - reserved - 2 * fs + 2) * 4 + 511) // 512
        if need <= fs:
            break
        fs = need
    clusters = sectors - reserved - 2 * fs
    assert clusters >= 65525, "ESP too small for FAT32"
    data_start = reserved + 2 * fs
    img = bytearray(sectors * 512)
    fat = [0] * (clusters + 2)
    fat[0], fat[1] = 0x0FFFFFF8, 0x0FFFFFFF
    nxt = [2]

    def alloc(n):
        n = max(n, 1)
        first = nxt[0]
        assert first + n <= clusters + 2, "ESP is full"
        for c in range(first, first + n - 1):
            fat[c] = c + 1
        fat[first + n - 1] = 0x0FFFFFFF
        nxt[0] += n
        return first

    def at(c):
        return (data_start + c - 2) * 512

    def entry(name, flags, attr, cluster, size):
        date = (40 << 9) | (1 << 5) | 1  # 2020-01-01（再現できるイメージ）
        return name + struct.pack("<BBBHHHHHHHI", attr, flags, 0, 0, date, date, cluster >> 16, 0, date, cluster & 0xFFFF, size)

    def put_dir(path, first, parent):
        ents = []
        if parent is not None:
            ents += [entry(b".          ", 0, 0x10, first, 0), entry(b"..         ", 0, 0x10, parent, 0)]
        for n in sorted(os.listdir(path)):
            p = os.path.join(path, n)
            sn, fl = fat_name(n)
            if os.path.isdir(p):
                c = alloc(((len(os.listdir(p)) + 2) * 32 + 511) // 512)
                put_dir(p, c, 0 if parent is None else first)
                ents.append(entry(sn, fl, 0x10, c, 0))
            else:
                data = open(p, "rb").read()
                c = alloc((len(data) + 511) // 512) if data else 0
                if data:
                    img[at(c):at(c) + len(data)] = data
                ents.append(entry(sn, fl, 0x20, c, len(data)))
        raw = b"".join(ents)
        img[at(first):at(first) + len(raw)] = raw

    root = alloc((max(len(os.listdir(src)), 1) * 32 + 511) // 512)
    assert root == 2
    put_dir(src, root, None)
    bs = bytearray(512)
    bs[0:11] = b"\xebX\x90KURA    "
    struct.pack_into("<HBHBHHBHHHII", bs, 11, 512, 1, reserved, 2, 0, 0, 0xF8, 0, 32, 64, hidden, sectors)
    struct.pack_into("<IHHIHH", bs, 36, fs, 0, 0, 2, 1, 6)
    bs[64], bs[66] = 0x80, 0x29
    struct.pack_into("<I", bs, 67, 0x4B555241)
    bs[71:90] = b"NO NAME    FAT32   "
    bs[510:512] = b"\x55\xaa"
    info = bytearray(512)
    struct.pack_into("<I", info, 0, 0x41615252)
    struct.pack_into("<III", info, 484, 0x61417272, clusters + 2 - nxt[0], nxt[0])
    struct.pack_into("<I", info, 508, 0xAA550000)
    for lba, d in ((0, bs), (1, info), (6, bs), (7, info)):
        img[lba * 512:(lba + 1) * 512] = d
    raw = struct.pack("<%dI" % len(fat), *fat)
    for k in range(2):
        o = (reserved + k * fs) * 512
        img[o:o + len(raw)] = raw
    return bytes(img)


def disk_image():
    """起動ディスクのイメージ（GPT：ESP と Kura の記録の区画）。配置が違えば 0 から作り直す（記録は Kura が最初の起動で初期化する）"""
    if PROFILE not in DISKS:
        return None
    img = os.environ.get("KURA_DISK") or os.path.join(BUILD, PROFILE + "-disk.img")
    esp_first, esp_n, store_first, store_n, total = disk_layout()
    ok = os.path.exists(img) and os.path.getsize(img) == total * 512
    if ok:
        with open(img, "rb") as f:
            f.seek(512)
            h = f.read(512)
            f.seek(1024)
            e = f.read(256)
        ok = h[:8] == b"EFI PART" and e[:16] == GPT_ESP.bytes_le and struct.unpack_from("<QQ", e, 32) == (esp_first, esp_first + esp_n - 1) \
            and e[128:144] == GPT_STORE.bytes_le and struct.unpack_from("<QQ", e, 160) == (store_first, store_first + store_n - 1)
    if not ok:
        os.makedirs(os.path.dirname(os.path.abspath(img)), exist_ok=True)
        with open(img, "wb") as f:
            f.truncate(total * 512)
            write_gpt(f, total, [(GPT_ESP, "EFI system partition", esp_first, esp_n), (GPT_STORE, "Kura store", store_first, store_n)])
    if SYNC_ESP or not ok:
        with open(img, "r+b") as f:
            f.seek(esp_first * 512)
            f.write(fat32_image(os.path.join(BUILD, "esp"), esp_n, esp_first))
    return img


def esp_partition(img):
    """ディスクのイメージから ESP の区画を取り出す（fsck.fat で確かめる）"""
    esp_first, esp_n, _, _, _ = disk_layout()
    with open(img, "rb") as f:
        f.seek(esp_first * 512)
        return f.read(esp_n * 512)


def tpm_dir():
    """TPM（swtpm）の状態を置く場所。KURA_TPM=0 か swtpm がなければ TPM を付けない"""
    # net6 は 2 台を同時に起動するので付けない
    if os.environ.get("KURA_TPM") == "0" or not shutil.which("swtpm") or PROFILE == "net6":
        return None
    return os.environ.get("KURA_TPM") or os.path.join(BUILD, PROFILE + "-tpm")


def start_tpm():
    """swtpm を起動し、QEMU への指定を返す（QEMU が終われば swtpm も終わる）"""
    d = tpm_dir()
    if not d:
        return None, []
    os.makedirs(d, exist_ok=True)
    sock = os.path.join(d, "swtpm.sock")
    if os.path.exists(sock):
        os.remove(sock)
    p = subprocess.Popen(["swtpm", "socket", "--tpm2", "--tpmstate", "dir=" + d, "--ctrl", "type=unixio,path=" + sock,
                          "--terminate", "--log", "level=0"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        if os.path.exists(sock):
            break
        time.sleep(0.05)
    return p, ["-chardev", "socket,id=chrtpm,path=" + sock, "-tpmdev", "emulator,id=tpm0,chardev=chrtpm", "-device", "tpm-tis,tpmdev=tpm0"]


def reset_tpm():
    d = tpm_dir()
    if d:
        shutil.rmtree(d, ignore_errors=True)


TPM_PROC = None


UDP_ECHO_PORT = 47123
_udp_echo = None


def udp_echo():
    """ホストの UDP の折返し（127.0.0.1:47123）。smoke は 10.0.2.2:47123 へ MTU を超えるデータグラムを送り、
    QEMU のユーザーモードネットワーク（slirp）の IPv4 の断片化・再構成と相互に動くことを確かめる"""
    global _udp_echo
    if _udp_echo is not None:
        return
    import threading
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.bind(("127.0.0.1", UDP_ECHO_PORT))
    except OSError:
        _udp_echo = False
        return
    _udp_echo = s
    def run():
        while True:
            d, a = s.recvfrom(65535)
            s.sendto(d, a)
    threading.Thread(target=run, daemon=True).start()


NTP_PORTS = {47124: ("ok", 0.0), 47125: ("ok", 100.0), 47126: ("spoof", 0.0)}
_ntp = None


def ntp_servers():
    """ホストの NTP（SNTP）サーバ。smoke は起動時に 10.0.2.2:47124（KURA_NTP）に時計を合わせ、
    47125（100 秒進んでいる）のずれを測り、47126（起点時刻を問い合わせと違う値にした偽の応答）を受け付けないことを確かめる"""
    global _ntp
    if _ntp is not None:
        return
    import struct
    import threading
    _ntp = []
    def ts(t):
        t += 2208988800
        return struct.pack("!II", int(t) & 0xFFFFFFFF, int((t - int(t)) * 4294967296) & 0xFFFFFFFF)
    for port, (kind, skew) in NTP_PORTS.items():
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            s.bind(("127.0.0.1", port))
        except OSError:
            continue
        _ntp.append(s)
        def run(s=s, kind=kind, skew=skew):
            while True:
                d, a = s.recvfrom(1024)
                if len(d) < 48 or d[0] & 7 != 3:
                    continue
                t2 = time.time() + skew
                origin = d[40:48] if kind == "ok" else bytes(b ^ 0x5A for b in d[40:48])
                r = bytes([0x24, 1, d[2], 0xEC]) + b"\0" * 8 + b"LOCL" + ts(t2) + origin + ts(t2) + ts(time.time() + skew)
                s.sendto(r, a)
        threading.Thread(target=run, daemon=True).start()


def qemu(timeout=120, extra=(), until=None, answers=None):
    """QEMU を動かし、終わる（until の文字列が出たら止める）まで待って (終了コード, 出力) を返す。
    answers：(出力に現れる文字列, シリアルに打つ行) の並び。文字列が出るたびに次の行を打つ（起動時の入力画面の試験）"""
    if PROFILE == "smoke":
        udp_echo()
        ntp_servers()
    cmd = qemu_cmd(extra)
    tp = TPM_PROC
    start = time.time()
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.PIPE if answers else subprocess.DEVNULL)
    todo = list(answers or [])
    seen = 0
    import threading
    def watchdog():
        if p.poll() is None:
            print("\nkura: QEMU timed out after %ds" % timeout, flush=True)
            p.kill()
    timer = threading.Timer(timeout, watchdog)
    timer.daemon = True
    timer.start()
    out = bytearray()
    try:
        while True:
            b = p.stdout.read1(4096) if hasattr(p.stdout, "read1") else p.stdout.read(1)
            if not b:
                break
            out += b
            sys.stdout.write(b.decode("utf-8", "replace").replace("\x1b", ""))
            sys.stdout.flush()
            if todo:
                at = out.find(todo[0][0].encode(), seen)
                if at >= 0:
                    seen = at + len(todo[0][0])
                    time.sleep(0.3)
                    # 1 文字ずつ打つ（シリアルの受信の FIFO があふれないように）
                    for ch in (todo[0][1] + "\r").encode():
                        p.stdin.write(bytes([ch]))
                        p.stdin.flush()
                        time.sleep(0.01)
                    todo.pop(0)
            if until and (until(out) if callable(until) else until.encode() in out):
                # 出力の残りを少し待ってから止める
                time.sleep(1)
                p.kill()
                break
    finally:
        p.wait()
        timer.cancel()
        if tp:
            try:
                tp.wait(timeout=10)
            except subprocess.TimeoutExpired:
                tp.kill()
    # isa-debug-exit：書いた値 v に対して終了コード (v << 1) | 1
    return p.returncode, out.decode("utf-8", "replace")


def qemu_env(env, answers=None):
    """env の行を足したイメージ（A 面）で 1 回起動する"""
    build(env=env)
    return qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")), answers=answers)


def pcr_extend(pcr, data):
    return hashlib.sha256(pcr + hashlib.sha256(data).digest()).digest()


def keys_test():
    """鍵管理サーバの永続鍵：鍵の元は TPM に封印した永続オブジェクトにあり、承認された起動では毎回同じ鍵になる。
    承認のない・別のイメージ向けの・別の鍵の承認、Secure Boot の設定が違う起動では TPM が出さず（起動ごとの鍵で動く）、封印したものは残る"""
    os.environ["KURA_TPM"] = os.path.join(BUILD, "keys-tpm")
    if not tpm_dir():
        print("kura: swtpm is not installed; persistent keys test skipped")
        return True
    reset_tpm()
    os.environ.setdefault("KURA_SMP", "2")
    line = re.compile(r"KTEST: KEYS-PERSIST root ([^,]+), public key ([0-9a-f]{64})")
    t = int(os.environ.get("KURA_TIMEOUT", "600"))

    def boot(what, **env):
        old = {k: os.environ.get(k) for k in env}
        os.environ.update(env)
        try:
            build()
            rc, out = qemu(timeout=t, until=lambda o: b"KTEST: KEYS-PERSIST PASS" in o or b"KTEST: KEYS-PERSIST FAIL" in o)
        finally:
            for k, v in old.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        m = line.search(re.sub(r"audit: #\d+[^\n]*\n", "", out))
        st, pk = (m.group(1), m.group(2)) if m else ("(no KEYS-PERSIST line)", "")
        print("\nkura: keys %s: %s, public key %s" % (what, st, pk[:16]))
        return st, pk

    ok = True

    def check(name, good):
        nonlocal ok
        print("kura: keys %s %s" % (name, "ok" if good else "FAILED"))
        ok = ok and good

    st, first = boot("first boot")
    check("first boot creates and seals a new root", st == "created and sealed by the TPM" and first)
    st, pk = boot("second boot")
    check("second boot unseals the same keys", st == "unsealed by the TPM" and pk == first)
    # 別のイメージ（initrd が違う = PCR 9 が違う）でも、そのイメージの承認があれば同じ鍵（OS を更新しても鍵は変わらない）
    st, pk = boot("another approved image", KURA_INITRD_NOTE="another approved image")
    check("another approved image unseals the same keys", st == "unsealed by the TPM" and pk == first)
    for name, how, want in (("without an approval", "none", "no PCR approval"), ("with another image's approval", "other", "refused by the TPM policy"),
                            ("with an approval signed by another key", "forged", "refused by the TPM policy")):
        st, pk = boot("image " + name, KURA_PCR_SIG=how)
        check("image %s gets per-boot keys only" % name, st == want and pk and pk != first)
    if shutil.which("sbsign") and shutil.which("virt-fw-vars"):
        # Secure Boot を有効にする（PCR 7 が変わる）と、同じイメージでも出ない
        st, pk = boot("with Secure Boot on", KURA_SECUREBOOT="1")
        check("changed Secure Boot settings (PCR 7) get per-boot keys only", st == "refused by the TPM policy" and pk and pk != first)
    # 拒まれた起動の後も、封印したものは残っていて、承認された起動では同じ鍵に戻る
    st, pk = boot("approved boot after the refused ones")
    check("approved boot after the refused ones unseals the same keys", st == "unsealed by the TPM" and pk == first)
    # 別の TPM（状態を消したもの）では前の鍵は出ない（新しい鍵の元を作る）
    reset_tpm()
    st, pk = boot("another TPM")
    check("another TPM creates different keys", st == "created and sealed by the TPM" and pk and pk != first)
    print("\nkura: persistent keys test", "PASSED" if ok else "FAILED")
    return ok


def secureboot_test():
    """UEFI Secure Boot（FR-01）：db の鍵で署名したローダだけをファームウェアが起動する"""
    global PROFILE
    sb_tools()
    os.environ["KURA_SECUREBOOT"] = "1"
    PROFILE = "smoke"
    # ほかの試験の TPM・ディスクを使わない
    os.environ.setdefault("KURA_TPM", os.path.join(BUILD, "sb-tpm"))
    os.environ.setdefault("KURA_DISK", os.path.join(BUILD, "sb-disk.img"))
    shutil.rmtree(os.environ["KURA_TPM"], ignore_errors=True)
    if os.path.exists(os.environ["KURA_DISK"]):
        os.remove(os.environ["KURA_DISK"])
    loader = os.path.join(BUILD, "esp", "EFI", "BOOT", "BOOTX64.EFI")
    t = int(os.environ.get("KURA_TIMEOUT", "300"))
    ok = True
    # 1. 署名したローダ：起動し、Secure Boot が有効なことを Kura（boot_flags）まで伝える
    build(env=["RTSMOKE_BOOT_ONLY=1", "RTSMOKE_EXPECT_SECURE=1"])
    rc, out = qemu(timeout=t)
    good = "KURA-BOOT: UEFI Secure Boot: on" in out and "RTSMOKE: PASS secure boot reported to Kura" in out and "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out
    print("\nkura: secureboot signed loader", "ok" if good else "FAILED")
    ok = ok and good
    original = open(loader, "rb").read()
    # 2〜4. 署名のないローダ・db にない鍵で署名したローダ・署名の後で 1 バイト書き換えたローダは、ファームウェアが実行しない
    unsigned = os.path.join(BUILD, "esp-unsigned.efi")
    shutil.copy(os.path.join(KURA, "boot", "target", "release", "kura_boot.efi"), unsigned)
    other = os.path.join(BUILD, "esp-other.efi")
    shutil.copy(unsigned, other)
    sign_loader(other, "other", os.path.join(BUILD, "sb-other"))
    tampered = bytearray(original)
    tampered[0x500] ^= 0x01
    for name, data in (("unsigned", open(unsigned, "rb").read()), ("wrong key", open(other, "rb").read()), ("tampered", bytes(tampered))):
        open(loader, "wb").write(data)
        rc, out = qemu(timeout=int(os.environ.get("KURA_SB_DENY_TIMEOUT", "60")))
        # OVMF は検証に失敗したイメージを読み込まず「Access Denied」と記録する（ローダの最初の行も出ない）
        good = "KURA-BOOT" not in out and "Access Denied" in out
        print("\nkura: secureboot %s loader %s" % (name, "refused" if good else "NOT REFUSED"))
        ok = ok and good
    open(loader, "wb").write(original)
    # 5. Secure Boot なし（既定）の起動では、Kura は無効と知る
    os.environ["KURA_SECUREBOOT"] = "0"
    build(env=["RTSMOKE_BOOT_ONLY=1", "RTSMOKE_EXPECT_SECURE=0"])
    rc, out = qemu(timeout=t)
    good = "KURA-BOOT: UEFI Secure Boot: off" in out and "RTSMOKE: PASS secure boot reported to Kura" in out and "RTSMOKE: DONE" in out
    print("\nkura: secureboot disabled", "ok" if good else "FAILED")
    ok = ok and good
    print("\nkura: secure boot test", "PASSED" if ok else "FAILED")
    return ok


def ab_test():
    """A 面・B 面と TPM の単調増加カウンター（新しい TPM とディスクで 7 回起動する）"""
    global PROFILE
    PROFILE = "smoke"
    os.environ["KURA_DISK"] = os.path.join(BUILD, "ab-disk.img")
    os.environ["KURA_DISK_MIB"] = "8"
    os.environ["KURA_TPM"] = os.path.join(BUILD, "ab-tpm")
    if os.path.exists(os.environ["KURA_DISK"]):
        os.remove(os.environ["KURA_DISK"])
    if not tpm_dir():
        print("kura: swtpm is not installed; A/B test skipped")
        return False
    reset_tpm()
    only = "RTSMOKE_BOOT_ONLY=1"
    results = []

    def boot(n, wants, avoid=()):
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
        miss = [w for w in wants if w not in out] + [a for a in avoid if a in out]
        print("\nkura: A/B boot %d %s%s" % (n, "ok" if not miss else "FAILED", "" if not miss else " " + repr(miss)), flush=True)
        results.append(not miss)
        return out

    # 1. A 面（版 1）で起動して確認し、次回から B 面（版 2、更新を模す）を試すよう印を付ける
    ka, ia = build(version=1, slot="a", env=[only, "RTSMOKE_TRY=b"])
    build(version=2, slot="b", env=[only, "RTSMOKE_TRY=a"], fresh=False)
    out = boot(1, ["KURA-BOOT: slot A: signature OK", "boot confirmed active A minimum version 1", "next boot tries slot B", "boot slot A version 1 flags 3"])
    # 計測ブート：PCR 9 = 拡張(拡張(0, SHA-256(カーネル)), SHA-256(initrd))
    want = pcr_extend(pcr_extend(b"\0" * 32, ka), ia).hex()
    got = [l.split()[-1] for l in out.splitlines() if l.startswith("RTSMOKE: PCR9 ")]
    print("kura: PCR 9 %s (expected %s)" % (got[-1] if got else "-", want))
    results.append(bool(got) and got[-1] == want)
    # 2. B 面を試して確認：B がいつもの面になり、カウンターが版 2 に進む（B は次回 A を試すよう印を付ける）
    boot(2, ["trying slot B (attempt 1 of 3)", "slot B: signature OK (Ed25519), image version 2", "boot confirmed active B minimum version 2", "next boot tries slot A"])
    # 3. A 面（版 1）を試すが、カウンターより古いので拒否され、B 面で起動する
    boot(3, ["trying slot A (attempt 1 of 3)", "slot A unusable: image version is older than the minimum (rollback)", "slot B: signature OK", "boot slot B version 2"])
    # 4〜6. A 面に確認しない版 3（壊れた更新）を置く：3 回試しても確認されない
    build(version=3, slot="a", env=[only, "RTSMOKE_NO_CONFIRM=1"], fresh=False)
    for i in (1, 2, 3):
        boot(3 + i, ["trying slot A (attempt %d of 3)" % i, "slot A: signature OK (Ed25519), image version 3", "boot not confirmed (test)"])
    # 7. 元の B 面に戻る。カウンターは版 2 のまま
    boot(7, ["was not confirmed after 3 boots; falling back to slot B", "slot B: signature OK", "boot confirmed active B minimum version 2"])
    ok = all(results)
    print("\nkura: A/B update test", "PASSED" if ok else "FAILED", results)
    return ok


def esp_test():
    """OS の更新を ESP に書く：A 面（版 1）で動く Kura が、ESP の /stage に置いた版 2 を ESP の B 面に書いて試すよう印を付け、
    作り直さずに起動し直すと、ブートローダが B 面を試し、確認されると B がいつもの面になる"""
    global PROFILE, SYNC_ESP
    PROFILE = "smoke"
    os.environ["KURA_DISK"] = os.path.join(BUILD, "esp-disk.img")
    os.environ["KURA_DISK_MIB"] = "8"
    os.environ["KURA_TPM"] = os.path.join(BUILD, "esp-tpm")
    if os.path.exists(os.environ["KURA_DISK"]):
        os.remove(os.environ["KURA_DISK"])
    if not tpm_dir():
        print("kura: swtpm is not installed; ESP update test skipped")
        return False
    reset_tpm()
    only = "RTSMOKE_BOOT_ONLY=1"
    results = []
    # 更新（版 2）を作り、ダウンロードした更新を模して ESP の stage に置く（B 面は空）
    build(version=2, slot="b", env=[only, "RTSMOKE_ESP=2"])
    d = os.path.join(BUILD, "esp", "kura", "b")
    update = [(n, open(os.path.join(d, n), "rb").read()) for n in ("kernel.elf", "initrd.img", "boot.sig", "pcr.sig")]
    build(version=1, slot="a", env=[only, "RTSMOKE_ESP=1"])
    assert not os.path.exists(d)
    os.makedirs(os.path.join(BUILD, "esp", "stage"))
    for n, data in update:
        open(os.path.join(BUILD, "esp", "stage", n), "wb").write(data)

    def boot(n, wants, avoid=("RTSMOKE: FAIL",)):
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
        miss = [w for w in wants if w not in out] + [a for a in avoid if a in out]
        print("\nkura: ESP update boot %d %s%s" % (n, "ok" if not miss else "FAILED", "" if not miss else " " + repr(miss)), flush=True)
        results.append(not miss)
        return out

    SYNC_ESP = True
    boot(1, ["KURA-BOOT: slot A: signature OK", "RTSMOKE: PASS esp: the update was written to slot B and reads back",
             "RTSMOKE: PASS esp: trial slot B requested", "RTSMOKE: esp update staged", "RTSMOKE: DONE"])
    # ここからは ESP を書き直さない（Kura が書いたものだけで B 面が起動する）
    SYNC_ESP = False
    try:
        boot(2, ["trying slot B (attempt 1 of 3)", "slot B: signature OK (Ed25519), image version 2",
                 "RTSMOKE: PASS esp: running the update from slot B", "boot confirmed active B minimum version 2", "RTSMOKE: DONE",
                 # 更新したイメージは PCR 9 が違うが、一緒に書いた承認（pcr.sig）で封印し直さずにディスクの鍵が出る
                 "persistent store loaded"], avoid=("RTSMOKE: FAIL", "persistent store locked", "is now sealed"))
        boot(3, ["slot B: signature OK", "boot slot B version 2", "RTSMOKE: PASS esp: running the update from slot B"], avoid=("RTSMOKE: FAIL", "trying slot"))
    finally:
        SYNC_ESP = True
    # Kura が書いた FAT32 を fsck.fat で確かめる（あれば）
    if shutil.which("fsck.fat"):
        part = os.path.join(BUILD, "esp-part.img")
        open(part, "wb").write(esp_partition(os.environ["KURA_DISK"]))
        r = subprocess.run(["fsck.fat", "-n", part], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        print(r.stdout)
        # 空きの数は「不明」にしてあるので、その注意だけは問題にしない
        bad = [l for l in r.stdout.splitlines()[1:] if l.strip() and "clusters" not in l and "Free cluster summary" not in l and "uninitialized" not in l]
        print("kura: fsck.fat on the ESP", "clean" if r.returncode == 0 and not bad else "FAILED %r" % bad)
        results.append(r.returncode == 0 and not bad)
        os.remove(part)
    ok = all(results)
    print("\nkura: ESP update test", "PASSED" if ok else "FAILED", results)
    return ok


def main():
    global PROFILE
    args = sys.argv[1:]
    if "--profile" in args:
        i = args.index("--profile")
        PROFILE = args[i + 1]
        del args[i:i + 2]
    cmd = args[0] if args else "build"
    if cmd == "build":
        build()
    elif cmd == "run":
        build()
        qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "300")))
    elif cmd == "test":
        # T-13（SMP）：既定で 4 コア・2 NUMA ノード。KURA_SMP=64 KURA_NUMA=2 で設計書どおりの構成
        os.environ.setdefault("KURA_SMP", "4")
        os.environ.setdefault("KURA_NUMA", "2")
        build()
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
        # KPTI の自己検査（ユーザ用の表にカーネルが写っていない）もカーネルの起動ログで確かめる
        # 他のコアのカーネルが出す監査ログの行は、ユーザ空間の出力の行の途中に割り込みうるので除いてから判定する
        plain = re.sub(r"audit: #\d+[^\n]*\n", "", out)
        ok = "KTEST: ALL PASSED" in plain and "KPTI self-check passed" in out and "KTEST: SR-08 verity.txt: Ok" in plain and "KTEST: FR-24 PASS" in plain and "KTEST: FR-27 PASS" in plain and "KTEST: SR-10 PASS" in plain and "kept in the secret area" in plain
        # 投機実行への対策（SR-06）の一覧が出ていること（CPU が持つものは各コアで設定して読み直している）
        if "kura: speculation controls:" not in out:
            print("kura: expected the speculation controls line")
            ok = False
        # 制御フロー保護（SR-05）の状態の行と、TCB の CET の設定の試験
        if "kura: CET:" not in out or "KTEST: SR-05 PASS" not in plain:
            print("kura: expected the CET line and KTEST SR-05")
            ok = False
        want = "kura: %s cores online, NUMA nodes: %s" % (os.environ["KURA_SMP"], os.environ["KURA_NUMA"])
        if int(os.environ["KURA_SMP"]) > 1 and want not in out:
            print("kura: expected '%s'" % want)
            ok = False
        # NUMA：ポリシーで core = 3 の drv は、ノード 1 のコアで動き、メモリもノード 1 から取る
        numa_want = "root: drv on core 3 (NUMA node 1), memory from node 1"
        if os.environ["KURA_SMP"] == "4" and os.environ["KURA_NUMA"] == "2" and numa_want not in out:
            print("kura: expected '%s'" % numa_want)
            ok = False
        print("\nkura: integration test", "PASSED" if ok else "FAILED", "(qemu exit %d)" % rc)
        sys.exit(0 if ok else 1)
    elif cmd == "smoke":
        PROFILE = "smoke"
        build()
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
        # 監査サーバの行がシリアルで RTSMOKE の行の途中に割り込むことがあるので、取り除いてから確かめる
        out = re.sub(r"audit: #\d+[^\n]*\n", "", out)
        ok = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out
        # NVMe で起動したなら、ディスクは NVMe のドライバが扱ったこと
        if os.environ.get("KURA_DISK_IF") == "nvme":
            ok = ok and "kura_rt: NVMe up" in out
        # IOMMU（既定で付ける）があれば、否定側の試験（登録していないページへの DMA が止まる）も行われたこと
        if iommu_args():
            ok = ok and "RTSMOKE: PASS iommu blocks device DMA" in out
        ok = ok and "RTSMOKE: PASS udp over ipv4 fragmented and reassembled with the host" in out
        # DHCPv4：QEMU のユーザーモードネットワークの DHCP サーバからリースを受け取り、更新した
        ok = ok and "RTSMOKE: PASS dhcp lease 10.0.2.15/24 router 10.0.2.2 dns 10.0.2.3 from the host" in out
        ok = ok and "RTSMOKE: PASS dhcp lease renewed" in out
        # NTP：ホストの NTP サーバに起動時に合わせ、ずれたサーバを測り、偽の応答を捨て、子が補正を引き継いだ
        ok = ok and "RTSMOKE: PASS ntp clock synced with the host at boot" in out
        ok = ok and "RTSMOKE: PASS ntp measures a server 100 s ahead (not applied)" in out
        ok = ok and "RTSMOKE: PASS ntp rejects a reply with the wrong origin timestamp" in out
        ok = ok and "RTSMOKE: PASS ntp clock offset inherited by child processes" in out
        # Linux 互換レイヤ：gcc があれば Linux の ELF を動かしたこと
        if shutil.which("gcc"):
            ok = ok and "RTSMOKE: PASS linux tcp with poll and non-blocking sockets" in out
            ok = ok and "RTSMOKE: PASS linux pthreads" in out
            ok = ok and "RTSMOKE: PASS linux signals" in out
            ok = ok and "RTSMOKE: PASS linux child processes" in out
            ok = ok and "RTSMOKE: PASS linux fork copies the address space" in out
            ok = ok and "RTSMOKE: PASS linux io_uring" in out
            ok = ok and "RTSMOKE: PASS linux io_uring register" in out
            ok = ok and "RTSMOKE: PASS linux fork copy-on-write" in out
            ok = ok and "RTSMOKE: PASS linux dynamically linked program" in out
        # SR-10：ディスクの鍵を秘密の Frame に置いた
        ok = ok and "kura_rt: disk key kept in the secret area" in out
        print("\nkura: kura_rt smoke test", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    elif cmd == "nginx":
        # T-12：Linux の nginx（マスタとワーカ、epoll・sendfile・socketpair・eventfd）をホストから要求して測る
        PROFILE = "nginx"
        build()
        ok, _ = nginx_test()
        print("\nkura: nginx test", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    elif cmd == "multi":
        # デバイスサーバの利用者が 2 つ：MAC の振り分け・中での切り替え・ディスクと TPM は利用者 0 だけ・送り元の偽装を捨てる
        PROFILE = "multi"
        build()
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "300")), until="MULTI: DONE")
        out = re.sub(r"audit: #\d+[^\n]*\n", "", out)
        ok = "MULTI: DONE" in out and "MULTI: FAIL" not in out and out.count("MULTI: PASS") >= 8
        ok = ok and "devd: serving 2 clients" in out and "client 0 has the disk" in out
        ok = ok and "devd: dropped a frame from client 1 with another source MAC" in out
        ok = ok and "over IPv4 is fragmented and reassembled" in out and "over IPv6 is fragmented and reassembled" in out
        # 割込みの再割当て（IOMMU があるとき）：devd の MSI-X が再割当てを通り、送り元の違う割込みと互換形式の割込みが止まること
        if iommu_args() and os.environ.get("KURA_INTREMAP", "1") != "0":
            ok = ok and "VT-d interrupt remapping on" in out and "devd: MSI-X goes through VT-d interrupt remapping" in out
            ok = ok and "devd: PASS interrupt remapping blocks an MSI whose source is not the registered device" in out
            ok = ok and "devd: INFO compatibility-format MSI" in out
            ok = ok and "devd: first interrupt from virtio-net" in out
        print("\nkura: device server with two clients", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    elif cmd == "persist":
        # 永続ストレージ：新しい小さなディスクで 3 回起動する。毎回、前の起動で書いたものを確かめ、領域の切り替えも起こす
        PROFILE = "smoke"
        img = os.path.join(BUILD, "persist-disk.img")
        if os.path.exists(img):
            os.remove(img)
        os.environ["KURA_DISK"] = img
        os.environ["KURA_DISK_MIB"] = "8"
        os.environ.setdefault("KURA_TPM", os.path.join(BUILD, "persist-tpm"))
        reset_tpm()
        build()

        def pboot(lines, answers=None):
            # 鍵が出ない起動で入力画面を待たない（入力画面を試すときは打つ行を渡す）
            return qemu_env(["KURA_RECOVERY_WAIT=%d" % (30 if answers else 0)] + lines, answers)

        ok = True
        gens = []
        for boot in (1, 2, 3):
            rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
            if boot == 1:
                open(os.path.join(BUILD, "persist-boot1.log"), "w").write(out)
            good = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out and ("RTSMOKE: persist boot %d" % boot) in out
            good = good and (boot == 1 or "persistent store loaded" in out) and "persistence stopped" not in out
            # 回復キーは鍵を作ったときに 1 度だけ出る
            good = good and (("recovery key for the persistent store" in out) == (boot == 1))
            m = re.findall(r"generation (\d+)", out)
            gens.append(int(m[-1]) if m else 0)
            print("\nkura: persist boot %d %s (generation %d)" % (boot, "ok" if good else "FAILED", gens[-1]))
            ok = ok and good
        # 2 回目・3 回目の起動では、前の起動で切り替えた後の領域から読んでいる
        ok = ok and gens[1] > gens[0] and gens[2] > gens[1]
        # 記録の区画には平文が残らない（記録の中身は TPM で封印した鍵で暗号化される。ESP の initrd には試験の文字列がそのまま入っている）
        _, _, store_first, store_n, _ = disk_layout()
        raw = open(img, "rb").read()[store_first * 512:(store_first + store_n) * 512]
        plain = [w for w in (b"Kura persisted", b"/data/persist", b"fd 3 ok") if w in raw]
        print("\nkura: plaintext on disk:", plain if plain else "none")
        ok = ok and not plain
        if tpm_dir():
            # ディスクの鍵は PCR 7（Secure Boot の設定）と、ビルドの鍵が署名した PCR 9（イメージ）の承認に結び付けてある
            first = open(os.path.join(BUILD, "persist-boot1.log")).read() if os.path.exists(os.path.join(BUILD, "persist-boot1.log")) else ""
            good = "sealed by the TPM to the measured boot (PCR 7 and the signed PCR 9 approval)" in first
            print("\nkura: persist disk key bound to the PCR policy %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            locked = "persistent store locked"
            # 別のイメージ（initrd が違う = PCR 9 が違う）でも、そのイメージの承認があれば封印し直さずに使える
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1", "RTSMOKE_NOTE=another approved image"])
            good = "persistent store loaded" in out and locked not in out and "is now sealed" not in out
            print("\nkura: persist another approved image %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            # 承認のないイメージ・別のイメージ向けの承認では TPM が鍵を出さない
            for name, how, want in (("without an approval", "none", "has no valid PCR approval"), ("with another image's approval", "other", "not approved by the PCR policy"),
                                    ("with an approval signed by another key", "forged", "not approved by the PCR policy")):
                os.environ["KURA_PCR_SIG"] = how
                try:
                    rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"])
                finally:
                    del os.environ["KURA_PCR_SIG"]
                good = want in out and locked in out
                print("\nkura: persist image %s refused %s" % (name, "ok" if good else "FAILED"))
                ok = ok and good
            # 回復キー（最初の起動で 1 度だけ出たもの）
            m = re.search(r"recovery key for the persistent store \(write it down; it is shown only once\): ([0-9A-F-]+)", first)
            rk = m.group(1) if m else ""
            print("\nkura: persist recovery key shown on the first boot %s" % ("ok" if len(rk) == 39 else "FAILED"))
            ok = ok and len(rk) == 39
            wrong_rk = "0123-4567-89AB-CDEF-0123-4567-89AB-CDEF"
            recovered = "disk key recovered with the recovery key"
            resealed = "recovered disk key sealed by the TPM to the measured boot"

            def recover(name):
                # 回復キーで開け、いまの起動に封印し直す。次の起動では回復キーなしで開く
                rc, out = pboot(["RTSMOKE_BOOT_ONLY=1", "KURA_RECOVERY_KEY=" + rk])
                good = recovered in out and resealed in out and "persistent store loaded" in out and locked not in out
                rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"])
                good = good and "persistent store loaded" in out and locked not in out and recovered not in out
                print("\nkura: persist %s recovered with the recovery key and resealed %s" % (name, "ok" if good else "FAILED"))
                return good

            # Secure Boot を有効にする（PCR 7 が変わる）と、同じイメージでも鍵は出ない。違う回復キーでも開かない。
            # 正しい回復キーなら開いて新しい設定に封印し直し、Secure Boot を元に戻すと（PCR 7 がまた変わる）もう一度回復キーが要る
            if shutil.which("sbsign") and shutil.which("virt-fw-vars"):
                os.environ["KURA_SECUREBOOT"] = "1"
                try:
                    rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"])
                    good = "UEFI Secure Boot: on" in out and "not approved by the PCR policy" in out and locked in out and "set KURA_RECOVERY_KEY" in out
                    print("\nkura: persist with changed Secure Boot settings (PCR 7) refused %s" % ("ok" if good else "FAILED"))
                    ok = ok and good
                    rc, out = pboot(["RTSMOKE_BOOT_ONLY=1", "KURA_RECOVERY_KEY=" + wrong_rk])
                    good = "the recovery key is wrong" in out and locked in out
                    print("\nkura: persist wrong recovery key refused %s" % ("ok" if good else "FAILED"))
                    ok = ok and good
                    ok = recover("with changed Secure Boot settings") and ok
                finally:
                    os.environ["KURA_SECUREBOOT"] = "0"
                rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"])
                good = "not approved by the PCR policy" in out and locked in out
                print("\nkura: persist with Secure Boot settings changed back refused %s" % ("ok" if good else "FAILED"))
                ok = ok and good
                ok = recover("with Secure Boot settings changed back") and ok
            # 違うログイン情報では TPM が鍵を出さず、ディスクに触れない。正しいログインに戻せば続きから使える
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1", "KURA_LOGIN=intruder"])
            good = "the TPM refused the login" in out and "persistent store locked" in out
            print("\nkura: persist wrong login %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            rc, out = qemu_env(None)
            good = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out and "RTSMOKE: persist boot 4" in out
            print("\nkura: persist boot 4 after the wrong login %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            # 別の TPM（状態を消したもの）では鍵を取り出せない
            reset_tpm()
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"])
            good = "could not unseal the disk key" in out and "persistent store locked" in out
            print("\nkura: persist with another TPM %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            # TPM を取り替えたときも、起動時の入力画面で回復キーを打てば開いて新しい TPM に封印し直せる（違う回復キー・回復キーでない行は
            # やり直しになる。打った文字は画面に出ない）。書いたものは残っている
            prompt = "enter the recovery key for the persistent store"
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"], answers=[(prompt, "not-a-key"), (prompt, wrong_rk), (prompt, rk.lower())])
            good = out.count(prompt) == 3 and "that is not a recovery key" in out and "the recovery key is wrong" in out
            good = good and "recovery key accepted at the prompt" in out and resealed in out and "persistent store loaded" in out and locked not in out
            good = good and rk not in out and rk.lower() not in out and wrong_rk not in out
            print("\nkura: persist with another TPM recovered at the boot prompt and resealed %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            rc, out = qemu_env(None)
            good = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out and "RTSMOKE: persist boot 5" in out and recovered not in out
            print("\nkura: persist boot 5 on the new TPM %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            # 入力画面で何も打たなければ（空の行）鍵は出ず、ディスクに触れない
            reset_tpm()
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"], answers=[(prompt, "")])
            good = "recovery key skipped" in out and locked in out
            print("\nkura: persist boot prompt skipped with an empty line %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            ok = recover("with a third TPM") and ok
            # 回復キーの取り替え：/sys/kura/store/recovery で新しい回復キーにすると、前の回復キーでは開かず、新しい回復キーで開く
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1", "RTSMOKE_ROTATE_RECOVERY=1"])
            m = re.search(r"RTSMOKE: new recovery key ([0-9A-F-]+)", out)
            nk = m.group(1) if m else ""
            good = "RTSMOKE: PASS recovery key rotated" in out and "RTSMOKE: FAIL" not in out and "recovery key rotated (the previous" in out and len(nk) == 39 and nk != rk
            print("\nkura: persist recovery key rotated %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            reset_tpm()
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1", "KURA_RECOVERY_KEY=" + rk])
            good = "the recovery key is wrong" in out and locked in out
            print("\nkura: persist previous recovery key refused after the rotation %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            rc, out = pboot(["RTSMOKE_BOOT_ONLY=1"], answers=[(prompt, nk)])
            good = "recovery key accepted at the prompt" in out and resealed in out and "persistent store loaded" in out and locked not in out
            print("\nkura: persist new recovery key accepted at the boot prompt %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            rc, out = qemu_env(None)
            good = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out and "RTSMOKE: persist boot 6" in out and recovered not in out
            print("\nkura: persist boot 6 after the rotation %s" % ("ok" if good else "FAILED"))
            ok = ok and good
        print("\nkura: persistent storage test", "PASSED" if ok else "FAILED", gens)
        sys.exit(0 if ok else 1)
    elif cmd == "keys":
        sys.exit(0 if keys_test() else 1)
    elif cmd == "ab":
        sys.exit(0 if ab_test() else 1)
    elif cmd == "balance":
        PROFILE = "balance"
        sys.exit(0 if balance_test() else 1)
    elif cmd == "esp":
        sys.exit(0 if esp_test() else 1)
    elif cmd == "secureboot":
        sys.exit(0 if secureboot_test() else 1)
    elif cmd == "verity":
        # SR-08：署名の後で initrd のファイルを 1 バイト書き換える。ローダはヘッダと root task しか確かめないので起動し、
        # ファイルサーバがそのファイルを開くときに見つけて IntegrityError を返す（ほかのファイル・サーバはそのまま動く）
        os.environ.setdefault("KURA_SMP", "4")
        os.environ.setdefault("KURA_NUMA", "2")
        build(tamper_file="www/verity.txt")
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
        plain = re.sub(r"audit: #\d+[^\n]*\n", "", out)
        ok = ("KTEST: ALL PASSED" in plain and "KTEST: SR-08 verity.txt: IntegrityError" in plain
              and "fs: integrity error" in plain and "initrd hash tree root signed" in out)
        print("\nkura: SR-08 (tampered initrd file is refused when read)", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    elif cmd == "test-unsigned":
        build(tamper=True)
        rc, out = qemu(timeout=120)
        ok = "KURA-BOOT: REFUSED" in out and "kura: Kura microkernel" not in out
        print("\nkura: T-09 (unsigned root task is refused)", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
