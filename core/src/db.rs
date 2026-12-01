use std::path::Path;

use rusqlite::{Connection, OpenFlags, Result, params};

use crate::{DiskSample, Download, FileSize};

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
CREATE INDEX IF NOT EXISTS downloads_sample ON downloads(sample_id);
CREATE INDEX IF NOT EXISTS samples_ts ON samples(ts);
";

/// Collector's connection: WAL so the UI can read while it writes.
pub fn open_rw(path: impl AsRef<Path>) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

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
) -> Result<i64> {
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO samples (ts) VALUES (?1)", params![ts])?;
    let id = tx.last_insert_rowid();
    for d in downloads {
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
    tx.commit()?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_a_sample() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let dl = crate::parse_do(include_str!("../../fixtures/do_status.json")).unwrap();
        let disk = DiskSample { volume: "C:".into(), free_bytes: 41_000_000_000, total_bytes: 511_000_000_000 };
        let file = FileSize { path: r"C:\hiberfil.sys".into(), bytes: 6_300_000_000 };

        let id = insert_sample(&mut conn, 1_796_000_000, &dl, &[disk], &[file]).unwrap();

        let n: i64 = conn.query_row("SELECT count(*) FROM downloads WHERE sample_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(n, 13);
        let free: i64 = conn.query_row("SELECT free_bytes FROM disk_samples WHERE sample_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(free, 41_000_000_000);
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
