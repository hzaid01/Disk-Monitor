//! What explains the disk change between two samples: `cargo run -p winwatch-core --example growth -- <db> <from_sample> <to_sample>`
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [db, from, to] = &a[..] else { return eprintln!("usage: growth <db> <from_sample> <to_sample>") };
    let conn = winwatch_core::open_ro(db).expect("open db");
    let g = winwatch_core::growth(&conn, from.parse().unwrap(), to.parse().unwrap(), 5).expect("query");
    println!("C: free dropped by {} MB", g.free_drop / 1_048_576);
    println!("folders:");
    g.folders.iter().for_each(|(p, b)| println!("  {:>8} MB  {p}", b / 1_048_576));
    println!("files:");
    g.files.iter().for_each(|(p, b)| println!("  {:>8} MB  {p}", b / 1_048_576));
}
