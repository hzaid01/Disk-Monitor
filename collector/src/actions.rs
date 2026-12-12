//! User actions (PLAN Phase 8). Each one runs only after the UI's confirm dialog. Never stops services or edits the registry.
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Networking::BackgroundIntelligentTransferService::{BackgroundCopyManager, IBackgroundCopyManager};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::System::UpdateAgent::{AutomaticUpdates, IAutomaticUpdates, IUpdateSession, UpdateSession};
use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, GUID, HSTRING, w};

use crate::{Result, com_init};

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

/// Starts this exe again elevated (one UAC prompt). The caller exits on Ok.
pub fn relaunch_as_admin() -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), None, None, SW_SHOWNORMAL) };
    if r.0 as isize > 32 { Ok(()) } else { Err("Not restarted (UAC prompt was cancelled?)".into()) }
}

/// Cancels a BITS job (Chrome/Edge/VS updaters). Other users' jobs need admin.
pub fn cancel_bits(job_id: &str) -> Result<()> {
    com_init();
    let id = GUID::try_from(job_id.trim_matches(['{', '}'])).map_err(|_| format!("bad job id {job_id:?}"))?;
    unsafe {
        let mgr: IBackgroundCopyManager = CoCreateInstance(&BackgroundCopyManager, None, CLSCTX_LOCAL_SERVER).map_err(|e| e.to_string())?;
        mgr.GetJob(&id).and_then(|j| j.Cancel()).map_err(|e| e.to_string())
    }
}

/// Hides (skip) or unhides one Windows update by UpdateID. Needs admin. Windows stops offering a hidden update.
pub fn set_update_hidden(update_id: &str, hidden: bool) -> Result<()> {
    // The id goes into a WUA search string: allow only GUID characters.
    if update_id.len() != 36 || !update_id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(format!("bad update id {update_id:?}"));
    }
    com_init();
    unsafe {
        let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let searcher = session.CreateUpdateSearcher().map_err(|e| e.to_string())?;
        searcher.SetOnline(VARIANT_BOOL::from(false)).map_err(|e| e.to_string())?; // local metadata is enough and fast
        let list = searcher.Search(&BSTR::from(format!("UpdateID='{update_id}'"))).and_then(|r| r.Updates()).map_err(|e| e.to_string())?;
        if list.Count().unwrap_or(0) == 0 {
            return Err("update not found".into());
        }
        list.get_Item(0).and_then(|u| u.SetIsHidden(VARIANT_BOOL::from(hidden))).map_err(|e| e.to_string())
    }
}

/// Windows Update Agent's own pause.
pub fn pause_updates() -> Result<()> {
    com_init();
    unsafe {
        let au: IAutomaticUpdates = CoCreateInstance(&AutomaticUpdates, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        au.Pause().map_err(|e| e.to_string())
    }
}

pub fn open_update_settings() -> Result<()> {
    Command::new("explorer").arg("ms-settings:windowsupdate").spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Runs one documented DeliveryOptimization cmdlet. Rare user actions only, never on a poll.
fn ps(script: &str) -> Result<String> {
    // CREATE_NO_WINDOW: from the GUI app, powershell.exe would otherwise flash a console window.
    // ErrorActionPreference=Stop: any failed cmdlet in "A; B" ends the script with exit code 1, so the exit code is the verdict
    // (stderr also carries harmless warnings and progress text).
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("$ErrorActionPreference = 'Stop'; {script}")])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { format!("PowerShell failed ({})", out.status) } else { err })
    }
}

