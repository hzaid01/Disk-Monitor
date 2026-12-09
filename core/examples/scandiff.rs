//! Which folders grew between two folder scans: `cargo run -p winwatch-core --example scandiff -- <db> <scan_a> <scan_b>`
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [db, x, y] = &a[..] else { return eprintln!("usage: scandiff <db> <scan_a> <scan_b>") };
    let conn = winwatch_core::open_ro(db).expect("open db");
    for (p, b) in winwatch_core::scan_diff(&conn, x.parse().unwrap(), y.parse().unwrap(), 8).expect("query") {
        println!("{:>8} MB  {p}", b / 1_048_576);
    }
}
