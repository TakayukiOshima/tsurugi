// 画面の試験（Playwright）。実際のコア2つと `fumi ui` を起動し、ブラウザで alice の画面を操作する。
// bob はコマンドライン版で動かし、標準入出力で操作・確認する。
//
//   node tests/ui.test.cjs [--bin ../target/debug/fumi] [--shots DIR]
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const ROOT = path.resolve(__dirname, "..", "..");
const argv = process.argv.slice(2);
const opt = (n, d) => { const i = argv.indexOf(n); return i >= 0 ? argv[i + 1] : d; };
const BIN = path.resolve(opt("--bin", path.join(ROOT, "target", "debug", "fumi")));
const SHOTS = opt("--shots", null);
const SHIM = path.join(ROOT, "target", "libv4shim.so");
const base = fs.mkdtempSync(path.join(os.tmpdir(), "fumi-ui-"));

function env(name, extra = {}) {
  const e = { ...process.env, FUMI_HOME: path.join(base, name), FUMI_STAY: "1", FUMI_ARGON2_MEM: "8388608",
    FUMI_SETTINGS: "mdns.iface=127.0.0.1;portmap.enabled=off", FUMI_DOWNLOADS: path.join(base, name, "dl"), FUMI_NO_UPDATE_CHECK: "1", ...extra };
  if (!fs.existsSync("/proc/net/if_inet6")) e.LD_PRELOAD = SHIM;
  return e;
}

class Proc {
  constructor(name, args, e, stdin = false) {
    this.name = name;
    this.lines = [];
    this.waiters = [];
    this.p = spawn(BIN, args, { env: e, stdio: [stdin ? "pipe" : "ignore", "pipe", "pipe"] });
    let buf = "";
    const feed = (d) => {
      buf += d.toString();
      let i;
      while ((i = buf.indexOf("\n")) >= 0) {
        const l = buf.slice(0, i); buf = buf.slice(i + 1);
        this.lines.push(l);
        if (process.env.UI_VERBOSE) console.log(`  ${name}| ${l}`);
      }
    };
    this.p.stdout.on("data", feed);
    this.p.stderr.on("data", feed);
  }
  send(cmd) { this.p.stdin.write(cmd + "\n"); }
  async wait(rx, ms = 30000) {
    const end = Date.now() + ms;
    let idx = 0;
    while (Date.now() < end) {
      for (; idx < this.lines.length; idx++) { const m = this.lines[idx].match(rx); if (m) return m; }
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error(`${this.name}: timed out waiting for ${rx}\n` + this.lines.slice(-20).join("\n"));
  }
  kill() { try { this.p.kill("SIGTERM"); } catch {} }
}

function init(name) {
  const r = spawnSync(BIN, ["init", "--name", name], { env: env(name), encoding: "utf8" });
  if (r.status !== 0) throw new Error(r.stdout + r.stderr);
  return r.stdout.match(/\[phrase\] (.+)/)[1];
}

/** 小さな PNG（グラデーション）を作る */
function makePng(w, h) {
  const zlib = require("node:zlib");
  const crcTable = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcTable[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (type, data) => {
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type), data]);
    const c = Buffer.alloc(4); c.writeUInt32BE(crc(td));
    return Buffer.concat([len, td, c]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const o = y * (w * 3 + 1) + 1 + x * 3; raw[o] = x * 4; raw[o + 1] = y * 4; raw[o + 2] = 160; }
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

function assert(c, m) { if (!c) throw new Error("assertion failed: " + m); }

(async () => {
  const procs = [];
  let browser;
  let ok = false;
  try {
    const phrase = init("alice");
    init("bob");
    const alice = new Proc("alice", ["run", "--headless", "--bind", "127.0.0.1"], env("alice"));
    procs.push(alice);
    await alice.wait(/\[ready\]/);
    const bob = new Proc("bob", ["run", "--bind", "127.0.0.1"], env("bob"), true);
    procs.push(bob);
    await bob.wait(/\[ready\]/);
    const urlFile = path.join(base, "ui-url");
    const ui = new Proc("ui", ["--home", path.join(base, "alice"), "ui", "--no-guard"], env("alice", { FUMI_UI_URL_FILE: urlFile, FUMI_UI_DIR: path.join(ROOT, "ui", "dist") }));
    procs.push(ui);
    const url = (await ui.wait(/\[ui\] (http\S+)/))[1];

    browser = await chromium.launch();
    const page = await browser.newPage({ viewport: { width: 1100, height: 720 } });
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
    await page.goto(url);
    // 印は URL から消える
    await page.waitForSelector('[data-testid="tab-contacts"]');
    assert(!page.url().includes("t="), "token must be removed from the URL");
    // 印のない要求は拒否される
    const forbidden = await page.evaluate(async () => (await fetch("/rpc", { method: "POST", body: "{}" })).status);
    assert(forbidden === 403, "rpc without token must be rejected: " + forbidden);
    const csp = await page.evaluate(async () => (await fetch("/")).headers.get("content-security-policy"));
    assert(csp && csp.includes("script-src 'self'"), "CSP header");
    errors.length = 0; // 上の 403 はわざと起こしたもの

    // 招待コードを作り、bob が受け入れる
    await page.click('[data-testid="tab-contacts"]');
    await page.click('[data-testid="invite-create"]');
    const code = await page.locator('[data-testid="invite-code"]').inputValue();
    assert(code.startsWith("fumi:"), "invite code");
    assert(await page.locator('[data-testid="invite-qr"]').isVisible(), "invite QR");
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, "invite.png") });
    // Esc で閉じる（F-U-04）
    await page.keyboard.press("Escape");
    await page.locator(".modal").waitFor({ state: "detached" });
    bob.send(`/accept ${code}`);
    await bob.wait(/\[conn\] alice direct/);
    await page.locator('[data-testid="contact"]').filter({ hasText: "bob" }).waitFor();
    await page.locator('[data-testid="connection"]').filter({ hasText: "直接" }).waitFor({ timeout: 20000 });

