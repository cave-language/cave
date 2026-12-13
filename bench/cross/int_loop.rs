// W1: serial multiplicative recurrence. Explicit i32 wrapping to match Cave.
fn main() {
    let mut acc: i32 = 1;
    let mut i: i32 = 0;
    while i < 120_000_000 {
        acc = acc.wrapping_mul(1000003).wrapping_add(i).wrapping_add(7);
        i += 1;
    }
    println!("{}", acc);
}
