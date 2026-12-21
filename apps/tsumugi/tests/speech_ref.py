#!/usr/bin/env python3
"""音声合成（CHAT-07 の音声出力）の numpy による基準実装。

Hugging Face transformers の VitsModel（modeling_vits.py）の推論を、PyTorch の並び（チャンネル × 時刻）のまま
numpy（64 ビット浮動小数点）で書き直したもの。乱数は Tsumugi と同じ（種の SHA-256 → splitmix64 →
xoshiro256**、Box-Muller で 1 つの値に 2 つの乱数）なので、同じ文・同じ種なら Tsumugi と同じ音声になるはず。

使い方:
  python3 tests/speech_ref.py <VITS のディレクトリ> "<文>" [種] [--wav 出力.wav] [--compare tsumugi の出力.wav]
--compare では、各文字の長さ（フレーム数）が一致し、波形の差が小さいことを確かめる。
"""
import hashlib
import json
import math
import os
import struct
import sys

import numpy as np

M64 = (1 << 64) - 1


class Prng:
    def __init__(self, seed: bytes):
        h = hashlib.sha256(seed).digest()
        x = int.from_bytes(h[:8], "big")
        s = []
        for _ in range(4):
            x = (x + 0x9E3779B97F4A7C15) & M64
            z = x
            z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
            s.append(z ^ (z >> 31))
        self.s = s

    def next(self):
        s = self.s
        rotl = lambda x, k: ((x << k) | (x >> (64 - k))) & M64
        r = (rotl((s[1] * 5) & M64, 7) * 9) & M64
        t = (s[1] << 17) & M64
        s[2] ^= s[0]
        s[3] ^= s[1]
        s[1] ^= s[2]
        s[0] ^= s[3]
        s[2] ^= t
        s[3] = rotl(s[3], 45)
        return r

    def gauss(self):
        u1 = ((self.next() >> 11) + 1.0) / 9007199254740992.0
        u2 = (self.next() >> 11) / 9007199254740992.0
        return math.sqrt(-2.0 * math.log(u1)) * math.cos(2.0 * math.pi * u2)


def load_safetensors(path):
    with open(path, "rb") as f:
        n = struct.unpack("<Q", f.read(8))[0]
        head = json.loads(f.read(n))
        data = f.read()
    out = {}
    for k, v in head.items():
        if k == "__metadata__":
            continue
        a, b = v["data_offsets"]
        assert v["dtype"] == "F32", v["dtype"]
        out[k] = np.frombuffer(data[a:b], dtype="<f4").reshape(v["shape"]).astype(np.float64)
    return out


class W:
    def __init__(self, d):
        self.t = load_safetensors(os.path.join(d, "model.safetensors"))

    def w(self, name):
        if name + ".weight" in self.t:
            return self.t[name + ".weight"]
        if name + ".weight_g" in self.t:
            g, v = self.t[name + ".weight_g"], self.t[name + ".weight_v"]
        else:
            g, v = self.t[name + ".parametrizations.weight.original0"], self.t[name + ".parametrizations.weight.original1"]
        norm = np.sqrt((v.reshape(v.shape[0], -1) ** 2).sum(1)).reshape([-1] + [1] * (v.ndim - 1))
        return g * v / norm

    def b(self, name, n):
        return self.t.get(name + ".bias", np.zeros(n))


def conv1d(x, w, b, dil=1, pad_l=None, pad_r=None, groups=1):
    """x: (C, T)、w: (out, in/groups, K)"""
    co, cig, k = w.shape
    if pad_l is None:
        pad_l = pad_r = (k * dil - dil) // 2
    xp = np.pad(x, ((0, 0), (pad_l, pad_r)))
    t = xp.shape[1] - dil * (k - 1)
    if groups == 1:
        out = np.zeros((co, t))
        for j in range(k):
            out += w[:, :, j] @ xp[:, j * dil:j * dil + t]
    else:
        out = np.zeros((co, t))
        for j in range(k):
            out += w[:, 0, j][:, None] * xp[:, j * dil:j * dil + t]
    return out + b[:, None]


def conv_t(x, w, b, s, p):
    ci, co, k = w.shape
    t = x.shape[1]
    full = np.zeros((co, (t - 1) * s + k))
    for j in range(k):
        full[:, j:j + (t - 1) * s + 1:s] += w[:, :, j].T @ x
    n = (t - 1) * s + k - 2 * p
    return full[:, p:p + n] + b[:, None]


def ln_c(x, g, b, eps=1e-5):
    """チャンネルの方向（軸 0）の LayerNorm"""
    m = x.mean(0, keepdims=True)
    v = ((x - m) ** 2).mean(0, keepdims=True)
    return (x - m) / np.sqrt(v + eps) * g[:, None] + b[:, None]


