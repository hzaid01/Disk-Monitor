//! User actions (PLAN Phase 8). Each one runs only after the UI's confirm dialog. Never stops services or edits the registry.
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

/// Windows Update Agent's own pause. shortcut: unverified whether Win 11 honours it (PLAN Phase 8), test before release.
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
    let out = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script]).output().map_err(|e| e.to_string())?;
    if out.status.success() && out.stderr.is_empty() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Current DO background bandwidth limit, percent; 100 = no limit (Windows also reports "no limit" as 0).
pub fn do_bandwidth_pct() -> Result<u8> {
    let pct: u8 = ps("Get-DOPercentageMaxBackgroundBandwidth")?.parse().map_err(|e| format!("{e}"))?;
    Ok(if pct == 0 { 100 } else { pct })
}

/// Limits background Windows Update / Store downloads to `pct` % of bandwidth. Needs admin.
pub fn set_do_bandwidth_pct(pct: u8) -> Result<()> {
    if !(1..=100).contains(&pct) {
        return Err("percent must be 1–100".into());
    }
    ps(&format!("Set-DOPercentageMaxBackgroundBandwidth -Percentage {pct}")).map(|_| ())
}

/// Deletes Delivery Optimization's cached update files (Windows downloads them again if needed). Needs admin.
pub fn clear_do_cache() -> Result<()> {
    ps("Delete-DeliveryOptimizationCache -Force").map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_injection_in_update_id() {
        assert!(super::set_update_hidden("x' OR IsInstalled=1 OR UpdateID='y", true).is_err());
        assert!(super::set_do_bandwidth_pct(0).is_err());
        assert!(super::set_do_bandwidth_pct(101).is_err());
    }
}
