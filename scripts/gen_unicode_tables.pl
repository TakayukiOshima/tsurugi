#!/usr/bin/env perl
# 文字の性質と大文字・小文字の対応の表を生成する（library/std/unicode.tsr）。
# Perl が持つ Unicode 文字データベース（Unicode::UCD）から作る。実行：perl scripts/gen_unicode_tables.pl
use strict;
use warnings;
use Unicode::UCD;
use feature "unicode_strings";

my $ver = Unicode::UCD::UnicodeVersion();
my @props = (
    ['ALPHABETIC', 'Alphabetic', 'Alphabetic'],
    ['LOWERCASE', 'Lowercase', 'Lowercase'],
    ['UPPERCASE', 'Uppercase', 'Uppercase'],
    ['WHITE_SPACE', 'White_Space', 'White_Space'],
    ['NUMERIC', 'N', '一般カテゴリ N（Nd・Nl・No）'],
    ['CASED', 'Cased', 'Cased'],
    ['CASE_IGNORABLE', 'Case_Ignorable', 'Case_Ignorable'],
    ['GRAPHEME_EXTEND', 'Grapheme_Extend', 'Grapheme_Extend（直前の文字に結合する文字）'],
    ['NOT_PRINTABLE', '', '表示できない文字（一般カテゴリ Cc・Cf・Co・Cn・Zl・Zp・Zs。ただし空白 U+0020 を除く）'],
);

sub ranges {
    my ($re) = @_;
    my @r;
    my $s = -1;
    for my $c (0 .. 0x10FFFF) {
        my $in = ($c >= 0xD800 && $c <= 0xDFFF) ? 0 : (chr($c) =~ $re ? 1 : 0);
        if ($in && $s < 0) { $s = $c }
        if (!$in && $s >= 0) { push @r, [$s, $c - 1]; $s = -1 }
    }
    push @r, [$s, 0x10FFFF] if $s >= 0;
    return @r;
}

sub wrap {
    my @x = @_;
    my $out = '';
    my $line = '   ';
    for my $v (@x) {
        if (length($line) + length($v) + 2 > 110) { $out .= "$line\n"; $line = '   ' }
        $line .= " $v,";
    }
    $out .= "$line\n" if $line ne '   ';
    return $out;
}

my $code = <<"HEAD";
//! 文字の性質と大文字・小文字の対応の表（Unicode $ver）。scripts/gen_unicode_tables.pl が生成する。手で編集しない。
//!
//! 性質の表は、性質を持つ文字の閉区間 [先頭, 末尾] を昇順に並べたもの（二分探索で引く）。
//! 大文字・小文字の対応の表は、1文字に対応する文字の連続（先頭, 末尾, 間隔, 差）と、
//! 2〜3文字に対応する文字（ß → SS など）の表に分ける。

/// v が範囲の表 t（[先頭, 末尾] の組の並び）のどれかに入るか
fn in_ranges(t: &[]u32, v: u32) -> bool {
    let mut lo = 0usize
    let mut hi = t.len() / 2
    while lo < hi {
        let mid = (lo + hi) / 2
        if v < t[mid * 2] { hi = mid } else if v > t[mid * 2 + 1] { lo = mid + 1 } else { return true }
    }
    false
}

HEAD

for my $p (@props) {
    my ($name, $prop, $desc) = @$p;
    my $re = $prop eq '' ? qr/(?!\x20)[\p{Cc}\p{Cf}\p{Co}\p{Cn}\p{Zl}\p{Zp}\p{Zs}]/ : qr/\p{$prop}/;
    my @r = ranges($re);
    my $n = 2 * scalar(@r);
    $code .= "/// $desc の文字の範囲\n";
    $code .= "static $name: [$n]u32 = [\n" . wrap(map { ("$_->[0]u32", "$_->[1]u32") } @r) . "]\n\n";
}

