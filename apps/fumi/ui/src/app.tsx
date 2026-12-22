// Fumi の画面。状態はコアが持ち、画面は JSON-RPC（13.2）で読み書きし、イベント（13.3）で更新する。
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import { RpcError, type Transport } from "./transport";
import { errorText, setLang, t } from "./i18n";
import jsQR from "jsqr";

/** 画像（ファイル・貼付け・カメラの1コマ）から QR を読む（F-U-01 の招待の読取り） */
async function readQr(src: Blob | HTMLVideoElement): Promise<string | null> {
  let w: number, h: number, draw: (c: CanvasRenderingContext2D) => void;
  if (src instanceof Blob) {
    const bmp = await createImageBitmap(src);
    w = bmp.width; h = bmp.height; draw = (c) => c.drawImage(bmp, 0, 0);
  } else {
    w = src.videoWidth; h = src.videoHeight; draw = (c) => c.drawImage(src, 0, 0);
  }
  if (!w || !h) return null;
  const canvas = document.createElement("canvas");
  canvas.width = w; canvas.height = h;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  draw(ctx);
  const r = jsQR(ctx.getImageData(0, 0, w, h).data, w, h);
  return r ? r.data : null;
}

type Contact = { id_key: string; name: string; short: string; verified: boolean; blocked: boolean; connection: string; kind: string; conv: string };
type FileInfo = { file_id: string; name: string; size: number; state: string; chunks: number; received_chunks: number; thumb_jpeg: string | null; executable: boolean };
type Msg = { msg_id: string; conv: string; sender: string; sender_name: string; mine: boolean; type: string; text: string | null; reply_to: string | null; status: string; sent_at: number; edited: boolean; deleted: boolean; file?: FileInfo };
type Conv = { conv: string; kind: "direct" | "group"; name: string; peer?: Contact; last: Msg | null; unread: number; last_at: number; members?: number };
type Member = { id_key: string; name: string; admin: boolean; me: boolean };
type Group = { group_id: string; name: string; members: Member[]; me_admin: boolean; me_member: boolean };
type UpdateInfo = { version: string; critical: boolean; notes: string; downloaded: boolean; approved: boolean };

const SETTINGS: [string, string][] = [
  ["relay.contacts", "settings-relay"],
  ["receipts.read", "settings-receipts"],
  ["typing", "settings-typing"],
  ["notify.preview", "settings-preview"],
  ["autostart", "settings-autostart"],
  ["update.github", "settings-github"],
];

function b64ToBlobUrl(b64: string, type: string): string {
  const bin = atob(b64.replace(/-/g, "+").replace(/_/g, "/"));
  const a = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) a[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([a], { type }));
}

function Img({ b64, type, alt, testid }: { b64: string | null; type: string; alt: string; testid?: string }) {
  const url = useMemo(() => (b64 ? b64ToBlobUrl(b64, type) : null), [b64]);
  useEffect(() => () => { if (url) URL.revokeObjectURL(url); }, [url]);
  return url ? <img src={url} alt={alt} data-testid={testid} /> : null;
}

function time(sec: number): string {
  const d = new Date(sec * 1000);
  return d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

function size(n: number): string {
  return n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : n >= 1024 ? `${Math.round(n / 1024)} KB` : `${n} B`;
}

function Modal({ title, onClose, children }: { title: string; onClose: () => void; children: ComponentChildren }) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
  return (
    <div class="modal-back" onClick={onClose}>
      <div class="modal" role="dialog" aria-label={title} onClick={(e) => e.stopPropagation()}>
        <header>
          <h2>{title}</h2>
          <button class="icon" aria-label={t("close")} onClick={onClose}>×</button>
        </header>
        {children}
      </div>
    </div>
  );
}

