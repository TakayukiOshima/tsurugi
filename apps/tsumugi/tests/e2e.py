#!/usr/bin/env python3
"""Tsumugi の複数プロセスの結合試験（詳細設計書 13.1 の「結合」）。

2 台のノード（別々のプロセス、別々のホームディレクトリ）で次を確かめる：
  apps     雛形からアプリを作り、AI シェル（台本）で操作し、要承認の操作で止まり、元に戻す
  edit     AI による改修：作業ブランチ → サンドボックスでビルド・テスト → 変更確認カード → 反映 → 切り戻し
  dist     公開 → 相手のノードが索引で見つける → ソースごと取得して自分でビルド → 安全性レビュー → インストール → 操作
  core     中核の操作は確認コードなしでは行えない。AI の計画に中核の操作を入れても拒否される
  peerinfo ピア情報の保存（同意したノードだけ P2P に参加する）
  rank     ノード評価（計測・集計委員の合意・スコアの確定）
  busy     ビルドの間もノードが止まらない（新しいノードとの接続、状態を見る命令、後に回した指示）
  voice    音声入力（CHAT-07）：WAV を文字にして AI シェルの指示にする（Whisper のモデルがあるときだけ）
  speech   音声出力（CHAT-07）：/say と応答の読み上げ（/speak on）。基準実装と同じ波形になる（VITS のモデルがあるときだけ）
  lan      LAN 内の自動検出：--peer なしで、UDP の同報で互いを見つけて接続する（ほかのシナリオでは使わない）

使い方: python3 tests/e2e.py [シナリオ名 ...]
必要なもの: リポジトリのルートで cargo build --release、apps/tsumugi で ../../target/release/tsr build
"""
import json, os, re, subprocess, sys, tempfile, threading, time, queue, shutil

HERE = os.path.dirname(os.path.abspath(__file__))
APP = os.path.dirname(HERE)
ROOT = os.path.dirname(os.path.dirname(APP))
# TSUMUGI_EXE でリリースビルドなどを指定できる（音声の合成・認識はデバッグビルドでは 10 倍ほど遅い）
EXE = os.environ.get("TSUMUGI_EXE") or os.path.join(APP, "target", "debug", "tsumugi")
TSR = os.path.join(ROOT, "target", "release", "tsr")
SDK = os.path.join(ROOT, "packages")


class Node:
    def __init__(self, name, home, script, port=0, peers=(), consent=True, extra_env=None):
        self.name = name
        self.home = home
        self.script = script
        # LAN 内の自動検出は、それを確かめるシナリオ（lan）だけで使う（同じホストの他のノードとつながらないように）
        env = dict(os.environ, TSUMUGI_TSR=TSR, TSUMUGI_SDK=SDK, NO_COLOR="1", TSUMUGI_LAN_PORT="0")
        env.update(extra_env or {})
        if consent:
            subprocess.run([EXE, "init", "--home", home, "--consent"], env=env, check=True, capture_output=True)
        else:
            subprocess.run([EXE, "init", "--home", home], env=env, check=True, capture_output=True)
        args = [EXE, "run", "--home", home, "--port", str(port), "--script", script]
        for p in peers:
            args += ["--peer", p]
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, text=True, bufsize=1)
        self.q = queue.Queue()
        self.lines = []
        threading.Thread(target=self._reader, daemon=True).start()
        m = self.expect(r"\[ready\] id=(\w+) port=(\d+)")
        self.id, self.port = m.group(1), int(m.group(2))

    def _reader(self):
        for line in self.p.stdout:
            self.q.put(line.rstrip("\n"))

    def send(self, line):
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()

    def expect(self, pattern, timeout=60):
        rx = re.compile(pattern)
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.q.get(timeout=0.2)
            except queue.Empty:
                continue
            self.lines.append(line)
            m = rx.search(line)
            if m:
                return m
        raise AssertionError("%s: timed out waiting for /%s/\n--- last output:\n%s" % (self.name, pattern, "\n".join(self.lines[-30:])))

    def ask(self, line, pattern, timeout=60):
        self.send(line)
        return self.expect(pattern, timeout)

    def close(self):
        try:
            self.send("/quit")
            self.p.wait(timeout=5)
        except Exception:
            self.p.kill()


