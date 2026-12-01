// コアへの経路。画面のコードはこの interface だけを使う。
//  - HttpTransport：Linux 版の `fumi ui`（POST /rpc と Server-Sent Events /events）
//  - WebViewTransport：Windows 版の fumi-ui.exe（WebView2 の postMessage。fumi-ui.exe が名前付きパイプへ中継する）

export type RpcEvent = { method: string; params: any };

export class RpcError extends Error {
  constructor(public code: number, message: string, public messageId: string) {
    super(message);
  }
}

export interface Transport {
  call(method: string, params?: object): Promise<any>;
  onEvent(cb: (e: RpcEvent) => void): void;
  /** ファイルを送る前に、コアが読めるパスにする（ブラウザはパスを渡せないので一時置き場へ送る） */
  stage(file: File): Promise<string>;
}

let nextId = 1;

function unwrap(v: any): any {
  if (v && v.error) {
    throw new RpcError(v.error.code, v.error.message, v.error.data?.message_id ?? `error-${v.error.code}`);
  }
  return v?.result;
}

export class HttpTransport implements Transport {
  private listeners: ((e: RpcEvent) => void)[] = [];
  private es: EventSource | null = null;

  constructor(private token: string) {
    this.connect();
  }

  private connect() {
    this.es = new EventSource(`/events?t=${encodeURIComponent(this.token)}`);
    this.es.onmessage = (m) => {
      try {
        const v = JSON.parse(m.data);
        for (const l of this.listeners) l({ method: v.method, params: v.params });
      } catch {
        /* 壊れた行は無視する */
      }
    };
  }

  async call(method: string, params: object = {}): Promise<any> {
    const r = await fetch("/rpc", {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Fumi-Token": this.token },
      body: JSON.stringify({ jsonrpc: "2.0", id: nextId++, method, params }),
    });
    if (!r.ok) throw new RpcError(9001, `HTTP ${r.status}`, "error-9001");
    return unwrap(await r.json());
  }

  onEvent(cb: (e: RpcEvent) => void) {
    this.listeners.push(cb);
  }

  async stage(file: File): Promise<string> {
    const r = await fetch(`/upload?t=${encodeURIComponent(this.token)}&name=${encodeURIComponent(file.name)}`, {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream" },
      body: file,
    });
    if (!r.ok) throw new RpcError(4002, `upload failed (${r.status})`, "error-4002");
    return (await r.json()).path;
  }
}

/** WebView2（window.chrome.webview）。ドロップされたファイルのパスは fumi-ui.exe が OS から取得して渡す（F-W-04） */
export class WebViewTransport implements Transport {
  private pending = new Map<number, (v: any) => void>();
  private listeners: ((e: RpcEvent) => void)[] = [];

  constructor(private wv: any) {
    wv.addEventListener("message", (m: any) => {
      const v = typeof m.data === "string" ? JSON.parse(m.data) : m.data;
      if (v.id !== undefined && this.pending.has(v.id)) {
        this.pending.get(v.id)!(v);
        this.pending.delete(v.id);
      } else if (v.method) {
        for (const l of this.listeners) l({ method: v.method, params: v.params });
      }
    });
  }

  call(method: string, params: object = {}): Promise<any> {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, (v) => {
        try {
          resolve(unwrap(v));
        } catch (e) {
          reject(e);
        }
      });
      this.wv.postMessage(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  }

  onEvent(cb: (e: RpcEvent) => void) {
    this.listeners.push(cb);
  }

  async stage(file: File): Promise<string> {
    // WebView2 のファイルには fumi-ui.exe が path を付ける
    const p = (file as any).path;
    if (!p) throw new RpcError(4002, "no path", "error-4002");
    return p;
  }
}

export function detectTransport(): Transport {
  const wv = (window as any).chrome?.webview;
  if (wv) return new WebViewTransport(wv);
  const t = new URLSearchParams(location.search).get("t") ?? sessionStorage.getItem("fumi.t") ?? "";
  if (t) {
    sessionStorage.setItem("fumi.t", t);
    // 印は URL から消す（履歴や画面の共有に残さない）
    history.replaceState(null, "", "/");
  }
  return new HttpTransport(t);
}