/// Current DO background limits: (absolute KB/s, percent of DO's measured bandwidth); 0 = not set. No admin needed.
pub fn do_bandwidth() -> Result<(u32, u8)> {
    let out = ps(r#"$c = Get-DOConfig; "$($c.DownBackLimitBps) $($c.DownBackLimitPct)""#)?;
    let (kbs, pct) = out.split_once(' ').ok_or_else(|| format!("unexpected Get-DOConfig output {out:?}"))?;
    Ok((kbs.parse().map_err(|e| format!("{e}"))?, pct.parse().map_err(|e| format!("{e}"))?))
}

/// Limits background Windows Update / Store / Office downloads to `kbs` KB/s; 0 = no limit. Needs admin.
/// Absolute, not a percent: the percent is of DO's own bandwidth estimate, and 10% left a live 4.8 GB Windows Update at
/// 1.2–3 MB/s (2026-12-09). A percent also applies on top of the absolute value, so it is set to 100
/// (`-Reset` brought back an old 45% on this PC instead of clearing it).
pub fn set_do_bandwidth_kbs(kbs: u32) -> Result<()> {
    if kbs > 1_000_000 {
        return Err("limit must be at most 1,000,000 KB/s".into());
    }
    let cmd = if kbs == 0 {
        "Set-DOPercentageMaxBackgroundBandwidth -MaxBackgroundBandwidthPercentage 100; Set-DOMaxBackgroundBandwidth -Reset".to_string()
    } else {
        format!("Set-DOPercentageMaxBackgroundBandwidth -MaxBackgroundBandwidthPercentage 100; Set-DOMaxBackgroundBandwidth -MaxBackgroundBandwidth {kbs}")
    };
    ps(&cmd).map(|_| ())
}

/// Bytes of finished update files Delivery Optimization keeps to share with other PCs. No admin needed.
pub fn do_cache_bytes() -> Result<i64> {
    ps("(Get-DeliveryOptimizationPerfSnap).CacheSizeBytes")?.parse().map_err(|e| format!("{e}"))
}

/// Deletes Delivery Optimization's cached update files (Windows downloads them again if needed). Needs admin.
pub fn clear_do_cache() -> Result<()> {
    ps("Delete-DeliveryOptimizationCache -Force").map(|_| ())
}

/// Deletes a file or folder permanently (no Recycle Bin), after the blocklist check. The only delete in WinWatch.
/// A junction or symlink is removed as a link; std's remove_dir_all never follows one, so its target stays.
pub fn delete_path(path: &str) -> Result<()> {
    if let Some(why) = winwatch_core::protected(path) {
        return Err(format!("WinWatch never deletes {why}: {path}"));
    }
    let ft = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?.file_type();
    // The text check alone can be walked around with a short name (C:\PROGRA~1) or a junction in a parent folder:
    // check the real path too. A link itself is deleted as a link, so only its parent is resolved.
    let real = if ft.is_symlink() {
        let p = std::path::Path::new(path);
        let parent = p.parent().ok_or("no parent folder")?;
        std::fs::canonicalize(parent).map_err(|e| e.to_string())?.join(p.file_name().ok_or("no file name")?)
    } else {
        std::fs::canonicalize(path).map_err(|e| e.to_string())?
    };
    let real = real.to_string_lossy();
    let real = real.strip_prefix(r"\\?\").unwrap_or(&real); // a \\?\UNC\ path stays "not a full path" and is refused
    if let Some(why) = winwatch_core::protected(real) {
        return Err(format!("WinWatch never deletes {why}: {path} (really {real})"));
    }
    let r = if ft.is_dir() {
        std::fs::remove_dir_all(path)
    } else if ft.is_symlink() {
        std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
    } else {
        std::fs::remove_file(path)
    };
    r.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn delete_keeps_junction_targets_and_refuses_system_paths() {
        let root = std::env::temp_dir().join(format!("winwatch-del-test-{}", std::process::id()));
        let (victim, keep) = (root.join("victim"), root.join("keep"));
        std::fs::create_dir_all(victim.join("sub")).unwrap();
        std::fs::create_dir_all(&keep).unwrap();
        std::fs::write(victim.join(r"sub\a.bin"), b"x").unwrap();
        std::fs::write(keep.join("precious.txt"), b"x").unwrap();
        let junction = |at: &std::path::Path| {
            assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(at).arg(&keep).output().unwrap().status.success());
        };
        junction(&victim.join("link"));
        junction(&root.join("link2"));
        let s = |p: &std::path::Path| p.to_string_lossy().into_owned();

        super::delete_path(&s(&victim)).unwrap();
        assert!(!victim.exists());
        super::delete_path(&s(&root.join("link2"))).unwrap();
        assert!(!root.join("link2").exists());
        assert!(keep.join("precious.txt").exists(), "junction target untouched");
        assert!(super::delete_path(r"C:\Windows\System32\drivers\etc\hosts").unwrap_err().contains("never deletes"));
        // Bypasses of the text check: a junction in a parent folder, and an 8.3 short name.
        assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(root.join("win")).arg(r"C:\Windows").output().unwrap().status.success());
        assert!(super::delete_path(&s(&root.join(r"win\System32\drivers\etc\hosts"))).unwrap_err().contains("never deletes"));
        if std::path::Path::new(r"C:\PROGRA~1").exists() {
            assert!(super::delete_path(r"C:\PROGRA~1").unwrap_err().contains("never deletes"));
        }
        super::delete_path(&s(&root)).unwrap(); // test temp dir only; the C:\Windows junction is removed as a link
    }


    #[test]
    fn rejects_injection_in_update_id() {
        assert!(super::set_update_hidden("x' OR IsInstalled=1 OR UpdateID='y", true).is_err());
        assert!(super::set_do_bandwidth_kbs(1_000_001).is_err());
    }
}