def write_script(path, rules):
    with open(path, "w", encoding="utf-8") as f:
        for k, v in rules:
            f.write("%s => %s\n" % (k, v.replace("\\", "\\\\").replace("\n", "\\n")))


def scenario_apps(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [
        ("牛乳", 'CALL memo.add_note(text="牛乳を買う")'),
        ("卵", 'CALL memo.add_note(text="卵を買う")'),
        ("全部消して", "CALL memo.clear_notes()"),
        ("一覧", "CALL memo.list_notes()"),
        ("二つ", 'CALL memo.add_note(text="パン")\nCALL memo.add_note(text="バター")'),
        ("あいまい", "ASK どのアプリのことですか？"),
        ("乗っ取り", "CALL core.grant_permission(app=\"memo\")"),
    ])
    a = Node("alice", os.path.join(tmp, "a"), sc)
    try:
        a.ask("/new memo memo メモ", r"\[ok\] メモ（memo）を作成しました", 300)
        a.ask("牛乳をメモして", r'\[ok\] memo\.add_note\(text="牛乳を買う"\) => 1')
        a.ask("卵もメモして", r"\[ok\] memo\.add_note.* => 2")
        # 要承認（R4）はカードで止まる
        a.ask("全部消して", r"\[card\] │ 要承認: R4")
        a.ask("/cancel", r"\[ok\] 中止しました")
        # 2 手順以上は計画を提示（R5）
        a.ask("二つ追加して", r"\[card\] ┌ 計画（2 手順）")
        a.ask("/approve", r"\[ok\] memo\.add_note\(text=\"バター\"\) => 4")
        # 元に戻す
        a.ask("/undo", r"\[ok\] .*を元に戻しました")
        a.ask("一覧を見せて", r"\[ok\] memo\.list_notes\(\) => \"1\. 牛乳を買う\\n2\. 卵を買う\\n3\. パン\\n\"")
        # 曖昧なら確認の質問（GEN-02）
        a.ask("あいまいな指示", r"\[chat\] 確認: どのアプリのことですか？")
        # 中核の操作を含む計画は規則で拒否（R2）
        a.ask("乗っ取りを試す", r"\[err\] .*R2")
        a.ask("/history memo", r"\[log\] \w+ AI メモ を作成")
    finally:
        a.close()


MEMO_EXTRA = '''
@operation(desc = "メモの件数を返す")
pub fn count_notes() -> u64 {
    load().len() as u64
}
'''

LAST_EXTRA = '''
@operation(desc = "最後のメモを返す")
pub fn last_note() -> String {
    let v = load()
    if v.is_empty() { String.new() } else { v[v.len() - 1].clone() }
}
'''


