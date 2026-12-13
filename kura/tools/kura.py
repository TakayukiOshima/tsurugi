#!/usr/bin/env python3
"""Kura のビルド・イメージ作成・QEMU 実行（tools/kura.py）

  python3 kura/tools/kura.py build            # 全パッケージをビルドし、署名付きの起動イメージ（build/esp）を作る
  python3 kura/tools/kura.py run              # QEMU（OVMF）で起動し、シリアル出力を表示する
  python3 kura/tools/kura.py test             # 結合テスト（ktest）を QEMU で実行し、結果を判定する
  python3 kura/tools/kura.py test-unsigned    # 改ざんした initrd で起動し、ブートローダが拒否することを確かめる（T-09）
  python3 kura/tools/kura.py smoke            # kura_rt（標準ライブラリのランタイム）と p2p-core の動作確認
  python3 kura/tools/kura.py persist          # 永続ストレージ（virtio-blk）：小さなディスクで 3 回起動して確かめる
  python3 kura/tools/kura.py --profile tsumugi run   # Tsumugi（P2P 分散 AI OS）を起動する

署名鍵（開発用）は kura/keys/dev_ed25519.pem に作る（リポジトリには入れない）。公開鍵はブートローダに埋め込む。
"""
import hashlib, os, struct, subprocess, sys, shutil, time

KURA = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(KURA)
TSR = os.environ.get("TSR", os.path.join(ROOT, "target", "release", "tsr"))
BUILD = os.path.join(KURA, "build")
KEY = os.path.join(KURA, "keys", "dev_ed25519.pem")
IMAGE_VERSION = 1
# initrd に入れるもの：(initrd 内の名前, パッケージのディレクトリ)
PROGRAMS = [("root.elf", "root"), ("audit.elf", "servers/audit"), ("drv.elf", "servers/drv"), ("fs.elf", "servers/fs"),
            ("net.elf", "servers/net"), ("keys.elf", "servers/keys"), ("ktest.elf", "tests/ktest")]
EXTRA = [("policy.toml", "policy.toml"), ("www/index.html", "rootfs/www/index.html")]  # (initrd 内の名前, ファイル)
BASE = [p for p in PROGRAMS if p[0] != "ktest.elf"]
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
    "smoke": (BASE + [("rtsmoke.elf", "apps/rtsmoke"), ("rootfs/bin/rtchild", "apps/rtchild")],
              [("policy.toml", "profiles/smoke/policy.toml"), ("rtsmoke.args", "profiles/smoke/rtsmoke.args"), ("rtsmoke.env", "profiles/smoke/rtsmoke.env"),
               ("rootfs/etc/hello.txt", "profiles/smoke/hello.txt"), ("rootfs/etc/delete-me.txt", "profiles/smoke/hello.txt"),
               ("rootfs/etc/hosts", "profiles/smoke/hosts")], 1024,
              # virtio-net と virtio-blk を両方付ける（DMA の領域と子プロセスのページ表が同じ Untyped から取れることも確かめる）
              # IPv6 の接頭辞はルータ広告（RA）で届く（既定の fec0:: と違うものにして、RA で決まったことを確かめる）
              ["-netdev", "user,id=n0,ipv6-prefix=fd00:6b75:7261::,ipv6-prefixlen=64", "-device", "virtio-net-pci,netdev=n0," + VIRTIO]),
}
PROFILE = "test"
# 永続ディスク（virtio-blk）を付ける構成と大きさ（MiB）。build/<構成>-disk.img に作り、作り直さない（KURA_DISK で別のファイル）
DISKS = {"smoke": 64, "tsumugi": 256}


def sh(cmd, cwd=None):
    r = subprocess.run(cmd, cwd=cwd)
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


def build_pkg(d, release=True):
    sh([TSR, "build"] + (["--release"] if release else []), cwd=os.path.join(KURA, d))
    prof = "release" if release else "debug"
    return os.path.join(KURA, d, "target", prof)


def mkinitrd(files):
    """files: [(名前, 内容)]。各ファイルを 4 KiB 境界に置く"""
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
    out[0:16] = struct.pack("<QII", 0x44524E494152554B, n, 0)
    for i, e in enumerate(entries):
        out[16 + 64 * i:16 + 64 * (i + 1)] = e
    for o, d in blobs:
        out[o:o + len(d)] = d
    return bytes(out)


def build(tamper=False):
    programs, extra, _, _ = PROFILES[PROFILE]
    k = key()
    kernel = os.path.join(build_pkg("kernel"), "kura_kernel")
    loader = os.path.join(build_pkg("boot"), "kura_boot.efi")
    files = []
    for name, d in programs:
        out = build_pkg(d)
        binary = os.path.join(out, "kura_" + os.path.basename(d))
        if not os.path.exists(binary):
            binary = os.path.join(out, os.path.basename(d))
        files.append((name, open(binary, "rb").read()))
    for name, p in extra:
        files.append((name, open(os.path.join(KURA, p), "rb").read()))
    initrd = mkinitrd(files)
    kimg = open(kernel, "rb").read()
    signed = struct.pack("<QQ", 0x3147495341525548 if False else 0x314749534152554B, IMAGE_VERSION) + hashlib.sha256(kimg).digest() + hashlib.sha256(initrd).digest()
    sig = signed + k.sign(signed)
    assert len(sig) == 144
    if tamper:
        # 署名した後で root task のイメージを1バイト書き換える（未署名の root task を模す）
        b = bytearray(initrd)
        b[-1] ^= 0xFF
        b[4096 + 100] ^= 0x01
        initrd = bytes(b)
    esp = os.path.join(BUILD, "esp")
    shutil.rmtree(esp, ignore_errors=True)
    os.makedirs(os.path.join(esp, "EFI", "BOOT"))
    os.makedirs(os.path.join(esp, "kura"))
    shutil.copy(loader, os.path.join(esp, "EFI", "BOOT", "BOOTX64.EFI"))
    shutil.copy(kernel, os.path.join(esp, "kura", "kernel.elf"))
    open(os.path.join(esp, "kura", "initrd.img"), "wb").write(initrd)
    open(os.path.join(esp, "kura", "boot.sig"), "wb").write(sig)
    print("kura: image ready: kernel %d bytes, initrd %d bytes (%d files)" % (len(kimg), len(initrd), len(files)))