    // 受信（イベントで一覧が更新され、未読の数が出る）
    bob.send("/msg alice こんにちは、画面の試験です");
    await page.click('[data-testid="tab-chats"]');
    await page.locator('[data-testid="conv"]').filter({ hasText: "bob" }).waitFor();
    await page.locator('[data-testid="unread"]').waitFor();
    await page.locator('[data-testid="conv"]').filter({ hasText: "bob" }).click();
    await page.locator('[data-testid="text"]').filter({ hasText: "こんにちは、画面の試験です" }).waitFor();
    // 開くと既読になり、bob に既読が届く
    await bob.wait(/\[status\] .* 既読 read/);

    // 送信と状態（到達・既読）
    await page.fill('[data-testid="composer"]', "画面から送ります");
    await page.keyboard.press("Enter");
    await bob.wait(/\[msg\] alice: 画面から送ります/);
    await page.locator('[data-testid="status"][data-status="delivered"]').waitFor();
    bob.send("/read alice");
    await page.locator('[data-testid="status"][data-status="read"]').waitFor();

    // 入力中
    bob.send("/typing alice on");
    await page.locator('[data-testid="typing"]').waitFor();

    // ファイル：画面から送る（ブラウザから一時置き場へ）、bob から画像を受け取る（縮小画像を表示）
    const note = path.join(base, "memo.txt");
    fs.writeFileSync(note, "memo from the UI\n");
    await page.setInputFiles('[data-testid="file-input"]', note);
    await bob.wait(/\[file\] memo\.txt を受信しました/);
    const recv = fs.readFileSync(path.join(base, "bob", "dl", "memo.txt"), "utf8");
    assert(recv === "memo from the UI\n", "file content");
    const png = path.join(base, "photo.png");
    fs.writeFileSync(png, makePng(64, 48));
    bob.send(`/send alice ${png}`);
    await page.locator('[data-testid="thumb"]').waitFor({ timeout: 30000 });
    await page.locator('[data-testid="file-open"]').waitFor({ timeout: 30000 });

