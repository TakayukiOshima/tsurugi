#!/usr/bin/env python3
"""貢献量の書き出し（/rank export、要件 RANK-12）の参照検証器。外部の報酬システム向け。

Tsumugi を動かさずに、書き出しのファイルだけで次を確かめ、結果を JSON で出す（`tsumugi contrib verify --json` と同じ形）：
  1. 書き出しはノードの鍵で署名されている（タグ tsumugi/contrib-export/v1、NodeId = SHA-256(公開鍵)）
  2. 各スコア記録は書き出したノード自身のもので、範囲内・エポックの昇順・重複なし
  3. 各スコア記録に、対象以外の異なる委員 4 人以上の正しい署名がある（タグ tsumugi/score-record/v1）
  4. 受取先の申告があれば、同じノードの正しい署名がある（タグ tsumugi/reward-claim/v1）
署名した委員がそのエポックの正しい委員だったかは、候補の一覧がないと確かめられない。結果の signers を、
外部のシステムが知っているノード（例えば、それぞれが書き出しを出したノード）と照らし合わせること。
報酬を出すかどうか・その額は外部のシステムが決める。実施の前に資金決済法・税務の専門家に確認すること。

  python3 tools/contrib_verify.py <書き出しのファイル>      （Python の cryptography パッケージが要る）
終了コード：0 = 検証できた、1 = 検証できない（理由を標準エラーに出す）
"""
import hashlib
import json
import struct
import sys

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

EXPORT_TAG = b"tsumugi/contrib-export/v1"
SCORE_TAG = b"tsumugi/score-record/v1"
CLAIM_TAG = b"tsumugi/reward-claim/v1"
THRESHOLD = 4
MAX_ACCOUNT = 128


class Bad(Exception):
    pass


class Item:
    """CBOR の項目と、その符号化（署名の対象をそのまま取り出すため）"""

    def __init__(self, value, raw):
        self.value = value
        self.raw = raw


def decode(b, i=0, depth=0):
    """CBOR（定長のみ）を読む。返り値は (Item, 次の位置)。配列は Item のリスト、マップは {キー: Item}"""
    if depth > 32 or i >= len(b):
        raise Bad("CBOR の形が正しくありません")
    start = i
    ib = b[i]
    i += 1
    major, info = ib >> 5, ib & 31
    if info < 24:
        arg = info
    elif info in (24, 25, 26, 27):
        n = 1 << (info - 24)
        if i + n > len(b):
            raise Bad("CBOR が途中で切れています")
        arg = int.from_bytes(b[i:i + n], "big")
        i += n
    else:
        raise Bad("不定長の CBOR は扱いません")
    if major == 0:
        v = arg
    elif major == 1:
        v = -1 - arg
    elif major in (2, 3):
        if i + arg > len(b):
            raise Bad("CBOR が途中で切れています")
        v = bytes(b[i:i + arg])
        if major == 3:
            v = v.decode("utf-8")
        i += arg
    elif major == 4:
        v = []
        for _ in range(arg):
            x, i = decode(b, i, depth + 1)
            v.append(x)
    elif major == 5:
        v = {}
        for _ in range(arg):
            k, i = decode(b, i, depth + 1)
            x, i = decode(b, i, depth + 1)
            v[k.value] = x
    elif major == 7:
        if info == 20:
            v = False
        elif info == 21:
            v = True
        elif info == 22:
            v = None
        elif info == 27:
            v = struct.unpack(">d", arg.to_bytes(8, "big"))[0]
        else:
            raise Bad("扱わない CBOR の単純値です")
    else:
        raise Bad("扱わない CBOR の型です（タグ）")
    return Item(v, bytes(b[start:i])), i


def field(m, k, typ, what):
    x = m.get(k)
    if x is None or not isinstance(x.value, typ) or isinstance(x.value, bool) and typ is int:
        raise Bad("%s がありません" % what)
    return x.value


def key32(m, k, what):
    v = field(m, k, bytes, what)
    if len(v) != 32:
        raise Bad("%s の長さが正しくありません" % what)
    return v


def ed25519_ok(pub, msg, sig):
    try:
        Ed25519PublicKey.from_public_bytes(pub).verify(sig, msg)
        return True
    except (InvalidSignature, ValueError):
        return False


