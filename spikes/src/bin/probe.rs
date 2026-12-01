//! Spike (c)+(f): read DO jobs and PID->service natively via WMI, no PowerShell. Prints timings and own RAM.
#![allow(non_snake_case, non_camel_case_types)]
use serde::Deserialize;
use std::time::Instant;
use windows::Win32::System::{ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS}, Threading::GetCurrentProcess};
use wmi::WMIConnection;

#[derive(Deserialize, Debug)]
struct MSFT_DeliveryOptimizationFile {
    FileId: String,
    FileSize: u64,
    TotalBytesDownloaded: u64,
    Status: u32,
    PredefinedCallerApplication: Option<String>,
    IsBackground: Option<bool>,
}

#[derive(Deserialize, Debug)]
struct Win32_Service {
    Name: String,
    ProcessId: u32,
}

fn mem_mb() -> (f64, f64) {
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).unwrap() };
    (c.WorkingSetSize as f64 / 1e6, c.PeakWorkingSetSize as f64 / 1e6)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("start RAM: {:.1} MB", mem_mb().0);

    for round in 1..=3 {
        let t = Instant::now();
        let dom = WMIConnection::with_namespace_path(r"root\Microsoft\Windows\DeliveryOptimization")?;
        let jobs: Vec<MSFT_DeliveryOptimizationFile> = dom.query()?;
        let t_do = t.elapsed();

        let t = Instant::now();
        let cim = WMIConnection::new()?;
        let svcs: Vec<Win32_Service> = cim.raw_query("SELECT Name, ProcessId FROM Win32_Service WHERE State = 'Running'")?;
        let t_svc = t.elapsed();

        println!("round {round}: DO {} jobs in {:?}; {} running services in {:?}", jobs.len(), t_do, svcs.len(), t_svc);
        if round == 1 {
            if let Some(j) = jobs.first() { println!("  first DO job: {j:?}"); }
            for name in ["DoSvc", "BITS", "wuauserv"] {
                let pid = svcs.iter().find(|s| s.Name == name).map(|s| s.ProcessId);
                let sharing: Vec<_> = pid.map(|p| svcs.iter().filter(|s| s.ProcessId == p).map(|s| s.Name.as_str()).collect()).unwrap_or_default();
                println!("  {name}: pid {pid:?}, services in that process: {sharing:?}");
            }
        }
    }
    let (ws, peak) = mem_mb();
    println!("end RAM: {ws:.1} MB working set, {peak:.1} MB peak");
    Ok(())
}
