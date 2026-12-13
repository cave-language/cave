// W2: short-lived Vec, runtime-variable length (1..7), contents depend on the
// running accumulator — cannot be scalar-replaced. i32 wrapping to match.
fn main() {
    let mut acc: i32 = 0;
    for _i in 0..2000 {
        for j in 0..1000i32 {
            let mut t: Vec<i32> = Vec::new();
            let m = (j % 7) + 1;
            for k in 0..m {
                t.push(acc.wrapping_add(k));
            }
            let mut s: i32 = 0;
            for p in 0..t.len() {
                s = s.wrapping_add(t[p]);
            }
            acc = acc.wrapping_add(s);
        }
    }
    println!("{}", acc);
}
