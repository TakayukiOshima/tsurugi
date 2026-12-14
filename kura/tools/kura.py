#!/usr/bin/env python3
"""Kura のビルド・イメージ作成・QEMU 実行（tools/kura.py）

  python3 kura/tools/kura.py build            # 全パッケージをビルドし、署名付きの起動イメージ（build/esp）を作る
  python3 kura/tools/kura.py run              # QEMU（OVMF）で起動し、シリアル出力を表示する
  python3 kura/tools/kura.py test             # 結合テスト（ktest）を QEMU で実行し、結果を判定する
  python3 kura/tools/kura.py test-unsigned    # 改ざんした initrd で起動し、ブートローダが拒否することを確かめる（T-09）
  python3 kura/tools/kura.py smoke            # kura_rt（標準ライブラリのランタイム）と p2p-core の動作確認
  python3 kura/tools/kura.py persist          # 永続ストレージ（virtio-blk、暗号化）：小さなディスクで起動を繰り返して確かめる
  python3 kura/tools/kura.py ab               # TPM（swtpm）：A 面・B 面の更新、巻き戻しの拒否、確認されない更新からの復帰、計測ブート
  python3 kura/tools/kura.py secureboot       # UEFI Secure Boot：署名したローダは起動し、署名のない・別の鍵の・改ざんしたローダは拒否される
  python3 kura/tools/kura.py --profile tsumugi run   # Tsumugi（P2P 分散 AI OS）を起動する

署名鍵（開発用）は kura/keys/dev_ed25519.pem に作る（リポジトリには入れない）。公開鍵はブートローダに埋め込む。
KURA_SECUREBOOT=1 なら UEFI Secure Boot で起動する：開発用の PK・KEK・db（RSA 2048、kura/keys/secureboot/）を作って OVMF の
変数に登録し（virt-fw-vars、pip の virt-firmware）、ローダを db の鍵で署名する（sbsign、sbsigntool）。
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
# Linux 互換レイヤ（FR-25）の試験用の Linux の静的な ELF（tests/linux/*.c を gcc -static でビルドする。gcc がなければ入れない）
LINUX_TESTS = ["lxtest"]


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
    return out
# 永続ディスク（virtio-blk）を付ける構成と大きさ（MiB）。build/<構成>-disk.img に作り、作り直さない（KURA_DISK で別のファイル）
DISKS = {"smoke": 64, "tsumugi": 256}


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


def build(tamper=False, version=None, slot="a", env=None, fresh=True):
    """起動イメージを作り、ESP の面（slot = "a" か "b"、\\kura\\<slot>\\）に置く。fresh なら ESP を作り直す（もう一方の面は消える）。
    env：プロファイルの *.env に足す行（A/B の試験で面ごとに振る舞いを変える）"""
    programs, extra, _, _ = PROFILES[PROFILE]
    if env is None and os.environ.get("KURA_ENV"):
        env = os.environ["KURA_ENV"].split(";")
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
    if PROFILE == "smoke":
        extra = list(extra) + linux_test_bins()
    for name, p in extra:
        data = open(os.path.join(KURA, p), "rb").read()
        if env and name.endswith(".env"):
            data = data.rstrip(b"\n") + b"\n" + "".join(l + "\n" for l in env).encode()
        files.append((name, data))
    initrd = mkinitrd(files)
    kimg = open(kernel, "rb").read()
    signed = struct.pack("<QQ", 0x314749534152554B, IMAGE_VERSION if version is None else version) + hashlib.sha256(kimg).digest() + hashlib.sha256(initrd).digest()
    sig = signed + k.sign(signed)
    assert len(sig) == 144
    if tamper:
        # 署名した後で root task のイメージを1バイト書き換える（未署名の root task を模す）
        b = bytearray(initrd)
        b[-1] ^= 0xFF
        b[4096 + 100] ^= 0x01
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
           "-drive", "format=raw,file=fat:rw:" + os.path.join(BUILD, "esp"),
           "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04", "-serial", "mon:stdio"] + (["-net", "none"] if not net else []) + list(extra)
    if os.environ.get("KURA_QEMU_EXTRA"):
        cmd += os.environ["KURA_QEMU_EXTRA"].split()
    img = disk_image()
    if img:
        cmd += ["-drive", "file=%s,format=raw,if=none,id=d0" % img, "-device", "virtio-blk-pci,drive=d0," + VIRTIO]
    global TPM_PROC
    TPM_PROC, targs = start_tpm()
    cmd += targs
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


def qemu(timeout=120, extra=()):
    cmd = qemu_cmd(extra)
    tp = TPM_PROC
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
        if tp:
            try:
                tp.wait(timeout=10)
            except subprocess.TimeoutExpired:
                tp.kill()
    # isa-debug-exit：書いた値 v に対して終了コード (v << 1) | 1
    return p.returncode, out.decode("utf-8", "replace")


def qemu_env(env):
    """env の行を足したイメージ（A 面）で 1 回起動する"""
    build(env=env)
    return qemu(timeout=int(os.environ.get("KURA_TIMEOUT", "600")))


def pcr_extend(pcr, data):
    return hashlib.sha256(pcr + hashlib.sha256(data).digest()).digest()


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
        # 投機実行への対策（SR-06）の一覧が出ていること（CPU が持つものは各コアで設定して読み直している）
        if "kura: speculation controls:" not in out:
            print("kura: expected the speculation controls line")
            ok = False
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
        # Linux 互換レイヤ：gcc があれば Linux の ELF を動かしたこと
        if shutil.which("gcc"):
            ok = ok and "RTSMOKE: PASS linux tcp with poll and non-blocking sockets" in out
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
        os.environ.setdefault("KURA_TPM", os.path.join(BUILD, "persist-tpm"))
        reset_tpm()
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
        # ディスクには平文が残らない（記録の中身は TPM で封印した鍵で暗号化される）
        raw = open(img, "rb").read()
        plain = [w for w in (b"Kura persisted", b"/data/persist", b"fd 3 ok") if w in raw]
        print("\nkura: plaintext on disk:", plain if plain else "none")
        ok = ok and not plain
        if tpm_dir():
            # 違うログイン情報では TPM が鍵を出さず、ディスクに触れない。正しいログインに戻せば続きから使える
            rc, out = qemu_env(["RTSMOKE_BOOT_ONLY=1", "KURA_LOGIN=intruder"])
            good = "the TPM refused the login" in out and "persistent store locked" in out
            print("\nkura: persist wrong login %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            rc, out = qemu_env(None)
            good = "RTSMOKE: DONE" in out and "RTSMOKE: FAIL" not in out and "RTSMOKE: persist boot 4" in out
            print("\nkura: persist boot 4 after the wrong login %s" % ("ok" if good else "FAILED"))
            ok = ok and good
            # 別の TPM（状態を消したもの）では鍵を取り出せない
            reset_tpm()
            rc, out = qemu_env(["RTSMOKE_BOOT_ONLY=1"])
            good = "could not unseal the disk key" in out and "persistent store locked" in out
            print("\nkura: persist with another TPM %s" % ("ok" if good else "FAILED"))
            ok = ok and good
        print("\nkura: persistent storage test", "PASSED" if ok else "FAILED", gens)
        sys.exit(0 if ok else 1)
    elif cmd == "ab":
        sys.exit(0 if ab_test() else 1)
    elif cmd == "secureboot":
        sys.exit(0 if secureboot_test() else 1)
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