export function App({ rpc }: { rpc: Transport }) {
  const [locked, setLocked] = useState(false);
  const [ready, setReady] = useState(false);
  const [coreDown, setCoreDown] = useState(false);
  const [me, setMe] = useState<any>(null);
  const [tab, setTab] = useState<"chats" | "contacts" | "settings">("chats");
  const [convs, setConvs] = useState<Conv[]>([]);
  const [contacts, setContacts] = useState<Contact[]>([]);
  const [groups, setGroups] = useState<Group[]>([]);
  const [sel, setSel] = useState<string | null>(null);
  const [msgs, setMsgs] = useState<Msg[]>([]);
  const [typing, setTyping] = useState<Record<string, number>>({});
  const [toast, setToast] = useState<string | null>(null);
  const [modal, setModal] = useState<ComponentChildren | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [search, setSearch] = useState("");
  const [results, setResults] = useState<Msg[] | null>(null);
  const selRef = useRef<string | null>(null);
  selRef.current = sel;

  const fail = (e: any) => setToast(errorText(e));
  const call = async (m: string, p: object = {}) => {
    try {
      return await rpc.call(m, p);
    } catch (e) {
      fail(e);
      throw e;
    }
  };

  async function refresh() {
    const [c, k, g] = await Promise.all([rpc.call("conversations.list"), rpc.call("contacts.list"), rpc.call("groups.list")]);
    setConvs(c);
    setContacts(k);
    setGroups(g);
  }

  async function loadMessages(conv: string) {
    const page: Msg[] = await rpc.call("messages.page", { conv, limit: 100 });
    if (selRef.current === conv) setMsgs(page.reverse());
  }

  async function start() {
    try {
      const h = await rpc.call("session.hello", { role: "ui" });
      setCoreDown(false);
      if (h.locked) { setLocked(true); return; }
      setLocked(false);
      const lang = (await rpc.call("settings.get", { key: "lang" })).value;
      setLang(lang);
      setMe(await rpc.call("me.get"));
      await refresh();
      const st = await rpc.call("update.status").catch(() => null);
      if (st?.available) setUpdate(st.available);
      setReady(true);
    } catch (e) {
      if (e instanceof RpcError && e.code === 2001) setCoreDown(true);
      setTimeout(start, 1000);
    }
  }

  useEffect(() => {
    rpc.onEvent((e) => {
      const p = e.params;
      if (e.method === "bridge.coreDown") { setCoreDown(true); setTimeout(start, 1000); return; }
      if (e.method === "message.received" || e.method === "message.updated") {
        if (p.message && p.conv === selRef.current) {
          setMsgs((cur) => {
            const i = cur.findIndex((m) => m.msg_id === p.message.msg_id);
            if (i >= 0) { const n = cur.slice(); n[i] = p.message; return n; }
            return e.method === "message.received" ? [...cur, p.message] : cur;
          });
          if (e.method === "message.received" && !p.message.mine && document.visibilityState === "visible") {
            rpc.call("messages.markRead", { conv: p.conv }).catch(() => {});
          }
        } else if (p.expired && p.conv === selRef.current) {
          setMsgs((cur) => cur.filter((m) => m.msg_id !== p.msg_id));
        }
        rpc.call("conversations.list").then(setConvs).catch(() => {});
      } else if (e.method === "message.status") {
        setMsgs((cur) => cur.map((m) => (m.msg_id === p.msg_id ? { ...m, status: p.status } : m)));
      } else if (e.method === "typing") {
        setTyping((cur) => ({ ...cur, [p.conv]: p.on ? Date.now() + 6000 : 0 }));
      } else if (e.method === "connection.status") {
        rpc.call("contacts.list").then(setContacts).catch(() => {});
      } else if (e.method === "contact.keyChanged") {
        setToast(t("key-changed", { name: p.name }));
        rpc.call("contacts.list").then(setContacts).catch(() => {});
      } else if (e.method === "file.progress") {
        setMsgs((cur) => cur.map((m) => (m.file && m.file.file_id === p.file_id ? { ...m, file: { ...m.file, received_chunks: p.received_chunks, state: p.received_chunks >= p.chunks ? "done" : "transferring" } } : m)));
      } else if (e.method === "update.available" || e.method === "update.approved") {
        setUpdate(p);
      }
    });
    start();
    const tick = setInterval(() => setTyping((cur) => ({ ...cur })), 2000);
    return () => clearInterval(tick);
  }, []);

  useEffect(() => {
    if (!sel) return;
    setMsgs([]);
    loadMessages(sel);
    rpc.call("messages.markRead", { conv: sel }).then(() => rpc.call("conversations.list").then(setConvs)).catch(() => {});
  }, [sel]);

  if (locked) return <Unlock rpc={rpc} onDone={() => { setLocked(false); setTimeout(start, 300); }} />;
  if (!ready) return <div class="splash">{coreDown ? t("core-down") : "Fumi"}</div>;

  const current = convs.find((c) => c.conv === sel) ?? (sel ? directConvFor(sel) : undefined);
  function directConvFor(conv: string): Conv | undefined {
    const c = contacts.find((x) => x.conv === conv);
    return c ? { conv, kind: "direct", name: c.name, peer: c, last: null, unread: 0, last_at: 0 } : undefined;
  }

  async function doSearch(q: string) {
    setSearch(q);
    if (q.trim().length === 0) { setResults(null); return; }
    setResults(await call("messages.search", { query: q, limit: 50 }));
  }

  return (
    <div class="app">
      <aside>
        <nav class="tabs" role="tablist">
          {(["chats", "contacts", "settings"] as const).map((k) => (
            <button role="tab" aria-selected={tab === k} class={tab === k ? "on" : ""} onClick={() => setTab(k)} data-testid={`tab-${k}`}>{t(`tab-${k}`)}</button>
          ))}
        </nav>
        {update && <UpdateBanner rpc={rpc} info={update} onError={fail} />}
        {coreDown && <div class="banner warn">{t("core-down")}</div>}
        {tab === "chats" && (
          <div class="list">
            <input class="search" type="search" placeholder={t("search-placeholder")} value={search} onInput={(e) => doSearch((e.target as HTMLInputElement).value)} data-testid="search" />
            {results ? (
              <div>
                <div class="muted">{t("search-results", { count: results.length })}</div>
                {results.map((m) => (
                  <button class="item" onClick={() => { setSel(m.conv); setResults(null); setSearch(""); }}>
                    <b>{m.sender_name}</b> <span>{m.text}</span>
                  </button>
                ))}
              </div>
            ) : (
              convs.map((c) => (
                <button class={`item ${sel === c.conv ? "sel" : ""}`} onClick={() => setSel(c.conv)} data-testid="conv">
                  <div class="row"><b>{c.name}</b>{c.unread > 0 && <span class="badge" data-testid="unread">{c.unread}</span>}</div>
                  <div class="muted ellipsis">{c.last ? (c.last.deleted ? t("deleted") : c.last.file ? `📎 ${c.last.file.name}` : c.last.text ?? "") : ""}</div>
                </button>
              ))
            )}
            <div class="actions">
              <button onClick={() => setModal(<GroupCreate rpc={rpc} contacts={contacts} onDone={(gid) => { setModal(null); refresh().then(() => setSel(gid)); }} onError={fail} />)} data-testid="group-create">{t("group-create")}</button>
            </div>
          </div>
        )}
        {tab === "contacts" && (
          <div class="list">
            <div class="actions">
              <button onClick={() => setModal(<InviteCreate rpc={rpc} onError={fail} />)} data-testid="invite-create">{t("invite-create")}</button>
              <button onClick={() => setModal(<InviteAccept rpc={rpc} onDone={(n) => { setModal(null); setToast(t("contact-added", { name: n })); refresh(); }} onError={fail} />)} data-testid="invite-accept">{t("invite-accept")}</button>
            </div>
            {contacts.filter((c) => c.kind === "contact").map((c) => (
              <div class="item contact" data-testid="contact">
                <button class="link" onClick={() => { setSel(c.conv); setTab("chats"); }}>
                  <b>{c.name}</b> {c.verified && <span class="ok" title={t("verified")}>✓</span>}
                </button>
                <span class={`conn ${c.connection}`} data-testid="connection">{t(`conn-${c.connection}`)}</span>
                <button class="small" onClick={() => setModal(<ContactInfo rpc={rpc} c={c} onChanged={() => refresh()} onError={fail} />)}>{t("safety-number")}</button>
              </div>
            ))}
          </div>
        )}
        {tab === "settings" && <Settings rpc={rpc} me={me} onError={fail} onToast={setToast} openModal={setModal} />}
      </aside>
      <main>
        {current ? (
          <Chat key={current.conv} rpc={rpc} reload={() => { loadMessages(current.conv); rpc.call("conversations.list").then(setConvs).catch(() => {}); }} conv={current} msgs={msgs} me={me} typingUntil={typing[current.conv] ?? 0}
            group={groups.find((g) => g.group_id === current.conv)} contacts={contacts} onError={fail} openModal={setModal}
            onGroupChanged={() => refresh()} />
        ) : (
          <div class="empty">{t("no-conversation")}</div>
        )}
      </main>
      {modal && <Modal title="" onClose={() => setModal(null)}>{modal}</Modal>}
      {toast && <div class="toast" role="status" onClick={() => setToast(null)} data-testid="toast">{toast}</div>}
    </div>
  );
}