def signed_record(item, tag):
    """SignedRecord {0: タグ, 1: 本体, 2: 署名者, 3: 公開鍵, 4: 署名} を検証し、(署名者, 本体の Item) を返す"""
    if not isinstance(item.value, dict):
        raise Bad("署名付きの記録の形が正しくありません")
    m = item.value
    if field(m, 0, str, "タグ").encode() != tag:
        raise Bad("タグが違います")
    body = m.get(1)
    if body is None:
        raise Bad("本体がありません")
    signer, pub = key32(m, 2, "署名者"), key32(m, 3, "公開鍵")
    sig = field(m, 4, bytes, "署名")
    if hashlib.sha256(pub).digest() != signer:
        raise Bad("署名者と公開鍵が合いません")
    if len(sig) != 64 or not ed25519_ok(pub, tag + body.raw, sig):
        raise Bad("署名が正しくありません")
    return signer, body


def valid_account(s):
    b = s.encode()
    return 0 < len(b) <= MAX_ACCOUNT and all(ord(c) >= 32 and ord(c) != 127 for c in s)


def verify(data):
    top, end = decode(data)
    if end != len(data):
        raise Bad("書き出しの後ろに余分なデータがあります")
    signer, body = signed_record(top, EXPORT_TAG)
    c = body.value
    if not isinstance(c, dict):
        raise Bad("書き出しの本体の形が正しくありません")
    node = key32(c, 0, "ノード ID")
    if node != signer:
        raise Bad("書き出したノードと署名者が違います")
    lo, hi = field(c, 1, int, "最初のエポック"), field(c, 2, int, "最後のエポック")
    if lo > hi:
        raise Bad("エポックの範囲が正しくありません")
    out = {"node": node.hex(), "from_epoch": lo, "to_epoch": hi,
           "epoch_ms": c[3].value if 3 in c else 0, "created_ms": c[4].value if 4 in c else 0,
           "provided_cu": 0, "used_cu": 0, "account": None, "epochs": [], "signers": []}
    recs = c.get(5)
    if recs is None or not isinstance(recs.value, list):
        raise Bad("記録の配列がありません")
    last = None
    for r in recs.value:
        if not isinstance(r.value, dict) or 0 not in r.value or 1 not in r.value:
            raise Bad("スコア記録の形が正しくありません")
        agg = r.value[0]
        a = agg.value
        if not isinstance(a, dict) or not set(a) <= set(range(9)):
            raise Bad("スコア記録の本体の形が正しくありません")
        target, e = key32(a, 0, "対象"), field(a, 1, int, "エポック")
        metrics = field(a, 2, list, "指標")
        if len(metrics) != 4:
            raise Bad("指標の数が正しくありません")
        score, provided, used = field(a, 4, int, "スコア"), field(a, 5, int, "提供量"), field(a, 6, int, "利用量")
        if target != node:
            raise Bad("エポック %d の記録はほかのノードのものです" % e)
        if not lo <= e <= hi:
            raise Bad("エポック %d の記録は範囲の外です" % e)
        if last is not None and e <= last:
            raise Bad("エポック %d の記録の順序が正しくないか、重複しています" % e)
        last = e
        signers = []
        sigs = r.value[1].value
        if not isinstance(sigs, list):
            raise Bad("署名の配列がありません")
        for s in sigs:
            if not isinstance(s.value, dict):
                raise Bad("署名の形が正しくありません")
            pub, sig = key32(s.value, 0, "委員の公開鍵"), field(s.value, 1, bytes, "委員の署名")
            sid = hashlib.sha256(pub).digest()
            if sid == target or sid in signers or len(sig) != 64:
                continue
            if ed25519_ok(pub, SCORE_TAG + agg.raw, sig):
                signers.append(sid)
        if len(signers) < THRESHOLD:
            raise Bad("エポック %d の記録の委員の署名が %d 人分しかありません（%d 人以上が必要）" % (e, len(signers), THRESHOLD))
        for sid in signers:
            if sid.hex() not in out["signers"]:
                out["signers"].append(sid.hex())
        out["provided_cu"] += provided
        out["used_cu"] += used
        out["epochs"].append({"epoch": e, "score": score, "provided_cu": provided, "used_cu": used, "signatures": len(signers)})
    if 6 in c:
        csigner, cbody = signed_record(c[6], CLAIM_TAG)
        if csigner != node:
            raise Bad("受取先の申告がほかのノードの署名です")
        if not isinstance(cbody.value, dict):
            raise Bad("受取先の申告の形が正しくありません")
        acct = field(cbody.value, 0, str, "受取先の識別子")
        if not valid_account(acct):
            raise Bad("受取先の識別子が正しくありません")
        out["account"] = acct
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit("使い方: contrib_verify.py <書き出しのファイル>")
    try:
        with open(sys.argv[1], "rb") as f:
            out = verify(f.read())
    except (Bad, UnicodeDecodeError, OSError) as e:
        print("検証できません: %s" % e, file=sys.stderr)
        sys.exit(1)
    print(json.dumps(out, ensure_ascii=False, separators=(",", ":")))


if __name__ == "__main__":
    main()
