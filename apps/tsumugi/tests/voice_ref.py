#!/usr/bin/env python3
"""音声認識（CHAT-07）の基準実装：numpy で書いた Whisper（Hugging Face の形式）。

Tsurugi の実装（src/ai/voice.tsr）と同じ手順（対数メルスペクトログラム・エンコーダ・デコーダ・貪欲法）で、
同じ文字起こしになることを確かめるのに使う。64 ビット浮動小数点で計算する。

使い方: python3 tests/voice_ref.py <Whisper のディレクトリ> <16 kHz・モノラルの WAV>
"""
import json, struct, sys, numpy as np, math
D = sys.argv[1]
def load(path):
    f = open(path, 'rb'); n = struct.unpack('<Q', f.read(8))[0]; h = json.loads(f.read(n)); base = 8 + n
    data = open(path, 'rb').read()
    W = {}
    for k, v in h.items():
        if k == '__metadata__': continue
        s, e = v['data_offsets']
        W[k] = np.frombuffer(data[base+s:base+e], dtype=np.float32).reshape(v['shape'])
    return W
W = load(D + '/model.safetensors')
cfg = json.load(open(D+'/config.json'))
def wav(path):
    b = open(path, 'rb').read()
    i = 12; pcm = None
    while i < len(b):
        cid = b[i:i+4]; sz = struct.unpack('<I', b[i+4:i+8])[0]
        if cid == b'data': pcm = np.frombuffer(b[i+8:i+8+sz], dtype='<i2').astype(np.float32) / 32768.0
        i += 8 + sz + (sz & 1)
    return pcm