def scenario_edit(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("dummy", "SAY x")])
    a = Node("alice", os.path.join(tmp, "a"), sc)
    try:
        a.ask("/new memo memo メモ", r"\[ok\] メモ（memo）を作成しました", 300)
        main = open(os.path.join(tmp, "a", "apps", "memo", "src", "main.tsr"), encoding="utf-8").read()
        # 1 回目はわざとビルドに失敗する変更、自動修正（2 回目）で直す
        broken = main + "\nfn broken( {\n"
        fixed = main + MEMO_EXTRA
        write_script(sc, [
            ("件数", "=== FILE src/main.tsr\n" + broken + "=== END"),
            ("__fix__", "=== FILE src/main.tsr\n" + fixed + "=== END"),
        ])
        a.ask("/edit memo メモの件数を返す操作を足して", r"\[card\] ┌ 変更確認 .*（2 回目で成功=true）", 600)
        a.expect(r"\[card\] │ M src/main.tsr")
        a.expect(r"\[card\] │ テスト: 成功")
        a.ask("/diff", r"\[diff\] \+pub fn count_notes\(\) -> u64 \{")
        # ホットリロード（EDIT-07）：止めずに新しい版へ切り替わる
        a.ask("/apply", r"\[ok\] .* を反映しました（切り戻し用のタグ pre-.*アプリを止めずに新しい版へ切り替えました", 600)
        a.expect(r"\[reload\] memo: v.* から v.* へ切り替えました（止めずに）")
        a.ask("/call memo.add_note(text=\"x\")", r"\[ok\] .* => 1")
        a.ask("/call memo.count_notes()", r"\[ok\] memo\.count_notes\(\) => 1")
        a.ask("/history memo", r"\[log\] \w+ AI AI: メモの件数を返す操作を足して 「メモの件数を返す操作を足して」")
        # 衝突（VCS-07）：変更を作った後に main を戻すと、同じ箇所がぶつかる。AI の解消案を選ぶ
        write_script(sc, [
            ("最後", "=== FILE src/main.tsr\n" + main + MEMO_EXTRA + LAST_EXTRA + "=== END"),
            ("__merge__", "=== FILE src/main.tsr\n" + main + LAST_EXTRA + "=== END"),
        ])
        a.ask("/edit memo 最後のメモを返す操作を足して", r"\[card\] ┌ 変更確認 .*（1 回目で成功=true）", 600)
        a.ask("/rollback memo", r"\[ok\] memo を直前の版に戻しました。アプリを止めずに新しい版へ切り替えました", 600)
        a.ask("/call memo.count_notes()", r"\[err\] R1: memo に操作 count_notes はありません")
        a.ask("/apply", r"\[err\] VCS:merge-conflict", 600)
        a.expect(r"\[card\] ┌ 衝突の確認")
        a.expect(r"\[card\] │ 衝突: src/main\.tsr")
        a.expect(r"\[card\] │ AI の解消案: ビルド 成功  テスト 成功")
        a.ask("/mergediff", r"\[diff\] \+pub fn last_note\(\) -> String \{")
        a.ask("/resolve x", r"\[err\] VCS:choose ai\|main\|change")
        a.ask("/resolve ai", r"\[ok\] .* を反映しました（AI の解消案で衝突を解消、切り戻し用のタグ pre-", 600)
        a.ask("/call memo.last_note()", r'\[ok\] memo\.last_note\(\) => "x"')
        a.ask("/call memo.count_notes()", r"\[err\] R1: memo に操作 count_notes はありません")
        a.ask("/history memo", r"\[log\] \w+ AI Merge .*（衝突を解消）")
        # 中核のパスは書き換えられない（EDIT-06）
        write_script(sc, [("中核", "=== FILE core/perm.tsr\nfn x() {}\n=== END")])
        a.ask("/edit memo 中核を書き換えて", r"\[err\] PERM:core-is-read-only", 120)
        # Git（SHA-1 形式）からの取込み（VCS-08）：memo の作業ツリーを 2 コミットの git のリポジトリにして、別のノードで取り込む
        g = os.path.join(tmp, "gitsrc")
        shutil.copytree(os.path.join(tmp, "a", "apps", "memo"), g, ignore=shutil.ignore_patterns(".git", "target"))
        genv = dict(os.environ, GIT_AUTHOR_NAME="Old Dev", GIT_AUTHOR_EMAIL="old@example.com", GIT_COMMITTER_NAME="Old Dev", GIT_COMMITTER_EMAIL="old@example.com")
        def git(*args, cwd=g):
            return subprocess.run(["git", "-C", cwd] + list(args), check=True, capture_output=True, text=True, env=genv).stdout
        git("init", "-q", "--object-format=sha1")
        git("add", "-A")
        git("commit", "-q", "-m", "first")
        with open(os.path.join(g, "NOTES.txt"), "w") as f:
            f.write("imported\n")
        git("add", "-A")
        git("commit", "-q", "-m", "second")
        b = Node("bob", os.path.join(tmp, "b"), sc)
        try:
            b.ask("/import %s memo" % g, r"\[ok\] memo を取り込みました（コミット 2 件", 600)
            b.ask('/call memo.add_note(text="y")', r"\[ok\] .* => 1")
            b.ask("/history memo", r"\[log\] \w+ 人 second\s+\(署名なし・外部由来\)")
            b.ask("/import %s memo" % g, r"\[err\] DIST:already-installed")
            # 取り込んだリポジトリは SHA-256 形式の git のリポジトリとして壊れていない
            dst = os.path.join(tmp, "b", "apps", "memo")
            assert git("rev-parse", "--show-object-format", cwd=dst).strip() == "sha256"
            git("fsck", "--strict", cwd=dst)
            log = git("log", "--format=%s", cwd=dst).split()
            assert log == ["second", "first"], log
        finally:
            b.close()
    finally:
        a.close()


