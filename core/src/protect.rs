//! Delete blocklist (PLAN Phase 8). Checked in Rust right before any delete; the UI copy only greys out buttons.

/// Why `path` must never be deleted, or None if it may be (after the user's confirm).
/// Only full paths like `C:\Users\me\Downloads\x.iso`; relative paths and `..` are refused so the check can't be walked around.
pub fn protected(path: &str) -> Option<&'static str> {
    let p = path.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let b = p.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" || p.split('\\').any(|c| c == ".." || c == ".") {
        return Some("not a full path");
    }
    let parts: Vec<&str> = p[3..].split('\\').collect();
    let top = parts[0];
    if parts.len() == 1 && top.is_empty() {
        return Some("a whole drive");
    }
    if matches!(top, "windows" | "recovery" | "boot" | "system volume information")
        || top.starts_with('$')
        || top.starts_with("program files")
        || (top == "programdata" && parts.get(1) == Some(&"microsoft"))
    {
        return Some("a Windows or program folder");
    }
    if parts.len() == 1 && matches!(top, "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "bootmgr" | "programdata" | "users") {
        return Some("a Windows system file or folder");
    }
    if top == "users" && parts.len() == 2 {
        return Some("a whole user profile");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::protected;

    #[test]
    fn blocklist() {
        for p in [
            r"C:\Windows\System32\x.dll",
            r"C:\pagefile.sys",
            r"C:\Program Files (x86)\a",
            r"c:\program files\b",
            r"C:\ProgramData\Microsoft\Windows",
            r"C:\",
            r"C:\Users",
            r"C:\Users\me\",
            r"C:\$Recycle.Bin",
            r"C:\$Recycle.Bin\S-1-5\x.iso",
            r"C:\Recovery\Customizations\USMT.ppkg",
            r"C:\Users\me\..\..\Windows",
            r"Downloads\big.iso",
            "C:/Windows/x",
        ] {
            assert!(protected(p).is_some(), "{p} must be protected");
        }
        for p in [r"C:\Users\me\Downloads\big.iso", r"C:\Users\me\AppData\Local\Temp\jvxobma1", r"D:\games\x.bin", r"C:\ProgramData\Docker"] {
            assert_eq!(protected(p), None, "{p} may be deleted");
        }
    }
}
