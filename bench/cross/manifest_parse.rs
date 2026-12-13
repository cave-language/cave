// W4: small manifest parser. Same single-pass "dep:"-prefix state machine.
fn parse_once(m: &[u8]) -> i32 {
    let mut acc: i32 = 0;
    let (mut col, mut matchpre, mut linelen) = (0i32, true, 0i32);
    for &b in m {
        if b == 10 {
            if matchpre && col >= 4 { acc = acc.wrapping_add(linelen); }
            col = 0; matchpre = true; linelen = 0;
        } else {
            if col == 0 && b != 100 { matchpre = false; }
            if col == 1 && b != 101 { matchpre = false; }
            if col == 2 && b != 112 { matchpre = false; }
            if col == 3 && b != 58 { matchpre = false; }
            col += 1; linelen += 1;
        }
    }
    if matchpre && col >= 4 { acc = acc.wrapping_add(linelen); }
    acc
}
fn main() {
    let manifest: &[u8] = b"entry:src/main.cave\ndep:greet=../greet/src\ndep:format=../fmt/src\ndep:leaf=../leaf/src\ndep:net=../net/src\ndep:json=../json/src\nother:ignored\ndep:time=../time/src";
    let mut acc: i32 = 0;
    for _ in 0..1_000_000 { acc = acc.wrapping_add(parse_once(manifest)); }
    println!("{}", acc);
}