function Unlock({ rpc, onDone }: { rpc: Transport; onDone: () => void }) {
  const [p, setP] = useState("");
  const [err, setErr] = useState<string | null>(null);
  return (
    <form class="unlock" onSubmit={async (e) => {
      e.preventDefault();
      try { await rpc.call("security.unlock", { passphrase: p }); onDone(); } catch (x) { setErr(errorText(x)); }
    }}>
      <h1>{t("locked-title")}</h1>
      <input type="password" value={p} onInput={(e) => setP((e.target as HTMLInputElement).value)} autoFocus data-testid="unlock-pass" />
      <button type="submit">{t("unlock")}</button>
      {err && <div class="error">{err}</div>}
    </form>
  );
}

function UpdateBanner({ rpc, info, onError }: { rpc: Transport; info: UpdateInfo; onError: (e: any) => void }) {
  return (
    <div class={`banner ${info.critical ? "critical" : ""}`} data-testid="update-banner">
      <div><b>{t("update-available", { version: info.version })}</b></div>
      {info.critical && <div>{t("update-critical")}</div>}
      {info.notes && <div class="muted">{info.notes}</div>}
      {info.approved ? <div>{t("update-approved")}</div> : info.downloaded ? (
        <button onClick={() => rpc.call("update.approve", { version: info.version }).catch(onError)} data-testid="update-approve">{t("update-approve")}</button>
      ) : <div class="muted">{t("update-downloading")}</div>}
    </div>
  );
}