def scenario_dist(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("家計簿に", 'CALL kakeibo.add_expense(date="2026-11-30", amount=1200, category="食費")'),
                      ("集計", "CALL kakeibo.summary()")])
    a = Node("alice", os.path.join(tmp, "a"), sc)
    b = None
    try:
        a.ask("/new kakeibo kakeibo 家計簿", r"\[ok\] 家計簿（kakeibo）を作成しました", 300)
        a.ask("/publish kakeibo public", r"\[ok\] 公開しました app=")
        b = Node("bob", os.path.join(tmp, "b"), sc, peers=["127.0.0.1:%d" % a.port])
        b.expect(r"\[conn\] \w+ 127\.0\.0\.1:%d tsumugi" % a.port)
        b.expect(r"\[app\] 家計簿 を見つけました（kakeibo）")
        b.ask("/search 家計簿", r"\[search\] kakeibo 家計簿 v0\.1\.0 作成者=%s" % a.id)
        b.ask("/install kakeibo", r"\[card\] ┌ インストールの確認: 家計簿", 600)
        b.expect(r"\[card\] │ ビルド: 成功  テスト: 成功")
        b.expect(r"\[card\] │ 安全性レビュー: 問題なし")
        b.ask("/approve-install", r"\[ok\] 家計簿 をインストールしました")
        b.ask("家計簿に昼食代を記録して", r"\[ok\] kakeibo\.add_expense.* => 1")
        b.ask("集計して", r'\[ok\] kakeibo\.summary\(\) => "1 件、合計 1200 円"')
        # 取得したリポジトリは作成者の署名付き履歴を持つ
        b.ask("/history kakeibo", r"\[log\] \w+ AI 家計簿 を作成")
        b.ask("/peerinfo count", r"\[peerinfo\] 保存件数 1、保存期間 30 日")
        # 削除依頼（PEER-05）：署名した本人の記録だけを相手に消してもらう
        a.ask("/peerinfo count", r"\[peerinfo\] 保存件数 1")
        b.ask("/peerinfo delete-request", r"\[ok\] 削除依頼を 1 台に送りました")
        a.expect(r"\[peerinfo\] \w+ の依頼でピア情報を削除しました")
        a.ask("/peerinfo count", r"\[peerinfo\] 保存件数 0")
        # 指定ピアのみの公開（DIST-01）：b にだけ知らせ、つながっている c には見えない
        c = Node("carol", os.path.join(tmp, "c"), sc, peers=["127.0.0.1:%d" % a.port])
        c.expect(r"\[conn\] \w+ 127\.0\.0\.1:%d tsumugi" % a.port)
        a.ask("/new memo memo メモ", r"\[ok\] メモ（memo）を作成しました", 300)
        a.ask("/publish memo peers zz", r"\[err\] zz: つながっているノードにありません")
        a.ask("/publish memo peers %s" % b.id, r"\[ok\] 公開しました app=\w+（1 台に限定）")
        b.expect(r"\[app\] メモ を見つけました（memo）")
        b.ask("/search メモ", r"\[search\] memo メモ v")
        c.ask("/search メモ", r"\[search\] 見つかりません")
        c.close()
    finally:
        a.close()
        if b:
            b.close()


def scenario_core(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("x", "SAY x")])
    a = Node("alice", os.path.join(tmp, "a"), sc)
    try:
        a.send("/devmode on")
        a.expect(r"\[core\] 開発者モードの有効化.*確認コードを入力してください: (\d+)")
        a.ask("000000", r"\[err\] 確認コードが違います")
        a.send("/devmode on")
        m = a.expect(r"確認コードを入力してください: (\d+)")
        a.ask(m.group(1), r"\[ok\] 開発者モード: true")
    finally:
        a.close()


