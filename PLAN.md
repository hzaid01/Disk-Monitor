# WinWatch — Execution Plan

Source spec: [windows-monitor-claude-code-prompt.md](windows-monitor-claude-code-prompt.md) (referred to below as **SPEC**).
Each phase is self-contained: start a fresh chat, point it at SPEC + this file + the phase number.

## Primary goal

A double-clickable Windows tool that, when C: shrinks or `svchost` is pulling 4 MB/s, tells the user in plain words **what** is downloading ("Windows Update, 4.9 GB, 3% done, started by WU Client") and **where the disk space went** over time — and lets the user stop an unwanted download or free up space with one confirmed click. Nothing changes without that click.

## Scope (decided 2026-11-30)

1. **Downloads** — name every background download/update (SPEC §1.1).
2. **Disk timeline** — C: free space over time and what grew, including a simple "compare two folder scans" check (SPEC §1.2).
3. **Actions (added 2026-11-30 by user)** — stop a download, free up space. Overrides SPEC §1 "read-only" and the SPEC non-goals "blocking or stopping downloads, cleaning files". Only on an explicit user click with a confirm dialog.

Dropped after a web search showed mature free tools already do them: Task-Manager-style performance history (AppControl, Task Manager+, System Informer) and a WizTree-style folder browser (WizTree, TreeSize, FolderSizes, built-in `dfp.exe`). Only the scan-compare piece is kept, because it explains disk drops.

## Ground rules (apply to every phase)

- Observer by default: the collector never changes anything. Changes happen only in Phase 8 actions, only after the user clicks and confirms. Never send data off the machine (SPEC §1).
- Files are deleted permanently (user decision 2026-11-30, no Recycle Bin), so the confirm dialog must say "permanent, cannot be undone". Never touch `C:\Windows`, `Program Files`, `pagefile.sys`, `hiberfil.sys` or other system files.
- Do not claim a thing works until it was run; every phase ends with real command output pasted into its report.
- Stop after each phase and report: what was run, real output, measured numbers.

## Environment facts (checked 2026-11-30 on this machine)

| Item | Version found |
|---|---|
| cargo / rustc | 1.100.0 |
| PowerShell 7 (`pwsh`) | 7.6.10 |
| Windows PowerShell | 5.1.26100 |
| `windows` crate | 0.62.2 |
| `rusqlite` | 0.43.0 (use feature `bundled`) |
| UI | Tauri 2.13 (npm `@tauri-apps/cli`), Node 26.13, WebView2 158 present, Astryx 0.7.17, recharts 3 (eframe/egui dropped 2026-11-30) |
| `tray-icon` | 0.27.0 |
| `ferrisetw` | 1.2.0 |
| `wmi` | 0.18.4 (candidate for PID→service, instead of spawning PowerShell) |
| `serde_json` / `tracing` | 1.0.154 / 0.1.44 |
| `ntfs` | 0.4.0 (fast MFT read for folder scans — only if the `std::fs` walk is too slow, Phase 0g) |

---

## Phase 0 — Documentation discovery + M0 spike

> **How this serves the primary goal:** every name the tool shows comes from DO, BITS, ETW, USN or WMI. If any of those sources behaves differently than assumed (needs admin, lacks byte counts), the design changes. This phase finds out before code is written on top of guesses.

**What to do**

1. Read, and record the exact API names used, in `SPIKE_RESULTS.md` under "Allowed APIs":
   - `Get-DeliveryOptimizationStatus`, `Get-DeliveryOptimizationPerfSnap`, `Get-DOConfig` (Microsoft Learn, DeliveryOptimization module).
   - `Get-BitsTransfer` (BitsTransfer module).
   - `ferrisetw` docs.rs page + its `examples/` folder (provider/trace setup).
   - `FSCTL_QUERY_USN_JOURNAL`, `FSCTL_READ_USN_JOURNAL`, `USN_RECORD_V2/V3` (Microsoft Learn) and their paths in the `windows` crate (search docs.rs `windows` feature list for `Win32_System_Ioctl`).
   - `GetDiskFreeSpaceExW` (`Win32_Storage_FileSystem`).
   - `wmi` crate README for querying `Win32_Service`.
