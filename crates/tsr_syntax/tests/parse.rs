use tsr_diag::Diags;

fn parse_ok(src: &str) -> tsr_syntax::ast::File {
    let d = Diags::default();
    let f = tsr_syntax::parse_file(src, 0, &d);
    let errs = d.take();
    assert!(errs.is_empty(), "errors: {:#?}", errs);
    f
}

#[test]
fn sample_from_design() {
    let f = parse_ok(r#"
use std.fmt

@derive(Eq, Debug)
enum ParseError {
    Empty
    OutOfRange(u32)
}

pub fn parse_port(s: &str) -> Result[u16, ParseError] {
    if s.is_empty() { return Err(ParseError.Empty) }
    let n = s.parse[u32]()?
    if n > 65535 { return Err(ParseError.OutOfRange(n)) }
    Ok(n as u16)
}

@test
fn rejects_large_port() {
    assert(parse_port("70000") == Err(ParseError.OutOfRange(70000)))
}

fn chain(users: Vec[User]) {
    let names = users
        .filter(|u| u.active)
        .map(|u| u.name)
    let v = Vec[i32].new()
    match x {
        Some(p) => p,
        None => 0
    }
    if a { b } else { c }
}
struct Parser['a] { src: &'a str }
fn zeros[comptime N: usize]() -> [N]f64 { [0.0; N] }
"#);
    assert_eq!(f.items.len(), 7);
}

#[test]
fn chained_comparison_is_error() {
    let d = Diags::default();
    tsr_syntax::parse_file("fn f() { let x = a < b < c }", 0, &d);
    let e = d.take();
    assert!(e.iter().any(|d| d.code == "E0014"));
}
