//! Shared types, parsers and the SQLite layer. No OS calls, no UI (SPEC §2).

mod db;
mod protect;
pub use protect::protected;
pub use db::{BIG_FILE_BYTES, BigFile, DiskDrop, Growth, SCAN_MIN_BYTES, ScanCompare, Timeline, big_files, SCHEMA, USN_MIN_BYTES, growth, insert_sample, insert_scan, last_scan_ts, open_ro, open_rw, prune, scan_diff, timeline, usn_cursor};
pub use rusqlite::{Connection, Result as DbResult};

use serde::{Deserialize, Serialize};

/// One download job, from Delivery Optimization or BITS, as stored in `downloads`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Download {
    pub source: &'static str, // "do" | "bits"
    pub source_id: String,
    pub display_name: String, // BITS DisplayName; empty for DO until the naming rules (Phase 3)
    pub caller: String,
    pub url_host: String,
    pub bytes_done: i64,
    pub bytes_total: i64,
    pub state: String,
    pub priority: String,
    #[serde(skip)]
    pub raw_json: String, // the source's own fields, so naming rules can improve later without re-collecting
}

/// Human name for a download, SPEC §5 rules 2–5 (rule 1 rate matching and 6 unknown traffic come with ETW, Phase 4).
pub fn name(d: &Download) -> String {
    // Rule 4 before 2: Office jobs can arrive under a generic caller, the FileId is the stronger signal.
    if d.source_id.contains("_16_0_") {
        return "Microsoft Office update".into();
    }
    const CALLERS: &[(&str, &str)] = &[
        ("WU Client Download", "Windows Update"),
        ("Microsoft Component Updater DO Job", "Microsoft component update"),
        ("Edge Update", "Microsoft Edge update"),
        ("Store", "Microsoft Store app"),
    ];
    if let Some((_, n)) = CALLERS.iter().find(|(c, _)| d.caller.eq_ignore_ascii_case(c)) {
        return (*n).into();
    }
    if !d.display_name.is_empty() {
        return d.display_name.clone(); // BITS jobs carry their own name, e.g. "Chrome Component Updater"
    }
    if d.url_host.ends_with("delivery.mp.microsoft.com") {
        return "Microsoft content".into();
    }
    if !d.caller.is_empty() {
        return d.caller.clone();
    }
    "Unknown download".into()
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiskSample {
    pub volume: String,
    pub free_bytes: i64,
    pub total_bytes: i64,
}

/// Network bytes of one process since the previous sample (ETW, admin only). `services` = services hosted in it, e.g. "DoSvc" for an svchost.
#[derive(Debug, Clone, PartialEq)]
pub struct NetSample {
    pub pid: u32,
    pub process: String,
    pub services: String,
    pub bytes_in: i64,
    pub bytes_out: i64,
}

/// One file changed since the last read of the USN journal, with its size now (0 = deleted). `reason` = USN_REASON_* flags.
#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub path: String,
    pub reason: u32,
    pub bytes: i64,
}

