# WinWatch — project memory

Running log of facts, decisions and status. Newest at the top of each section. Update at the end of every phase.

## Status

| Phase | State | Date |
|---|---|---|
| Plan written ([PLAN.md](PLAN.md)) | done | 2026-11-30 |
| 0 — Spike (M0, incl. folder scan speed) | done: all items a–h answered, see SPIKE_RESULTS.md | 2026-12-01 |
| 1 — Skeleton | done: workspace + `winwatch-core` (types, DO/BITS parsers, schema, open_rw/open_ro, insert_sample), 7 tests pass | 2026-12-01 |
| 2 — Collector v0 (M1) | started: `collector` lib with live readers (DO, BITS, WUA); no 10-min loop, no DB writes, no 1-h run yet | 2026-12-01 |
| 3 — Attribution (M2) | partly: `core::name()` rules 2–5 + tests; 10 s fast poll is in the UI only; Office/Chrome not seen live yet | 2026-12-01 |
| 4 — ETW network (M3) | not started | |
| 5 — Disk timeline / USN (M4) | not started | |
| 6 — Folder scan compare | not started | |
| 7 — UI (M5), Tauri + Astryx | Now screen live; Timeline + Big files still mock | 2026-12-01 |
| 8 — Actions | built + confirm dialogs (stop BITS, skip/bring back update, pause, speed limit); NOT yet tested as admin; file delete + DO cache still demo | 2026-12-01 |
| 9 — Tray + release (M6) | not started | |
| 10 — Final verification | not started | |

## Verified facts

- 2026-12-01: DO status "Caching" = leftover partial file in the DO cache, NOT a running download (13 such jobs, 2–16% done, while Windows Update said "You're up to date"). Now screen hides them unless their bytes move. The stale `ui/src-tauri/target/debug/ui.exe` (20:21) is the old MOCK build; the real one is `target/debug/ui.exe`. Actions log to `%LOCALAPPDATA%\WinWatch\actions.log`.

- 2026-12-01: `Get-DeliveryOptimizationStatus` works from pwsh 7 WITHOUT admin (13 jobs: 12 "WU Client Download", 1 "Microsoft Component Updater DO Job", all Caching). Windows PowerShell 5.1 not tested yet.
- 2026-12-01: `Get-BitsTransfer` (own user) works without admin (24 VsBitsDownloadJob, all Transferred). `Get-BitsTransfer -AllUsers` FAILS without admin: "Access is denied (0x80070005)". So Chrome/Edge (SYSTEM-owned) jobs need an elevated collector or are missed.
- 2026-12-01: Crate is named `winwatch-core` (folder `core/`) because `core` clashes with Rust's built-in crate. Workspace root `Cargo.toml` = core + ui/src-tauri; build output now in root `target/`.
- 2026-12-01: Fixtures: SourceURL query (signed tokens) stripped, BITS OwnerAccount replaced with `PC\user`. BITS unknown total = u64::MAX, stored as 0.

- 2026-12-01: `npx tauri build --debug --no-bundle` builds `ui/src-tauri/target/debug/ui.exe` (2 min 22 s first build); it opens a window titled "WinWatch" showing the mock screens.

- 2026-11-30: cargo/rustc 1.100.0, pwsh 7.6.10, Windows PowerShell 5.1.26100 installed. `sqlite3` CLI is NOT installed.
- 2026-11-30: cmdlets present on this machine: `Delete-DeliveryOptimizationCache` (DeliveryOptimization), `Remove-BitsTransfer`, `Suspend-BitsTransfer` (BitsTransfer).- 2026-11-30: latest crates — windows 0.62.2, rusqlite 0.43.0, eframe 0.37.0, egui_plot 0.38.0, tray-icon 0.27.0, ferrisetw 1.2.0, wmi 0.18.4, ntfs 0.4.0.
- 2026-11-30: web search — no existing tool found that names background downloads (DO FileId → name, svchost traffic → Windows Update) or links disk drops to them. Performance history (AppControl, Task Manager+, System Informer) and folder-size tools (WizTree, TreeSize, FolderSizes, SizeTrend, built-in `dfp.exe`) already exist.

