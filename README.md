# WinWatch (Disk-Monitor)

A Windows tool, written in Rust, that answers two questions Windows never answers clearly:

1. **What is downloading in the background right now?** It shows "Windows Update, 4.9 GB, 3% done" instead of `svchost.exe (netsvcs)` at 4 MB/s.
2. **Where did my C: drive space go?** It keeps a timeline of free space on C: and shows which folders grew.

It can also **stop an unwanted download or free up space**, but only when you click a button and confirm.

> **Status: work in progress.** The *Now* screen (live downloads and actions) works on real data. The *Timeline* and *Big files* screens still show demo data. See [Project status](#project-status).

---

## Why this exists

Windows downloads a lot by itself: Windows Update, Office updates, Microsoft Store apps, and Chrome/Edge components (Chrome's on-device AI model is about 4 GB). Existing tools show only part of the picture:

| Tool | What it shows | What it doesn't show |
|---|---|---|
| Resource Monitor, System Informer, GlassWire | Traffic per process | That `svchost` traffic is "Windows Update, 4.9 GB" |
| WizTree, TreeSize | Folder sizes right now | How sizes changed over time, or which download caused it |
| Windows Settings | Some Windows Update progress | BITS jobs, Office updates, the Delivery Optimization cache |

WinWatch puts names on background downloads and connects drops in disk space to their cause.

---

## Features

### 1. Name every background download (Now screen, live)

WinWatch reads three Windows sources directly, without starting PowerShell:

| Source | What it gives | How it's read |
|---|---|---|
| **Delivery Optimization (DO)** | Windows Update, Office and Store downloads: size, progress, caller, source | WMI class `MSFT_DeliveryOptimizationFile` |
| **BITS** | Chrome/Edge component updater, Visual Studio and other app downloads | COM `IBackgroundCopyManager` (all users when run as admin) |
| **Windows Update Agent** | Pending updates with real titles, for example "Apple, Inc. USBDevice Driver Update" | COM `Microsoft.Update.Session` |

Raw jobs only have IDs like `FileId 50caf2fe…`. These rules turn them into human names ([core/src/lib.rs](core/src/lib.rs)):

- A FileId containing `_16_0_` → **Microsoft Office update**
- Caller `WU Client Download` → **Windows Update**
- Caller `Microsoft Component Updater DO Job` → **Microsoft component update**
- Caller `Edge Update` → **Microsoft Edge update**; caller `Store` → **Microsoft Store app**
- A BITS job uses its own display name, for example **Chrome Component Updater**
- A URL on `*.delivery.mp.microsoft.com` → **Microsoft content**
- Anything else → **Unknown download** (WinWatch never guesses)

DO jobs in the "Caching" state are leftover partial files, not running downloads. The Now screen hides them unless their byte count changes.

### 2. Disk growth timeline (planned)

- C: free space recorded every 10 minutes into a local SQLite database.
- The NTFS USN change journal (admin) shows which folders changed between two points in time.
- **Folder scan compare** works without admin. Two scans of C: are compared to show which folders grew ("`Downloads` +4 GB"). Only folders of 10 MB or more are stored.

### 3. Actions (user-confirmed only)

Every action needs a click and a confirm dialog, and each one is written to `%LOCALAPPDATA%\WinWatch\actions.log`.

| Action | How | State |
|---|---|---|
| Stop a BITS download | `IBackgroundCopyJob::Cancel` | Built |
| Skip a Windows update | WUA `IUpdate.IsHidden = true` (can be undone: "bring back") | Built |
| Pause all updates | WUA `IAutomaticUpdates::Pause` | Built, not yet confirmed on Windows 11 |
| Slow down background downloads | DO background bandwidth limit (%) | Built |
| Clear the Delivery Optimization cache | `Delete-DeliveryOptimizationCache` | Demo only |
| Delete a big file or folder | Permanent delete with a system-path blocklist | Demo only |

Actions that change Windows Update or other users' BITS jobs need admin. The app can restart itself elevated.

---

## What WinWatch will never do

- Change anything without your click and confirmation.
- Stop Windows services, kill processes, or edit Windows Update registry keys.
- Touch system files or folders. `C:\Windows`, `Program Files*`, `ProgramData\Microsoft`, `pagefile.sys`, `hiberfil.sys` and `swapfile.sys` are blocklisted.
- Send any data off your machine.
- Clean anything up automatically or on a schedule.

> ⚠️ File deletes are **permanent**. Deleted files don't go to the Recycle Bin, and the confirm dialog says this cannot be undone.

---

## Architecture

```
┌──────────────────────┐     reads / acts      ┌───────────────────────────┐
│  ui  (Tauri 2 app)   │ ───────────────────▶ │ collector (Rust library)  │
│  React + Astryx      │                       │ WMI · COM BITS · WUA COM  │
│  Now · Timeline ·    │                       │ actions (cancel, hide,    │
│  Big files           │                       │ pause, bandwidth, cache)  │
└─────────┬────────────┘                       └────────────┬──────────────┘
          │ read-only                                       │ writes (planned)
          ▼                                                 ▼
     ┌─────────────────────────────────────────────────────────────┐
     │ core: shared types, naming rules, SQLite schema (WAL mode)   │
     └─────────────────────────────────────────────────────────────┘
```

| Folder | What's in it |
|---|---|
| [`core/`](core/) | `winwatch-core` crate: `Download`/`DiskSample` types, DO/BITS JSON parsers, `name()` rules, SQLite schema with `open_rw`/`open_ro`. No OS calls and no UI. |
| [`collector/`](collector/) | `winwatch-collector` crate: live readers (`read_do`, `read_bits`, `read_updates`) and actions. Will become the always-on background process. |
| [`ui/`](ui/) | Tauri 2 desktop app. Frontend in [`ui/src`](ui/src) (React 19 + Astryx + recharts), Rust commands in [`ui/src-tauri/src/lib.rs`](ui/src-tauri/src/lib.rs). |
| [`fixtures/`](fixtures/) | Real DO/BITS output captured on a test machine (signed URLs and account names removed), used by unit tests. |
| [`spikes/`](spikes/) | Throwaway Phase 0 experiments (ETW, USN, BITS, folder scan). Not part of the workspace. |

**Planned design:** the collector runs elevated at logon through Task Scheduler ("Run with highest privileges", so UAC asks only once at install). The UI stays non-elevated and sends actions to the collector over a local named pipe.

---

## Measured numbers

Everything below was measured on one Windows 11 Pro machine (details in [SPIKE_RESULTS.md](SPIKE_RESULTS.md)). Nothing is estimated.

| What | Result |
|---|---|
| One poll using PowerShell cmdlets | 1.6–3.8 s, **129–177 MB** peak RAM |
| The same poll in native Rust (WMI/COM) | DO 13–152 ms, **12.6 MB** RAM. This is why the collector doesn't use PowerShell. |
| Mapping a PID to its services (WMI `Win32_Service`) | 63–125 ms, no admin needed |
| BITS enumeration, all users (admin) | 115 ms |
| Windows Update online search | ~50 s, so it runs only on the slow poll |
| Full `std::fs` scan of C: (no admin) | 108 s, 1.52 M files, **13.5 MB** peak RAM |
| USN journal size | 32 MB, which holds only recent history |
| UI debug build while open | ~273 MB (mostly WebView2). Release build not measured yet. |

### What needs admin

| Works without admin | Needs admin |
|---|---|
| DO jobs, your own BITS jobs, PID→service, C: free space, folder scan, Windows Update search | Other users' BITS jobs (Chrome/Edge run as SYSTEM), per-process network bytes (ETW), USN journal, hiding/pausing updates |

---

## Build and run

### Requirements

- Windows 10/11 (x64)
- Rust 1.100+ (`rustup`)
- Node.js 26+ and npm
- WebView2 runtime (already installed on Windows 11)

### Commands

```powershell
# Run all tests
cargo test --workspace

# See what the readers find right now, no UI
cargo run -p winwatch-collector --example peek

# Run the desktop app in dev mode (hot reload)
cd ui
npm install
npm run tauri dev

# Release build, plain .exe with no installer
cd ui
npx tauri build --no-bundle
# Output: target\release\ui.exe
```

Run from an **elevated** terminal to see Chrome/Edge (SYSTEM) BITS jobs and to use the Windows Update actions.

> Rust build output in `target/` grows to several GB (Tauri and the `windows` crate are large). `cargo clean` deletes it safely, and the next build recreates it.

---

## Project status

Work goes phase by phase. The full plan is in [PLAN.md](PLAN.md) and the running log is in [MEMORY.md](MEMORY.md).

| Phase | What | State |
|---|---|---|
| 0 | Spike: test every Windows API on a real machine | ✅ Done |
| 1 | Workspace, `core` types, parsers, SQLite schema | ✅ Done (tests pass) |
| 2 | Collector: 10-minute loop writing SQLite | 🟡 Readers done; loop and DB writes not yet |
| 3 | Naming rules + 10 s fast poll | 🟡 Rules and tests done; Office/Chrome not yet seen live |
| 4 | Per-process network via ETW | ⏳ Not started |
| 5 | Disk timeline via USN journal | ⏳ Not started |
| 6 | Folder scan compare | ⏳ Not started |
| 7 | UI (Tauri + Astryx) | 🟡 Now screen live; Timeline and Big files still demo |
| 8 | Actions | 🟡 BITS and Windows Update actions built, not yet tested as admin; delete and cache clear still demo |
| 9 | Tray icon, release packaging | ⏳ Not started |
| 10 | Final verification on real downloads | ⏳ Not started |

### Known limits

- Windows has no API to cancel a single Delivery Optimization download. For Windows Update, WinWatch skips the update, pauses updates, or limits bandwidth instead.
- Chrome or Edge may start a cancelled BITS job again later.
- `MSFT_DeliveryOptimizationFile` is the WMI class behind `Get-DeliveryOptimizationStatus`, but Microsoft doesn't document the class itself.
- Dropped on purpose, because good free tools already exist: Task-Manager-style performance history and a WizTree-style folder browser.

---

## Tech stack

Rust · [`windows`](https://crates.io/crates/windows) 0.62 (COM/Win32) · [`wmi`](https://crates.io/crates/wmi) · [`rusqlite`](https://crates.io/crates/rusqlite) (bundled, WAL) · [Tauri 2](https://tauri.app) · React 19 · Astryx design system · recharts · planned: [`ferrisetw`](https://crates.io/crates/ferrisetw), [`tray-icon`](https://crates.io/crates/tray-icon)

## Docs in this repo

- [windows-monitor-claude-code-prompt.md](windows-monitor-claude-code-prompt.md): original spec
- [PLAN.md](PLAN.md): phase plan, scope decisions, verification checklists
- [SPIKE_RESULTS.md](SPIKE_RESULTS.md): which Windows APIs work, with and without admin, plus measured costs
- [MEMORY.md](MEMORY.md): running log of facts and decisions