function statusMark(s: string): string {
  return s === "read" ? "✓✓" : s === "delivered" ? "✓" : s === "failed" ? "!" : s === "deposited" ? "⧗" : "…";
}

function Chat(props: { rpc: Transport; reload: () => void; conv: Conv; msgs: Msg[]; me: any; typingUntil: number; group?: Group; contacts: Contact[]; onError: (e: any) => void; openModal: (m: ComponentChildren | null) => void; onGroupChanged: () => void }) {
  const { rpc, conv, msgs } = props;
  const [text, setText] = useState("");
  const [replyTo, setReplyTo] = useState<Msg | null>(null);
  const [editing, setEditing] = useState<Msg | null>(null);
  const lastTyping = useRef(0);
  const bottom = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  useEffect(() => { bottom.current?.scrollIntoView({ block: "end" }); }, [msgs.length]);

  async function send() {
    const v = text.trim();
    if (!v) return;
    try {
      if (editing) {
        await rpc.call("messages.edit", { msg_id: editing.msg_id, text: v });
        setEditing(null);
      } else {
        await rpc.call("messages.send", { conv: conv.conv, text: v, ...(replyTo ? { reply_to: replyTo.msg_id } : {}) });
        setReplyTo(null);
      }
      setText("");
      if (conv.kind === "direct") rpc.call("messages.typing", { conv: conv.conv, on: false }).catch(() => {});
      props.reload();
    } catch (e) {
      props.onError(e);
    }
  }

  function onInput(v: string) {
    setText(v);
    if (conv.kind === "direct" && Date.now() - lastTyping.current > 4000 && v.length > 0) {
      lastTyping.current = Date.now();
      rpc.call("messages.typing", { conv: conv.conv, on: true }).catch(() => {});
    }
  }

  async function sendFiles(files: FileList | File[]) {
    for (const f of Array.from(files)) {
      try {
        const path = await rpc.stage(f);
        await rpc.call("files.offer", { conv: conv.conv, path });
        props.reload();
      } catch (e) {
        props.onError(e);
      }
    }
  }

  async function openFile(m: Msg, confirm = false) {
    try {
      await rpc.call("files.open", { file_id: m.file!.file_id, confirm });
    } catch (e) {
      if (e instanceof RpcError && e.code === 3006) {
        props.openModal(
          <div>
            <p class="warn">{t("file-exec-warning")}</p>
            <button onClick={() => { props.openModal(null); openFile(m, true); }}>{t("open-anyway")}</button>
          </div>,
        );
      } else props.onError(e);
    }
  }

  const byId = new Map(msgs.map((m) => [m.msg_id, m]));
  const typingName = conv.kind === "direct" && props.typingUntil > Date.now() ? conv.name : null;

  return (
    <section class="chat" onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); if (e.dataTransfer?.files) sendFiles(e.dataTransfer.files); }}>
      <header>
        <h2 data-testid="chat-title">{conv.name}</h2>
        {conv.peer && <span class={`conn ${conv.peer.connection}`}>{t(`conn-${conv.peer.connection}`)}</span>}
        {props.group && (
          <button class="small" onClick={() => props.openModal(<GroupInfo rpc={rpc} g={props.group!} contacts={props.contacts} onChanged={props.onGroupChanged} onError={props.onError} />)}>{t("group-members")}</button>
        )}
      </header>
      <div class="messages" data-testid="messages">
        {msgs.map((m) => (
          <div class={`msg ${m.mine ? "mine" : ""}`} data-testid="message">
            {conv.kind === "group" && !m.mine && <div class="who">{m.sender_name}</div>}
            {m.reply_to && byId.get(m.reply_to) && <div class="quote">{byId.get(m.reply_to)!.text}</div>}
            {m.deleted ? <i class="muted">{t("deleted")}</i> : m.file ? (
              <div class="file">
                <Img b64={m.file.thumb_jpeg} type="image/jpeg" alt={m.file.name} testid="thumb" />
                <div><b>{m.file.name}</b> <span class="muted">{size(m.file.size)}</span></div>
                {m.file.executable && <div class="warn">{t("file-exec-warning")}</div>}
                {!m.mine && m.file.state === "offered" && <button class="small" onClick={() => rpc.call("files.accept", { file_id: m.file!.file_id }).catch(props.onError)}>{t("file-accept")}</button>}
                {m.file.state === "transferring" && <progress max={m.file.chunks} value={m.file.received_chunks} />}
                {!m.mine && m.file.state === "done" && <button class="small" onClick={() => openFile(m)} data-testid="file-open">{t("file-open")}</button>}
              </div>
            ) : <div class="text" data-testid="text">{m.text}</div>}
            <div class="meta">
              {time(m.sent_at)} {m.edited && <span>· {t("edited")}</span>}
              {m.mine && <span class="status" title={t(`status-${m.status}`)} data-testid="status" data-status={m.status}> {statusMark(m.status)}</span>}
              {!m.deleted && (
                <span class="msg-actions">
                  <button class="link" onClick={() => setReplyTo(m)}>{t("reply")}</button>
                  {m.mine && conv.kind === "direct" && !m.file && <button class="link" onClick={() => { setEditing(m); setText(m.text ?? ""); }}>{t("edit")}</button>}
                  {m.mine && conv.kind === "direct" && <button class="link" onClick={() => props.openModal(
                    <div>
                      <p>{t("delete-note")}</p>
                      <button onClick={() => { props.openModal(null); rpc.call("messages.delete", { msg_id: m.msg_id }).catch(props.onError); }}>{t("delete")}</button>
                    </div>)}>{t("delete")}</button>}
                </span>
              )}
            </div>
          </div>
        ))}
        <div ref={bottom} />
      </div>
      {typingName && <div class="typing" data-testid="typing">{t("typing", { name: typingName })}</div>}
      {(replyTo || editing) && (
        <div class="replying">
          {editing ? t("edit") : t("reply")}: {(editing ?? replyTo)!.text}
          <button class="link" onClick={() => { setReplyTo(null); setEditing(null); setText(""); }}>{t("cancel")}</button>
        </div>
      )}
      <form class="composer" onSubmit={(e) => { e.preventDefault(); send(); }}>
        <button type="button" class="small" onClick={() => fileInput.current?.click()} disabled={conv.kind !== "direct"}>{t("attach")}</button>
        <input ref={fileInput} type="file" multiple hidden onChange={(e) => { const f = (e.target as HTMLInputElement).files; if (f) sendFiles(f); }} data-testid="file-input" />
        <textarea value={text} rows={2} placeholder={t("composer-placeholder")} onInput={(e) => onInput((e.target as HTMLTextAreaElement).value)}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); } }}
          onPaste={(e) => {
            const fs = Array.from(e.clipboardData?.files ?? []);
            if (fs.length > 0 && conv.kind === "direct") { e.preventDefault(); sendFiles(fs.map((f, i) => (f.name && f.name !== "image.png") ? f : new File([f], `pasted-${Date.now()}-${i}.png`, { type: f.type }))); }
          }} data-testid="composer" />
        <button type="submit" data-testid="send">{t("send")}</button>
      </form>
    </section>
  );
}

