//! Collector v0 (PLAN Phase 2): every `--interval` seconds write one sample (downloads, C: free space, watch-list sizes) to SQLite.
//! Usage: collector [--interval SECS] [--db PATH] [--once] [--scan] [--background]   (--scan: one folder scan of C:, then exit; --background: tray only, no window)
// Started by a Task Scheduler task at sign-in: no console window in release builds (logs still go to a redirected stderr).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod tray;

use winwatch_core::{BIG_FILE_BYTES, DiskSample, Download, FileSize, SCAN_MIN_BYTES, insert_sample, insert_scan, last_scan_ts, open_rw, prune};

const SCAN_EVERY: i64 = 86_400; // PLAN Phase 6: once a day
const KEEP_SECS: i64 = 90 * 86_400;

/// Full folder scan of C: at background priority, saved as one `scans` row. Takes minutes; runs on its own thread.
fn run_scan(db: &str) {
    winwatch_collector::background_priority();
    let t = std::time::Instant::now();
    let (folders, files) = winwatch_collector::scan(std::path::Path::new(r"C:\"), SCAN_MIN_BYTES, BIG_FILE_BYTES);
    let secs = t.elapsed().as_secs_f64();
    // Old data goes once a day, right after the scan: 90 days of samples, the last 30 scans.
    match open_rw(db).and_then(|mut c| insert_scan(&mut c, now(), "C:", secs, &folders, &files).and_then(|id| prune(&mut c, now() - KEEP_SECS, 30).map(|_| id))) {
        Ok(id) => log(format_args!(
            "scan {id}: {} folders >= 10 MB, {} files >= 100 MB, C:\\ holds {} MB in files, {secs:.0} s",
            folders.len(),
            files.len(),
            folders.iter().find(|f| f.0 == r"C:\").map_or(0, |f| f.1 / 1_048_576)
        )),
        Err(e) => log(format_args!("scan save failed: {e}")),
    }
}

// Big system files every Windows PC has; a missing one is just skipped.
const WATCH: &[&str] = &[r"C:\hiberfil.sys", r"C:\pagefile.sys", r"C:\swapfile.sys"];

/// To stderr and to %ProgramData%\WinWatch\collector.log: a release build started by the sign-in task has no console.
fn log(msg: impl std::fmt::Display) {
    use std::io::Write;
    static FILE: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    let line = format!("{} {msg}\n", now());
    eprint!("{line}");
    let file = FILE.get_or_init(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("ProgramData")?).join("WinWatch");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join("collector.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
            let _ = std::fs::rename(&path, dir.join("collector.old.log")); // keep the log at most ~2 MB
        }
        std::fs::OpenOptions::new().create(true).append(true).open(path).ok().map(std::sync::Mutex::new)
    });
    if let Some(Ok(mut f)) = file.as_ref().map(|m| m.lock()) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Logs the error and exits with code 1, so the sign-in task counts it as a failure and restarts the collector.
fn die(msg: impl std::fmt::Display) -> ! {
    log(format_args!("fatal: {msg}"));
    std::process::exit(1)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn disk(volume: &str) -> Option<DiskSample> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let root = windows::core::HSTRING::from(format!("{volume}\\"));
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None) }.ok()?;
    Some(DiskSample { volume: volume.into(), free_bytes: free as i64, total_bytes: total as i64 })
}

/// One poll cycle. A failing source is logged and skipped so the rest of the sample is still written.
fn sample() -> (Vec<Download>, Vec<DiskSample>, Vec<FileSize>) {
    let mut dl = Vec::new();
    match winwatch_collector::read_do() {
        Ok(v) => dl.extend(v),
        Err(e) => log(format_args!("DO read failed: {e}")),
    }
    match winwatch_collector::read_bits() {
        Ok((v, _)) => dl.extend(v),
        Err(e) => log(format_args!("BITS read failed: {e}")),
    }
    let disks: Vec<_> = disk("C:").into_iter().collect();
    if disks.is_empty() {
        log("C: free space read failed");
    }
    let files = WATCH
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok().map(|m| FileSize { path: (*p).into(), bytes: m.len() as i64 }))
        .collect();
    (dl, disks, files)
}

/// Runs the collector as a `--worker` child and starts it again after a crash.
/// Task Scheduler's own restart-on-failure only covers a failed launch, not a process that dies later.
fn supervise(args: &[String]) {
    let exe = std::env::current_exe().unwrap_or_else(|e| die(e));
    let mut extra = vec!["--worker"];
    let mut quick_fails = 0;
    loop {
        let started = std::time::Instant::now();
        match std::process::Command::new(&exe).args(&args[1..]).args(&extra).status() {
            Ok(s) if s.success() => return, // quit from the tray, or another collector already runs
            Ok(s) => log(format_args!("collector stopped ({s}), restarting in 30 s")),
            Err(e) => die(format_args!("cannot start the collector: {e}")),
        }
        quick_fails = if started.elapsed() < Duration::from_secs(300) { quick_fails + 1 } else { 1 };
        if quick_fails >= 5 {
            die("the collector crashed 5 times in a row within 5 minutes of starting; giving up until the next sign-in");
        }
        extra = vec!["--worker", "--background"]; // a restart must not open the UI again
        std::thread::sleep(Duration::from_secs(30));
    }
}

