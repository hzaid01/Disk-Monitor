//! Spike (b): list BITS jobs natively via COM (IBackgroundCopyManager), all users if allowed, else own jobs.
use windows::Win32::Networking::BackgroundIntelligentTransferService::{BG_JOB_ENUM_ALL_USERS, BG_JOB_PROGRESS, BackgroundCopyManager, IBackgroundCopyManager};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};

fn main() -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let t = std::time::Instant::now();
    let mgr: IBackgroundCopyManager = unsafe { CoCreateInstance(&BackgroundCopyManager, None, CLSCTX_LOCAL_SERVER)? };
    let (jobs, scope) = match unsafe { mgr.EnumJobs(BG_JOB_ENUM_ALL_USERS) } {
        Ok(e) => (e, "all users"),
        Err(err) => { println!("all-users enum failed: {err}"); (unsafe { mgr.EnumJobs(0)? }, "own user") }
    };
    let mut count = 0;
    loop {
        let mut slot = [None];
        let mut fetched = 0u32;
        let _ = unsafe { jobs.Next(&mut slot, &mut fetched) };
        let Some(job) = slot[0].take() else { break };
        if fetched == 0 { break }
        count += 1;
        let name = unsafe { job.GetDisplayName()? };
        let name_s = unsafe { name.to_string().unwrap_or_default() };
        unsafe { CoTaskMemFree(Some(name.0 as _)) };
        let state = unsafe { job.GetState()? };
        let mut p = BG_JOB_PROGRESS::default();
        unsafe { job.GetProgress(&mut p)? };
        if count <= 5 { println!("  {name_s:?} state {} bytes {}/{}", state.0, p.BytesTransferred, p.BytesTotal); }
    }
    println!("{count} BITS jobs ({scope}) in {:?}", t.elapsed());
    Ok(())
}
