# Project prompt: Windows Download & Disk Monitor (working name: WinWatch)

**Language: Rust** for everything (collector, core, and UI). The only possible non-Rust piece is the small .NET ETW helper in M3, and only if `ferrisetw` fails.

Build a Windows desktop tool in Rust. Work milestone by milestone and stop after each one to report what you ran and what the real output was. Do not claim something works until you have run it.

## 1. What we are building

Problem: Windows downloads and updates things in the background and nothing says what they are. In Resource Monitor the traffic shows up as `svchost.exe (netsvcs)` at 4 MB/s, and the C: drive silently loses several GB. Existing tools (Resource Monitor, GlassWire, NetLimiter, System Informer, WizTree) show either per-process traffic or disk size. None of them name a background download ("Windows Update, 4.9 GB, 3% done") and show where the disk space went over time.

The tool must do two things better than the others:

1. **Name every background download/update**: what it is, size, progress, speed, and which Windows component started it.
2. **Disk growth timeline**: how C: free space changed over time and which files/folders grew.

Build nothing outside these two until both work.

The tool is a read-only observer: it never changes the system, never stops services, never deletes files, and never sends data off the machine.

Non-goals for now: cross-platform support, blocking or stopping downloads, cleaning files, cloud sync.

## 2. Architecture

Cargo workspace with three crates:

- `core`: shared types, SQLite schema, naming/attribution rules. No UI, no OS calls.
- `collector`: always-on background process with a tray icon, no window. Polls the sources and writes SQLite.
- `ui`: native Rust GUI (`egui`/`eframe`), opened on demand, reads the SQLite file read-only (WAL mode). No webview, no Electron.

The collector runs all day, so it must stay tiny. The UI only exists while it is open. If `egui` charts turn out painful, the `ui` crate can later be swapped for a Tauri front end without touching the collector.

