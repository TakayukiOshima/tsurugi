#!/usr/bin/env python3
"""IPv6 の試験：2 台の Kura（QEMU）を仮想の Ethernet（-netdev socket）でつなぎ、近隣探索・UDP・TCP（200 KB）・リンクローカルを確かめる。
TCP はセグメントを捨てながら送り、SACK なし・ありの両方で正しく届くことと、SACK で 1 つの回復の中の複数の欠けを送り直すことを確かめる。
重複アドレス検出（DAD）と、ルータ広告の接頭辞・RDNSS、M フラグのルータ広告からの DHCPv6（アドレスと DNS サーバ）も確かめる。
試験用の DHCPv4 サーバで、重複確認（ARP）と DECLINE・T2 の再束縛・NAK・期限切れ・RELEASE・INFORM も確かめる。
あわせて IPv4 の同報による LAN 内の自動検出と、近隣表（/proc/net/arp）から相手の MAC アドレスが分かること（PEER-06）も確かめる。

    python3 kura/tests/net6/run.py

この環境のホストは IPv6 を使えないことがあるため、QEMU のユーザーモードネットワーク（ホストへの転送）ではなく、Kura どうしで試す。
"""
import os, shutil, socket, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
KURA = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(KURA, "tools"))
sys.path.insert(0, os.path.join(KURA, "tests", "tsumugi"))
import kura  # noqa: E402
from e2e import Proc  # noqa: E402


def vm_cmd(tmp, name, mac, netdev):
    d = os.path.join(tmp, name)
    shutil.copytree(os.path.join(kura.BUILD, "esp"), os.path.join(d, "esp"))
    cmd = kura.qemu_cmd()
    out = []
    i = 0
    while i < len(cmd):
        a = cmd[i]
        if a == "-net" and cmd[i + 1] == "none":
            i += 2
            continue
        if a.startswith("if=pflash,format=raw,file="):
            v = os.path.join(d, "OVMF_VARS.fd")
            shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", v)
            a = "if=pflash,format=raw,file=" + v
        if a.startswith("format=raw,file=fat:rw:"):
            a = "format=raw,file=fat:rw:" + os.path.join(d, "esp")
        out.append(a)
        i += 1
    return out + ["-netdev", "socket,id=n0," + netdev, "-device", "virtio-net-pci,netdev=n0," + kura.VIRTIO + ",mac=" + mac]


def main():
    kura.PROFILE = "net6"
    kura.build()
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    tmp = tempfile.mkdtemp(prefix="kura-net6-")
    a = b = None
    try:
        a = Proc("server", vm_cmd(tmp, "a", "52:54:00:12:34:57", "listen=127.0.0.1:%d" % port))
        a.expect(r"NET6: server ready", 600)
        print("ok   server up", flush=True)
        b = Proc("client", vm_cmd(tmp, "b", "52:54:00:12:34:58", "connect=127.0.0.1:%d" % port))
        m = b.expect(r"NET6: (PASS|FAIL)", 600)
        ms = a.expect(r"NET6: lan-server=(true|false)", 60)
        for x in (a, b):
            x.dump()
        if m.group(1) != "PASS" or ms.group(1) != "true":
            sys.exit("kura: IPv6 test FAILED")
        print("kura: IPv6 test PASSED (neighbor discovery, UDP, TCP 200 KB with loss and SACK, timestamps, delayed ACK and pacing, link-local, DAD, RA prefix and RDNSS, DHCPv6 (renew/rebind/no-binding/expiry/decline/release), NTP over IPv6, DHCPv4 decline/rebind/NAK/expiry/release/inform, LAN broadcast discovery and ARP MAC between two Kura VMs)", flush=True)
    finally:
        for x in (a, b):
            if x:
                x.close()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