2. Run and capture output for SPEC §6 M0 items (a)–(f), each both elevated and non-elevated where admin is a question:
   - (a) DO status from `pwsh` and from `powershell.exe` 5.1.
   - (b) `Get-BitsTransfer -AllUsers` with/without admin.
   - (c) PID→service for a shared `svchost` (`tasklist /svc` vs `wmi` crate vs `Win32_Service.ProcessId`).
   - (d) Tiny throwaway `cargo new spike-etw` with `ferrisetw` on `Microsoft-Windows-Kernel-Network`: do events carry PID + byte size?
   - (e) Tiny `spike-usn` binary: open `\\.\C:`, query journal, read 20 records, print fields. Confirm no file size in record.
   - (f) One batched PowerShell script (DO + BITS + PerfSnap → one JSON) — measure peak working set and wall time (`Measure-Command`, `Get-Process` sampling).
   - (h) Actions, tested on a throwaway job: `Start-BitsTransfer -Asynchronous` a test file, then `Remove-BitsTransfer` it — does it need admin for jobs owned by others (Chrome/Edge run as SYSTEM)? Does Chrome/Edge just re-create the job? Is there any documented way to cancel one DO job (Windows Update/Office)? If not, the action is "open Windows Update settings so the user can pause" (`ms-settings:windowsupdate`). Run `Delete-DeliveryOptimizationCache -WhatIf` / check its docs for what it removes.
   - (g) Folder scan speed on C:: `ntfs`/`mft` crate reading the MFT (admin) vs plain `std::fs` directory walk (no admin). Record time and peak RAM for each.
3. Save real fixtures to `fixtures/` (DO JSON, BITS JSON) — they become unit-test input in Phases 2–3.

**Verification checklist**
- [ ] Every "To verify" row in SPEC §3 is now **Verified** or **Failed: reason** in `SPIKE_RESULTS.md`.
- [ ] `fixtures/do_status.json` and `fixtures/bits.json` exist with real data.
- [ ] Plan adjustments written at the bottom of `SPIKE_RESULTS.md` (e.g. "ETW failed → Phase 4 uses .NET helper").

**Anti-pattern guards**
- Don't use `IDownloadProgress` to watch Windows' own downloads (SPEC §3: only for caller-started downloads).
- Don't keep spike crates in the workspace; delete or move to `spikes/` excluded from the workspace.

---

## Phase 1 — Workspace skeleton + `core` types and schema

> **How this serves the primary goal:** the collector and UI both need one shared definition of a "download" and one DB layout; without it the naming rules have nowhere to live.

**What to implement**
- Cargo workspace: `core`, `collector`, `ui` (SPEC §2).
- `core`: plain structs for `Download`, `DiskSample`, `FileSize`; SQLite schema from SPEC §4 as one `const SCHEMA: &str`, plus `open_rw(path)` (sets `PRAGMA journal_mode=WAL`) and `open_ro(path)` (`SQLITE_OPEN_READ_ONLY`). Every table gets a `raw_json TEXT` column (SPEC §4).
- Parsers from Phase 0 fixtures → `Download` (DO and BITS).

**Doc references:** rusqlite docs (`Connection::open_with_flags`, `OpenFlags::SQLITE_OPEN_READ_ONLY`), SPEC §4, `fixtures/`.

**Verification checklist**
- [ ] `cargo test -p core` passes; tests parse both fixtures.
- [ ] Test opens an in-memory DB, applies schema, inserts + reads a row.

**Anti-pattern guards:** no OS calls in `core` (SPEC §2). No ORM, no migration framework — one schema string with `CREATE TABLE IF NOT EXISTS`.

---

## Phase 2 — M1: Collector v0

> **How this serves the primary goal:** this is the always-on recorder; without history there is no "where did the space go" and no record of a download that finished at 3 AM.

