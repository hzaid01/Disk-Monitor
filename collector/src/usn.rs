//! NTFS USN change journal of C: (SPIKE_RESULTS row e, PLAN Phase 5). Admin only. The volume is opened for reading; nothing is ever written.
use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAGS_AND_ATTRIBUTES, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdType, GetFinalPathNameByHandleW, OPEN_EXISTING, OpenFileById, VOLUME_NAME_DOS,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0, USN_REASON_FILE_DELETE, USN_REASON_RENAME_OLD_NAME, USN_RECORD_V2};
use windows::core::w;
use winwatch_core::{FileChange, UsnBatch};

use crate::Result;

pub struct UsnJournal {
    vol: HANDLE,
    // Paths of big files seen so far: a file deleted together with its folder can no longer be resolved through the folder.
    // shortcut: lost on collector restart, so such a delete after a restart is missed; the daily folder scan still shows the drop.
    big: HashMap<u64, String>,
}

impl Drop for UsnJournal {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.vol);
        }
    }
}

struct Seen {
    parent: u64,
    name: String,
    reason: u32,
}

impl UsnJournal {
    pub fn open() -> Result<Self> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        unsafe { CreateFileW(w!(r"\\.\C:"), GENERIC_READ.0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }
            .map(|vol| Self { vol, big: HashMap::new() })
            .map_err(|e| format!("open C: volume: {e}"))
    }

    /// Files changed since `cursor` (journal id, next USN), each with its size now. No cursor = start from now.
    /// If the journal was recreated or wrapped past the cursor (it holds only ~32 MB, SPIKE e), the returned note says so and
    /// reading restarts from now; the folder scan compare (Phase 6) covers such gaps.
    pub fn read(&mut self, cursor: Option<(i64, i64)>) -> Result<(UsnBatch, Option<String>)> {
        let mut j = USN_JOURNAL_DATA_V0::default();
        let mut got = 0u32;
        unsafe { DeviceIoControl(self.vol, FSCTL_QUERY_USN_JOURNAL, None, 0, Some(&mut j as *mut _ as _), size_of::<USN_JOURNAL_DATA_V0>() as u32, Some(&mut got), None) }
            .map_err(|e| format!("query USN journal: {e}"))?;
        let jid = j.UsnJournalID as i64;
        let (start, note) = match cursor {
            Some((id, usn)) if id == jid && usn >= j.FirstUsn => (usn, None),
            Some(_) => (j.NextUsn, Some("USN journal wrapped or was recreated: changes since the last read are lost, restarting from now".to_string())),
            None => (j.NextUsn, None),
        };

        let mut files: HashMap<u64, Seen> = HashMap::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut usn = start;
        while usn < j.NextUsn {
            let req = READ_USN_JOURNAL_DATA_V0 { StartUsn: usn, ReasonMask: u32::MAX, ReturnOnlyOnClose: 0, Timeout: 0, BytesToWaitFor: 0, UsnJournalID: j.UsnJournalID };
            unsafe {
                DeviceIoControl(self.vol, FSCTL_READ_USN_JOURNAL, Some(&req as *const _ as _), size_of::<READ_USN_JOURNAL_DATA_V0>() as u32, Some(buf.as_mut_ptr() as _), buf.len() as u32, Some(&mut got), None)
            }
            .map_err(|e| format!("read USN journal: {e}"))?;
            if got < 8 {
                break;
            }
            let next = i64::from_le_bytes(buf[..8].try_into().unwrap());
            let mut off = 8;
            while off + size_of::<USN_RECORD_V2>() <= got as usize {
                let r = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const USN_RECORD_V2) };
                if r.RecordLength == 0 || off + r.RecordLength as usize > got as usize {
                    break;
                }
                let name_at = off + r.FileNameOffset as usize;
                if r.MajorVersion == 2 && r.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0 && name_at + r.FileNameLength as usize <= got as usize {
                    let units: Vec<u16> = buf[name_at..name_at + r.FileNameLength as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    let s = files.entry(r.FileReferenceNumber).or_insert(Seen { parent: 0, name: String::new(), reason: 0 });
                    // Last record wins for name and folder, so a renamed or moved file ends up under its new path.
                    s.parent = r.ParentFileReferenceNumber;
                    s.name = String::from_utf16_lossy(&units);
                    s.reason |= r.Reason;
                }
                off += r.RecordLength as usize;
            }
            if next <= usn {
                break; // no progress: stop instead of looping forever
            }
            usn = next;
        }

        let mut dirs: HashMap<u64, Option<String>> = HashMap::new();
        let mut changes = Vec::new();
        for (frn, s) in files {
            let deleted = s.reason & USN_REASON_FILE_DELETE != 0;
            let dir = dirs.entry(s.parent).or_insert_with(|| path_of(self.vol, s.parent));
            let path = match (dir, deleted) {
                (Some(d), _) => format!(r"{}\{}", d.trim_end_matches('\\'), s.name),
                (None, true) => match self.big.get(&frn) {
                    Some(p) => p.clone(),
                    None => continue, // small or never seen: nothing stored to correct
                },
                (None, false) => continue, // folder not readable
            };
            let bytes = if deleted { 0 } else { std::fs::metadata(&path).map_or(0, |m| m.len() as i64) };
            // Renamed or moved (a finished browser download, a delete to the Recycle Bin): the old path is empty now.
            if let Some(old) = self.big.get(&frn).filter(|o| **o != path) {
                changes.push(FileChange { path: old.clone(), reason: USN_REASON_RENAME_OLD_NAME, bytes: 0 });
            }
            if deleted {
                self.big.remove(&frn);
            } else if bytes >= winwatch_core::USN_MIN_BYTES {
                self.big.insert(frn, path.clone());
            }
            changes.push(FileChange { path, reason: s.reason, bytes });
        }
        Ok((UsnBatch { changes, journal_id: jid, next_usn: usn }, note))
    }
}

/// Full path of a folder from its file reference number, e.g. `C:\Users\me\Downloads`.
fn path_of(vol: HANDLE, frn: u64) -> Option<String> {
    let id = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: frn as i64 } };
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let h = unsafe { OpenFileById(vol, &id, FILE_READ_ATTRIBUTES.0, share, None, FILE_FLAG_BACKUP_SEMANTICS) }.ok()?;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetFinalPathNameByHandleW(h, &mut buf, VOLUME_NAME_DOS) } as usize;
    unsafe {
        let _ = CloseHandle(h);
    }
    if n == 0 || n > buf.len() {
        return None;
    }
    let p = String::from_utf16_lossy(&buf[..n]);
    Some(p.strip_prefix(r"\\?\").unwrap_or(&p).to_string())
}