    // 検索
    await page.fill('[data-testid="search"]', "画面から");
    await page.locator(".item").filter({ hasText: "画面から送ります" }).waitFor();
    await page.fill('[data-testid="search"]', "");
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, "chat.png") });

    // 安全番号
    await page.click('[data-testid="tab-contacts"]');
    await page.locator('[data-testid="contact"]').filter({ hasText: "bob" }).locator("button.small").click();
    const sn = await page.locator('[data-testid="safety-number"]').innerText();
    assert(/^(\d{5} ){11}\d{5}$/.test(sn.trim()), "safety number: " + sn);
    bob.send("/safety alice");
    const bsn = (await bob.wait(/\[safety\] alice (.+)/))[1].trim();
    assert(bsn === sn.trim(), "safety numbers match");
    await page.click(".modal-back", { position: { x: 5, y: 5 } });

    // 招待の QR を画像から読む（F-U-01）：bob の招待（fumi rpc で作る）の QR 画像を選ぶ
    const r = spawnSync(BIN, ["--home", path.join(base, "bob"), "rpc", "contacts.invite.create"], { env: env("bob"), encoding: "utf8" });
    const binv = JSON.parse(r.stdout);
    const qrFile = path.join(base, "invite-qr.png");
    fs.writeFileSync(qrFile, Buffer.from(binv.qr_png.replace(/-/g, "+").replace(/_/g, "/"), "base64"));
    await page.click('[data-testid="invite-accept"]');
    await page.setInputFiles('[data-testid="qr-file"]', qrFile);
    await page.waitForFunction(() => document.querySelector('[data-testid="invite-input"]').value.length > 0);
    const read = await page.locator('[data-testid="invite-input"]').inputValue();
    assert(read === binv.code.toUpperCase(), "QR read from image");
    await page.keyboard.press("Escape");
    await page.locator(".modal").waitFor({ state: "detached" });

    // グループ
    await page.click('[data-testid="tab-chats"]');
    await page.click('[data-testid="group-create"]');
    await page.fill('[data-testid="group-name"]', "画面グループ");
    await page.locator("label.check").filter({ hasText: "bob" }).locator("input").check();
    await page.click('[data-testid="group-submit"]');
    await bob.wait(/\[group\] 画面グループ に参加しました/);
    await page.locator('[data-testid="chat-title"]').filter({ hasText: "画面グループ" }).waitFor();
    await page.fill('[data-testid="composer"]', "グループへ");
    await page.click('[data-testid="send"]');
    await bob.wait(/\[gmsg\] 画面グループ\/alice: グループへ/);

    // 設定：復旧フレーズ（再認証の後）
    await page.click('[data-testid="tab-settings"]');
    await page.click('[data-testid="phrase-show"]');
    await page.click('[data-testid="reauth-confirm"]');
    await page.locator('[data-testid="phrase"] li').nth(23).waitFor();
    const words = await page.locator('[data-testid="phrase"] li').allInnerTexts();
    assert(words.join(" ") === phrase, `recovery phrase: [${words.join(" ")}] vs [${phrase}]`);
    await page.click(".modal-back", { position: { x: 5, y: 5 } });
    await page.locator('[data-testid="setting-typing"]').uncheck();
    await page.waitForTimeout(300);
    bob.send("/get typing");
    // 表示の言語
    await page.selectOption('[data-testid="setting-lang"]', "en");
    await page.locator('[data-testid="tab-chats"]').filter({ hasText: "Chats" }).waitFor();
    if (SHOTS) await page.screenshot({ path: path.join(SHOTS, "settings.png") });
    const typingSetting = await page.evaluate(async () => {
      const r = await fetch("/rpc", { method: "POST", headers: { "X-Fumi-Token": sessionStorage.getItem("fumi.t") }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "settings.get", params: { key: "typing" } }) });
      return (await r.json()).result.value;
    });
    assert(typingSetting === "off", "typing setting saved");
    assert(errors.length === 0, "no page errors: " + errors.join("\n"));
    ok = true;
    console.log("ok   ui");
  } catch (e) {
    console.log("FAIL ui: " + (e && e.stack ? e.stack : e));
  } finally {
    if (browser) await browser.close();
    for (const p of procs) p.kill();
    fs.rmSync(base, { recursive: true, force: true });
    process.exit(ok ? 0 : 1);
  }
})();