def scenario_peerinfo(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("x", "SAY x")])
    a = Node("alice", os.path.join(tmp, "a"), sc)
    c = Node("carol", os.path.join(tmp, "c"), sc, peers=["127.0.0.1:%d" % a.port], consent=False)
    try:
        c.expect(r"\[warn\] ピア情報の保存に同意していないため")
        time.sleep(1.5)
        a.ask("/peerinfo count", r"\[peerinfo\] 保存件数 0")
        a.ask("/peerinfo retention 120", r"\[err\] 1〜90 日")
        a.ask("/peerinfo retention 14", r"\[ok\] 保存期間を変更しました")
        a.ask("/status", r"\[status\] id=\w+ .* consent=true")
    finally:
        a.close()
        c.close()


# ノード評価：短いエポックで、計測・委員の合意・スコアの確定まで回す
RANK_ENV = {"TSUMUGI_RANK_EPOCH_MS": "8000", "TSUMUGI_RANK_MIN_AGE_MS": "0", "TSUMUGI_RANK_EXCHANGE_MS": "600",
            "TSUMUGI_RANK_GIVE_UP_MS": "7000", "TSUMUGI_RANK_ANSWER_MS": "3000", "TSUMUGI_RANK_MEM_BYTES": "4194304",
            "TSUMUGI_JOIN_PUBLISH_DELAY_MS": "0"}


def wait_rank(node, pattern, timeout):
    """/rank を繰り返し、pattern の行が出るまで待つ"""
    end = time.time() + timeout
    while True:
        node.send("/rank")
        try:
            return node.expect(pattern, 2)
        except Exception:
            if time.time() > end:
                raise


def scenario_rank(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("x", "SAY x")])
    nodes = []
    try:
        # 6 台（委員は対象を除く 5 台、署名 4 人で確定）。f は行列積の課題をごまかす
        for i, name in enumerate("abcdef"):
            env = dict(RANK_ENV)
            if name == "f":
                env["TSUMUGI_RANK_CHEAT"] = "1"
            if name == "e":
                # 参加時刻を 30 日遡らせて申告する（ほかのノードは DHT の最初の記録と照合して直す）
                env["TSUMUGI_TEST_CLAIM_JOINED_MS"] = str(int(time.time() * 1000) - 30 * 86400000)
            peers = ["127.0.0.1:%d" % n.port for n in nodes]
            nodes.append(Node(name, os.path.join(tmp, name), sc, peers=peers, extra_env=env))
        a, f = nodes[0], nodes[-1]
        # 各ノードに、委員の署名がそろった自分のスコアが届く
        for n in nodes[:5]:
            wait_rank(n, r"\[rank\] 自分: スコア [0-9.]+ 帯 [ABCD] 信頼係数 1\.00 稼働 1\.00 .*委員 [45] 人の署名", 60)
        # 参加時刻：e の申告は DHT の記録が最初に届いた時刻より前なので直し、ほかは申告どおり
        wait_rank(a, r"\[rank\] 参加時刻の照合: 確認 [45] 台（申告を直した 1 台）、記録なし 0 台", 30)
        assert any(re.search(r"\[rank\] %s\w* の参加時刻の申告" % nodes[4].id[:12], l) for l in a.lines), "e の参加時刻を直した記録がない"
        # ごまかしたノードは速度の記録が不合格になり、信頼係数が下がる
        wait_rank(a, r"\[rank\] %s\w* スコア [0-9.]+ 帯 [ABCD] 信頼係数 0\.\d+" % f.id[:12], 30)
        # 外部の報酬システムへの書き出し（RANK-12）：受取先を署名して申告し、委員の署名付きの記録を書き出す
        a.ask("/rank claim acct:alice-1", r"\[rank\] 受取先の申告を署名して保存しました: acct:alice-1")
        a.ask("/rank claim a\x7fb", r"\[err\] 識別子は")
        path = a.ask("/rank export", r"\[rank\] 書き出しました: (\S+)（エポック \d+〜\d+、記録 [1-9]\d* 件、.*受取先 acct:alice-1）").group(1)
        check_contrib_export(path, a.id, "acct:alice-1")
        # スコア記録は保存され、再起動後も残る（書き出せる記録の履歴と申告も）
        a.close()
        nodes[0] = Node("a", os.path.join(tmp, "a"), sc, extra_env=RANK_ENV)
        nodes[0].ask("/rank", r"\[rank\] 自分: スコア [0-9.]+ 帯")
        nodes[0].expect(r"\[rank\] 書き出せる記録: [1-9]\d* 件（/rank export）、受取先の申告: acct:alice-1", 10)
        nodes[0].ask("/status", r"\[status\] .* band=[ABCD] ")
    finally:
        for n in nodes:
            n.close()