Suggested crates (use latest compatible versions, check each one exists and builds before relying on it): `windows` (Microsoft's official Win32/COM/registry bindings), `rusqlite` (feature `bundled`), `eframe` + `egui` + `egui_plot`, `tray-icon`, `ferrisetw` (ETW), `serde`, `serde_json`, `tracing`.

Resource targets (measure, do not assume, and report real numbers):

- Collector idle: aim for under 30 MB resident memory and about 0% CPU between polls.
- Spawning PowerShell is heavy. Batch all PowerShell queries of one poll cycle into a single invocation that returns JSON, and measure its peak memory. If it is too heavy, replace the hot paths with native COM/WinAPI calls.

## 3. Data sources

Status legend: **Verified** = confirmed in Microsoft docs or on my machine. **To verify** = from memory, test in M0 before building on it.

| Source | What it gives | How to read | Status |
|---|---|---|---|
| Delivery Optimization (DO) | Live snapshot of every current DO job: `FileId` (GUID/hash, no human name), `FileSize`, `TotalBytesDownloaded`, `BytesFromHttp`, `Status` (Downloading/Complete/Caching/Paused), `Priority`, `SourceURL`, `PredefinedCallerApplication`, `ExpireOn`, `IsPinned` | PowerShell `Get-DeliveryOptimizationStatus`; summary via `Get-DeliveryOptimizationPerfSnap` (`DownlinkBps`, `CacheSizeBytes`, `AvailableDiskBytes`); cache folder via `Get-DOConfig -Verbose` (`WorkingDirectory`) | Verified (docs + my machine) |
| BITS | Job `DisplayName`, `JobState`, `BytesTransferred`, `BytesTotal`, owner | `Get-BitsTransfer -AllUsers` | Verified on my machine (jobs seen: `Chrome Component Updater`, `Edge Component Updater`, `VsBitsDownloadJob`). Admin need: to verify |
| Windows Update Agent (WUA) COM API | Update history (`IUpdateSearcher::QueryHistory`), pending updates (`Search`) | COM via the `windows` crate | History/search verified in docs. `IDownloadProgress` is documented as the progress of an asynchronous download operation started by the caller, so do not rely on it to watch Windows' own running download. Use DO for live progress |
| Office Click-to-Run | Installed version, update channel | Registry `HKLM\SOFTWARE\Microsoft\Office\ClickToRun\Configuration` (`VersionToReport`, `CDNBaseUrl`, `UpdateChannel`) | Registry keys verified via search. The Office update download itself appeared as DO jobs whose `FileId` contains `16_0_` (seen on my machine) |
| Chrome/Edge component updater | Large component downloads (Chrome's 4 GB on-device AI model came through BITS as `Chrome Component Updater`) | BITS (above); folder sizes under `%LOCALAPPDATA%\Google\Chrome\User Data` | Verified on my machine |
| Per-process network | Send/receive bytes per process over time | ETW kernel network events (provider `Microsoft-Windows-Kernel-Network`) | To verify: that it gives per-process byte counts. ETW sessions need elevation |
| TCP connections | Established connections and owning PID | `GetExtendedTcpTable` or `Get-NetTCPConnection` | Verified (no byte counts) |
| NTFS USN change journal | Which files changed and why, whole volume | `FSCTL_QUERY_USN_JOURNAL`, `FSCTL_READ_USN_JOURNAL`, `FSCTL_ENUM_USN_DATA` on `\\.\C:` | Control codes verified in docs. Volume must be NTFS 3.0+ or ReFS. The journal has a `MaximumSize` and old records get truncated. To verify: admin requirement, and that records carry no file size (size must be read separately) |
| C: free space | Free/total bytes | `GetDiskFreeSpaceEx` | Standard |
| Watch-list files | Size of known heavy files | `std::fs::metadata` polling | From my WizTree scan: WSL `ext4.vhdx` ~19.5 GB (find its real path under `AppData\Local\Packages\...\LocalState`), `hiberfil.sys` ~6.3 GB, Chrome `User Data` ~7.7 GB |
| PID to service | Which services run inside a shared `svchost.exe` | WMI `Win32_Service.ProcessId` (or `tasklist /svc`) | To verify |

Example DO job from my machine (use this shape for test fixtures): `FileId 50caf2fe...`, `FileSize 4898703157`, `PredefinedCallerApplication: WU Client Download`, `Priority: Background`, `SourceURL` on `*.delivery.mp.microsoft.com`, `Status: Caching/Downloading`. A second DO family had `FileId` like `95D2EE60-C9D3-45E4-876D-BAE16D758A87_16_0_20527_20150_STREAM_X64_X_NONE` (Microsoft Office update).

## 4. SQLite data model (starting point)

- `samples(id, ts)`: one row per poll cycle.
- `downloads(sample_id, source, source_id, display_name, caller, url_host, bytes_done, bytes_total, state, priority)`
- `disk_samples(sample_id, volume, free_bytes, total_bytes)`
- `file_sizes(sample_id, path, bytes)`
- `net_samples(sample_id, pid, process, services, bytes_in, bytes_out)` (from M3)
- `unknown_traffic(sample_id, pid, remote_ip, bytes)`
- `usn_events(ts, path, reason, size_after)` (from M4)

Store the raw source fields as JSON next to the parsed columns, so naming rules can be improved later without re-collecting.

## 5. Naming / attribution rules (the core idea)

To give a human name to a download seen in traffic, decide in this order:

1. If a DO job is `Downloading` and its byte growth over 10 s matches the `svchost` traffic rate, attribute the traffic to that job. (This rate-matching method is a proposal and untested; test it in M0/M2.)
2. Name from `PredefinedCallerApplication` (`WU Client Download` becomes "Windows Update").
3. Name from the `SourceURL` host (`delivery.mp.microsoft.com` means Microsoft content).
4. Name from the `FileId` pattern (a GUID containing `16_0_` means "Microsoft Office update").
5. If no DO job matches, check BITS jobs (`DisplayName`).
6. Otherwise log it as `unknown svchost traffic` with the remote IP. An IP-based guess is only a hint, never a name.

Keep these rules as small functions plus config in `core`, with unit tests using real captured fixtures.

## 6. Milestones (in order)

**M0: Spike (no app code yet).**
Write `SPIKE_RESULTS.md` answering, with real command output:
- (a) Does `Get-DeliveryOptimizationStatus` work from `pwsh` and from Windows PowerShell 5.1, and does it need admin?
- (b) Does `Get-BitsTransfer -AllUsers` need admin?
- (c) PID to service mapping for a shared `svchost`.
- (d) Does ETW `Microsoft-Windows-Kernel-Network` give per-process byte counts, tested with `ferrisetw`?
- (e) Can the USN journal be opened, and what does a record contain?
- (f) Memory and CPU cost of one batched PowerShell poll.

Done when every "To verify" item in section 3 is Verified or marked Failed with the reason, and the plan is adjusted.

**M1: Collector v0.**
Poll every 10 minutes (configurable): DO jobs, unfinished BITS jobs, C: free space, watch-list file sizes. Write to SQLite.
Done when it runs for 1 hour without crashing, the DB has sensible rows, and the memory number is reported.

**M2: Attribution.**
Implement section 5 with tests. Add a 10-second fast poll that only runs while a download is active.
Done when it correctly labels the running Windows Update download and the Office update on my machine, with the output shown.

**M3: Per-process network (ETW).**
Try `ferrisetw` first. If it cannot give per-process bytes, build a tiny separate helper (C#/.NET with `Microsoft.Diagnostics.Tracing.TraceEvent`) and have the collector read its output.
Done when `svchost` traffic is split by PID with bytes over time.

**M4: Disk growth timeline.**
USN journal reader (opt-in, admin only). Combine with `disk_samples` to answer: "free space dropped X GB between times A and B; these folders grew".
Done when it correctly explains a real drop that I trigger, for example by downloading a known large file.

**M5: egui UI**, three screens:
- *Now*: table of current downloads (name, source, size, progress, speed, started by).
- *Timeline*: C: free space over time, with the biggest growth causes listed under each drop.
- *Big files*: watch-list files and their size history.

Done when it loads fast, reads the DB read-only, and does not freeze while the collector writes.

**M6: Tray, packaging, README.**
Tray icon (open UI, pause, quit), optional autostart (off by default), release `.exe`. README with screenshots/GIF, the problem story, and a table of measured numbers only: collector idle RAM, UI RAM, CPU, DB growth per day.

## 7. Definition of done

- A release build I can start by double-clicking, in a public-ready repo.
- It correctly names these three real cases from my machine: a Windows Update download, an Office update, a Chrome/Edge component download.
- The README has measured resource numbers and a one-line statement of what is different from Resource Monitor, GlassWire, and WizTree.