function InviteCreate({ rpc, onError }: { rpc: Transport; onError: (e: any) => void }) {
  const [inv, setInv] = useState<any>(null);
  useEffect(() => { rpc.call("contacts.invite.create", { expires_sec: 86400 }).then(setInv).catch(onError); }, []);
  if (!inv) return <div>…</div>;
  return (
    <div class="invite">
      <p>{t("invite-help")}</p>
      <Img b64={inv.qr_png} type="image/png" alt="QR" testid="invite-qr" />
      <label>{t("invite-code-label")}</label>
      <textarea readOnly rows={4} value={inv.code} data-testid="invite-code" onFocus={(e) => (e.target as HTMLTextAreaElement).select()} />
      <div class="muted">{t("invite-expires", { when: new Date(inv.expires_at * 1000).toLocaleString() })}</div>
    </div>
  );
}

function InviteAccept({ rpc, onDone, onError }: { rpc: Transport; onDone: (name: string) => void; onError: (e: any) => void }) {
  const [code, setCode] = useState("");
  const [scanning, setScanning] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const video = useRef<HTMLVideoElement>(null);
  async function fromImage(f: Blob) {
    const q = await readQr(f);
    if (q) setCode(q); else setNote(t("qr-not-found"));
  }
  useEffect(() => {
    if (!scanning) return;
    let stream: MediaStream | null = null;
    let timer = 0;
    navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" } }).then((s) => {
      stream = s;
      if (video.current) { video.current.srcObject = s; video.current.play(); }
      timer = window.setInterval(async () => {
        if (!video.current) return;
        const q = await readQr(video.current);
        if (q) { setCode(q); setScanning(false); }
      }, 300);
    }).catch(() => { setNote(t("camera-unavailable")); setScanning(false); });
    return () => { clearInterval(timer); stream?.getTracks().forEach((tr) => tr.stop()); };
  }, [scanning]);
  return (
    <form onSubmit={async (e) => {
      e.preventDefault();
      try { const r = await rpc.call("contacts.invite.accept", { code: code.trim() }); onDone(r.contact.name); } catch (x) { onError(x); }
    }} onPaste={(e) => {
      const f = Array.from(e.clipboardData?.files ?? []).find((x) => x.type.startsWith("image/"));
      if (f) { e.preventDefault(); fromImage(f); }
    }}>
      <label>{t("invite-code-label")}</label>
      <textarea rows={4} value={code} onInput={(e) => setCode((e.target as HTMLTextAreaElement).value)} data-testid="invite-input" />
      <div class="actions">
        <label class="button">{t("qr-from-image")}<input type="file" accept="image/*" hidden onChange={(e) => { const f = (e.target as HTMLInputElement).files?.[0]; if (f) fromImage(f); }} data-testid="qr-file" /></label>
        <button type="button" onClick={() => setScanning(!scanning)}>{t("qr-camera")}</button>
      </div>
      {scanning && <video ref={video} class="scan" muted playsInline />}
      {note && <div class="muted">{note}</div>}
      <button type="submit" data-testid="invite-submit" disabled={!code.trim()}>{t("invite-accept-button")}</button>
    </form>
  );
}