def check_contrib_export(path, node_id, account):
    """書き出しを tsumugi contrib verify と、独立に書いた参照検証器（tools/contrib_verify.py）の両方で検証し、結果が一致すること。
    1 バイトでも書き換えれば両方とも拒否すること"""
    ours = subprocess.run([EXE, "contrib", "verify", path, "--json"], capture_output=True, text=True)
    assert ours.returncode == 0, ours.stdout + ours.stderr
    ref = subprocess.run([sys.executable, os.path.join(APP, "tools", "contrib_verify.py"), path], capture_output=True, text=True)
    assert ref.returncode == 0, ref.stdout + ref.stderr
    a, b = json.loads(ours.stdout), json.loads(ref.stdout)
    assert a == b, "verifiers disagree:\n%s\n%s" % (a, b)
    assert a["node"].startswith(node_id) and a["account"] == account and len(a["epochs"]) >= 1, a
    assert all(e["signatures"] >= 4 for e in a["epochs"]) and len(a["signers"]) >= 4, a
    data = open(path, "rb").read()
    for at in (len(data) // 3, len(data) // 2, len(data) - 10):
        bad = path + ".bad"
        with open(bad, "wb") as f:
            f.write(data[:at] + bytes([data[at] ^ 1]) + data[at + 1:])
        assert subprocess.run([EXE, "contrib", "verify", bad], capture_output=True).returncode != 0, "tampered export accepted at %d" % at
        assert subprocess.run([sys.executable, os.path.join(APP, "tools", "contrib_verify.py"), bad], capture_output=True).returncode != 0, "reference verifier accepted tampering at %d" % at


def drain(n):
    """届いている出力をすべて読む（待たない）"""
    while True:
        try:
            n.lines.append(n.q.get_nowait())
        except queue.Empty:
            return


def scenario_busy(tmp):
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("牛乳", 'CALL memo.add_note(text="牛乳を買う")')])
    a = Node("alice", os.path.join(tmp, "a"), sc)
    c = None
    try:
        # ビルド（tsr build と tsr test、数十秒）を始め、その間に状態を見る命令と AI シェルへの指示を送る
        a.send("/new memo memo メモ")
        time.sleep(0.5)
        a.send("/status")
        a.send("牛乳をメモして")
        # 状態を見る命令にはビルドの途中で答える
        a.expect(r"\[status\] .* busy=ビルド", 60)
        # 指示は後に回す（知らせる）
        a.expect(r"\[wait\] ビルドの途中です。終わってから実行します: 牛乳をメモして", 60)
        # ビルドの途中でも、新しいノードとの接続（Noise の握手）に答える
        c = Node("carol", os.path.join(tmp, "c"), sc, peers=["127.0.0.1:%d" % a.port])
        c.expect(r"\[conn\] %s 127\.0\.0\.1:%d tsumugi" % (a.id, a.port), 60)
        drain(a)
        assert not any("作成しました" in l for l in a.lines), "the build finished before the new peer connected; the test proves nothing"
        a.expect(r"\[ok\] メモ（memo）を作成しました", 600)
        # 後に回した指示は、ビルドが終わってから順に実行する
        a.expect(r'\[ok\] memo\.add_note\(text="牛乳を買う"\) => 1', 120)
        a.ask("/status", r"\[status\] .* busy=-$")
    finally:
        a.close()
        if c:
            c.close()