def gelu(x):
    from math import erf
    return 0.5 * x * (1.0 + np.vectorize(erf)(x / math.sqrt(2.0)))


def leaky(x, s):
    return np.where(x < 0, x * s, x)


def softplus(x):
    return np.where(x > 20, x, np.log1p(np.exp(np.minimum(x, 20))))


def spline_inverse(x, uw, uh, ud, tail):
    """x: (T,)、uw・uh: (T, bins)、ud: (T, bins-1)"""
    out = x.copy()
    inside = (x >= -tail) & (x <= tail)
    nb = uw.shape[1]
    minw = minh = mind = 1e-3
    const = math.log(math.exp(1 - mind) - 1)
    for i in np.nonzero(inside)[0]:
        def knots(u, minb):
            e = np.exp(u - u.max())
            w = e / e.sum()
            w = minb + (1 - minb * nb) * w
            c = np.concatenate([[0.0], np.cumsum(w)])
            c = 2 * tail * c - tail
            c[0], c[-1] = -tail, tail
            return c
        cw, ch = knots(uw[i], minw), knots(uh[i], minh)
        d = mind + softplus(np.concatenate([[const], ud[i], [const]]))
        loc = ch.copy()
        loc[-1] += 1e-6
        bi = int((x[i] >= loc).sum()) - 1
        w = cw[bi + 1] - cw[bi]
        h = ch[bi + 1] - ch[bi]
        delta = h / w
        i1 = d[bi] + d[bi + 1] - 2 * delta
        i2 = x[i] - ch[bi]
        i3 = i2 * i1
        a = h * (delta - d[bi]) + i3
        bb = h * d[bi] - i3
        c = -delta * i2
        disc = max(bb * bb - 4 * a * c, 0.0)
        root = (2 * c) / (-bb - math.sqrt(disc))
        out[i] = root * w + cw[bi]
    return out