/// Changes from one journal read plus where to resume next time.
#[derive(Debug, Clone, PartialEq)]
pub struct UsnBatch {
    pub changes: Vec<FileChange>,
    pub journal_id: i64,
    pub next_usn: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileSize {
    pub path: String,
    pub bytes: i64,
}

// Field names as PowerShell `ConvertTo-Json -AsArray` prints them (see fixtures/).
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DoJob {
    file_id: String,
    file_size: i64,
    total_bytes_downloaded: i64,
    status: String,
    #[serde(default)]
    priority: String,
    #[serde(default)]
    predefined_caller_application: String,
    #[serde(rename = "SourceURL", default)]
    source_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BitsJob {
    job_id: String,
    display_name: String,
    job_state: String,
    bytes_transferred: u64,
    bytes_total: u64,
    #[serde(default)]
    owner_account: String,
}

/// Parses `Get-DeliveryOptimizationStatus | ConvertTo-Json -AsArray` output.
pub fn parse_do(json: &str) -> serde_json::Result<Vec<Download>> {
    let raw: Vec<serde_json::Value> = serde_json::from_str(json)?;
    raw.into_iter()
        .map(|v| {
            let j: DoJob = serde_json::from_value(v.clone())?;
            Ok(Download {
                source: "do",
                source_id: j.file_id,
                display_name: String::new(),
                caller: j.predefined_caller_application,
                url_host: url_host(&j.source_url).to_string(),
                bytes_done: j.total_bytes_downloaded,
                bytes_total: j.file_size,
                state: j.status,
                priority: j.priority,
                raw_json: v.to_string(),
            })
        })
        .collect()
}

/// Parses `Get-BitsTransfer | ConvertTo-Json -AsArray` output.
pub fn parse_bits(json: &str) -> serde_json::Result<Vec<Download>> {
    let raw: Vec<serde_json::Value> = serde_json::from_str(json)?;
    raw.into_iter()
        .map(|v| {
            let j: BitsJob = serde_json::from_value(v.clone())?;
            Ok(Download {
                source: "bits",
                source_id: j.job_id,
                display_name: j.display_name,
                caller: j.owner_account,
                url_host: String::new(),
                bytes_done: i64::try_from(j.bytes_transferred).unwrap_or(0),
                // BITS reports an unknown total as u64::MAX; store 0 = unknown.
                bytes_total: i64::try_from(j.bytes_total).unwrap_or(0),
                state: j.job_state,
                priority: String::new(),
                raw_json: v.to_string(),
            })
        })
        .collect()
}

/// "http://host.example.com/path" -> "host.example.com"
fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', ':']).next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DO_FIXTURE: &str = include_str!("../../fixtures/do_status.json");
    const BITS_FIXTURE: &str = include_str!("../../fixtures/bits.json");

    #[test]
    fn parses_real_do_fixture() {
        let jobs = parse_do(DO_FIXTURE).unwrap();
        assert_eq!(jobs.len(), 13);
        let first = &jobs[0];
        assert_eq!(first.source, "do");
        assert_eq!(first.source_id, "b1ec752fa5e29accb7a88870e9680622905d2224");
        assert_eq!(first.bytes_total, 38_685_692);
        assert_eq!(first.bytes_done, 3_034_108);
        assert_eq!(first.state, "Caching");
        assert_eq!(first.caller, "WU Client Download");
        assert_eq!(first.url_host, "1d.tlu.dl.delivery.mp.microsoft.com");
        assert!(first.raw_json.contains("\"FileId\""));
    }

    #[test]
    fn parses_real_bits_fixture() {
        let jobs = parse_bits(BITS_FIXTURE).unwrap();
        assert_eq!(jobs.len(), 24);
        assert_eq!(jobs[0].display_name, "VsBitsDownloadJob - 1830121947");
        assert_eq!(jobs[0].state, "Transferred");
        assert_eq!(jobs[0].bytes_done, jobs[0].bytes_total);
    }

    #[test]
    fn names_follow_spec_rules() {
        let base = parse_do(DO_FIXTURE).unwrap()[0].clone();
        assert_eq!(name(&base), "Windows Update");
        let office = Download { source_id: "95D2EE60-C9D3-45E4-876D-BAE16D758A87_16_0_20527_20150_STREAM_X64_X_NONE".into(), caller: String::new(), ..base.clone() };
        assert_eq!(name(&office), "Microsoft Office update");
        let chrome = Download { source: "bits", display_name: "Chrome Component Updater".into(), caller: r"NT AUTHORITY\SYSTEM".into(), ..base.clone() };
        assert_eq!(name(&chrome), "Chrome Component Updater");
        let mystery = Download { caller: String::new(), url_host: "1d.tlu.dl.delivery.mp.microsoft.com".into(), ..base.clone() };
        assert_eq!(name(&mystery), "Microsoft content");
        let nothing = Download { caller: String::new(), url_host: String::new(), ..base };
        assert_eq!(name(&nothing), "Unknown download");
    }

    #[test]
    fn bits_unknown_total_is_zero() {
        let json = r#"[{"JobId":"x","DisplayName":"Chrome Component Updater","JobState":"Connecting","BytesTransferred":0,"BytesTotal":18446744073709551615}]"#;
        assert_eq!(parse_bits(json).unwrap()[0].bytes_total, 0);
    }

    #[test]
    fn url_host_edge_cases() {
        assert_eq!(url_host("http://a.b.com/x?y=1"), "a.b.com");
        assert_eq!(url_host("https://a.b.com:443/x"), "a.b.com");
        assert_eq!(url_host(""), "");
    }

    #[test]
    fn bad_json_is_an_error_not_a_panic() {
        assert!(parse_do("not json").is_err());
        assert!(parse_do("{}").is_err()); // single object, not array: collector must pass -AsArray
    }
}
