use std::path::Path;

use rusqlite::{Connection, OpenFlags, Result, params};

use rusqlite::OptionalExtension;

use serde::Serialize;

use crate::{DiskSample, Download, FileSize, NetSample, UsnBatch};

/// Files under this size are only stored once they were stored before (keeps browser caches and logs out of the DB).
pub const USN_MIN_BYTES: i64 = 1_048_576;
/// USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME: the file is new at this path.
const USN_NEW: i64 = 0x0100 | 0x2000;

/// Where the collector stopped reading the USN journal: (journal id, next USN).
pub fn usn_cursor(conn: &Connection) -> Result<Option<(i64, i64)>> {
    conn.query_row("SELECT journal_id, next_usn FROM usn_cursor WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

/// What explains a disk drop between two samples (PLAN Phase 5).
#[derive(Debug, PartialEq)]
pub struct Growth {
    pub free_drop: i64, // C: free bytes at `from` minus at `to`; positive = space was used
    pub files: Vec<(String, i64)>,   // path, bytes grown (negative = shrank/deleted), biggest growth first
    pub folders: Vec<(String, i64)>, // parent folder, sum of its files' growth
}

/// Files that changed in samples (from, to], each compared with its last known size at or before `from`. With no row before
/// `from`, a file created or renamed in starts at 0; any other file existed before we watched it, so its first size in the
/// window is the start (else an old 3 GB mail file would show as +3 GB the first time it changes).
/// shortcut: a big file moved for the first time shows its full size as growth (old path never stored); rare, the folder scan corrects it.
pub fn growth(conn: &Connection, from: i64, to: i64, top: usize) -> Result<Growth> {
    let free = |s: i64| conn.query_row("SELECT free_bytes FROM disk_samples WHERE sample_id = ?1 AND volume = 'C:'", [s], |r| r.get::<_, i64>(0)).optional();
    let free_drop = match (free(from)?, free(to)?) {
        (Some(a), Some(b)) => a - b,
        _ => 0,
    };
    // SQLite returns the row holding MAX(sample_id) for the bare `bytes` column.
    let mut st = conn.prepare(
        "SELECT path, bytes - COALESCE(
             (SELECT e2.bytes FROM usn_events e2 WHERE e2.path = e.path AND e2.sample_id <= ?1 ORDER BY e2.sample_id DESC LIMIT 1),
             (SELECT CASE WHEN e3.reason & ?3 THEN 0 ELSE e3.bytes END FROM usn_events e3 WHERE e3.path = e.path AND e3.sample_id > ?1 ORDER BY e3.sample_id LIMIT 1)),
           MAX(sample_id)
         FROM usn_events e WHERE sample_id > ?1 AND sample_id <= ?2 GROUP BY path",
    )?;
    let mut files: Vec<(String, i64)> = st.query_map([from, to, USN_NEW], |r|Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    let mut by_dir: std::collections::HashMap<String, i64> = Default::default();
    for (p, d) in &files {
        *by_dir.entry(p.rsplit_once('\\').map_or("", |x| x.0).to_string()).or_default() += d;
    }
    let mut folders: Vec<_> = by_dir.into_iter().collect();
    files.sort_by_key(|f| -f.1);
    folders.sort_by_key(|f| -f.1);
    files.truncate(top);
    folders.truncate(top);
    Ok(Growth { free_drop, files, folders })
}

// Tables for M1 only; later phases add theirs with CREATE TABLE IF NOT EXISTS (SPEC §4).
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS samples (
    id INTEGER PRIMARY KEY,
    ts INTEGER NOT NULL -- unix seconds
);
CREATE TABLE IF NOT EXISTS downloads (
    sample_id INTEGER NOT NULL REFERENCES samples(id),
    source TEXT NOT NULL,
    source_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    caller TEXT NOT NULL,
    url_host TEXT NOT NULL,
    bytes_done INTEGER NOT NULL,
    bytes_total INTEGER NOT NULL,
    state TEXT NOT NULL,
    priority TEXT NOT NULL,
    raw_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS disk_samples (
    sample_id INTEGER NOT NULL REFERENCES samples(id),
    volume TEXT NOT NULL,
    free_bytes INTEGER NOT NULL,
    total_bytes INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS file_sizes (
    sample_id INTEGER NOT NULL REFERENCES samples(id),
    path TEXT NOT NULL,
    bytes INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS net_samples (
    sample_id INTEGER NOT NULL REFERENCES samples(id),
    pid INTEGER NOT NULL,
    process TEXT NOT NULL,
    services TEXT NOT NULL,
    bytes_in INTEGER NOT NULL,
    bytes_out INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS net_samples_sample ON net_samples(sample_id);
-- One row per changed file per sample, size read after the change (USN records carry none). See USN_MIN_BYTES.
CREATE TABLE IF NOT EXISTS usn_events (
    sample_id INTEGER NOT NULL REFERENCES samples(id),
    path TEXT NOT NULL,
    reason INTEGER NOT NULL, -- USN_REASON_* flags OR'd over the cycle
    bytes INTEGER NOT NULL   -- 0 = deleted
);
CREATE INDEX IF NOT EXISTS usn_events_path ON usn_events(path, sample_id);
CREATE INDEX IF NOT EXISTS usn_events_sample ON usn_events(sample_id);
-- Daily folder scan (PLAN Phase 6). Only folders of at least SCAN_MIN_BYTES, sizes include subfolders.
CREATE TABLE IF NOT EXISTS scans (
    id INTEGER PRIMARY KEY,
    ts INTEGER NOT NULL,
    volume TEXT NOT NULL,
    method TEXT NOT NULL, -- 'walk' = std::fs, no admin
    seconds REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS folder_sizes (
    scan_id INTEGER NOT NULL REFERENCES scans(id),
    path TEXT NOT NULL,
    bytes INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS folder_sizes_scan ON folder_sizes(scan_id, path);
-- Single files of at least BIG_FILE_BYTES found by the same scan (Big files screen).
CREATE TABLE IF NOT EXISTS big_files (
    scan_id INTEGER NOT NULL REFERENCES scans(id),
    path TEXT NOT NULL,
    bytes INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS big_files_scan ON big_files(scan_id, path);
-- Where to resume reading the journal; one row.
CREATE TABLE IF NOT EXISTS usn_cursor (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    journal_id INTEGER NOT NULL,
    next_usn INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS downloads_sample ON downloads(sample_id);
CREATE INDEX IF NOT EXISTS downloads_job ON downloads(source, source_id, sample_id);
CREATE INDEX IF NOT EXISTS samples_ts ON samples(ts);
";

pub const SCAN_MIN_BYTES: i64 = 10 * 1_048_576;
pub const BIG_FILE_BYTES: i64 = 100 * 1_048_576;

/// Saves one folder scan; `folders` = (path, bytes incl. subfolders), already filtered to SCAN_MIN_BYTES;
/// `files` = single files of at least BIG_FILE_BYTES.
pub fn insert_scan(conn: &mut Connection, ts: i64, volume: &str, seconds: f64, folders: &[(String, i64)], files: &[(String, i64)]) -> Result<i64> {
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO scans (ts, volume, method, seconds) VALUES (?1, ?2, 'walk', ?3)", params![ts, volume, seconds])?;
    let id = tx.last_insert_rowid();
    for (p, b) in folders {
        tx.execute("INSERT INTO folder_sizes VALUES (?1, ?2, ?3)", params![id, p, b])?;
    }
    for (p, b) in files {
        tx.execute("INSERT INTO big_files VALUES (?1, ?2, ?3)", params![id, p, b])?;
    }
    tx.commit()?;
    Ok(id)
}

/// One hour in which C: free space fell, and what explains it.
#[derive(Debug, Serialize)]
pub struct DiskDrop {
    pub from: i64, // unix seconds
    pub to: i64,
    pub bytes: i64,
    pub files: Vec<(String, i64)>, // files that grew (USN, admin only)
    pub downloads: Vec<String>,    // downloads that made progress in the same time
}

#[derive(Debug, Serialize)]
pub struct ScanCompare {
    pub from: i64,
    pub to: i64,
    pub folders: Vec<(String, i64)>,
}

/// What the Timeline screen shows (PLAN Phase 7).
#[derive(Debug, Serialize)]
pub struct Timeline {
    pub free: Vec<(i64, i64)>, // (unix seconds, C: free bytes), at most one point per 10 minutes
    pub drops: Vec<DiskDrop>,  // newest first, at most 10
    pub scan: Option<ScanCompare>, // the last two folder scans
}

/// C: free space since `since`, every hour where it fell by at least `min_drop` with its cause, and the last scan compare.
pub fn timeline(conn: &Connection, since: i64, min_drop: i64) -> Result<Timeline> {
    let mut st = conn.prepare(
        "SELECT s.id, s.ts, d.free_bytes FROM samples s JOIN disk_samples d ON d.sample_id = s.id AND d.volume = 'C:'
         WHERE s.ts >= ?1 ORDER BY s.id",
    )?;
    let pts: Vec<(i64, i64, i64)> = st.query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()?;
    let (mut free, mut hours): (Vec<(i64, i64)>, Vec<(i64, i64, i64)>) = (Vec::new(), Vec::new());
    for &p in &pts {
        // Keep the last sample of each 10-minute slot for the chart, and of each hour for the drops.
        match free.last_mut() {
            Some(l) if l.0 / 600 == p.1 / 600 => *l = (p.1, p.2),
            _ => free.push((p.1, p.2)),
        }
        match hours.last_mut() {
            Some(l) if l.1 / 3600 == p.1 / 3600 => *l = p,
            _ => hours.push(p),
        }
    }
    let mut drops = Vec::new();
    for w in hours.windows(2).rev().filter(|w| w[0].2 - w[1].2 >= min_drop).take(10) {
        let (a, b) = (w[0], w[1]);
        let g = growth(conn, a.0, b.0, 8)?;
        drops.push(DiskDrop {
            from: a.1,
            to: b.1,
            bytes: a.2 - b.2,
            files: g.files.into_iter().filter(|f| f.1 > 0).collect(),
            downloads: downloads_between(conn, a.0, b.0)?,
        });
    }
    let scans: Vec<(i64, i64)> = conn.prepare("SELECT id, ts FROM scans ORDER BY id DESC LIMIT 2")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    let scan = match scans[..] {
        // Changes under 1 MB are temp-file noise between two scans.
        [b, a] => Some(ScanCompare { from: a.1, to: b.1, folders: scan_diff(conn, a.0, b.0, 15)?.into_iter().filter(|f| f.1.abs() >= 1_048_576).collect() }),
        _ => None,
    };
    Ok(Timeline { free, drops, scan })
}

/// Names of the downloads whose bytes went up in samples (from, to]. Rows are only stored when a job changed (insert_sample).
fn downloads_between(conn: &Connection, from: i64, to: i64) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT source, source_id, display_name, caller, url_host FROM downloads d WHERE sample_id > ?1 AND sample_id <= ?2
           AND bytes_done > COALESCE((SELECT p.bytes_done FROM downloads p WHERE p.source = d.source AND p.source_id = d.source_id
                                      AND p.sample_id < d.sample_id ORDER BY p.sample_id DESC LIMIT 1), 0)",
    )?;
    let mut names: Vec<String> = st
        .query_map([from, to], |r| {
            Ok(crate::name(&Download {
                source: if r.get::<_, String>(0)? == "do" { "do" } else { "bits" },
                source_id: r.get(1)?,
                display_name: r.get(2)?,
                caller: r.get(3)?,
                url_host: r.get(4)?,
                bytes_done: 0,
                bytes_total: 0,
                state: String::new(),
                priority: String::new(),
                raw_json: String::new(),
            }))
        })?
        .collect::<Result<_>>()?;
    names.sort();
    names.dedup();
    Ok(names)
}

#[derive(Debug, Serialize)]
pub struct BigFile {
    pub path: String,
    pub bytes: i64,
    pub history: Vec<i64>, // size in each of the last scans, oldest first
}

/// The `top` biggest files of the newest scan, with their size in the last `scans` scans.
/// shortcut: a file under BIG_FILE_BYTES in an older scan shows as 0 there; fine for spotting growth, store sizes if it misleads.
pub fn big_files(conn: &Connection, top: i64, scans: i64) -> Result<Vec<BigFile>> {
    let ids: Vec<i64> = conn.prepare("SELECT id FROM scans ORDER BY id DESC LIMIT ?1")?.query_map([scans], |r| r.get(0))?.collect::<Result<_>>()?;
    let Some(&last) = ids.first() else { return Ok(Vec::new()) };
    let mut size = conn.prepare("SELECT bytes FROM big_files WHERE scan_id = ?1 AND path = ?2")?;
    let mut st = conn.prepare("SELECT path, bytes FROM big_files WHERE scan_id = ?1 ORDER BY bytes DESC LIMIT ?2")?;
    let rows: Vec<(String, i64)> = st.query_map([last, top], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    rows.into_iter()
        .map(|(path, bytes)| {
            let history = ids.iter().rev().map(|id| size.query_row(params![id, path], |r| r.get(0)).optional().map(|b| b.unwrap_or(0))).collect::<Result<_>>()?;
            Ok(BigFile { path, bytes, history })
        })
        .collect()
}

/// Drops samples older than `before` (unix seconds) and all but the newest `keep_scans` folder scans. Keeps each file's newest
/// old `usn_events` row, since `growth` needs it as the file's start size.
pub fn prune(conn: &mut Connection, before: i64, keep_scans: i64) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS old (id INTEGER PRIMARY KEY); DELETE FROM old;")?;
    tx.execute("INSERT INTO old SELECT id FROM samples WHERE ts < ?1", [before])?;
    tx.execute_batch(
        "DELETE FROM usn_events WHERE sample_id IN old
           AND sample_id < (SELECT MAX(e2.sample_id) FROM usn_events e2 WHERE e2.path = usn_events.path AND e2.sample_id IN old);
         DELETE FROM downloads WHERE sample_id IN old;
         DELETE FROM disk_samples WHERE sample_id IN old;
         DELETE FROM file_sizes WHERE sample_id IN old;
         DELETE FROM net_samples WHERE sample_id IN old;
         DELETE FROM samples WHERE id IN old AND id NOT IN (SELECT sample_id FROM usn_events);",
    )?;
    tx.execute("DELETE FROM folder_sizes WHERE scan_id NOT IN (SELECT id FROM scans ORDER BY id DESC LIMIT ?1)", [keep_scans])?;
    tx.execute("DELETE FROM big_files WHERE scan_id NOT IN (SELECT id FROM scans ORDER BY id DESC LIMIT ?1)", [keep_scans])?;
    tx.execute("DELETE FROM scans WHERE id NOT IN (SELECT id FROM scans ORDER BY id DESC LIMIT ?1)", [keep_scans])?;
    tx.commit()
}

pub fn last_scan_ts(conn: &Connection) -> Result<Option<i64>> {
    conn.query_row("SELECT MAX(ts) FROM scans", [], |r| r.get(0))
}

/// Folders that grew (or shrank, negative) from scan `a` to scan `b`, most specific first: a folder is left out when one
/// of its subfolders in the result already accounts for 90% of its change (else C:\ and C:\Users would top every list).
/// shortcut: a folder below SCAN_MIN_BYTES in one scan counts as 0 there, so changes across the 10 MB line are overstated.
pub fn scan_diff(conn: &Connection, a: i64, b: i64, top: usize) -> Result<Vec<(String, i64)>> {
    let mut st = conn.prepare(
        "SELECT path, SUM(CASE WHEN scan_id = ?2 THEN bytes ELSE -bytes END) d FROM folder_sizes
         WHERE scan_id IN (?1, ?2) GROUP BY path HAVING d != 0",
    )?;
    let all: Vec<(String, i64)> = st.query_map([a, b], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
    let child_explains = |p: &str, d: i64| {
        let prefix = format!(r"{}\", p.trim_end_matches('\\'));
        all.iter().any(|(c, cd)| c.starts_with(&prefix) && cd.signum() == d.signum() && cd.abs() * 10 >= d.abs() * 9)
    };
    let mut out: Vec<_> = all.iter().filter(|(p, d)| !child_explains(p, *d)).cloned().collect();
    out.sort_by_key(|x| -x.1.abs());
    out.truncate(top);
    Ok(out)
}

/// Collector's connection: WAL so the UI can read while it writes.
pub fn open_rw(path: impl AsRef<Path>) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?; // the scan thread and the poll loop each hold a connection
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        // A newer WinWatch wrote this file: don't touch tables this build doesn't know.
        return Err(rusqlite::Error::InvalidParameterName(format!("database schema {version} is newer than this WinWatch ({SCHEMA_VERSION})")));
    }
    conn.execute_batch(SCHEMA)?; // creates missing tables; existing ones are left as they are
    // Schema changes go here as `if version < N { ALTER TABLE ... }`, then SCHEMA_VERSION = N.
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(conn)
}

/// Bump when SCHEMA changes, and add the migration in `open_rw`. 0 = a database from before versioning (same as 1).
pub const SCHEMA_VERSION: i32 = 1;

/// UI's connection: can never write.
pub fn open_ro(path: impl AsRef<Path>) -> Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// Writes one poll cycle in one transaction, so a crash never leaves half a sample.
pub fn insert_sample(
    conn: &mut Connection,
    ts: i64,
    downloads: &[Download],
    disks: &[DiskSample],
    files: &[FileSize],
    net: &[NetSample],
    usn: Option<&UsnBatch>,
) -> Result<i64> {
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO samples (ts) VALUES (?1)", params![ts])?;
    let id = tx.last_insert_rowid();
    for d in downloads {
        // Most jobs sit unchanged for days (DO "Caching", BITS "Transferred"): store a row only when the job moved.
        let last: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT bytes_done, bytes_total, state FROM downloads WHERE source = ?1 AND source_id = ?2 ORDER BY sample_id DESC LIMIT 1",
                params![d.source, d.source_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if last.is_some_and(|l| (l.0, l.1, l.2.as_str()) == (d.bytes_done, d.bytes_total, d.state.as_str())) {
            continue;
        }
        tx.execute(
            "INSERT INTO downloads VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![id, d.source, d.source_id, d.display_name, d.caller, d.url_host, d.bytes_done, d.bytes_total, d.state, d.priority, d.raw_json],
        )?;
    }
    for d in disks {
        tx.execute("INSERT INTO disk_samples VALUES (?1, ?2, ?3, ?4)", params![id, d.volume, d.free_bytes, d.total_bytes])?;
    }
    for f in files {
        tx.execute("INSERT INTO file_sizes VALUES (?1, ?2, ?3)", params![id, f.path, f.bytes])?;
    }
    for n in net {
        tx.execute("INSERT INTO net_samples VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![id, n.pid, n.process, n.services, n.bytes_in, n.bytes_out])?;
    }
    if let Some(b) = usn {
        for c in &b.changes {
            // Small files are noise, unless we stored them before: then the shrink/delete must be recorded too.
            let known = || tx.query_row("SELECT 1 FROM usn_events WHERE path = ?1 LIMIT 1", [&c.path], |_| Ok(())).optional().map(|r| r.is_some());
            if c.bytes >= USN_MIN_BYTES || known()? {
                tx.execute("INSERT INTO usn_events VALUES (?1, ?2, ?3, ?4)", params![id, c.path, c.reason, c.bytes])?;
            }
        }
        // Saved in the same transaction as the events, so a crash never skips or repeats a batch.
        tx.execute("INSERT OR REPLACE INTO usn_cursor VALUES (1, ?1, ?2)", params![b.journal_id, b.next_usn])?;
    }
    tx.commit()?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_version_is_set_and_newer_files_are_refused() {
        let path = std::env::temp_dir().join(format!("winwatch-version-test-{}.db", std::process::id()));
        let v = |c: &Connection| c.pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0)).unwrap();
        assert_eq!(v(&open_rw(&path).unwrap()), SCHEMA_VERSION);
        Connection::open(&path).unwrap().pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
        assert!(open_rw(&path).unwrap_err().to_string().contains("newer"));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display())); // test temp file only
        }
    }

    #[test]
    fn writes_and_reads_a_sample() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let dl = crate::parse_do(include_str!("../../fixtures/do_status.json")).unwrap();
        let disk = DiskSample { volume: "C:".into(), free_bytes: 41_000_000_000, total_bytes: 511_000_000_000 };
        let file = FileSize { path: r"C:\hiberfil.sys".into(), bytes: 6_300_000_000 };

        let net = NetSample { pid: 10984, process: "svchost.exe".into(), services: "DoSvc".into(), bytes_in: 4_000_000, bytes_out: 1_000 };
        let id = insert_sample(&mut conn, 1_796_000_000, &dl, &[disk], &[file], &[net], None).unwrap();
        let svc: String = conn.query_row("SELECT services FROM net_samples WHERE sample_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(svc, "DoSvc");

        let n: i64 = conn.query_row("SELECT count(*) FROM downloads WHERE sample_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(n, 13);
        let free: i64 = conn.query_row("SELECT free_bytes FROM disk_samples WHERE sample_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(free, 41_000_000_000);
    }

    #[test]
    fn growth_explains_a_drop() {
        use crate::FileChange;
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        const MB: i64 = 1_048_576;
        // USN_REASON_* flags: create, data extend, delete, rename old name, rename new name.
        const NEW: u32 = 0x100;
        const GROW: u32 = 0x2;
        const DEL: u32 = 0x200;
        const OLD: u32 = 0x1000;
        const REN: u32 = 0x2000;
        let ch = |p: &str, reason: u32, b: i64| FileChange { path: p.into(), reason, bytes: b };
        let disk = |free| [DiskSample { volume: "C:".into(), free_bytes: free, total_bytes: 500 * 1024 * MB }];
        let mut put = |free, changes: Vec<FileChange>, usn| {
            let b = UsnBatch { changes, journal_id: 7, next_usn: usn };
            insert_sample(&mut conn, 0, &[], &disk(free), &[], &[], Some(&b)).unwrap()
        };
        let s1 = put(10_000 * MB, vec![ch(r"C:\big\old.iso", NEW, 500 * MB), ch(r"C:\dl\x.crdownload", NEW, 200 * MB), ch(r"C:\tiny\a.log", NEW, 10)], 100);
        // mail.ost existed before the collector: first seen at 3000 MB, must not count as +3000.
        put(9_000 * MB, vec![ch(r"C:\dl\new.iso", NEW, 1_000 * MB), ch(r"C:\big\old.iso", GROW, 700 * MB), ch(r"C:\mail\mail.ost", GROW, 3_000 * MB)], 200);
        // The browser renames the finished download: the old name goes to 0, the new name starts at 0.
        let s3 = put(
            9_500 * MB,
            vec![ch(r"C:\big\old.iso", DEL, 0), ch(r"C:\tiny\b.log", NEW, 20), ch(r"C:\mail\mail.ost", GROW, 3_010 * MB), ch(r"C:\dl\x.crdownload", OLD, 0), ch(r"C:\dl\x.iso", REN, 200 * MB)],
            300,
        );

        assert_eq!(usn_cursor(&conn).unwrap(), Some((7, 300)));
        let tiny: i64 = conn.query_row("SELECT count(*) FROM usn_events WHERE path LIKE '%tiny%'", [], |r| r.get(0)).unwrap();
        assert_eq!(tiny, 0, "files under 1 MB that were never big are not stored");

        let g = growth(&conn, s1, s3, 10).unwrap();
        assert_eq!(g.free_drop, 500 * MB);
        let f = |v: &[(&str, i64)]| v.iter().map(|(p, b)| (p.to_string(), b * MB)).collect::<Vec<_>>();
        assert_eq!(g.files, f(&[(r"C:\dl\new.iso", 1_000), (r"C:\dl\x.iso", 200), (r"C:\mail\mail.ost", 10), (r"C:\dl\x.crdownload", -200), (r"C:\big\old.iso", -500)]));
        assert_eq!(g.folders, f(&[(r"C:\dl", 1_000), (r"C:\mail", 10), (r"C:\big", -500)]));
    }

    #[test]
    fn unchanged_downloads_are_stored_once_and_old_data_is_pruned() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let mut dl = crate::parse_do(include_str!("../../fixtures/do_status.json")).unwrap();
        let count = |c: &Connection, sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        let file = |b| UsnBatch { changes: vec![crate::FileChange { path: r"C:\a.bin".into(), reason: 0x2, bytes: b }], journal_id: 1, next_usn: 1 };
        insert_sample(&mut conn, 100, &dl, &[], &[], &[], Some(&file(5_000_000))).unwrap();
        insert_sample(&mut conn, 200, &dl, &[], &[], &[], Some(&file(6_000_000))).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM downloads"), 13, "nothing moved, nothing stored");
        dl[0].bytes_done += 1;
        let s3 = insert_sample(&mut conn, 300, &dl, &[], &[], &[], Some(&file(7_000_000))).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM downloads"), 14);

        for (ts, folders) in [(1, 1), (2, 2), (3, 3)] {
            insert_scan(&mut conn, ts, "C:", 1.0, &vec![(r"C:\".to_string(), 1); folders], &[(r"C:\x.iso".to_string(), 1)]).unwrap();
        }
        prune(&mut conn, 250, 2).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM samples"), 2, "the sample of the kept usn row stays");
        assert_eq!(count(&conn, "SELECT count(*) FROM downloads"), 1);
        assert_eq!(count(&conn, "SELECT min(ts) FROM scans"), 2);
        assert_eq!(count(&conn, "SELECT count(*) FROM folder_sizes"), 5);
        assert_eq!(count(&conn, "SELECT count(*) FROM big_files"), 2);
        // a.bin keeps its newest pruned row (6 MB) as start size, so growth into the kept sample is +1 MB, not +7 MB.
        assert_eq!(count(&conn, "SELECT count(*) FROM usn_events"), 2);
        assert_eq!(growth(&conn, s3 - 1, s3, 5).unwrap().files, vec![(r"C:\a.bin".to_string(), 1_000_000)]);
    }

    #[test]
    fn scan_diff_names_the_folder_that_grew() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        const MB: i64 = 1_048_576;
        let f = |v: &[(&str, i64)]| v.iter().map(|(p, b)| (p.to_string(), b * MB)).collect::<Vec<_>>();
        let a = insert_scan(&mut conn, 1, "C:", 100.0, &f(&[(r"C:\", 5000), (r"C:\Users", 3000), (r"C:\Users\me\Downloads", 500), (r"C:\Temp", 300), (r"C:\Gone", 50)]), &f(&[(r"C:\Users\me\Downloads\a.iso", 400)])).unwrap();
        let files = f(&[(r"C:\Users\me\Downloads\a.iso", 400), (r"C:\Users\me\Downloads\b.iso", 1000)]);
        let b = insert_scan(&mut conn, 2, "C:", 100.0, &f(&[(r"C:\", 5950), (r"C:\Users", 4000), (r"C:\Users\me\Downloads", 1500), (r"C:\Temp", 300)]), &files).unwrap();
        assert_eq!(last_scan_ts(&conn).unwrap(), Some(2));
        // C:\ (+950) and C:\Users (+1000) are explained by Downloads; Temp did not change; Gone dropped below 10 MB or was deleted.
        assert_eq!(scan_diff(&conn, a, b, 10).unwrap(), vec![(r"C:\Users\me\Downloads".into(), 1000 * MB), (r"C:\Gone".into(), -50 * MB)]);
        let t = timeline(&conn, 0, 1).unwrap();
        assert_eq!(t.scan.map(|s| (s.from, s.to, s.folders.len())), Some((1, 2, 2)));
        let big: Vec<_> = big_files(&conn, 10, 7).unwrap().into_iter().map(|f| (f.path, f.history)).collect();
        assert_eq!(big, vec![(files[1].0.clone(), vec![0, 1000 * MB]), (files[0].0.clone(), vec![400 * MB, 400 * MB])], "biggest first, oldest scan first");
    }


    #[test]
    fn timeline_finds_the_hour_space_dropped_and_its_cause() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        const MB: i64 = 1_048_576;
        let mut dl = crate::parse_do(include_str!("../../fixtures/do_status.json")).unwrap();
        let disk = |free| [DiskSample { volume: "C:".into(), free_bytes: free * MB, total_bytes: 500_000 * MB }];
        let iso = UsnBatch { changes: vec![crate::FileChange { path: r"C:\dl\new.iso".into(), reason: 0x100, bytes: 1_000 * MB }], journal_id: 1, next_usn: 1 };
        insert_sample(&mut conn, 0, &dl, &disk(10_000), &[], &[], None).unwrap();
        insert_sample(&mut conn, 1800, &dl, &disk(10_000), &[], &[], None).unwrap();
        dl[0].bytes_done += 1; // only this job moves while space drops
        insert_sample(&mut conn, 3700, &dl, &disk(9_000), &[], &[], Some(&iso)).unwrap();
        insert_sample(&mut conn, 7300, &dl, &disk(9_000), &[], &[], None).unwrap();

        let t = timeline(&conn, 0, 500 * MB).unwrap();
        assert_eq!(t.free.len(), 4);
        assert_eq!(t.drops.len(), 1, "the hour without a change is not a drop");
        let d = &t.drops[0];
        assert_eq!((d.from, d.to, d.bytes), (1800, 3700, 1_000 * MB));
        assert_eq!(d.files, vec![(r"C:\dl\new.iso".to_string(), 1_000 * MB)]);
        assert_eq!(d.downloads, vec![crate::name(&dl[0])], "jobs seen before that did not move are not blamed");
        assert!(t.scan.is_none());
    }

    #[test]
    fn read_only_connection_cannot_write() {
        let dir = std::env::temp_dir().join(format!("winwatch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        open_rw(&path).unwrap();
        let ro = open_ro(&path).unwrap();
        assert!(ro.execute("INSERT INTO samples (ts) VALUES (1)", []).is_err());
        let rows: i64 = ro.query_row("SELECT count(*) FROM samples", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0);
        drop(ro);
        let _ = std::fs::remove_dir_all(&dir); // test temp dir only
    }
}
