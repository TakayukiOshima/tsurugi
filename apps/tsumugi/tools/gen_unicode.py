#!/usr/bin/env python3
"""src/common/unicode.tsr を作る（トークナイザの前処理で使う Unicode の文字種の表）。

  python3 tools/gen_unicode.py > src/common/unicode.tsr

\\p{L}・\\p{N} は Python の unicodedata の一般カテゴリ、\\s は Unicode の White_Space プロパティ。
"""
import unicodedata


def ranges(pred):
    out, start = [], None
    for cp in range(0x110001):
        ok = cp < 0x110000 and pred(cp)
        if ok and start is None:
            start = cp
        if not ok and start is not None:
            out.append((start, cp - 1))
            start = None
    return out


def table(name, rs):
    flat = [x for r in rs for x in r]
    lines = ["    " + ", ".join("%d" % x for x in flat[i:i + 16]) + "," for i in range(0, len(flat), 16)]
    return "static %s: [%d]u32 = [\n%s\n]\n" % (name, len(flat), "\n".join(lines))


letters = ranges(lambda c: unicodedata.category(chr(c)) in ("Lu", "Ll", "Lt", "Lm", "Lo"))
numbers = ranges(lambda c: unicodedata.category(chr(c)) in ("Nd", "Nl", "No"))
ws = sorted([0x9, 0xA, 0xB, 0xC, 0xD, 0x20, 0x85, 0xA0, 0x1680] + list(range(0x2000, 0x200B)) + [0x2028, 0x2029, 0x202F, 0x205F, 0x3000])
spaces = []
for c in ws:
    if spaces and spaces[-1][1] == c - 1:
        spaces[-1] = (spaces[-1][0], c)
    else:
        spaces.append((c, c))

print("//! Unicode の文字種（トークナイザの前処理の正規表現 \\p{L}・\\p{N}・\\s）。")
print("//! Python の unicodedata（Unicode %s）から生成した範囲の表（開始・終了の組を並べたもの）。生成：tools/gen_unicode.py" % unicodedata.unidata_version)
print()
print(table("LETTER", letters))
print(table("NUMBER", numbers))
print(table("SPACE", spaces), end="")
print('''
fn in_table(t: &[]u32, c: u32) -> bool {
    // 二分探索：c 以下の開始のうち最後のもの
    let n = t.len() / 2
    let mut lo = 0usize
    let mut hi = n
    while lo < hi {
        let mid = (lo + hi) / 2
        if t[2 * mid] <= c { lo = mid + 1 } else { hi = mid }
    }
    lo > 0 && c <= t[2 * (lo - 1) + 1]
}

/// \\p{L}（Lu・Ll・Lt・Lm・Lo）
pub fn is_letter(c: u32) -> bool { if c < 128 { (c >= 65 && c <= 90) || (c >= 97 && c <= 122) } else { in_table(&LETTER, c) } }
/// \\p{N}（Nd・Nl・No）
pub fn is_number(c: u32) -> bool { if c < 128 { c >= 48 && c <= 57 } else { in_table(&NUMBER, c) } }
/// \\s（White_Space）
pub fn is_space(c: u32) -> bool { in_table(&SPACE, c) }

@test
fn unicode_classes() {
    assert(is_letter(97) && is_letter(12354) && is_letter(28450) && !is_letter(48) && !is_letter(32) && !is_letter(12290))
    assert(is_number(48) && is_number(65297) && is_number(8544) && !is_number(97))
    assert(is_space(32) && is_space(10) && is_space(12288) && !is_space(97) && !is_space(8203))
}''')
