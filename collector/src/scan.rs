//! Folder sizes of a drive with a plain std::fs walk (SPIKE_RESULTS row g: C: in 108 s, 13.5 MB). No admin needed.
//! Read-only: never deletes or moves anything.
use std::path::Path;

/// Every folder of at least `min` bytes under `root`, with its size including subfolders, and every file of at least `min_file`.
/// Junctions and symlinks are skipped (no double counting, no loops); unreadable folders count as 0.
pub fn scan(root: &Path, min: i64, min_file: i64) -> (Vec<(String, i64)>, Vec<(String, i64)>) {
    let (mut out, mut files) = (Vec::new(), Vec::new());
    walk(root, min, min_file, &mut out, &mut files);
    (out, files)
}

fn walk(dir: &Path, min: i64, min_file: i64, out: &mut Vec<(String, i64)>, files: &mut Vec<(String, i64)>) -> i64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut total = 0;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        total += if ft.is_dir() {
            walk(&e.path(), min, min_file, out, files)
        } else {
            let len = e.metadata().map_or(0, |m| m.len() as i64);
            if len >= min_file {
                files.push((e.path().to_string_lossy().into_owned(), len));
            }
            len
        };
    }
    if total >= min {
        out.push((dir.to_string_lossy().into_owned(), total));
    }
    total
}

/// Lowers this thread's CPU and disk priority so a full scan doesn't slow the PC down.
pub fn background_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_include_subfolders_and_skip_small_ones() {
        let root = std::env::temp_dir().join(format!("winwatch-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(r"a\b")).unwrap();
        std::fs::create_dir_all(root.join("small")).unwrap();
        std::fs::write(root.join(r"a\b\x.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(root.join(r"a\y.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(root.join(r"small\z.bin"), vec![0u8; 10]).unwrap();
        // A junction back to `a` must not be counted twice (mklink /J needs no admin).
        let ok = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(root.join("loop")).arg(root.join("a")).output().unwrap().status.success();
        assert!(ok, "mklink /J failed");

        let (mut got, files) = super::scan(&root, 1000, 2000);
        got.sort();
        let p = |s: &str| root.join(s).to_string_lossy().into_owned();
        assert_eq!(got, vec![(root.to_string_lossy().into_owned(), 4010), (p("a"), 4000), (p(r"a\b"), 3000)]);
        assert_eq!(files, vec![(p(r"a\b\x.bin"), 3000)], "only files of at least min_file, once");
        let _ = std::fs::remove_dir_all(&root); // test temp dir only
    }
}
