//! Spike (e): open the C: USN journal read-only, print journal info and the fields of a few records. Needs admin.
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0, USN_RECORD_V2};
use windows::core::w;

fn main() {
    let h = match unsafe { CreateFileW(w!(r"\\.\C:"), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) } {
        Ok(h) => h,
        Err(e) => { println!("open \\\\.\\C: FAILED: {e} (needs admin?)"); return }
    };
    let mut j = USN_JOURNAL_DATA_V0::default();
    let mut got = 0u32;
    if let Err(e) = unsafe { DeviceIoControl(h, FSCTL_QUERY_USN_JOURNAL, None, 0, Some(&mut j as *mut _ as _), size_of::<USN_JOURNAL_DATA_V0>() as u32, Some(&mut got), None) } {
        println!("FSCTL_QUERY_USN_JOURNAL FAILED: {e}");
        return;
    }
    println!("journal id {:#x}: FirstUsn {}, NextUsn {}, MaximumSize {} MB, AllocationDelta {} MB", j.UsnJournalID, j.FirstUsn, j.NextUsn, j.MaximumSize / 1_048_576, j.AllocationDelta / 1_048_576);

    let req = READ_USN_JOURNAL_DATA_V0 { StartUsn: j.FirstUsn, ReasonMask: u32::MAX, ReturnOnlyOnClose: 0, Timeout: 0, BytesToWaitFor: 0, UsnJournalID: j.UsnJournalID };
    let mut buf = vec![0u8; 64 * 1024];
    if let Err(e) = unsafe { DeviceIoControl(h, FSCTL_READ_USN_JOURNAL, Some(&req as *const _ as _), size_of::<READ_USN_JOURNAL_DATA_V0>() as u32, Some(buf.as_mut_ptr() as _), buf.len() as u32, Some(&mut got), None) } {
        println!("FSCTL_READ_USN_JOURNAL FAILED: {e}");
        return;
    }
    let mut off = 8; // first 8 bytes = next USN to read
    let mut n = 0;
    while off + size_of::<USN_RECORD_V2>() <= got as usize && n < 8 {
        let r = unsafe { &*(buf.as_ptr().add(off) as *const USN_RECORD_V2) };
        if r.RecordLength == 0 { break }
        let name_ptr = unsafe { buf.as_ptr().add(off + r.FileNameOffset as usize) as *const u16 };
        let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name_ptr, r.FileNameLength as usize / 2) });
        println!("record v{}: usn {}, reason {:#010x}, attrs {:#x}, file ref {:#x}, parent ref {:#x}, name {name:?}", r.MajorVersion, r.Usn, r.Reason, r.FileAttributes, r.FileReferenceNumber, r.ParentFileReferenceNumber);
        off += r.RecordLength as usize;
        n += 1;
    }
    println!("read {got} bytes; USN_RECORD_V2 fields: RecordLength, Major/MinorVersion, FileReferenceNumber, ParentFileReferenceNumber, Usn, TimeStamp, Reason, SourceInfo, SecurityId, FileAttributes, FileName. No file size field.");
    unsafe { let _ = CloseHandle(h); }
}