function ContactInfo({ rpc, c, onChanged, onError }: { rpc: Transport; c: Contact; onChanged: () => void; onError: (e: any) => void }) {
  const [sn, setSn] = useState<any>(null);
  const [name, setName] = useState(c.name);
  useEffect(() => { rpc.call("contacts.safetyNumber", { id_key: c.id_key }).then(setSn).catch(onError); }, []);
  const act = (m: string, p: object) => rpc.call(m, { id_key: c.id_key, ...p }).then(onChanged).catch(onError);
  return (
    <div class="contact-info">
      <h3>{c.name}</h3>
      <p class="muted">{t("safety-help")}</p>
      {sn && <div class="safety" data-testid="safety-number">{sn.number}</div>}
      {sn && <Img b64={sn.qr_png} type="image/png" alt="QR" />}
      <div class="actions">
        {!c.verified && <button onClick={() => act("contacts.setVerified", { verified: true })}>{t("verify")}</button>}
        <button onClick={() => act("contacts.block", { blocked: !c.blocked })}>{c.blocked ? t("unblock") : t("block")}</button>
      </div>
      <form onSubmit={(e) => { e.preventDefault(); act("contacts.rename", { name }); }}>
        <input value={name} onInput={(e) => setName((e.target as HTMLInputElement).value)} />
        <button type="submit">{t("rename")}</button>
      </form>
    </div>
  );
}