**What to implement**
- `collector` main loop: every 10 min (configurable via a CLI flag or small TOML/JSON next to the exe), run the single batched PowerShell script from Phase 0(f), parse JSON with the `core` parsers, call `GetDiskFreeSpaceExW` for C:, `std::fs::metadata` for the watch-list (SPEC §3 last rows; resolve the real WSL `ext4.vhdx` path found in Phase 0), write one `samples` row + children in one transaction.
- No tray yet; plain console process with `tracing` logs.

**Doc references:** Phase 0 "Allowed APIs", `windows` crate `GetDiskFreeSpaceExW` signature, `std::process::Command`.

**Verification checklist**
- [ ] Run for 1 hour (use a 1-minute interval for the test run) without crash.
- [ ] `sqlite3 winwatch.db "select count(*) from samples; select * from downloads limit 5;"` output pasted.
- [ ] Collector idle working set measured (`Get-Process collector | select WS,PM`) and reported vs the 30 MB target.

**Anti-pattern guards:** one PowerShell spawn per cycle, never one per cmdlet. Don't swallow parse errors silently — log and keep the raw JSON.

---

## Phase 3 — M2: Attribution rules + fast poll

> **How this serves the primary goal:** this phase turns `FileId 50caf2fe…` into "Windows Update" — it *is* the naming feature.

**What to implement**
- In `core`: one small function per SPEC §5 rule (caller → name, URL host → name, FileId pattern → name, BITS DisplayName), run in SPEC §5 order; mapping tables as a `const` array. Rule 1 (rate matching) only after Phase 4 provides per-PID bytes; until then skip it.
- In `collector`: 10-second fast poll that runs only while any job has `Status = Downloading`, stops when none do.

**Doc references:** SPEC §3 example DO job + Office FileId, SPEC §5, `fixtures/`.

**Verification checklist**
- [ ] Unit tests: WU fixture → "Windows Update"; `_16_0_` FileId → "Microsoft Office update"; BITS `Chrome Component Updater` → Chrome component; unknown → `unknown`.
- [ ] Live run output showing the real WU and Office jobs labeled on this machine.

**Anti-pattern guards:** IP-based guesses are hints, never names (SPEC §5.6). No regex crate for one `contains("_16_0_")`.

---

## Phase 4 — M3: Per-process network (ETW)

> **How this serves the primary goal:** "svchost at 4 MB/s" only becomes "Windows Update at 4 MB/s" if traffic is split by PID and service.

**What to implement**
- If Phase 0(d) succeeded: copy the `ferrisetw` trace setup from its example into `collector`, aggregate bytes per PID per poll, map PID→services via the Phase 0(c) winner, write `net_samples`; unmatched svchost traffic → `unknown_traffic`.
- If it failed: tiny .NET helper with `Microsoft.Diagnostics.Tracing.TraceEvent` writing JSON lines to stdout; collector reads it (SPEC §6 M3).
- Then enable SPEC §5 rule 1 (rate matching) using these numbers.

**Verification checklist**
- [ ] With a download running, `net_samples` shows svchost bytes split by PID with service names; output pasted.
- [ ] Collector memory re-measured with ETW on.

**Anti-pattern guards:** ETW needs elevation — collector must run fine without it (feature off, logged once), not crash.

---

## Phase 5 — M4: Disk growth timeline (USN)

> **How this serves the primary goal:** answers "free space dropped 4 GB between 14:00 and 15:00; these folders grew".

**What to implement**
- Opt-in, admin-only USN reader based on the Phase 0(e) spike: store last USN, read new records each cycle, aggregate by top-level folder, read sizes via `metadata` for changed files (USN has no size), write `usn_events`.
- `core` query: given two `disk_samples`, return the drop and top-N growing folders/files.

**Verification checklist**
- [ ] Download a known large file (e.g. a 1 GB test file), then show the query output naming that folder and the right size.
- [ ] Handles journal truncation (`MaximumSize` wrap) by logging and resyncing, not crashing.

**Anti-pattern guards:** never write to the volume; open `\\.\C:` read-only.