def iommu_args():
    """IOMMU（VT-d）。他の PCI デバイスより先に指定する。KURA_IOMMU=0 で付けない（比較のため）"""
    if os.environ.get("KURA_IOMMU", "1") == "0":
        return []
    return ["-device", "intel-iommu,intremap=off,aw-bits=" + os.environ.get("KURA_IOMMU_AW", "48")]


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
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", vars_fd)
    _, _, mem, net = PROFILES[PROFILE]
    if net:
        extra = list(net) + list(extra)
    cmd = ["qemu-system-x86_64", "-machine", "q35", "-cpu", "max"] + iommu_args() + ["-m", str(mem)] + smp_args(mem) + ["-nographic", "-no-reboot",
           "-drive", "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd",
           "-drive", "if=pflash,format=raw,file=" + vars_fd,
           "-drive", "format=raw,file=fat:rw:" + os.path.join(BUILD, "esp"),
           "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04", "-serial", "mon:stdio"] + (["-net", "none"] if not net else []) + list(extra)
    if os.environ.get("KURA_QEMU_EXTRA"):
        cmd += os.environ["KURA_QEMU_EXTRA"].split()
    img = disk_image()
    if img:
        cmd += ["-drive", "file=%s,format=raw,if=none,id=d0" % img, "-device", "virtio-blk-pci,drive=d0," + VIRTIO]
    if os.path.exists("/dev/kvm"):
        cmd[1:1] = ["-enable-kvm"]
    return cmd


def disk_image():
    """永続ディスクのイメージ。なければ 0 で埋めて作る（Kura が最初の起動で初期化する）"""
    if PROFILE not in DISKS:
        return None
    img = os.environ.get("KURA_DISK") or os.path.join(BUILD, PROFILE + "-disk.img")
    if not os.path.exists(img):
        os.makedirs(os.path.dirname(os.path.abspath(img)), exist_ok=True)
        with open(img, "wb") as f:
            f.truncate(int(os.environ.get("KURA_DISK_MIB", DISKS[PROFILE])) * 1048576)
    return img


def qemu(timeout=120, extra=()):
    cmd = qemu_cmd(extra)
    start = time.time()
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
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
    finally:
        p.wait()
        timer.cancel()
    # isa-debug-exit：書いた値 v に対して終了コード (v << 1) | 1
    return p.returncode, out.decode("utf-8", "replace")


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
        ok = "KTEST: ALL PASSED" in out and "KPTI self-check passed" in out
        want = "kura: %s cores online, NUMA nodes: %s" % (os.environ["KURA_SMP"], os.environ["KURA_NUMA"])
        if int(os.environ["KURA_SMP"]) > 1 and want not in out:
            print("kura: expected '%s'" % want)
            ok = False
        print("\nkura: integration test", "PASSED" if ok else "FAILED", "(qemu exit %d)" % rc)
        sys.exit(0 if ok else 1)
    elif cmd == "smoke":
        PROFILE = "smoke"
        build()
        rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
        ok = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out
        # IOMMU（既定で付ける）があれば、否定側の試験（登録していないページへの DMA が止まる）も行われたこと
        if iommu_args():
            ok = ok and "RTSMOKE: PASS iommu blocks device DMA" in out
        print("\nkura: kura_rt smoke test", "PASSED" if ok else "FAILED")
        sys.exit(0 if ok else 1)
    elif cmd == "persist":
        # 永続ストレージ：新しい小さなディスクで 3 回起動する。毎回、前の起動で書いたものを確かめ、領域の切り替えも起こす
        PROFILE = "smoke"
        img = os.path.join(BUILD, "persist-disk.img")
        if os.path.exists(img):
            os.remove(img)
        os.environ["KURA_DISK"] = img
        os.environ["KURA_DISK_MIB"] = "8"
        build()
        ok = True
        gens = []
        for boot in (1, 2, 3):
            rc, out = qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))
            good = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out and ("RTSMOKE: persist boot %d" % boot) in out
            good = good and (boot == 1 or "persistent store loaded" in out) and "persistence stopped" not in out
            import re
            m = re.findall(r"generation (\d+)", out)
            gens.append(int(m[-1]) if m else 0)
            print("\nkura: persist boot %d %s (generation %d)" % (boot, "ok" if good else "FAILED", gens[-1]))
            ok = ok and good
        # 2 回目・3 回目の起動では、前の起動で切り替えた後の領域から読んでいる
        ok = ok and gens[1] > gens[0] and gens[2] > gens[1]
        print("\nkura: persistent storage test", "PASSED" if ok else "FAILED", gens)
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
