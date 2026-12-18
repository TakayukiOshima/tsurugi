//! ドキュメント内テスト（T-09、§15.5.3）：`///`・`//!` の中のコードブロックをテストにする。
//!
//! - 言語の指定がないか `tsurugi`・`tsr` のブロックが対象。`ignore`・`compile_fail`・他の言語は飛ばし、
//!   `no_run` は型検査だけ、`should_panic` はパニックすれば成功とする。
//! - `# ` で始まる行は文書には出ないがテストには含まれる（準備のコードを隠す）。
//! - ブロックごとに、元のファイルのモジュールの子モジュール `__doctest_<行>` を作り、`use <モジュール>.*` で
//!   公開された項目を取り込む（文書の例は公開 API を使う）。
//! - ブロックの中に `fn main` があれば項目の並びとみなして `main()` を呼ぶ。項目（`fn`・`struct`・`use` など）と文が
//!   混ざっていれば、項目はモジュールに、文はテスト関数に置く。
//! - コードの行は元のファイルと同じ行番号に置くので、診断・パニックの位置は元のファイルの行を指す。

pub struct DocTest {
    /// 開きのフェンスの行（1 始まり）
    pub line: usize,
    /// 説明している項目の名前（`//!` はモジュール）
    pub item: String,
    /// (行番号, コード)
    pub code: Vec<(usize, String)>,
    pub no_run: bool,
    pub should_panic: bool,
}

fn doc_content(line: &str) -> Option<(&'static str, String)> {
    let t = line.trim_start();
    let (kind, rest) = if let Some(r) = t.strip_prefix("///") {
        if r.starts_with('/') {
            return None;
        }
        ("///", r)
    } else if let Some(r) = t.strip_prefix("//!") {
        ("//!", r)
    } else {
        return None;
    };
    Some((kind, rest.strip_prefix(' ').unwrap_or(rest).to_string()))
}

fn item_name(lines: &[&str], from: usize) -> String {
    for l in lines.iter().skip(from) {
        let t = l.trim();
        if t.is_empty() || t.starts_with('@') || t.starts_with("//") {
            continue;
        }
        let mut words = t.split(|c: char| c.is_whitespace() || c == '(' || c == '[' || c == '{' || c == ':' || c == '<');
        let mut w = words.next().unwrap_or("");
        while matches!(w, "pub" | "unsafe" | "async" | "extern" | "\"C\"") {
            w = words.next().unwrap_or("");
        }
        if w == "impl" {
            let rest: String = t["impl".len()..].trim_start().chars().skip_while(|c| *c == '[' || *c != ' ' && !c.is_alphanumeric()).collect();
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            return if name.is_empty() { "impl".into() } else { name };
        }
        if matches!(w, "fn" | "struct" | "enum" | "trait" | "type" | "const" | "static") {
            let name: String = words.next().unwrap_or("").chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !name.is_empty() {
                return name;
            }
        }
        return "item".into();
    }
    "item".into()
}

/// ファイルの本文からドキュメント内テストを取り出す
pub fn extract(text: &str) -> Vec<DocTest> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        let Some((kind, _)) = doc_content(lines[i]) else {
            i += 1;
            continue;
        };
        // 同じ種類のドキュメントコメントが続く範囲
        let start = i;
        while i < lines.len() && doc_content(lines[i]).map(|(k, _)| k == kind).unwrap_or(false) {
            i += 1;
        }
        let end = i;
        let item = if kind == "//!" { "module".to_string() } else { item_name(&lines, end) };
        let mut j = start;
        while j < end {
            let (_, c) = doc_content(lines[j]).unwrap();
            let ct = c.trim_start();
            if let Some(info) = ct.strip_prefix("```") {
                let fence_line = j + 1;
                let flags: Vec<String> = info.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
                let is_code = flags.iter().all(|f| matches!(f.as_str(), "tsurugi" | "tsr" | "no_run" | "should_panic" | "ignore" | "compile_fail"));
                let skip = !is_code || flags.iter().any(|f| f == "ignore" || f == "compile_fail");
                let mut code = vec![];
                j += 1;
                while j < end {
                    let (_, c) = doc_content(lines[j]).unwrap();
                    if c.trim_start().starts_with("```") {
                        break;
                    }
                    let shown = if c == "#" { String::new() } else if let Some(h) = c.strip_prefix("# ") { h.to_string() } else { c };
                    code.push((j + 1, shown));
                    j += 1;
                }
                if !skip && code.iter().any(|(_, l)| !l.trim().is_empty()) {
                    out.push(DocTest {
                        line: fence_line,
                        item: item.clone(),
                        code,
                        no_run: flags.iter().any(|f| f == "no_run"),
                        should_panic: flags.iter().any(|f| f == "should_panic"),
                    });
                }
            }
            j += 1;
        }
    }
    out
}

