#!/usr/bin/env python3
"""ローカル小型モデル（Qwen3 系）の照合試験。

1. 小さな Qwen3-MoE（密な層・MoE の層・別の出力行列を含む乱数の重み）を作って取り込み、
   各段の上位 5 個のロジットを numpy の基準実装（同じ 4 ビット量子化・同じ所で bf16 に丸める）と比べる
2. トークン化を Hugging Face の tokenizers と比べる（tokenizers があるとき）
3. 2 台のノードで、つながっているノードからモデルを取り寄せる（信頼していない署名者は断り、モデル ID の指定で受け入れる）。
   3 台で分散推論：2 台が層を自分から分け合って引き受け、埋め込み・出力側だけを持つ 1 台が経路を組んで続きを作る
4. 実際のモデル（TSUMUGI_QWEN_DIR。例：Qwen3-0.6B）があれば、取り込んで貪欲法の生成を基準実装と比べる

必要なもの：numpy（1）、tokenizers（2・3）。無ければその部分を飛ばす。
"""
import json, os, queue, re, shutil, struct, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
TSUMUGI = os.environ.get("TSUMUGI_BIN", os.path.join(HERE, "..", "target", "release", "tsumugi"))

try:
    import numpy as np
except ImportError:
    print("SKIP numpy がありません")
    sys.exit(0)
try:
    from tokenizers import Tokenizer
except ImportError:
    Tokenizer = None

# ---------------- 基準実装 ----------------

def bf16(x):
    b = np.asarray(x, dtype=np.float32).view(np.uint32)
    return ((b + 0x7FFF + ((b >> 16) & 1)) & 0xFFFF0000).view(np.float32)

def q4(w):
    """q4g32：32 個ごとに bf16 の尺度と -8..7 の整数"""
    g = w.reshape(-1, 32)
    s = bf16(np.abs(g).max(axis=1, keepdims=True) / 7)
    qi = np.clip(np.round(np.where(s == 0, 0, g / np.where(s == 0, 1, s))), -8, 7)
    return (qi * s).reshape(w.shape).astype(np.float32)

def load_safetensors(path):
    out = {}
    with open(path, "rb") as f:
        n = struct.unpack("<Q", f.read(8))[0]
        hdr = json.loads(f.read(n))
        base = 8 + n
        for k, v in hdr.items():
            if k == "__metadata__":
                continue
            a, b = v["data_offsets"]
            f.seek(base + a)
            raw = f.read(b - a)
            if v["dtype"] == "BF16":
                x = (np.frombuffer(raw, dtype=np.uint16).astype(np.uint32) << 16).view(np.float32)
            elif v["dtype"] == "F16":
                x = np.frombuffer(raw, dtype=np.float16).astype(np.float32)
            else:
                x = np.frombuffer(raw, dtype=np.float32)
            out[k] = x.reshape(v["shape"])
    return out

def mv(w, x): return bf16(w @ x)
def rms(x, w, eps): return bf16(x / np.sqrt(np.mean(x * x, axis=-1, keepdims=True) + eps) * w)
def silu(x): return np.where(x < -80, 0, x / (1 + np.exp(-np.maximum(x, -80))))