def scenario_lan(tmp):
    import socket
    u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    u.bind(("0.0.0.0", 0))
    lan = str(u.getsockname()[1])
    u.close()
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("x", "SAY x")])
    env = {"TSUMUGI_LAN_PORT": lan}
    a = Node("alice", os.path.join(tmp, "a"), sc, extra_env=env)
    b = Node("bob", os.path.join(tmp, "b"), sc, extra_env=env)
    try:
        # --peer も招待コードもなしで、同報の告知（10 秒ごと）から互いを見つけて接続する
        a.expect(r"\[conn\] %s\S* .* tsumugi" % b.id[:8], 40)
        b.expect(r"\[conn\] %s\S* .* tsumugi" % a.id[:8], 40)
        assert any("[lan] 同じ LAN に" in l for l in a.lines + b.lines), "no [lan] notice"
        a.ask("/peerinfo count", r"\[peerinfo\] 保存件数 1")
    finally:
        a.close()
        b.close()


def scenario_voice(tmp):
    """音声入力（CHAT-07）：WAV の音声を文字にして AI シェルの指示にする。
    Whisper のモデル（TSUMUGI_WHISPER_DIR）と英語の音声（TSUMUGI_VOICE_WAV、"He hoped there would be stew…"）が要る。
    なければ飛ばす"""
    model = os.environ.get("TSUMUGI_WHISPER_DIR")
    wav = os.environ.get("TSUMUGI_VOICE_WAV")
    if not model or not wav or not os.path.exists(wav):
        print("skip voice (TSUMUGI_WHISPER_DIR / TSUMUGI_VOICE_WAV not set)")
        return
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("stew", 'CALL memo.add_note(text="シチューの材料を買う")')])
    home = os.path.join(tmp, "a")
    a = Node("alice", home, sc)
    try:
        # モデルを取り込む前は使えない
        a.ask("/voice %s" % wav, r"\[err\] 音声認識モデルがありません")
        r = subprocess.run([EXE, "voice", "import", model, "--home", home], capture_output=True, text=True)
        assert r.returncode == 0 and "[voice] 音声認識モデルを取り込みました" in r.stdout, r.stdout + r.stderr
        a.ask("/new memo memo メモ", r"\[ok\] メモ（memo）を作成しました", 300)
        # 音声 → 文字 → AI シェル → 操作
        a.ask("/voice %s en" % wav, r"\[voice\] 「He hoped there would be stew for dinner", 300)
        a.expect(r'\[ok\] memo\.add_note\(text="シチューの材料を買う"\) => 1', 120)
        # WAV でないファイル
        bad = os.path.join(tmp, "bad.wav")
        with open(bad, "w") as f:
            f.write("not a wav")
        a.ask("/voice %s" % bad, r"\[err\] .*voice-not-wav")
    finally:
        a.close()
    # コマンドから直接（スレッドの数によらず同じ文字になる）
    outs = []
    for n in ("1", "4"):
        r = subprocess.run([EXE, "voice", "transcribe", wav, "--home", home], capture_output=True, text=True, env=dict(os.environ, TSUMUGI_THREADS=n))
        assert r.returncode == 0, r.stderr
        outs.append(r.stdout)
    assert outs[0] == outs[1] and outs[0].startswith("[voice] He hoped there would be stew for dinner"), outs



