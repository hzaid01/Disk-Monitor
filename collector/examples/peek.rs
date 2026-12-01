//! Prints what the readers see right now: `cargo run -p winwatch-collector --example peek`
fn main() {
    println!("admin: {}", winwatch_collector::is_admin());
    match winwatch_collector::read_do() {
        Ok(v) => { println!("DO: {} jobs", v.len()); for d in v.iter().take(3) { println!("  {} | {} | {}/{} | {}", winwatch_core::name(d), d.state, d.bytes_done, d.bytes_total, d.url_host); } }
        Err(e) => println!("DO error: {e}"),
    }
    match winwatch_collector::read_bits() {
        Ok((v, all)) => println!("BITS: {} jobs (all users: {all}), unfinished: {}", v.len(), v.iter().filter(|d| d.state != "Transferred" && d.state != "Acknowledged").count()),
        Err(e) => println!("BITS error: {e}"),
    }
    println!("DO bandwidth limit: {:?}", winwatch_collector::do_bandwidth_pct());
    let t = std::time::Instant::now();
    match winwatch_collector::read_updates() {
        Ok(v) => { println!("Windows Update: {} pending in {:?}", v.len(), t.elapsed()); for u in &v { println!("  {} | {} | downloaded {} | hidden {} | {} bytes", u.id, u.title, u.is_downloaded, u.is_hidden, u.max_download_bytes); } }
        Err(e) => println!("WU error: {e}"),
    }
}