def rope(x, pos, theta):
    hd = x.shape[-1]
    ang = pos * (1.0 / (theta ** (np.arange(0, hd, 2, dtype=np.float64) / hd)))
    cos = np.concatenate([np.cos(ang), np.cos(ang)]).astype(np.float32)
    sin = np.concatenate([np.sin(ang), np.sin(ang)]).astype(np.float32)
    rot = np.concatenate([-x[..., hd // 2:], x[..., :hd // 2]], axis=-1)
    return bf16(x * cos + rot * sin)

class Ref:
    """HF の Qwen3 / Qwen3-MoE と同じ計算（重みは q4g32、途中の値はエンジンと同じ所で bf16 に丸める）"""
    def __init__(self, d):
        self.c = json.load(open(os.path.join(d, "config.json")))
        self.w = {k: (q4(v) if v.ndim == 2 else v) for k, v in load_safetensors(os.path.join(d, "model.safetensors")).items()}
        self.cache = [([], []) for _ in range(self.c["num_hidden_layers"])]

    def ffn(self, p, x):
        w, c = self.w, self.c
        def sw(q): return mv(w[q + "down_proj.weight"], bf16(silu(mv(w[q + "gate_proj.weight"], x)) * mv(w[q + "up_proj.weight"], x)))
        if p + "mlp.gate.weight" not in w:
            return sw(p + "mlp.")
        lg = mv(w[p + "mlp.gate.weight"], x)
        prob = np.exp(lg - lg.max()); prob /= prob.sum()
        top = np.argsort(-lg, kind="stable")[:c["num_experts_per_tok"]]
        wt = prob[top]
        if c.get("norm_topk_prob"):
            wt = wt / wt.sum()
        out = np.zeros_like(x)
        for e, g in zip(top, wt):
            out += g * sw(p + "mlp.experts.%d." % e)
        return out

    def step(self, tok, pos):
        c, w = self.c, self.w
        eps = c["rms_norm_eps"]; H = c["num_attention_heads"]; KV = c["num_key_value_heads"]
        hd = c.get("head_dim") or c["hidden_size"] // H
        x = bf16(w["model.embed_tokens.weight"][tok].copy())
        for l in range(c["num_hidden_layers"]):
            p = "model.layers.%d." % l
            h = rms(x, w[p + "input_layernorm.weight"], eps)
            q = mv(w[p + "self_attn.q_proj.weight"], h).reshape(H, hd)
            k = mv(w[p + "self_attn.k_proj.weight"], h).reshape(KV, hd)
            v = mv(w[p + "self_attn.v_proj.weight"], h).reshape(KV, hd)
            q = rope(rms(q, w[p + "self_attn.q_norm.weight"], eps), pos, c["rope_theta"])
            k = rope(rms(k, w[p + "self_attn.k_norm.weight"], eps), pos, c["rope_theta"])
            ks, vs = self.cache[l]
            ks.append(k); vs.append(v)
            K = np.stack(ks); V = np.stack(vs)
            att = np.zeros((H, hd), dtype=np.float32)
            g = H // KV
            for i in range(H):
                s = K[:, i // g, :] @ q[i] / np.sqrt(hd)
                s = np.exp(s - s.max()); s /= s.sum()
                att[i] = s @ V[:, i // g, :]
            x = bf16(x + mv(w[p + "self_attn.o_proj.weight"], bf16(att.reshape(-1))))
            x = bf16(x + self.ffn(p, rms(x, w[p + "post_attention_layernorm.weight"], eps)))
        x = rms(x, w["model.norm.weight"], eps)
        return mv(w.get("lm_head.weight", w["model.embed_tokens.weight"]), x)

    def run(self, ids, n):
        """各段の上位 5 個（番号, 値）と生成したトークン"""
        for i, t in enumerate(ids):
            lg = self.step(t, i)
        steps, out = [], []
        for i in range(n):
            o = np.argsort(-lg, kind="stable")[:5]
            steps.append([(int(j), float(lg[j])) for j in o])
            out.append(int(o[0]))
            if i + 1 < n:
                lg = self.step(int(o[0]), len(ids) + i)
        return steps, out

# ---------------- 試験用のモデル ----------------

def write_safetensors(path, tensors):
    hdr, blobs, off = {}, [], 0
    for k, v in tensors.items():
        b = v.astype(np.float32).view(np.uint32)
        raw = ((b + 0x7FFF + ((b >> 16) & 1)) >> 16).astype(np.uint16).tobytes()
        hdr[k] = {"dtype": "BF16", "shape": list(v.shape), "data_offsets": [off, off + len(raw)]}
        off += len(raw)
        blobs.append(raw)
    h = json.dumps(hdr).encode()
    h += b" " * ((8 - len(h) % 8) % 8)
    with open(path, "wb") as f:
        f.write(struct.pack("<Q", len(h)))
        f.write(h)
        for raw in blobs:
            f.write(raw)

def make_moe(d, tokenizer_json, vocab):
    """3 層（0・2 は MoE、1 は密な層）、専門家 8・上位 2、出力行列は埋め込みと別"""
    rng = np.random.default_rng(7)
    Hd, H, KV, hd, L, E, K, EF, F = 64, 4, 2, 32, 3, 8, 2, 32, 64
    cfg = dict(model_type="qwen3_moe", vocab_size=vocab, hidden_size=Hd, num_attention_heads=H, num_key_value_heads=KV, head_dim=hd,
               num_hidden_layers=L, intermediate_size=F, moe_intermediate_size=EF, num_experts=E, num_experts_per_tok=K,
               decoder_sparse_step=1, mlp_only_layers=[1], norm_topk_prob=True, rms_norm_eps=1e-6, rope_theta=1000000.0,
               rope_scaling=None, tie_word_embeddings=False, max_position_embeddings=4096, hidden_act="silu")
    json.dump(cfg, open(os.path.join(d, "config.json"), "w"))
    shutil.copy(tokenizer_json, os.path.join(d, "tokenizer.json"))
    def r(*s, sc=0.12): return (rng.standard_normal(s) * sc).astype(np.float32)
    t = {"model.embed_tokens.weight": r(vocab, Hd, sc=1.0), "lm_head.weight": r(vocab, Hd, sc=0.5), "model.norm.weight": 1 + r(Hd, sc=0.1)}
    for l in range(L):
        p = "model.layers.%d." % l
        t[p + "input_layernorm.weight"] = 1 + r(Hd, sc=0.1)
        t[p + "post_attention_layernorm.weight"] = 1 + r(Hd, sc=0.1)
        t[p + "self_attn.q_proj.weight"] = r(H * hd, Hd)
        t[p + "self_attn.k_proj.weight"] = r(KV * hd, Hd)
        t[p + "self_attn.v_proj.weight"] = r(KV * hd, Hd)
        t[p + "self_attn.o_proj.weight"] = r(Hd, H * hd)
        t[p + "self_attn.q_norm.weight"] = 1 + r(hd, sc=0.1)
        t[p + "self_attn.k_norm.weight"] = 1 + r(hd, sc=0.1)
        if l == 1:
            t[p + "mlp.gate_proj.weight"] = r(F, Hd); t[p + "mlp.up_proj.weight"] = r(F, Hd); t[p + "mlp.down_proj.weight"] = r(Hd, F)
        else:
            t[p + "mlp.gate.weight"] = r(E, Hd, sc=1.0)
            for e in range(E):
                q = p + "mlp.experts.%d." % e
                t[q + "gate_proj.weight"] = r(EF, Hd); t[q + "up_proj.weight"] = r(EF, Hd); t[q + "down_proj.weight"] = r(Hd, EF)
    write_safetensors(os.path.join(d, "model.safetensors"), t)

# ---------------- Tsumugi ----------------

def tsumugi(*args, stdin=None, env=None):
    e = dict(os.environ)
    e.update(env or {})
    p = subprocess.run([TSUMUGI] + list(args), input=stdin, capture_output=True, env=e, timeout=1800)
    if p.returncode != 0:
        raise RuntimeError("tsumugi %s: %s" % (" ".join(args), p.stderr.decode(errors="replace")))
    return p.stdout.decode(errors="replace"), p.stderr.decode(errors="replace")

def new_home(tmp, name):
    h = os.path.join(tmp, name)
    tsumugi("init", "--home", h)
    return h

def traced(home, prompt, n):
    _, err = tsumugi("model", "generate", prompt, "--max", str(n), "--home", home, env={"TSUMUGI_TRACE": "1"})
    steps = []
    for line in err.splitlines():
        if line.startswith("[trace]"):
            steps.append([(int(a), float(b)) for a, b in (x.split(":") for x in line.split()[1:])])
    return steps

class Node:
    """tsumugi run を動かし、標準入力に命令を送って出力の行を待つ"""
    def __init__(self, home, args, env=None):
        e = dict(os.environ)
        e.update(env or {})
        self.p = subprocess.Popen([TSUMUGI, "run", "--home", home] + args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=e)
        self.q = queue.Queue()
        self.lines = []
        threading.Thread(target=self._read, daemon=True).start()
    def _read(self):
        for l in self.p.stdout:
            self.q.put(l.decode(errors="replace").rstrip("\n"))
    def send(self, line):
        self.p.stdin.write((line + "\n").encode()); self.p.stdin.flush()
    def expect(self, pat, timeout=60):
        end = time.time() + timeout
        while time.time() < end:
            try:
                l = self.q.get(timeout=0.5)
            except queue.Empty:
                continue
            self.lines.append(l)
            m = re.search(pat, l)
            if m:
                return m
        raise RuntimeError("待っていた行が出ません: %s\n%s" % (pat, "\n".join(self.lines[-20:])))
    def close(self):
        if self.p.poll() is not None:
            return
        try:
            self.send("/quit")
            self.p.wait(timeout=10)
        except Exception:
            self.p.kill()

def distribution(tmp, model_dir):
    a, b = os.path.join(tmp, "node-a"), os.path.join(tmp, "node-b")
    for h in (a, b):
        tsumugi("init", "--home", h, "--consent")
    out, _ = tsumugi("model", "import", model_dir, "--license", "MIT", "--home", a)
    model_id = re.search(r"model=([0-9a-f]{64})", out).group(1)
    na = Node(a, ["--port", "0", "--model", "none"])
    try:
        m = na.expect(r"\[ready\] id=([0-9a-f]+) port=(\d+)")
        aid, port = m.group(1), m.group(2)
        nb = Node(b, ["--port", "0", "--peer", "127.0.0.1:" + port])
        try:
            nb.expect(r"\[ready\]")
            nb.expect(r"\[conn\] " + aid)
            nb.send("/model fetch " + aid[:8])
            nb.expect(r"\[err\] .*untrusted-model-signer")
            nb.send("/model fetch %s %s" % (aid[:8], model_id))
            nb.expect(r"\[ok\] .*取り寄せました", 120)
            nb.send("/status")
            nb.expect(r"\[status\] .*model=tiny-moe 1")
            # テンソル並列：B が A（同じ機械＝LAN 内）と 1 層の行列を分けて計算する。結果は 1 台のときと同じ
            want, _ = tsumugi("model", "generate", "分散して計算", "--max", "6", "--home", a)
            want = want[:-1].replace("\n", "\\n") if want.endswith("\n") else want
            nb.send("/model tp on")
            nb.expect(r"\[ok\] テンソル並列: 2 台")
            nb.send("/status")
            nb.expect(r"\[status\] .* tp=2")
            nb.send("/model gen 6 分散して計算")
            got = nb.expect(r"\[gen\] (.*)", 120).group(1)
            if got != want:
                raise RuntimeError("テンソル並列の生成が 1 台のときと違います: %r / %r" % (got, want))
            print("PASS テンソル並列（2 台）の生成が 1 台のときと同じ")
            # 組んだノードが止まると、自分だけで計算し直す（結果は同じ）
            na.close()
            nb.send("/model gen 6 分散して計算")
            got = nb.expect(r"\[gen\] (.*)", 120).group(1)
            if not any("[ai] テンソル並列で組んだノードが答えない" in l for l in nb.lines):
                nb.expect(r"\[ai\] テンソル並列で組んだノードが答えない", 30)
            if got != want:
                raise RuntimeError("切り替え後の生成が違います: %r / %r" % (got, want))
            nb.send("/status")
            nb.expect(r"\[status\] .* tp=1")
            print("PASS テンソル並列の相手が止まったら自分だけで計算し直す")
        finally:
            nb.close()
    finally:
        na.close()
    ga, _ = tsumugi("model", "generate", "分散", "--max", "4", "--home", a)
    gb, _ = tsumugi("model", "generate", "分散", "--max", "4", "--home", b)
    return ga == gb

def distributed(tmp, model_dir):
    """分散推論：A と B が層を 2 つずつまで自分から引き受け（全 3 層を分け合う）、埋め込み・出力側だけを持つ C が
    2 台を経路にして続きを作る。結果は 1 台で全部を計算したときと同じ。計算した A・B は C の受領証を受け取る"""
    a, b, c = (os.path.join(tmp, "dist-" + x) for x in "abc")
    for h in (a, b, c):
        tsumugi("init", "--home", h, "--consent")
    out, _ = tsumugi("model", "import", model_dir, "--license", "MIT", "--home", a)
    model_id = re.search(r"model=([0-9a-f]{64})", out).group(1)
    want, _ = tsumugi("model", "generate", "分散推論で続きを", "--max", "6", "--home", a)
    want = want[:-1].replace("\n", "\\n") if want.endswith("\n") else want
    env = {"TSUMUGI_STAGE_LAYERS": "2"}
    na = Node(a, ["--port", "0", "--model", "none"], env)
    nodes = [na]
    try:
        m = na.expect(r"\[ready\] id=([0-9a-f]+) port=(\d+)")
        aid, port = m.group(1), m.group(2)
        ra = na.expect(r"\[ai\] 分散推論の層 (\d+)〜(\d+) を引き受けます", 60)
        nb = Node(b, ["--port", "0", "--peer", "127.0.0.1:" + port, "--model", "none"], env)
        nodes.append(nb)
        nb.expect(r"\[conn\] " + aid)
        nb.send("/model fetch %s %s" % (aid[:8], model_id))
        nb.expect(r"\[ok\] .*取り寄せました", 120)
        rb = nb.expect(r"\[ai\] 分散推論の層 (\d+)〜(\d+) を引き受けます", 60)
        cover = set(range(int(ra.group(1)), int(ra.group(2)))) | set(range(int(rb.group(1)), int(rb.group(2))))
        if cover != {0, 1, 2}:
            raise RuntimeError("A（%s〜%s）と B（%s〜%s）で全 3 層を覆っていません" % (ra.group(1), ra.group(2), rb.group(1), rb.group(2)))
        print("PASS A は層 %s〜%s、B は層 %s〜%s を自分から引き受けた（保持の少ない層を選ぶ）" % (ra.group(1), ra.group(2), rb.group(1), rb.group(2)))
        nc = Node(c, ["--port", "0", "--peer", "127.0.0.1:" + port, "--model", "none"], {"TSUMUGI_STAGE": "0"})
        nodes.append(nc)
        nc.expect(r"\[conn\] " + aid)
        nc.send("/model fetch %s %s ends" % (aid[:8], model_id))
        nc.expect(r"\[ok\] .*埋め込み・出力側", 120)
        nc.send("/model dist 6 分散推論で続きを")
        route = nc.expect(r"\[dist\] 経路: (.*)", 120).group(1)
        got = nc.expect(r"\[(?:gen|err)\] (.*)", 300).group(0)
        if got != "[gen] " + want:
            raise RuntimeError("分散推論の生成が 1 台のときと違います: %r / %r" % (got, "[gen] " + want))
        done = nc.expect(r"\[dist\] (\d+) 台に計算してもらいました.*受領証 (\d+) 件", 60)
        if int(done.group(1)) != 2 or int(done.group(2)) != 2:
            raise RuntimeError("計算した台数・受領証が違います: " + done.group(0))
        print("PASS 埋め込み・出力側だけを持つノードが、2 台の経路（%s）で 1 台のときと同じ続きを作った（受領証 2 件）" % route)
        for n in (na, nb):
            n.send("/model stage")
            t = int(n.expect(r"計算したトークン (\d+)", 30).group(1))
            if t == 0:
                raise RuntimeError("層を引き受けたノードが計算していません")
        print("PASS 層を引き受けた 2 台がそれぞれ計算した")
        return True
    finally:
        for n in nodes:
            n.close()

CASES = [
    "Hello, world!", "The quick brown fox jumps over the lazy dog.", "日本の首都は東京です。今日はいい天気ですね！",
    "def fibonacci(n):\n    if n < 2:\n        return n\n    return fibonacci(n-1) + fibonacci(n-2)",
    "I'm sure they've done it; we'll see what's what. DON'T STOP", "   leading spaces and   multiple   spaces   ",
    "tabs\tand\nnewlines\r\n\r\nmixed  \n  end", "<|im_start|>user\nこんにちは<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
    "Numbers 1234567 and 3.14159 and ١٢٣ and ①②", "emoji 😀🎉👍🏽 and symbols ©®™ → ← ∀∃",
    "Ελληνικά, русский текст, العربية, עברית, हिन्दी, 한국어", 'CALL memo.add(title="買い物", body="牛乳\n卵")',
    "x=1;y=2;z=x**y//3 if x!=y else None  # comment", "https://example.com/path?q=a&b=c#frag",
    "ﾃｽﾄ ｶﾀｶﾅ and fullwidth ＡＢＣ１２３", "a\n\n\n\nb    \n\t\t c",
]

def esc(s): return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t").replace("\r", "\\r")

def main():
    real = os.environ.get("TSUMUGI_QWEN_DIR", "")
    tok_json = os.path.join(real, "tokenizer.json") if real else os.environ.get("TSUMUGI_TOKENIZER_JSON", "")
    if not tok_json or not os.path.exists(tok_json):
        print("SKIP tokenizer.json がありません（TSUMUGI_QWEN_DIR か TSUMUGI_TOKENIZER_JSON）")
        return 0
    vocab = json.load(open(os.path.join(real, "config.json")))["vocab_size"] if real else 151936
    fails = 0
    with tempfile.TemporaryDirectory() as tmp:
        # 1. 小さな Qwen3-MoE
        md = os.path.join(tmp, "tiny-moe")
        os.makedirs(md)
        make_moe(md, tok_json, vocab)
        h = new_home(tmp, "moe-home")
        out, _ = tsumugi("model", "import", md, "--license", "MIT", "--home", h)
        print(out.strip().splitlines()[-1])
        prompt = "Hello MoE world, 日本語も"
        ids = [int(x) for x in tsumugi("model", "tokenize", "--home", h, stdin=esc(prompt).encode())[0].split()]
        # 入力の最後の位置の上位 5 個を比べる（生成を続けると、ほぼ同点で分かれたあとの比較になるため）
        got = traced(h, prompt, 1)
        want, _ = Ref(md).run(ids, 1)
        ok = len(got) == 1
        if ok:
            g, w = got[0], want[0]
            common = {j for j, _ in g} & {j for j, _ in w}
            top_ok = g[0][0] == w[0][0] or w[0][1] - w[1][1] < 0.25
            err = max(abs(dict(g)[j] - v) for j, v in w if j in common)
            ok = len(common) >= 4 and top_ok and err < 0.5
            print("上位 5 個の一致 %d/5、値の差の最大 %.3f" % (len(common), err))
        print(("PASS" if ok else "FAIL") + " Qwen3-MoE（乱数の重み）を基準実装と照合")
        fails += 0 if ok else 1

        # 2. トークン化
        if Tokenizer is not None:
            ht = Tokenizer.from_file(tok_json)
            mine = tsumugi("model", "tokenize", "--home", h, stdin="\n".join(esc(c) for c in CASES).encode())[0].splitlines()
            bad = [c for c, m in zip(CASES, mine) if m.split() != [str(x) for x in ht.encode(c, add_special_tokens=False).ids]]
            ok = len(mine) == len(CASES) and not bad
            print(("PASS" if ok else "FAIL") + " トークン化を tokenizers と照合（%d 件）" % len(CASES) + ("" if ok else " 不一致: %r" % bad[:3]))
            fails += 0 if ok else 1
        else:
            print("SKIP tokenizers がありません")

        # 3. 配布
        try:
            ok = distribution(tmp, md)
        except RuntimeError as e:
            print(e)
            ok = False
        print(("PASS" if ok else "FAIL") + " つながっているノードからモデルを取り寄せる（署名・モデル ID・チャンクのハッシュを確かめる）")
        fails += 0 if ok else 1
        try:
            ok = distributed(tmp, md)
        except RuntimeError as e:
            print(e)
            ok = False
        print(("PASS" if ok else "FAIL") + " 分散推論：ノードが層を自分から引き受け、要求元は埋め込み・出力側だけで続きを作る")
        fails += 0 if ok else 1

        # 4. 実際のモデル
        if real and Tokenizer is not None:
            h = new_home(tmp, "real-home")
            out, _ = tsumugi("model", "import", real, "--license", os.environ.get("TSUMUGI_QWEN_LICENSE", "Apache-2.0"), "--home", h)
            print(out.strip().splitlines()[-1])
            ht = Tokenizer.from_file(tok_json)
            ref = Ref(real)
            for p in ["The capital of France is", "def fibonacci(n):"]:
                ref.cache = [([], []) for _ in range(ref.c["num_hidden_layers"])]
                _, want = ref.run(ht.encode(p).ids, 8)
                got, _ = tsumugi("model", "generate", p, "--max", "8", "--home", h)
                got = got[:-1] if got.endswith("\n") else got
                ok = got == p + ht.decode(want)
                print(("PASS" if ok else "FAIL") + " %r → %r（基準 %r）" % (p, got[len(p):], ht.decode(want)))
                fails += 0 if ok else 1
            # テンソル並列（2 台）でも同じ続きになる（2 台目は同じモデルを置いたノード）
            h2 = new_home(tmp, "real-home-2")
            shutil.rmtree(os.path.join(h2, "models"), ignore_errors=True)
            shutil.copytree(os.path.join(h, "models"), os.path.join(h2, "models"))
            tsumugi("init", "--home", h, "--consent")
            tsumugi("init", "--home", h2, "--consent")
            p = "The capital of France is"
            ref.cache = [([], []) for _ in range(ref.c["num_hidden_layers"])]
            _, want = ref.run(ht.encode(p).ids, 8)
            na = Node(h2, ["--port", "0", "--model", "none"])
            try:
                m = na.expect(r"\[ready\] id=([0-9a-f]+) port=(\d+)")
                nb = Node(h, ["--port", "0", "--peer", "127.0.0.1:" + m.group(2)])
                try:
                    nb.expect(r"\[conn\] " + m.group(1), 60)
                    nb.send("/model tp on")
                    nb.expect(r"\[ok\] テンソル並列: 2 台", 60)
                    nb.send("/model gen 8 " + p)
                    got = nb.expect(r"\[gen\] (.*)", 600).group(1)
                    ok = got == (p + ht.decode(want)).replace("\n", "\\n")
                except RuntimeError as e:
                    print(e)
                    ok = False
                finally:
                    nb.close()
            finally:
                na.close()
            print(("PASS" if ok else "FAIL") + " テンソル並列（2 台）で %r → 基準と同じ続き" % p)
            fails += 0 if ok else 1
        else:
            print("SKIP 実際のモデル（TSUMUGI_QWEN_DIR）がありません")
    return 1 if fails else 0

if __name__ == "__main__":
    sys.exit(main())
