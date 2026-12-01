# Phase 0 spike results (2026-12-01)

Machine: Windows 11 Pro 10.0.26300, pwsh 7.6.10, Windows PowerShell 5.1.26100. All numbers below were measured on this machine. Spike code: `spikes/` (not part of the workspace).

## Allowed APIs (checked to exist and work)

| Need | API | Source |
|---|---|---|
| DO jobs | WMI `root\Microsoft\Windows\DeliveryOptimization` class `MSFT_DeliveryOptimizationFile` (what `Get-DeliveryOptimizationStatus` reads, see `DeliveryOptimizationStatus.psm1` line 246) via `wmi` crate 0.18 | module source on this machine |
| DO totals | same namespace, `MSFT_DOCurrentStatus` (`CacheSizeBytes`, `DiskAvailableBytes`, ...) | `DeliveryOptimizationStatus.psm1` line 309 |
| DO status number | 0 Downloading, 1 Complete, 2 Caching, 3 Paused (`enum SwarmStatus` in the .psm1) | module source |
| BITS jobs | COM `IBackgroundCopyManager::EnumJobs(BG_JOB_ENUM_ALL_USERS)` via `windows` 0.62 feature `Win32_Networking_BackgroundIntelligentTransferService` (`Next(&mut [slot], &mut fetched)`, `GetProgress(&mut BG_JOB_PROGRESS)`) | windows crate source |
| PID → service | WMI `SELECT Name, ProcessId FROM Win32_Service WHERE State='Running'` via `wmi` crate | run |
| Per-process network bytes | ETW provider Microsoft-Windows-Kernel-Network `7dd42a49-5329-4832-8dfd-43d979153a88`, fields `PID`, `size`, via `ferrisetw` 1.2 `UserTrace` | run |
| USN journal | `CreateFileW("\\.\C:")` + `FSCTL_QUERY_USN_JOURNAL` + `FSCTL_READ_USN_JOURNAL`, records `USN_RECORD_V2` | run |
| Stop a BITS job | `Remove-BitsTransfer` (COM: `IBackgroundCopyJob::Cancel`) | run |
| Clear DO cache | `Delete-DeliveryOptimizationCache [-FileId] [-Force]` (exists; NOT run, it deletes) | `Get-Command` |

Do not use: `IDownloadProgress` (only for downloads we start), `Set-DeliveryOptimizationStatus` to stop a job (it only has `-Pin` and `-ExpireOn`).

## Results

| # | Question | Result |
|---|---|---|
| a | `Get-DeliveryOptimizationStatus` from pwsh 7 / PS 5.1, needs admin? | **Works in both without admin.** 13 jobs (12 "WU Client Download", 1 "Microsoft Component Updater DO Job"). |
| b | `Get-BitsTransfer -AllUsers` needs admin? | **Yes.** Without admin: "Access is denied (0x80070005)", same for native `EnumJobs(ALL_USERS)`. Own jobs work without admin (24 jobs, 84 ms native). With admin: all users, 115 ms. No Chrome/Edge job existed at test time. |
| c | PID → service for shared svchost | **Works without admin.** WMI `Win32_Service`: 140 services, 63–125 ms native (3 s via PowerShell CIM). `DoSvc` (PID 10984) and `BITS` (PID 11632) each run in **their own** svchost; `wuauserv` was stopped. |
| d | ETW Kernel-Network per-process bytes? | **Yes, needs admin.** Without admin: "Access is denied". With admin, 20 s: bytes per PID (top PID 26896 = the test download, 467 KB). Event ids seen: 10/11 (TCP v4 send/recv), 42/43 (UDP v4), plus 12 and 18; **id 18 carried almost the same bytes as id 11 — count only send/recv ids or bytes are doubled.** |
| e | USN journal: open, record contents | **Works, needs admin.** Without admin: "Access is denied". Journal `MaximumSize` = **32 MB**, and First→Next USN already spans ~34 MB, so it holds only recent history. Records give name, reason, file/parent reference, timestamp — **no size and no full path** (path needs parent-ref lookup, size needs a separate `metadata` call). |
| f | Cost of one batched PowerShell poll | pwsh 7: 1.6–3.8 s, ~1.6 s CPU, **peak 174–177 MB**. PS 5.1: 1.6–2.1 s, ~1.2 s CPU, **peak 129–136 MB**. Native Rust via WMI instead: DO 13–152 ms, whole probe **12.6 MB** RAM. |
| g | Folder scan speed (no admin, `std::fs` walk of C:) | **108 s**, 1,520,285 files, 322.9 GB of ~327 GB used (~99%), 190 unreadable dirs, **peak 13.5 MB** RAM. |
| h | Stop downloads | Own BITS job: `Remove-BitsTransfer` works without admin (job gone, no file). Other users' (SYSTEM) jobs: not tested, no such job existed. DO (Windows Update/Office): **no cmdlet can stop one job** → keep the "open Windows Update settings to pause" action. |

## Plan adjustments

1. **No PowerShell in the collector.** Read DO through WMI (`wmi` crate) and BITS through COM. Keeps the collector around ~13 MB instead of a 130–177 MB spike every poll, and makes the 10 s fast poll cheap. Risk: `MSFT_DeliveryOptimizationFile` is not a documented API (the cmdlet on top of it is); keep the PowerShell path as a fallback if the class disappears.
2. **Admin splits the features.** Without admin: DO jobs, own BITS jobs, PID→service, C: free space, folder scan. With admin only: Chrome/Edge (SYSTEM) BITS jobs, ETW per-process bytes, USN journal. Decide in Phase 2 how the collector gets admin (e.g. scheduled task "run with highest privileges") or runs with those features off.
3. **No MFT reader.** The plain `std::fs` walk is good enough for a daily scan (Phase 6).
4. **ETW (Phase 4): sum only send/recv event ids** (10/11, 26/27, 42/43, 58/59), not every event with a `size` field.
5. **USN (Phase 5): journal is small (32 MB).** Read it often (every poll) and handle "journal wrapped" by falling back to the scan diff; resolve names to paths via parent references.
6. **Attribution (Phase 3/4) is easier than feared:** DoSvc and BITS each have their own svchost PID, so traffic from DoSvc's PID is Delivery Optimization traffic, no rate matching needed in the common case.

## Still to capture later

- A live Chrome/Edge BITS job and an Office DO job (`_16_0_` FileId) as fixtures for Phase 3 naming tests — none existed today.
