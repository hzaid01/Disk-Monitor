#![allow(non_snake_case, non_camel_case_types)]
use serde::{Deserialize, Serialize};
use windows::Win32::Networking::BackgroundIntelligentTransferService::{BG_JOB_ENUM_ALL_USERS, BG_JOB_PROGRESS, BackgroundCopyManager, IBackgroundCopyManager};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};
use windows::core::BSTR;
use winwatch_core::Download;
use wmi::WMIConnection;

use crate::{Result, com_init};

// What Get-DeliveryOptimizationStatus reads (SPIKE_RESULTS.md, row a).
#[derive(Deserialize, Serialize)]
struct MSFT_DeliveryOptimizationFile {
    FileId: String,
    FileSize: u64,
    TotalBytesDownloaded: u64,
    Status: u32,
    PredefinedCallerApplication: Option<String>,
    SourceURL: Option<String>,
    IsBackground: Option<bool>,
}

/// Delivery Optimization jobs (Windows Update, Store, Office...). Works without admin.
pub fn read_do() -> Result<Vec<Download>> {
    let con = WMIConnection::with_namespace_path(r"root\Microsoft\Windows\DeliveryOptimization").map_err(|e| e.to_string())?;
    let jobs: Vec<MSFT_DeliveryOptimizationFile> = con.query().map_err(|e| e.to_string())?;
    Ok(jobs
        .into_iter()
        .map(|j| {
            let url = j.SourceURL.clone().unwrap_or_default();
            let host = url.split_once("://").map_or(url.as_str(), |(_, r)| r).split(['/', '?', ':']).next().unwrap_or("").to_ascii_lowercase();
            Download {
                source: "do",
                state: ["Downloading", "Complete", "Caching", "Paused"].get(j.Status as usize).unwrap_or(&"Unknown").to_string(),
                priority: if j.IsBackground.unwrap_or(true) { "Background" } else { "Foreground" }.into(),
                caller: j.PredefinedCallerApplication.clone().unwrap_or_default(),
                bytes_done: j.TotalBytesDownloaded as i64,
                bytes_total: j.FileSize as i64,
                display_name: String::new(),
                url_host: host,
                raw_json: serde_json::to_string(&j).unwrap_or_default(),
                source_id: j.FileId,
            }
        })
        .collect())
}

/// BITS jobs of all users when running as admin (Chrome/Edge run as SYSTEM), else only this user's.
/// Returns (jobs, saw_all_users).
pub fn read_bits() -> Result<(Vec<Download>, bool)> {
    com_init();
    const STATES: [&str; 9] = ["Queued", "Connecting", "Transferring", "Suspended", "Error", "TransientError", "Transferred", "Acknowledged", "Cancelled"];
    unsafe {
        let mgr: IBackgroundCopyManager = CoCreateInstance(&BackgroundCopyManager, None, CLSCTX_LOCAL_SERVER).map_err(|e| e.to_string())?;
        let (jobs, all) = match mgr.EnumJobs(BG_JOB_ENUM_ALL_USERS) {
            Ok(e) => (e, true),
            Err(_) => (mgr.EnumJobs(0).map_err(|e| e.to_string())?, false),
        };
        let mut out = Vec::new();
        loop {
            let mut slot = [None];
            let mut fetched = 0u32;
            if jobs.Next(&mut slot, &mut fetched).is_err() || fetched == 0 {
                break;
            }
            let Some(job) = slot[0].take() else { break };
            let take = |p: windows::core::PWSTR| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            let name = job.GetDisplayName().map(take).unwrap_or_default();
            let owner = job.GetOwner().map(take).unwrap_or_default();
            let state = job.GetState().map(|s| STATES.get(s.0 as usize).unwrap_or(&"Unknown").to_string()).unwrap_or_default();
            let mut p = BG_JOB_PROGRESS::default();
            let _ = job.GetProgress(&mut p);
            let id = job.GetId().map(|g| format!("{g:?}")).unwrap_or_default();
            out.push(Download {
                source: "bits",
                source_id: id,
                display_name: name,
                caller: owner,
                url_host: String::new(),
                bytes_done: i64::try_from(p.BytesTransferred).unwrap_or(0),
                bytes_total: i64::try_from(p.BytesTotal).unwrap_or(0), // u64::MAX = unknown
                state,
                priority: String::new(),
                raw_json: String::new(),
            });
        }
        Ok((out, all))
    }
}

#[derive(Serialize, Clone)]
pub struct PendingUpdate {
    pub id: String,
    pub title: String,
    pub is_downloaded: bool,
    pub is_hidden: bool,
    pub max_download_bytes: u64,
}

/// Pending Windows updates with their real titles. Slow (online search ~50 s on this machine): never on the fast poll.
pub fn read_updates() -> Result<Vec<PendingUpdate>> {
    com_init();
    unsafe {
        let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let searcher = session.CreateUpdateSearcher().map_err(|e| e.to_string())?;
        let result = searcher.Search(&BSTR::from("IsInstalled=0")).map_err(|e| e.to_string())?;
        let list = result.Updates().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for i in 0..list.Count().unwrap_or(0) {
            let Ok(u) = list.get_Item(i) else { continue };
            let size = u.MaxDownloadSize().map(|d| d.Anonymous2.Lo64).unwrap_or(0); // DECIMAL; byte counts fit in Lo64
            out.push(PendingUpdate {
                id: u.Identity().and_then(|x| x.UpdateID()).map(|b| b.to_string()).unwrap_or_default(),
                title: u.Title().map(|b| b.to_string()).unwrap_or_default(),
                is_downloaded: u.IsDownloaded().map(|b| b.as_bool()).unwrap_or(false),
                is_hidden: u.IsHidden().map(|b| b.as_bool()).unwrap_or(false),
                max_download_bytes: size,
            });
        }
        Ok(out)
    }
}
