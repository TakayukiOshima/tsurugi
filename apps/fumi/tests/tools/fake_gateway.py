#!/usr/bin/env python3
"""試験用の家庭用ルーターの模擬（UPnP-IGD・PCP・NAT-PMP）。ループバックだけで動く。

  python3 fake_gateway.py --mode upnp|pcp|natpmp [--ext 203.0.113.7]

受けたポート開放の要求を標準出力に 1 行ずつ書く（試験が確認する）。
"""
import argparse, http.server, socket, struct, sys, threading

ap = argparse.ArgumentParser()
ap.add_argument("--mode", default="upnp")
ap.add_argument("--ext", default="203.0.113.7")
args = ap.parse_args()
EXT = args.ext

def log(s):
    print(s, flush=True)

class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        body = ("<?xml version=\"1.0\"?><root><device><deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>"
                "<serviceList><service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3</controlURL></service>"
                "<service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/ipc</controlURL></service>"
                "</serviceList></device></root>").encode()
        self.send_response(200); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0")); req = self.rfile.read(n).decode()
        action = self.headers.get("SOAPAction", "")
        if "AddPortMapping" in action:
            import re
            port = re.search(r"<NewExternalPort>(\d+)</NewExternalPort>", req).group(1)
            client = re.search(r"<NewInternalClient>([\d.]+)</NewInternalClient>", req).group(1)
            log(f"upnp map {port} -> {client}")
            body = b"<s:Envelope><s:Body><u:AddPortMappingResponse/></s:Body></s:Envelope>"
        else:
            body = f"<s:Envelope><s:Body><u:GetExternalIPAddressResponse><NewExternalIPAddress>{EXT}</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>".encode()
        self.send_response(200); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)

def ssdp(http_port):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
    s.bind(("0.0.0.0", 1900))
    s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, struct.pack("4s4s", socket.inet_aton("239.255.255.250"), socket.inet_aton("127.0.0.1")))
    while True:
        d, a = s.recvfrom(2000)
        if b"M-SEARCH" in d and b"InternetGatewayDevice" in d:
            s.sendto(f"HTTP/1.1 200 OK\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\nLOCATION: http://127.0.0.1:{http_port}/desc.xml\r\n\r\n".encode(), a)

def pmp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 5351))
    while True:
        d, a = s.recvfrom(2000)
        if args.mode == "pcp" and len(d) >= 60 and d[0] == 2 and d[1] == 1:
            nonce = d[24:36]; port = struct.unpack(">H", d[42:44])[0]
            log(f"pcp map {port}")
            resp = bytes([2, 0x81, 0, 0]) + struct.pack(">I", 3600) + struct.pack(">I", 1) + bytes(12) + nonce + bytes([17, 0, 0, 0]) + struct.pack(">HH", port, port + 1000) + bytes(10) + b"\xff\xff" + socket.inet_aton(EXT)
            s.sendto(resp, a)
        elif args.mode == "natpmp" and len(d) >= 2 and d[0] == 0:
            if d[1] == 0:
                s.sendto(bytes([0, 128, 0, 0]) + struct.pack(">I", 1) + socket.inet_aton(EXT), a)
            elif d[1] == 1 and len(d) >= 12:
                port = struct.unpack(">H", d[4:6])[0]
                log(f"natpmp map {port}")
                s.sendto(bytes([0, 129, 0, 0]) + struct.pack(">I", 1) + struct.pack(">HH", port, port + 2000) + struct.pack(">I", 3600), a)
        elif d[0] == 2:
            # PCP に対応しない NAT-PMP のルーター：版 0 の「未対応の版」で答える
            s.sendto(bytes([0, 0x80 | d[1], 0, 1]) + bytes(8), a)

if args.mode == "upnp":
    srv = http.server.HTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    threading.Thread(target=ssdp, args=(srv.server_address[1],), daemon=True).start()
threading.Thread(target=pmp, daemon=True).start()
log("ready")
threading.Event().wait()