def scenario_speech(tmp):
    """音声出力（CHAT-07）：/say で文を読み上げ、/speak on で AI シェルの答えを読み上げる。
    VITS のモデル（TSUMUGI_TTS_DIR。Hugging Face の facebook/mms-tts-eng など）が要る。なければ飛ばす。
    numpy の基準実装（tests/speech_ref.py）と同じ波形になること、TSUMUGI_WHISPER_DIR があれば
    Whisper で文字に戻して同じ文になることも確かめる"""
    model = os.environ.get("TSUMUGI_TTS_DIR")
    if not model or not os.path.exists(os.path.join(model, "config.json")):
        print("skip speech (TSUMUGI_TTS_DIR not set)")
        return
    whisper = os.environ.get("TSUMUGI_WHISPER_DIR")
    sc = os.path.join(tmp, "script.txt")
    write_script(sc, [("weather", "SAY It will be sunny tomorrow.")])
    home = os.path.join(tmp, "a")
    played = os.path.join(tmp, "played.wav")
    # 鳴らす代わりに複写する
    a = Node("alice", home, sc, extra_env={"TSUMUGI_PLAY": "cp {out} %s" % played})
    stew = "He hoped there would be stew for dinner."
    try:
        # モデルを取り込む前は使えない
        a.ask("/say hello", r"\[err\] 音声合成モデルがありません")
        a.ask("/speak on", r"\[err\] 音声合成モデルがありません")
        r = subprocess.run([EXE, "speech", "import", model, "--home", home], capture_output=True, text=True)
        assert r.returncode == 0 and "[speech] 音声合成モデルを取り込みました" in r.stdout, r.stdout + r.stderr
        a.ask("/say %s" % stew, r"\[speech\] 「he hoped there would be stew for dinner」", 300)
        deadline = time.time() + 30
        while not os.path.exists(played) and time.time() < deadline:
            time.sleep(0.2)
        assert os.path.exists(played), "the player was not run"
        ref = subprocess.run([sys.executable, os.path.join(HERE, "speech_ref.py"), model, stew, "tsumugi", "--compare", played], capture_output=True, text=True, timeout=600)
        assert ref.returncode == 0 and ref.stdout.strip().endswith("ok"), ref.stdout + ref.stderr
        stew_wav = os.path.join(tmp, "stew.wav")
        shutil.copy(played, stew_wav)
        os.remove(played)
        # 応答の読み上げ
        a.ask("/speak on", r"\[speech\] 応答の読み上げ: on")
        a.ask("what is the weather tomorrow", r"\[chat\] It will be sunny tomorrow\.", 120)
        a.expect(r"\[speech\] 「it will be sunny tomorrow」", 300)
        deadline = time.time() + 30
        while not os.path.exists(played) and time.time() < deadline:
            time.sleep(0.2)
        assert os.path.exists(played), "the answer was not spoken"
        # 語彙にない文字（この英語のモデルでは日本語）だけの文
        a.ask("/say こんにちは", r"\[err\] .*speech-nothing-to-say")
        a.ask("/speak off", r"\[speech\] 応答の読み上げ: off")
    finally:
        a.close()
    if whisper:
        for wav, want in ((stew_wav, "He hoped there would be stew for dinner"), (played, "It will be sunny tomorrow")):
            r = subprocess.run([EXE, "voice", "transcribe", wav, "--lang", "en", "--model", whisper, "--home", home], capture_output=True, text=True)
            assert r.returncode == 0 and r.stdout.startswith("[voice] " + want), r.stdout + r.stderr
    # コマンドから直接（スレッドの数によらず同じ波形になる。--speed で速さを変えられる）
    outs = []
    for n in ("1", "4"):
        out = os.path.join(tmp, "say%s.wav" % n)
        r = subprocess.run([EXE, "speech", "say", "Hello, world!", "--speed", "1.5", "--out", out, "--home", home], capture_output=True, text=True, env=dict(os.environ, TSUMUGI_THREADS=n))
        assert r.returncode == 0 and "[speech] 「hello world」" in r.stdout, r.stdout + r.stderr
        outs.append(open(out, "rb").read())
    assert outs[0] == outs[1], "the waveform depends on the thread count"


SCENARIOS = {"lan": scenario_lan, "busy": scenario_busy, "apps": scenario_apps, "edit": scenario_edit, "dist": scenario_dist, "core": scenario_core, "peerinfo": scenario_peerinfo, "rank": scenario_rank, "voice": scenario_voice, "speech": scenario_speech}


def main():
    names = sys.argv[1:] or list(SCENARIOS)
    failed = 0
    for n in names:
        tmp = tempfile.mkdtemp(prefix="tsumugi-e2e-")
        t0 = time.time()
        try:
            SCENARIOS[n](tmp)
            print("ok   %s (%.1fs)" % (n, time.time() - t0))
        except Exception as e:
            failed += 1
            print("FAIL %s: %s" % (n, e))
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