class Vits:
    def __init__(self, d):
        self.c = json.load(open(os.path.join(d, "config.json")))
        self.vocab = json.load(open(os.path.join(d, "vocab.json"), encoding="utf-8"))
        tc = os.path.join(d, "tokenizer_config.json")
        self.tc = json.load(open(tc)) if os.path.exists(tc) else {}
        self.w = W(d)

    def ids(self, text):
        keep = []
        for ch in text:
            if ch not in self.vocab:
                ch = ch.lower()
            if ch in self.vocab:
                keep.append(ch)
        s = "".join(keep).strip()
        out = []
        for ch in s:
            if self.tc.get("add_blank", True):
                out.append(0)
            out.append(self.vocab[ch])
        if self.tc.get("add_blank", True) and out:
            out.append(0)
        return out, s

    def encode(self, ids):
        c, w = self.c, self.w
        h = c["hidden_size"]
        heads = c["num_attention_heads"]
        hd = h // heads
        win = c["window_size"]
        x = w.t["text_encoder.embed_tokens.weight"][ids] * math.sqrt(h)  # (L, H)
        n = len(ids)
        for l in range(c["num_hidden_layers"]):
            p = "text_encoder.encoder.layers.%d." % l
            lin = lambda name, v: v @ w.t[p + name + ".weight"].T + w.t[p + name + ".bias"]
            q = lin("attention.q_proj", x) * hd ** -0.5
            k = lin("attention.k_proj", x)
            v = lin("attention.v_proj", x)
            rk = w.t[p + "attention.emb_rel_k"][0]
            rv = w.t[p + "attention.emb_rel_v"][0]
            out = np.zeros((n, h))
            for hh in range(heads):
                sl = slice(hh * hd, (hh + 1) * hd)
                sc = q[:, sl] @ k[:, sl].T
                for i in range(n):
                    for j in range(max(0, i - win), min(n, i + win + 1)):
                        sc[i, j] += q[i, sl] @ rk[j - i + win]
                sc = np.exp(sc - sc.max(1, keepdims=True))
                pr = sc / sc.sum(1, keepdims=True)
                o = pr @ v[:, sl]
                for i in range(n):
                    for j in range(max(0, i - win), min(n, i + win + 1)):
                        o[i] += pr[i, j] * rv[j - i + win]
                out[:, sl] = o
            a = lin("attention.out_proj", out)
            x = ln_c((x + a).T, w.t[p + "layer_norm.weight"], w.t[p + "layer_norm.bias"]).T
            kf = c["ffn_kernel_size"]
            pl, pr_ = (kf - 1) // 2, kf // 2
            f = conv1d(x.T, w.w(p + "feed_forward.conv_1"), w.b(p + "feed_forward.conv_1", c["ffn_dim"]), 1, pl, pr_)
            f = np.maximum(f, 0)
            f = conv1d(f, w.w(p + "feed_forward.conv_2"), w.b(p + "feed_forward.conv_2", h), 1, pl, pr_)
            x = ln_c(x.T + f, w.t[p + "final_layer_norm.weight"], w.t[p + "final_layer_norm.bias"]).T
        st = conv1d(x.T, w.w("text_encoder.project"), w.b("text_encoder.project", 2 * c["flow_size"]))
        fl = c["flow_size"]
        return x.T, st[:fl], st[fl:]  # (H, L)、(flow, L)、(flow, L)

    def dds(self, p, x, g=None):
        w = self.w
        if g is not None:
            x = x + g
        k = self.c["duration_predictor_kernel_size"]
        for i in range(self.c["depth_separable_num_layers"]):
            hdn = conv1d(x, w.w(p + ".convs_dilated.%d" % i), w.b(p + ".convs_dilated.%d" % i, x.shape[0]), k ** i, groups=x.shape[0])
            hdn = gelu(ln_c(hdn, w.t[p + ".norms_1.%d.weight" % i], w.t[p + ".norms_1.%d.bias" % i]))
            hdn = conv1d(hdn, w.w(p + ".convs_pointwise.%d" % i), w.b(p + ".convs_pointwise.%d" % i, x.shape[0]))
            hdn = gelu(ln_c(hdn, w.t[p + ".norms_2.%d.weight" % i], w.t[p + ".norms_2.%d.bias" % i]))
            x = x + hdn
        return x

    def durations(self, x, rng, noise):
        c, w = self.c, self.w
        h = c["hidden_size"]
        n = x.shape[1]
        if not c.get("use_stochastic_duration_prediction", True):
            pdp = "duration_predictor."
            f = c["duration_predictor_filter_channels"]
            y = np.maximum(conv1d(x, w.w(pdp + "conv_1"), w.b(pdp + "conv_1", f)), 0)
            y = ln_c(y, w.t[pdp + "norm_1.weight"], w.t[pdp + "norm_1.bias"], c["layer_norm_eps"])
            y = np.maximum(conv1d(y, w.w(pdp + "conv_2"), w.b(pdp + "conv_2", f)), 0)
            y = ln_c(y, w.t[pdp + "norm_2.weight"], w.t[pdp + "norm_2.bias"], c["layer_norm_eps"])
            return conv1d(y, w.w(pdp + "proj"), w.b(pdp + "proj", 1))[0]
        g = conv1d(x, w.w("duration_predictor.conv_pre"), w.b("duration_predictor.conv_pre", h))
        g = self.dds("duration_predictor.conv_dds", g)
        g = conv1d(g, w.w("duration_predictor.conv_proj"), w.b("duration_predictor.conv_proj", h))
        z = np.array([[rng.gauss() * noise for _ in range(n)] for _ in range(2)])
        bins = c["duration_predictor_flow_bins"]
        nf = c["duration_predictor_num_flows"]
        # flows = [affine, cf1..cfN]；逆向きは cfN..cf2、affine（cf1 は使わない）
        for fi in list(range(nf, 1, -1)) + [0]:
            z = z[::-1].copy()
            p = "duration_predictor.flows.%d" % fi
            if fi == 0:
                tr = w.t[p + ".translate"].reshape(2, 1)
                ls = w.t[p + ".log_scale"].reshape(2, 1)
                z = (z - tr) * np.exp(-ls)
            else:
                hdn = conv1d(z[:1], w.w(p + ".conv_pre"), w.b(p + ".conv_pre", h))
                hdn = self.dds(p + ".conv_dds", hdn, g)
                hdn = conv1d(hdn, w.w(p + ".conv_proj"), w.b(p + ".conv_proj", 3 * bins - 1))  # (29, T)
                hdn = hdn.T
                uw = hdn[:, :bins] / math.sqrt(h)
                uh = hdn[:, bins:2 * bins] / math.sqrt(h)
                ud = hdn[:, 2 * bins:]
                z[1] = spline_inverse(z[1], uw, uh, ud, c["duration_predictor_tail_bound"])
        return z[0]

    def wavenet(self, p, x, layers):
        h = self.c["hidden_size"]
        w = self.w
        out = np.zeros_like(x)
        for i in range(layers):
            a = conv1d(x, w.w(p + ".in_layers.%d" % i), w.b(p + ".in_layers.%d" % i, 2 * h), self.c["wavenet_dilation_rate"] ** i)
            acts = np.tanh(a[:h]) * (1 / (1 + np.exp(-a[h:])))
            rc = 2 * h if i < layers - 1 else h
            r = conv1d(acts, w.w(p + ".res_skip_layers.%d" % i), w.b(p + ".res_skip_layers.%d" % i, rc))
            if i < layers - 1:
                x = x + r[:h]
                out = out + r[h:]
            else:
                out = out + r
        return out

    def synth(self, text, seed):
        c, w = self.c, self.w
        ids, spoken = self.ids(text)
        rng = Prng(seed.encode())
        x, m, lv = self.encode(ids)
        logw = self.durations(x, rng, c["noise_scale_duration"])
        d = np.ceil(np.exp(logw) / c.get("speaking_rate", 1.0)).astype(int)
        frames = max(int(d.sum()), 1)
        fl = c["flow_size"]
        pm = np.zeros((fl, frames))
        pl = np.zeros((fl, frames))
        f = 0
        for i in range(len(ids)):
            for _ in range(d[i]):
                pm[:, f] = m[:, i]
                pl[:, f] = lv[:, i]
                f += 1
        noise = np.array([[rng.gauss() for _ in range(frames)] for _ in range(fl)])
        z = pm + noise * np.exp(pl) * c["noise_scale"]
        half = fl // 2
        for k in reversed(range(c["prior_encoder_num_flows"])):
            z = z[::-1].copy()
            p = "flow.flows.%d" % k
            hdn = conv1d(z[:half], w.w(p + ".conv_pre"), w.b(p + ".conv_pre", c["hidden_size"]))
            hdn = self.wavenet(p + ".wavenet", hdn, c["prior_encoder_num_wavenet_layers"])
            mean = conv1d(hdn, w.w(p + ".conv_post"), w.b(p + ".conv_post", half))
            z[half:] = z[half:] - mean
        y = conv1d(z, w.w("decoder.conv_pre"), w.b("decoder.conv_pre", c["upsample_initial_channel"]))
        nk = len(c["resblock_kernel_sizes"])
        for i, (r, k) in enumerate(zip(c["upsample_rates"], c["upsample_kernel_sizes"])):
            y = leaky(y, c["leaky_relu_slope"])
            y = conv_t(y, w.w("decoder.upsampler.%d" % i), w.b("decoder.upsampler.%d" % i, y.shape[0] // 2), r, (k - r) // 2)
            acc = 0
            for j, (rk, dils) in enumerate(zip(c["resblock_kernel_sizes"], c["resblock_dilation_sizes"])):
                p = "decoder.resblocks.%d" % (i * nk + j)
                xr = y
                for q, dl in enumerate(dils):
                    t = conv1d(leaky(xr, c["leaky_relu_slope"]), w.w(p + ".convs1.%d" % q), w.b(p + ".convs1.%d" % q, y.shape[0]), dl)
                    t = conv1d(leaky(t, c["leaky_relu_slope"]), w.w(p + ".convs2.%d" % q), w.b(p + ".convs2.%d" % q, y.shape[0]), 1)
                    xr = xr + t
                acc = acc + xr
            y = acc / nk
        y = conv1d(leaky(y, 0.01), w.w("decoder.conv_post"), w.b("decoder.conv_post", 1))
        return np.tanh(y[0]), d, spoken


def read_wav16(path):
    b = open(path, "rb").read()
    assert b[:4] == b"RIFF" and b[8:12] == b"WAVE"
    i = 12
    while i + 8 <= len(b):
        tag, n = b[i:i + 4], struct.unpack("<I", b[i + 4:i + 8])[0]
        if tag == b"data":
            return np.frombuffer(b[i + 8:i + 8 + n], dtype="<i2").astype(np.float64) / 32767.0
        i += 8 + n + (n & 1)
    raise ValueError("no data")


def write_wav16(path, x, rate):
    s = np.clip(np.floor(x * 32767.0 + 0.5), -32768, 32767).astype("<i2").tobytes()
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", 36 + len(s)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(s)) + s)


def main():
    args = sys.argv[1:]
    opt = {}
    for k in ("--wav", "--compare"):
        if k in args:
            i = args.index(k)
            opt[k] = args[i + 1]
            del args[i:i + 2]
    d, text = args[0], args[1]
    seed = args[2] if len(args) > 2 else "tsumugi"
    m = Vits(d)
    wav, durs, spoken = m.synth(text, seed)
    print("spoken:", spoken)
    print("frames:", int(durs.sum()), "samples:", len(wav))
    print("durations:", " ".join(str(int(x)) for x in durs))
    if "--wav" in opt:
        write_wav16(opt["--wav"], wav, m.c["sampling_rate"])
    if "--compare" in opt:
        got = read_wav16(opt["--compare"])
        ref = np.clip(np.floor(wav * 32767.0 + 0.5), -32768, 32767) / 32767.0
        if len(got) != len(ref):
            print("FAIL length %d != %d" % (len(got), len(ref)))
            sys.exit(1)
        err = np.abs(got - ref)
        snr = 10 * math.log10((ref ** 2).sum() / max(((got - ref) ** 2).sum(), 1e-30))
        print("max abs diff %.6f, mean %.7f, SNR %.1f dB" % (err.max(), err.mean(), snr))
        if snr < 40:
            print("FAIL")
            sys.exit(1)
        print("ok")


if __name__ == "__main__":
    main()
