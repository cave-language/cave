// W3: two long-lived Vecs grown interleaved (3,000,000 pushes each).
fn main() {
    let mut a: Vec<i32> = Vec::new();
    let mut b: Vec<i32> = Vec::new();
    for i in 0..3_000_000i32 {
        a.push(i);
        b.push(-i);
    }
    println!("{}", a[2_999_999] + b[2_999_999]);
    println!("{}", a[0] + b[0]);
}