function GroupCreate({ rpc, contacts, onDone, onError }: { rpc: Transport; contacts: Contact[]; onDone: (gid: string) => void; onError: (e: any) => void }) {
  const [name, setName] = useState("");
  const [pick, setPick] = useState<Set<string>>(new Set());
  return (
    <form onSubmit={async (e) => {
      e.preventDefault();
      try { const r = await rpc.call("groups.create", { name, members: [...pick] }); onDone(r.group_id); } catch (x) { onError(x); }
    }}>
      <label>{t("group-name")}</label>
      <input value={name} onInput={(e) => setName((e.target as HTMLInputElement).value)} data-testid="group-name" />
      <label>{t("group-members")}</label>
      {contacts.filter((c) => c.kind === "contact").map((c) => (
        <label class="check"><input type="checkbox" checked={pick.has(c.id_key)} onChange={() => { const n = new Set(pick); n.has(c.id_key) ? n.delete(c.id_key) : n.add(c.id_key); setPick(n); }} /> {c.name}</label>
      ))}
      <button type="submit" disabled={!name || pick.size === 0} data-testid="group-submit">{t("group-create")}</button>
    </form>
  );
}

function GroupInfo({ rpc, g, contacts, onChanged, onError }: { rpc: Transport; g: Group; contacts: Contact[]; onChanged: () => void; onError: (e: any) => void }) {
  const act = (m: string, p: object = {}) => rpc.call(m, { group_id: g.group_id, ...p }).then(onChanged).catch(onError);
  const others = contacts.filter((c) => c.kind === "contact" && !g.members.some((m) => m.id_key === c.id_key));
  return (
    <div>
      <h3>{g.name}</h3>
      <ul class="members">
        {g.members.map((m) => (
          <li>
            {m.name} {m.admin && <span class="muted">({t("group-admin")})</span>}
            {g.me_admin && !m.me && <button class="link" onClick={() => act("groups.remove", { id_key: m.id_key })}>{t("group-remove")}</button>}
            {g.me_admin && !m.me && <button class="link" onClick={() => act("groups.setAdmin", { id_key: m.id_key, admin: !m.admin })}>{t("group-admin")}</button>}
          </li>
        ))}
      </ul>
      {g.me_admin && others.map((c) => <button class="small" onClick={() => act("groups.add", { id_key: c.id_key })}>{t("group-add")}: {c.name}</button>)}
      <div class="actions"><button onClick={() => act("groups.leave")}>{t("group-leave")}</button></div>
    </div>
  );
}

function Reauth({ rpc, hasPass, hello, onToken, onError }: { rpc: Transport; hasPass: boolean; hello?: boolean; onToken: (t: string) => void; onError: (e: any) => void }) {
  const [p, setP] = useState("");
  return (
    <form onSubmit={async (e) => {
      e.preventDefault();
      try { const r = await rpc.call("security.reauth", hasPass ? { passphrase: p } : { confirm: true }); onToken(r.reauth_token); } catch (x) { onError(x); }
    }}>
      <h3>{t("reauth-title")}</h3>
      {hello && (
        <button type="button" onClick={async () => {
          try { const r = await rpc.call("security.reauth", { windows_hello: true }); onToken(r.reauth_token); } catch (x) { onError(x); }
        }} data-testid="reauth-hello">{t("reauth-hello")}</button>
      )}
      {hasPass && <input type="password" value={p} onInput={(e) => setP((e.target as HTMLInputElement).value)} data-testid="reauth-pass" />}
      {(hasPass || !hello) && <button type="submit" data-testid="reauth-confirm">{t("reauth-confirm")}</button>}
    </form>
  );
}