fn uses_try(code: &[(usize, String)]) -> bool {
    code.iter().any(|(_, l)| {
        let t = l.trim_end();
        t.ends_with('?') || t.contains(")?") || t.contains("]?")
    })
}

fn is_item_start(l: &str) -> bool {
    if l.starts_with(char::is_whitespace) {
        return false;
    }
    let first = l.split_whitespace().next().unwrap_or("");
    matches!(first, "fn" | "pub" | "struct" | "enum" | "trait" | "impl" | "type" | "const" | "static" | "use" | "unsafe" | "async" | "extern")
        || first.starts_with("impl[")
        || first.starts_with('@')
}

/// 1つのドキュメント内テストのソース（元のファイルと行番号をそろえる）
pub fn render(dt: &DocTest, use_path: &str) -> String {
    let fname = format!("doctest_{}", dt.item.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect::<String>());
    let attrs = if dt.no_run {
        String::new()
    } else if dt.should_panic {
        "@should_panic @test ".to_string()
    } else {
        "@test ".to_string()
    };
    let vis = if dt.no_run { "pub " } else { "" };
    let last = dt.code.last().map(|c| c.0).unwrap_or(dt.line) + 1;
    let mut lines: Vec<String> = vec![String::new(); last + 2];
    let has_main = dt.code.iter().any(|(_, l)| l.starts_with("fn main(") || l.starts_with("fn main ("));
    // 項目の行を見分ける（列 0 で項目の語から始まり、字下げした行・`}` が続く間）
    let mut is_item = vec![false; dt.code.len()];
    let mut in_item = false;
    for (k, (_, l)) in dt.code.iter().enumerate() {
        if is_item_start(l) {
            in_item = true;
        } else if !l.is_empty() && !l.starts_with(char::is_whitespace) && !l.starts_with('}') {
            in_item = false;
        }
        is_item[k] = in_item || (l.is_empty() && in_item);
    }
    let any_item = is_item.iter().any(|x| *x);
    let header = format!("use {}.*", use_path);
    if has_main {
        lines[dt.line - 1] = header;
        for (n, l) in &dt.code {
            lines[n - 1] = l.clone();
        }
        lines[last - 1] = format!("{}{}fn {}() {{ main() }}", attrs, vis, fname);
    } else if !any_item {
        // `?` を使う例は Result[(), String] を返すクロージャの中で実行する
        if uses_try(&dt.code) {
            lines[dt.line - 1] = format!("{}; fn __doc_body() -> Result[(), String] {{", header);
            lines[last - 1] = format!("Ok(()) }}; {}{}fn {}() {{ __doc_body().unwrap() }}", attrs, vis, fname);
        } else {
            lines[dt.line - 1] = format!("{}; {}{}fn {}() {{", header, attrs, vis, fname);
            lines[last - 1] = "}".into();
        }
        for (n, l) in &dt.code {
            lines[n - 1] = l.clone();
        }
    } else {
        lines[dt.line - 1] = header;
        let mut stmts = vec![];
        for (k, (n, l)) in dt.code.iter().enumerate() {
            if is_item[k] {
                lines[n - 1] = l.clone();
            } else {
                stmts.push(l.clone());
            }
        }
        lines[last - 1] = format!("{}{}fn {}() {{", attrs, vis, fname);
        for s in stmts {
            lines.push(s);
        }
        lines.push("}".into());
    }
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

/// 文書に出すときに、コードブロックの中の `# ` で始まる隠し行を除く
pub fn strip_hidden(doc: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for l in doc.lines() {
        let t = l.trim_start();
        if let Some(info) = t.strip_prefix("```") {
            if in_code {
                in_code = false;
            } else {
                in_code = info.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).all(|f| matches!(f, "tsurugi" | "tsr" | "no_run" | "should_panic" | "ignore" | "compile_fail"));
            }
        } else if in_code && (t == "#" || t.starts_with("# ")) {
            continue;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}
