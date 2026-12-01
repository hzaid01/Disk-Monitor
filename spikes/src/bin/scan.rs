//! Spike (g): plain std::fs walk of a drive. Sums file sizes, counts unreadable dirs, prints time and RAM.
//! Usage: scan [root]   (default C:\)
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;
use windows::Win32::System::{ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS}, Threading::GetCurrentProcess};

fn main() {
    let root = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| r"C:\".into()));
    let t = Instant::now();
    let (mut files, mut bytes, mut denied) = (0u64, 0u64, 0u64);
    let mut top: HashMap<String, u64> = HashMap::new(); // size per top-level folder
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { denied += 1; continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() { continue } // junctions/symlinks: skip, avoids double counting and loops
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(m) = e.metadata() {
                files += 1;
                bytes += m.len();
                let rel = e.path().strip_prefix(&root).ok().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
                *top.entry(rel).or_default() += m.len();
            }
        }
    }
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).unwrap() };
    println!("scanned {} in {:?}: {files} files, {:.1} GB, {denied} unreadable dirs, peak RAM {:.1} MB", root.display(), t.elapsed(), bytes as f64 / 1e9, c.PeakWorkingSetSize as f64 / 1e6);
    let mut v: Vec<_> = top.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (name, b) in v.iter().take(8) { println!("  {:>7.1} GB  {name}", *b as f64 / 1e9); }
}