---

## Phase 6 — Folder scan compare

> **How this serves the primary goal:** comparing two folder scans explains a disk drop ("C:\Users\…\Downloads grew 4 GB") even without admin rights or the USN journal.

**What to implement**
- Scanner using the Phase 0(g) winner (`std::fs` walk; MFT read only if the walk is too slow). Runs once a day in the collector and on demand.
- Tables: `scans(id, ts, volume, method)`, `folder_sizes(scan_id, path, bytes)` — only folders ≥ 10 MB, to keep the DB small.
- `core` query: diff two scans → folders that grew most (feeds the Timeline screen).

**Verification checklist**
- [ ] Copy a known 1 GB file, rescan, diff shows that folder +1 GB.
- [ ] Scan time and peak RAM reported.

**Anti-pattern guards:** no folder-browser UI (dropped). Don't follow junctions/symlinks (double counting, loops). The scanner itself never deletes or moves files — that only happens through Phase 8 actions.

---

## Phase 7 — M5: UI (Tauri 2 + React + Astryx) — frontend built first, 2026-11-30

> **How this serves the primary goal:** the user has to see the answers; three screens map exactly to the two features.

**Done already (mock data):** `ui/` = Tauri 2.13 + Vite + React 19 + Astryx 0.7.17 (neutral theme, light/dark follows Windows) + recharts. Screens *Now*, *Timeline*, *Big files* with Stop / Pause updates / Clear cache / Delete buttons and confirm dialogs. All data comes from `ui/src/data.ts` (shaped like SPEC §3 jobs); actions only show a "Demo" toast.

**What is left**
- Replace `ui/src/data.ts` with Tauri commands (`invoke`) that read the DB via `core::open_ro`, refreshed on a timer.
- Wire the action buttons to Phase 8 Rust commands.

**Doc references:** `ui/AGENTS.md` (Astryx rules: templates first, no raw div/hex/px, `npx astryx component <Name>` before using one). Tauri 2 `invoke` / `#[tauri::command]` docs.

**Verification checklist**
- [ ] `npm run build` and `npx astryx doctor --built dist` pass (they do with mock data: 0 fail).
- [ ] Startup time measured; UI stays responsive while collector writes.
- [ ] UI RAM measured (WebView2 included) — report honestly.

**Anti-pattern guards:** UI never writes to the DB. Delete blocklist is checked again in Rust; the UI copy in `ui/src/format.ts` is only for greying out buttons.

---

## Phase 8 — Actions: stop a download, free up space

> **How this serves the primary goal:** after the tool names "Chrome AI model, 4 GB" or "Delivery Optimization cache, 6 GB", the user can act on it right there instead of hunting for the setting.

**What to implement** (each action = a button in the UI → confirm dialog that says exactly what will happen and how much space it frees → run → show result)
- **Stop a BITS download** (Chrome/Edge/VS updaters, all users — collector is admin): COM `IBackgroundCopyJob::Cancel`. Warn that the app may start it again later.
- **Windows Update download** (user request 2026-12-01; Windows has no "cancel one DO job" API, so use the official Windows Update Agent COM API instead):
  - *Skip this update*: WUA `IUpdate.IsHidden = true` for that update (documented, admin) — Windows stops offering/downloading it; then `Delete-DeliveryOptimizationCache -FileId` for its partial files. Undo = unhide (show hidden updates in the app).
  - *Pause all updates*: WUA `IAutomaticUpdates::Pause` (method exists on this machine; test it really pauses on Win 11 before shipping — if not, fall back to opening `ms-settings:windowsupdate`).
  - *Slow it down*: DO background bandwidth limit (`MSFT_DeliveryOptimizationConfig` / `Set-DOPercentageMaxBackgroundBandwidth`, documented).
  - To test when a real update is downloading: does hiding stop the running DO job, and can the DO job be matched to its WUA update (title/size)?