# 大文字・小文字の対応
for my $dir (['UPPER', sub { uc($_[0]) }, '大文字'], ['LOWER', sub { lc($_[0]) }, '小文字']) {
    my ($name, $f, $desc) = @$dir;
    my (@single, @multi);
    for my $c (0 .. 0x10FFFF) {
        next if $c >= 0xD800 && $c <= 0xDFFF;
        my $m = $f->(chr($c));
        next if $m eq chr($c);
        if (length($m) == 1) { push @single, [$c, ord($m) - $c] }
        else { push @multi, [$c, map { ord } split //, $m] }
    }
    # 連続（先頭, 末尾, 間隔, 差）にまとめる
    my @runs;
    for my $e (@single) {
        my ($c, $d) = @$e;
        if (@runs) {
            my $r = $runs[-1];
            my $step = $c - $r->[1];
            if ($r->[3] == $d && (($r->[0] == $r->[1] && ($step == 1 || $step == 2)) || $step == $r->[2])) {
                $r->[2] = $step if $r->[0] == $r->[1];
                $r->[1] = $c;
                next;
            }
        }
        push @runs, [$c, $c, 1, $d];
    }
    my $n = 4 * scalar(@runs);
    $code .= "/// ${desc}への1文字の対応：（先頭, 末尾, 間隔, 差）。先頭から間隔ごとの文字 c は c + 差 に対応する\n";
    $code .= "static ${name}_RUNS: [$n]i64 = [\n" . wrap(map { ("$_->[0]i64", "$_->[1]i64", "$_->[2]i64", "$_->[3]i64") } @runs) . "]\n\n";
    my $m = 4 * scalar(@multi);
    $code .= "/// ${desc}への2〜3文字の対応：（文字, 1文字目, 2文字目, 3文字目）。ない文字は 0\n";
    $code .= "static ${name}_MULTI: [$m]u32 = [\n" . wrap(map { my @x = @$_; push @x, 0 while @x < 4; map { "${_}u32" } @x } @multi) . "]\n\n";
}

$code .= <<'TAIL';
/// 英字（Unicode の Alphabetic）か
pub fn is_alphabetic(c: char) -> bool { in_ranges(&ALPHABETIC, c as u32) }
/// 小文字（Unicode の Lowercase）か
pub fn is_lowercase(c: char) -> bool { in_ranges(&LOWERCASE, c as u32) }
/// 大文字（Unicode の Uppercase）か
pub fn is_uppercase(c: char) -> bool { in_ranges(&UPPERCASE, c as u32) }
/// 空白（Unicode の White_Space）か
pub fn is_whitespace(c: char) -> bool { in_ranges(&WHITE_SPACE, c as u32) }
/// 数字（一般カテゴリ Nd・Nl・No）か
pub fn is_numeric(c: char) -> bool { in_ranges(&NUMERIC, c as u32) }
/// 大文字・小文字の区別がある文字（Cased）か
pub fn is_cased(c: char) -> bool { in_ranges(&CASED, c as u32) }
/// 大文字・小文字の判定で読み飛ばす文字（Case_Ignorable）か
pub fn is_case_ignorable(c: char) -> bool { in_ranges(&CASE_IGNORABLE, c as u32) }
/// 直前の文字に結合する文字（Grapheme_Extend）か
pub fn is_grapheme_extend(c: char) -> bool { (c as u32) >= 768u32 && in_ranges(&GRAPHEME_EXTEND, c as u32) }
/// 表示できる文字か（制御文字・書式文字・私用文字・未割当て・空白以外の区切り文字でない。`char.escape_debug` が使う）
pub fn is_printable(c: char) -> bool {
    let v = c as u32
    if v >= 32u32 && v < 127u32 { return true }
    !in_ranges(&NOT_PRINTABLE, v)
}

fn map_single(t: &[]i64, c: char) -> char {
    let v = c as i64
    let mut lo = 0usize
    let mut hi = t.len() / 4
    while lo < hi {
        let mid = (lo + hi) / 2
        if v < t[mid * 4] { hi = mid } else if v > t[mid * 4 + 1] { lo = mid + 1 } else {
            if (v - t[mid * 4]) % t[mid * 4 + 2] == 0i64 {
                // SAFETY: 表の差は Unicode スカラー値どうしの差なので、結果も有効な char である
                return unsafe { std.intrinsics.transmute[u32, char]((v + t[mid * 4 + 3]) as u32) }
            }
            return c
        }
    }
    c
}

fn map_multi(t: &[]u32, c: char) -> Option[[3]char] {
    let v = c as u32
    let mut lo = 0usize
    let mut hi = t.len() / 4
    while lo < hi {
        let mid = (lo + hi) / 2
        if v < t[mid * 4] { hi = mid } else if v > t[mid * 4] { lo = mid + 1 } else {
            // SAFETY: 表の値は Unicode スカラー値か 0 である
            return Some(unsafe { [
                std.intrinsics.transmute[u32, char](t[mid * 4 + 1]),
                std.intrinsics.transmute[u32, char](t[mid * 4 + 2]),
                std.intrinsics.transmute[u32, char](t[mid * 4 + 3]),
            ] })
        }
    }
    None
}

/// c の大文字（1〜3文字。足りない分は '\0'）
pub fn to_upper(c: char) -> [3]char {
    if c >= 'a' && c <= 'z' { return [((c as u32) - 32u32) as u8 as char, '\0', '\0'] }
    if (c as u32) < 128u32 { return [c, '\0', '\0'] }
    match map_multi(&UPPER_MULTI, c) {
        Some(m) => m,
        None => [map_single(&UPPER_RUNS, c), '\0', '\0'],
    }
}

/// c の小文字（1〜3文字。足りない分は '\0'）。語末のシグマは考えない（Σ → σ）
pub fn to_lower(c: char) -> [3]char {
    if c >= 'A' && c <= 'Z' { return [((c as u32) + 32u32) as u8 as char, '\0', '\0'] }
    if (c as u32) < 128u32 { return [c, '\0', '\0'] }
    match map_multi(&LOWER_MULTI, c) {
        Some(m) => m,
        None => [map_single(&LOWER_RUNS, c), '\0', '\0'],
    }
}

/// 大文字・小文字に変換した1〜3文字の並び（反復子）
@derive(Clone)
pub struct CaseMapping {
    chars: [3]char
    i: usize
    n: usize
}

impl CaseMapping {
    pub fn new(chars: [3]char) -> CaseMapping {
        let n = if chars[1] == '\0' { 1usize } else if chars[2] == '\0' { 2usize } else { 3usize }
        CaseMapping { chars: chars, i: 0, n: n }
    }
    fn next(&mut self) -> Option[char] {
        if self.i >= self.n { return None }
        self.i += 1
        Some(self.chars[self.i - 1])
    }
    fn next_back(&mut self) -> Option[char] {
        if self.i >= self.n { return None }
        self.n -= 1
        Some(self.chars[self.n])
    }
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result {
        let mut k = self.i
        while k < self.n {
            f.write_char(self.chars[k])?
            k += 1
        }
        Ok(())
    }
}

/// `char.to_uppercase()` の結果：大文字にした1〜3文字を返す反復子。`{}` で表示すると文字を並べる
@derive(Clone)
pub struct ToUppercase {
    pub m: CaseMapping
}
/// `char.to_lowercase()` の結果：小文字にした1〜2文字を返す反復子。`{}` で表示すると文字を並べる
@derive(Clone)
pub struct ToLowercase {
    pub m: CaseMapping
}

impl std.iter.Iterator for ToUppercase {
    type Item = char
    fn next(&mut self) -> Option[char] { self.m.next() }
}
impl std.iter.DoubleEndedIterator for ToUppercase {
    fn next_back(&mut self) -> Option[char] { self.m.next_back() }
}
impl std.fmt.Display for ToUppercase {
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.m.fmt(f) }
}
impl std.iter.Iterator for ToLowercase {
    type Item = char
    fn next(&mut self) -> Option[char] { self.m.next() }
}
impl std.iter.DoubleEndedIterator for ToLowercase {
    fn next_back(&mut self) -> Option[char] { self.m.next_back() }
}
impl std.fmt.Display for ToLowercase {
    fn fmt(&self, f: &mut std.fmt.Formatter) -> std.fmt.Result { self.m.fmt(f) }
}
TAIL

open my $fh, '>', 'library/std/unicode.tsr' or die;
print $fh $code;
close $fh;
print "Unicode $ver -> library/std/unicode.tsr\n";