def mel_filters():
    # slaney mel, 80 bins, 0..8000 Hz, n_fft 400 (librosa default norm="slaney")
    sr, n_fft, n_mels = 16000, 400, 80
    fft_freqs = np.linspace(0, sr/2, n_fft//2+1)
    def hz_to_mel(f):
        f = np.asarray(f, dtype=np.float64); m = f/ (200.0/3)
        lg = f >= 1000.0
        return np.where(lg, 15.0 + np.log(np.maximum(f,1e-10)/1000.0)/(np.log(6.4)/27.0), m)
    def mel_to_hz(m):
        m = np.asarray(m, dtype=np.float64); f = (200.0/3)*m
        return np.where(m >= 15.0, 1000.0*np.exp((np.log(6.4)/27.0)*(m-15.0)), f)
    mels = np.linspace(hz_to_mel(0.0), hz_to_mel(8000.0), n_mels+2)
    pts = mel_to_hz(mels)
    fd = np.diff(pts); ramps = pts[:, None] - fft_freqs[None, :]
    w = np.zeros((n_mels, n_fft//2+1))
    for i in range(n_mels):
        lower = -ramps[i]/fd[i]; upper = ramps[i+2]/fd[i+1]
        w[i] = np.maximum(0, np.minimum(lower, upper))
    enorm = 2.0/(pts[2:n_mels+2]-pts[:n_mels]); w *= enorm[:, None]
    return w
def features(x):
    x = x[:480000]; x = np.pad(x, (0, 480000-len(x)))
    win = (0.5 - 0.5*np.cos(2*np.pi*np.arange(400)/400)).astype(np.float64)
    xp = np.pad(x.astype(np.float64), (200, 200), mode='reflect')
    nfr = 1 + (len(xp)-400)//160
    fr = np.stack([xp[i*160:i*160+400]*win for i in range(nfr)])
    spec = np.abs(np.fft.rfft(fr, axis=1))**2
    mel = mel_filters() @ spec.T
    lg = np.log10(np.maximum(mel, 1e-10))[:, :-1]
    lg = np.maximum(lg, lg.max()-8.0)
    return ((lg+4.0)/4.0).astype(np.float32)
erf = np.vectorize(math.erf, otypes=[np.float64])
def gelu(x): return 0.5*x*(1+erf(x/np.sqrt(2)))
def ln(x, p): m = x.mean(-1, keepdims=True); v = ((x-m)**2).mean(-1, keepdims=True); return (x-m)/np.sqrt(v+1e-5)*W[p+'.weight']+W[p+'.bias']
def lin(x, p, bias=True): y = x @ W[p+'.weight'].T; return y + W[p+'.bias'] if bias else y
def attn(xq, xkv, p, causal, H):
    hd = xq.shape[1]//H
    q = lin(xq, p+'.q_proj')*(hd**-0.5); k = lin(xkv, p+'.k_proj', False); v = lin(xkv, p+'.v_proj')
    out = np.zeros_like(q)
    for h in range(H):
        s = q[:, h*hd:(h+1)*hd] @ k[:, h*hd:(h+1)*hd].T
        if causal: s = s + np.triu(np.full(s.shape, -np.inf), 1)
        s = np.exp(s - s.max(-1, keepdims=True)); s /= s.sum(-1, keepdims=True)
        out[:, h*hd:(h+1)*hd] = s @ v[:, h*hd:(h+1)*hd]
    return lin(out, p+'.out_proj')
def conv(x, p, stride):
    w = W[p+'.weight']; T = x.shape[1]; xp = np.pad(x, ((0,0),(1,1)))
    To = (T + 2 - 3)//stride + 1
    cols = np.stack([xp[:, t*stride:t*stride+3].reshape(-1) for t in range(To)])
    return (cols @ w.reshape(w.shape[0], -1).T + W[p+'.bias'])
def encode(mel):
    x = gelu(conv(mel.astype(np.float64), 'model.encoder.conv1', 1)).T
    x = gelu(conv(x, 'model.encoder.conv2', 2))
    x = x + W['model.encoder.embed_positions.weight']
    for l in range(cfg['encoder_layers']):
        p = f'model.encoder.layers.{l}'
        x = x + attn(ln(x, p+'.self_attn_layer_norm'), ln(x, p+'.self_attn_layer_norm'), p+'.self_attn', False, cfg['encoder_attention_heads'])
        x = x + lin(gelu(lin(ln(x, p+'.final_layer_norm'), p+'.fc1')), p+'.fc2')
    return ln(x, 'model.encoder.layer_norm')
def decode_logits(toks, enc):
    x = W['model.decoder.embed_tokens.weight'][toks] + W['model.decoder.embed_positions.weight'][:len(toks)]
    for l in range(cfg['decoder_layers']):
        p = f'model.decoder.layers.{l}'
        h = ln(x, p+'.self_attn_layer_norm'); x = x + attn(h, h, p+'.self_attn', True, cfg['decoder_attention_heads'])
        x = x + attn(ln(x, p+'.encoder_attn_layer_norm'), enc, p+'.encoder_attn', False, cfg['decoder_attention_heads'])
        x = x + lin(gelu(lin(ln(x, p+'.final_layer_norm'), p+'.fc1')), p+'.fc2')
    x = ln(x, 'model.decoder.layer_norm')
    return x[-1] @ W['model.decoder.embed_tokens.weight'].T
x = wav(sys.argv[2]); mel = features(x)
try:
    mf = np.array(json.load(open(D+'/preprocessor_config.json'))['mel_filters'])
    print('mel filter max diff', np.abs((mf.T if mf.shape[0] == 201 else mf) - mel_filters()).max())
except FileNotFoundError:
    pass
print('mel', mel.shape, mel[:3,:3], mel.mean())
enc = encode(mel); print('enc', enc.shape, enc[0,:4], enc.mean())
lg = decode_logits([50258], enc); sot = 50258; lang = sot + 1 + int(np.argmax(lg[sot+1:50358])); print('lang', lang)
toks = [50258, lang, 50359, 50363]; out = []
sup = set(cfg['suppress_tokens'])
for step in range(100):
    lg = decode_logits(toks, enc).copy()
    for s in sup: lg[s] = -np.inf
    if step == 0:
        for s in cfg['begin_suppress_tokens']: lg[s] = -np.inf
    t = int(np.argmax(lg))
    if t == 50257: break
    toks.append(t); out.append(t)
print('tokens', out)
tj = json.load(open(D+'/tokenizer.json'))
inv = {v:k for k,v in tj['model']['vocab'].items()}
bs = list(range(33,127))+list(range(161,173))+list(range(174,256)); cs = bs[:]; n=0
for b in range(256):
    if b not in bs: bs.append(b); cs.append(256+n); n+=1
dec = {chr(c):b for b,c in zip(bs,cs)}
print('text', bytes([dec[ch] for t in out for ch in inv.get(t,'')]).decode('utf-8','replace'))