- **Office download**: no per-download API either; offer *Slow it down* and open Office's own "Disable updates" (File → Account) — test first.
- **Clear Delivery Optimization cache**: `Delete-DeliveryOptimizationCache -Force` (documented Microsoft cmdlet). Show cache size from `Get-DeliveryOptimizationPerfSnap` (`CacheSizeBytes`) before/after.
- **Delete a file/folder permanently**: from *Big files* or a Timeline scan diff row, using `std::fs::remove_file` / `std::fs::remove_dir_all` (std's `remove_dir_all` does not follow symlinks/junctions). Dialog shows full path + size + "permanent, cannot be undone". Blocklist in `core`: `C:\Windows`, `C:\Program Files*`, `C:\ProgramData\Microsoft`, any root system file (`pagefile.sys`, `hiberfil.sys`, `swapfile.sys`), WSL `ext4.vhdx` (warn only: tell user to use `wsl --manage --set-sparse` or WSL's own tools instead).
- The collector runs elevated (user decision 2026-12-01): started at logon by a Task Scheduler task with "Run with highest privileges" (one UAC prompt when the task is installed, none after). It performs all actions; the UI (non-elevated) asks it over a local named pipe. No per-action UAC prompt.
- Every action appended to `actions.log` next to the DB (time, action, target, result). The UI keeps the DB read-only.

**Verification checklist**
- [ ] Cancel a test BITS job started for the test; `Get-BitsTransfer` shows it gone. Output pasted.
- [ ] Clear DO cache; `CacheSizeBytes` before/after pasted, C: free space went up.
- [ ] Delete a test 1 GB file; it is gone (not in Recycle Bin) and C: free space went up by ~1 GB.
- [ ] Delete a test folder containing a junction to another folder; the junction target is untouched.
- [ ] Unit test: blocklist rejects `C:\Windows\System32\x.dll`, `C:\pagefile.sys`, `C:\Program Files (x86)\a`; allows `C:\Users\me\Downloads\big.iso`.
- [ ] Cancel in the confirm dialog does nothing (log shows no action).

**Anti-pattern guards:** delete code lives in one function in `ui` that checks the blocklist first; nothing else calls `remove_file`/`remove_dir_all`. No `Stop-Service`, `sc stop`, killing `svchost`, or editing Windows Update registry keys. No action without a confirm dialog. No automatic/scheduled cleanup.

---

## Phase 9 — M6: Tray, packaging, README

> **How this serves the primary goal:** turns working pieces into something the user starts by double-clicking and keeps running.

**What to implement**
- `tray-icon` in collector: Open UI (spawn `ui.exe`), Pause, Quit. Optional autostart via `HKCU\...\Run`, **off by default**.
- `cargo build --release`; README with problem story, screenshots/GIF, measured-numbers table only, one-line comparison vs Resource Monitor / GlassWire / WizTree.

**Verification checklist**
- [ ] Double-click release exe → tray appears, Open UI works, Quit exits cleanly.
- [ ] README numbers each trace to a pasted measurement.

---

## Phase 10 — Final verification

> **How this serves the primary goal:** proves SPEC §7: the three real cases are named correctly, with real numbers.

- [ ] Live demo output: Windows Update download, Office update, Chrome/Edge component download — each correctly named.
- [ ] A real disk drop is explained on the Timeline (USN and/or scan diff).
- [ ] One stop-download and one free-space action shown end to end, with `actions.log` lines.
- [ ] `cargo test --workspace` passes.
- [ ] Grep guards: no `IDownloadProgress`; `remove_file`/`remove_dir_all` appear only in the one Phase 8 delete function (after the blocklist check); no `DeleteFile`/`Stop-Service`/`ControlService`/`TerminateProcess` anywhere; no network send code (`reqwest`, `TcpStream::connect`) in the workspace.
- [ ] Resource table: collector idle RAM, UI RAM, CPU, DB growth/day — all measured.

## Not now

Task-Manager-style CPU/RAM/GPU history · WizTree-style folder browser/treemap · cross-platform · Recycle Bin / undo · automatic/scheduled cleanup · stopping Windows services · killing processes · cloud sync.