function Settings({ rpc, me, onError, onToast, openModal }: { rpc: Transport; me: any; onError: (e: any) => void; onToast: (s: string) => void; openModal: (m: ComponentChildren | null) => void }) {
  const [vals, setVals] = useState<Record<string, string>>({});
  const [status, setStatus] = useState<any>(null);
  const [pass, setPass] = useState("");
  const [path, setPath] = useState("");
  const [bpass, setBpass] = useState("");
  const [hasPass, setHasPass] = useState<boolean>(!!me?.passphrase);
  const hello = me?.windows_hello === "available";
  useEffect(() => {
    Promise.all([...SETTINGS.map(([k]) => k), "lang"].map((k) => rpc.call("settings.get", { key: k }))).then((rs) => {
      const v: Record<string, string> = {};
      for (const r of rs) v[r.key] = r.value;
      setVals(v);
    }).catch(onError);
    rpc.call("status.get").then(setStatus).catch(() => {});
  }, []);
  const set = async (k: string, v: string) => {
    try { await rpc.call("settings.set", { key: k, value: v }); setVals({ ...vals, [k]: v }); if (k === "lang") { setLang(v); onToast(v); } } catch (e) { onError(e); }
  };
  function showPhrase() {
    openModal(<Reauth rpc={rpc} hasPass={hasPass} hello={hello} onError={onError} onToken={async (tok) => {
      try {
        const r = await rpc.call("security.showRecoveryPhrase", { reauth_token: tok });
        openModal(<div><p class="warn">{t("phrase-help")}</p><ol class="phrase" data-testid="phrase">{r.words.map((w: string) => <li>{w}</li>)}</ol></div>);
      } catch (e) { onError(e); }
    }} />);
  }
  async function setPassphrase(tok?: string) {
    try {
      await rpc.call("security.setPassphrase", { passphrase: pass, ...(tok ? { reauth_token: tok } : {}) });
      setHasPass(pass.length > 0);
      setPass("");
      openModal(null);
      onToast("OK");
    } catch (e) {
      if (e instanceof RpcError && e.code === 3003) openModal(<Reauth rpc={rpc} hasPass={hasPass} hello={hello} onError={onError} onToken={(tk) => setPassphrase(tk)} />);
      else onError(e);
    }
  }
  return (
    <div class="list settings">
      <section>
        <h3>{me?.name}</h3>
        <div class="muted mono">{me?.short}</div>
        {status && <div class="muted" data-testid="status-line">{t("status")}: {t("status-line", { direct: status.direct, relayed: status.relayed, nodes: status.dht_nodes })}</div>}
        {status && !status.reachable && <div class="muted">{t("firewall-note")}</div>}
      </section>
      <section>
        {SETTINGS.map(([k, label]) => (
          <label class="check"><input type="checkbox" checked={vals[k] === "on"} onChange={(e) => set(k, (e.target as HTMLInputElement).checked ? "on" : "off")} data-testid={`setting-${k}`} /> {t(label)}</label>
        ))}
        <label>{t("settings-lang")} <select value={vals.lang} onChange={(e) => set("lang", (e.target as HTMLSelectElement).value)} data-testid="setting-lang">
          <option value="ja">日本語</option><option value="en">English</option>
        </select></label>
      </section>
      <section>
        <h3>{t("security")}</h3>
        <button onClick={showPhrase} data-testid="phrase-show">{t("phrase-show")}</button>
        <form onSubmit={(e) => { e.preventDefault(); setPassphrase(); }}>
          <input type="password" placeholder={t("passphrase-placeholder")} value={pass} onInput={(e) => setPass((e.target as HTMLInputElement).value)} />
          <button type="submit">{hasPass ? t("passphrase-change") : t("passphrase-set")}</button>
        </form>
      </section>
      <section>
        <h3>{t("backup")}</h3>
        <input placeholder={t("backup-path")} value={path} onInput={(e) => setPath((e.target as HTMLInputElement).value)} />
        <input type="password" placeholder={t("passphrase-placeholder")} value={bpass} onInput={(e) => setBpass((e.target as HTMLInputElement).value)} />
        <div class="actions">
          {(["export", "import"] as const).map((k) => (
            <button onClick={async () => { try { const r = await rpc.call(`backup.${k}`, { path, passphrase: bpass }); onToast(t("backup-done", { count: r.messages })); } catch (e) { onError(e); } }}>{t(`backup-${k}`)}</button>
          ))}
        </div>
      </section>
    </div>
  );
}