## Decisions

- 2026-12-01: Now screen is REAL: `collector` crate (lib) reads DO via WMI, BITS via COM (all users when admin), pending updates via WUA; actions cancel_bits, set_update_hidden (skip/bring back), pause_updates (IAutomaticUpdates::Pause, unverified on Win 11), set_do_bandwidth_pct, clear_do_cache, relaunch_as_admin. Tauri commands in `ui/src-tauri/src/lib.rs`. `core::name()` = SPEC §5 rules 2–5 with tests. This machine already had a 45% DO background bandwidth limit before WinWatch touched anything.

- 2026-12-01: User wants the app to run with admin, always in background → collector elevated via Task Scheduler (highest privileges, at logon); UI non-elevated, sends actions to the collector over a named pipe. Include Chrome/Edge (SYSTEM) BITS jobs + cancel. For Windows Update: build "Skip this update" (WUA IUpdate.IsHidden), "Pause all updates" (IAutomaticUpdates::Pause, test on Win 11), "Slow it down" (DO bandwidth limit).
- 2026-12-01: WUA COM (`Microsoft.Update.Session`) works without admin and gives real update titles (1 pending: "Apple, Inc. USBDevice Driver Update"), but an online search took 50 s — run it on the 10-min poll only, never the 10 s fast poll.

- 2026-12-01: From Phase 0 (SPIKE_RESULTS.md): collector uses NO PowerShell — DO via WMI `MSFT_DeliveryOptimizationFile` (wmi crate), BITS via COM, services via WMI `Win32_Service`. No MFT reader (std::fs walk = 108 s, 13.5 MB). ETW: count only send/recv event ids. Admin needed for SYSTEM BITS jobs, ETW, USN — how the collector gets admin is decided in Phase 2.

- 2026-11-30: UI switched from egui to Tauri 2 + React + Astryx (user wanted design skills; still a Windows .exe). Frontend built FIRST with mock data in `ui/src/data.ts`; build + `astryx doctor --built dist` pass; checked light/dark/dialog by screenshot.

- 2026-11-30: User added actions: stop a download + free up space (overrides spec's read-only / non-goals). Rules: click + confirm only, permanent delete (user chose this over Recycle Bin, 2026-11-30), system paths blocklisted, no service stopping or registry hacks, every action in `actions.log`.

- 2026-11-30: Scope = features 1–2 only (name downloads + disk timeline). Task-Manager-style performance history and WizTree-style folder browser dropped (free tools exist; perf sampling would break the collector's small RAM/CPU target). Kept only "compare two folder scans" (Phase 6) to explain disk drops.
- 2026-11-30: Folder scans store only folders ≥ 10 MB.
- 2026-11-30: Keep SQLite (history, USN volume, safe concurrent read/write); JSONL considered and rejected.
- 2026-11-30: `wmi` crate is the candidate for PID→service mapping; confirm in Phase 0(c).
- 2026-11-30: SPEC §5 rule 1 (rate matching) waits until Phase 4 gives per-PID bytes.

## Open questions / risks

- No known documented way to cancel a single Windows Update/Office DO download — fallback is opening Windows Update settings to pause (Phase 0h).
- Chrome/Edge may re-create a cancelled BITS job (Phase 0h).

- Folder scan of C: without admin may take minutes (Phase 0g).
- UI RAM is higher than guessed: 2026-12-01 debug build measured 273 MB private memory while open (ui.exe 6 MB + 6 WebView2 processes). Re-measure on a release build in Phase 7; only matters while the window is open, the collector is separate.
- Admin needs for BITS `-AllUsers`, ETW, USN — unverified (Phase 0).
- Does ETW Kernel-Network give per-process byte counts? (Phase 0d)