fn main() {
    // panic = "abort" in release: the hook is the only place a panic's message can be kept.
    std::panic::set_hook(Box::new(|info| log(format_args!("panic: {info}"))));
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let interval: u64 = arg("--interval").map_or(600, |s| s.parse().unwrap_or_else(|_| die("--interval must be seconds")));
    let db = arg("--db").unwrap_or_else(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| die("LOCALAPPDATA not set"))).join("WinWatch");
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| die(format_args!("cannot create {}: {e}", dir.display())));
        dir.join("winwatch.db").to_string_lossy().into_owned()
    });
    let once = args.iter().any(|a| a == "--once");
    if args.iter().any(|a| a == "--scan") {
        return run_scan(&db);
    }
    if !once && !args.iter().any(|a| a == "--worker") {
        return supervise(&args);
    }
    // One collector per PC: a second one would stop the first one's ETW session (same name) and write duplicate samples.
    // The handle is never closed, so Windows holds the mutex until this process exits.
    let _single = unsafe { windows::Win32::System::Threading::CreateMutexW(None, false, windows::core::w!(r"Global\WinWatchCollector")) };
    if unsafe { windows::Win32::Foundation::GetLastError() } == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
        return log("another collector is already running, exiting");
    }
    if !once {
        // `--background` = started by the sign-in task: tray only. Started by the user: open the UI too.
        tray::start(!args.iter().any(|a| a == "--background"));
    }
    let scanning = Arc::new(AtomicBool::new(false));

    let mut conn = open_rw(&db).unwrap_or_else(|e| die(format_args!("cannot open {db}: {e}")));
    let admin = winwatch_collector::is_admin();
    log(format_args!("collector started: db={db} interval={interval}s admin={admin}"));
    // Per-process network needs admin (ETW); without it the rest still runs.
    let net = if admin {
        winwatch_collector::NetTrace::start().map_err(|e| log(format_args!("network per process off: ETW failed: {e}"))).ok()
    } else {
        log("network per process off: not running as admin");
        None
    };
    // Which files changed (USN journal) also needs admin; the daily folder scan (Phase 6) works without it.
    let mut journal = if admin { winwatch_collector::UsnJournal::open().map_err(|e| log(format_args!("file changes off: {e}"))).ok() } else { None };
    loop {
        let t = std::time::Instant::now();
        let (dl, disks, files) = sample();
        let traffic = net.as_ref().map_or_else(Vec::new, |n| n.take());
        let usn = journal.as_mut().and_then(|j| {
            let cursor = winwatch_core::usn_cursor(&conn).map_err(|e| log(format_args!("USN cursor read failed: {e}"))).ok()?;
            match j.read(cursor) {
                Ok((b, note)) => {
                    note.map(log);
                    Some(b)
                }
                Err(e) => {
                    log(format_args!("USN read failed: {e}"));
                    None
                }
            }
        });
        match insert_sample(&mut conn, now(), &dl, &disks, &files, &traffic, usn.as_ref()) {
            Ok(id) => log(format_args!(
                "sample {id}: {} downloads ({} active), {} processes on network{}, {} changed files, C: free {} MB, {} watch files, {:?}",
                dl.len(),
                dl.iter().filter(|d| active(std::slice::from_ref(d))).count(),
                traffic.len(),
                traffic.first().map_or(String::new(), |n| format!(" (top: {} [{}] in {} KB)", n.process, n.services, n.bytes_in / 1024)),
                usn.as_ref().map_or(0, |b| b.changes.len()),
                disks.first().map_or(-1, |d| d.free_bytes / 1_048_576),
                files.len(),
                t.elapsed()
            )),
            Err(e) => log(format_args!("DB write failed: {e}")),
        }
        if once {
            break;
        }
        let due = last_scan_ts(&conn).map(|t| t.is_none_or(|t| now() - t >= SCAN_EVERY)).unwrap_or(false);
        if due && !scanning.swap(true, Ordering::SeqCst) {
            let (db, busy) = (db.clone(), scanning.clone());
            log("folder scan of C: started (background priority)");
            std::thread::spawn(move || {
                run_scan(&db);
                busy.store(false, Ordering::SeqCst);
            });
        }
        // PLAN Phase 3 fast poll: follow a running download every 10 s, back to the normal interval when none runs.
        std::thread::sleep(Duration::from_secs(if active(&dl) { FAST.min(interval) } else { interval }));
    }
}

const FAST: u64 = 10;

/// A download is moving right now. DO "Caching" is a leftover partial file and BITS "Queued" can wait for days, so neither counts.
fn active(dl: &[Download]) -> bool {
    dl.iter().any(|d| matches!(d.state.as_str(), "Downloading" | "Transferring" | "Connecting"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(state: &str) -> Download {
        Download { source: "do", source_id: String::new(), display_name: String::new(), caller: String::new(), url_host: String::new(), bytes_done: 0, bytes_total: 0, state: state.into(), priority: String::new(), raw_json: String::new() }
    }

    #[test]
    fn fast_poll_only_for_moving_downloads() {
        assert!(!active(&[]));
        assert!(!active(&[job("Caching"), job("Queued"), job("Transferred"), job("Paused")]));
        assert!(active(&[job("Caching"), job("Downloading")]));
        assert!(active(&[job("Transferring")]));
    }
}
