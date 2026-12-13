<div align="center">

# WinWatch

### Windows Background Download Monitor and Disk Space Tracker

**See what Windows is downloading in the background, and where your C: drive space went.** Names Windows Update, Office, Store, Chrome and Edge downloads, tracks C: free space over time, and lets you stop a download or free up space with one confirmed click.

![Rust](https://img.shields.io/badge/Rust-1.100%2B-orange?logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)
![SQLite](https://img.shields.io/badge/SQLite-WAL-003B57?logo=sqlite&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows&logoColor=white)

![Status](https://img.shields.io/badge/Status-Complete%20%26%20tested-brightgreen)
![RAM](https://img.shields.io/badge/RAM-~20%20MB-brightgreen)
![Installer](https://img.shields.io/badge/Installer-3.8%20MB-blue)
![Privacy](https://img.shields.io/badge/Data-100%25%20local-informational)

**[Website](https://hzaid01.github.io/Disk-Monitor/)** · **[Download for Windows](https://github.com/hzaid01/Disk-Monitor/releases/latest)** · **[Watch the 48-second film](https://hzaid01.github.io/Disk-Monitor/#film)**

</div>

---

## Table of Contents

- [Overview](#overview)
- [Screenshots](#screenshots)
- [Why this exists](#why-this-exists)
- [Features](#features)
- [What WinWatch will never do](#what-winwatch-will-never-do)
- [Architecture](#architecture)
- [Measured numbers](#measured-numbers)
- [Install](#install)
- [Build and run](#build-and-run)
- [Project status](#project-status)
- [FAQ](#faq)
- [Tech stack](#tech-stack)
- [Docs in this repo](#docs-in-this-repo)

---

## Overview

**WinWatch (Disk-Monitor) is a free, open-source Windows 10/11 tool written in Rust.** It answers two questions Windows never answers clearly:

| | Windows shows | WinWatch shows |
|---|---|---|
| **What is downloading right now?** | `svchost.exe (netsvcs)` at 4 MB/s | **Windows Update, 4.9 GB, 3% done** |
| **Where did my C: space go?** | Free space now | **A timeline, and which files and folders grew in the hour it dropped** |

It can also **stop an unwanted download or free up space**, but only when you click a button and confirm. It runs on only about 20 MB of RAM and keeps everything in a local database.

> **Status: complete and tested.** All three screens (*Now*, *Timeline*, *Big files*), all actions, the background collector, the tray icon and the installer are built, and the author has installed and tested it on a real Windows machine. See [Project status](#project-status).

**Keywords:** Windows download monitor, background download monitor, Windows Update monitor, Delivery Optimization, BITS jobs, disk space tracker, C: drive full, disk usage over time, NTFS USN journal, WizTree alternative, Rust, Tauri 2, React, SQLite.

---

## Screenshots

### Now: what Windows is downloading in the background

Refreshes every 10 seconds. Shows active downloads with a readable name, the background speed limit, leftover Delivery Optimization files, and pending Windows updates with their real names.

![WinWatch Now screen: active downloads, background speed limit and pending Windows updates](docs/screenshots/now.png)

### Timeline: where your C: drive space went

C: free space over the last 7 days. Shaded hours are drops that WinWatch can explain, with the files that grew and a Delete button for each.

![WinWatch Timeline screen: C: free space chart and the files that grew in the hour it dropped](docs/screenshots/timeline.png)

### Big files: files of 100 MB or more

From the daily folder scan of C:, with each file's size over the last 7 scans. System files are marked Protected and have no Delete button.

![WinWatch Big files screen: the largest files on C: with size history and protected system files](docs/screenshots/big-files.png)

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

### 2. Disk growth timeline (Timeline and Big files screens)

- The collector records C: free space into a local SQLite database: every 10 minutes, and every 10 s while a download is running.
- **Which files grew** comes from the NTFS USN change journal (admin). The Timeline marks every hour in which C: lost 500 MB or more, and lists the files that grew in it and the downloads that moved. Example from a real test: a 1,576 MB drop with the top cause `+1024 MB ...\Temp\winwatch-drop-test.bin`.
- **Folder scan compare** works without admin. Once a day the collector scans C: at background priority, and the last two scans are compared to show which folders grew ("`Downloads` +4 GB"). Only folders of 10 MB or more are stored.
- **Big files** lists every file of 100 MB or more from the newest scan, with its size over the last 7 scans. System files show as *Protected* and have no Delete button.

### 3. Actions (user-confirmed only)

Every action needs a click and a confirm dialog, and each one is written to `%LOCALAPPDATA%\WinWatch\actions.log`.

| Action | How | State |
|---|---|---|
| Stop a BITS download | `IBackgroundCopyJob::Cancel` | Built and tested |
| Skip a Windows update | WUA `IUpdate.IsHidden = true` (can be undone: "bring back") | Built |
| Pause all updates | WUA `IAutomaticUpdates::Pause` | Built, not yet run on a real machine (it really pauses updates) |
| Limit background download speed | DO absolute limit in KB/s (`Set-DOMaxBackgroundBandwidth`) | Built; a percent limit turned out not to slow real downloads |
| Clear the Delivery Optimization cache | `Delete-DeliveryOptimizationCache` | Built and tested (admin): 2.5 GB → 0, C: free +2.18 GB |
| Delete a big file or folder | Permanent delete after a system-path blocklist check | Built and tested: 1 GB file deleted, a folder junction's target left untouched, `C:\Windows\notepad.exe` refused |

Actions that change Windows Update, the DO cache or other users' BITS jobs need admin. The Now screen shows a **Restart as administrator** button when the app runs without it.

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
┌──────────────────────┐                        ┌───────────────────────────────┐
│  ui  (Tauri 2 app)   │  live reads + actions  │ collector (Rust library)      │
│  React + Astryx      │ ─────────────────────▶ │ WMI · COM BITS · WUA COM      │
│  Now · Timeline ·    │                        │ actions (cancel, hide, pause, │
│  Big files           │                        │ speed limit, cache, delete)   │
└─────────┬────────────┘                        └───────────────────────────────┘
          │ read-only                     ┌───────────────────────────────────────┐
          │                               │ winwatch-collector.exe (background)   │
          │                               │ tray icon · ETW network · USN journal │
          │                               │ daily folder scan                     │
          ▼                               └──────────────┬────────────────────────┘
     ┌───────────────────────────────────────────────────▼──────────┐
     │ %LOCALAPPDATA%\WinWatch\winwatch.db   (SQLite, WAL mode)     │
     │ schema, naming rules and queries live in `core`               │
     └──────────────────────────────────────────────────────────────┘
```

| Folder | What's in it |
|---|---|
| [`core/`](core/) | [`winwatch-core`](https://crates.io/crates/winwatch-core) crate: types, DO/BITS parsers, `name()` rules, SQLite schema and queries (`timeline`, `big_files`, `scan_diff`, `prune`), the `protected` path blocklist. No OS calls and no UI. |
| [`collector/`](collector/) | [`winwatch-collector`](https://crates.io/crates/winwatch-collector): a library with the live readers and actions, and the background process that writes the database, shows the tray icon and runs the daily scan. |
| [`ui/`](ui/) | [`winwatch-desktop`](https://crates.io/crates/winwatch-desktop): Tauri 2 desktop app. Frontend in [`ui/src`](ui/src) (React 19 + Astryx + recharts), Rust commands in [`ui/src-tauri/src/lib.rs`](ui/src-tauri/src/lib.rs). |
| [`fixtures/`](fixtures/) | Real DO/BITS output captured on a test machine (signed URLs and account names removed), used by unit tests. |
| [`spikes/`](spikes/) | Throwaway Phase 0 experiments (ETW, USN, BITS, folder scan). Not part of the workspace. |

**How it runs after install:** the installer asks for UAC once and creates a Task Scheduler task, "WinWatch Collector". The task starts `winwatch-collector.exe --background` at every sign-in with highest privileges, so the collector can read the USN journal, ETW and all users' BITS jobs. It shows a tray icon: **Open WinWatch** starts the UI, and **Quit WinWatch** stops the collector. The UI reads the database read-only and runs actions itself; admin-only actions need the UI restarted as administrator. Only one collector runs at a time (a global mutex).

## Measured numbers

Everything below was measured on one Windows 11 Pro machine (details in [SPIKE_RESULTS.md](SPIKE_RESULTS.md)). Nothing is estimated.

| What | Result |
|---|---|
| One poll using PowerShell cmdlets | 1.6–3.8 s, **129–177 MB** peak RAM |
| The same poll in native Rust (WMI/COM) | DO 13–152 ms, **12.6 MB** RAM. This is why the collector doesn't use PowerShell. |
| Collector, no admin (1-hour run, 60 s interval) | **5.4–6.3 MB** working set, 2.4–3.4 MB private, **~1 s CPU per hour**, 0 errors |
| Collector, admin (ETW + USN on) | **17 MB** working set, 5 MB private, 4.9 s CPU in ~11 min |
| One collector cycle | 125–500 ms |
| Whole app, release build, open (UI + collector) | **~20 MB** (checked by the author on two laptops, Task Manager) |
| Folder scan of C: (no admin, background priority) | 166 s cold / 71 s warm, **9–11 MB** peak RAM, ~6,000 folders stored |
| Database | ~1.25 MB per folder scan; downloads stored only when they change. Pruned to 90 days of samples and the last 30 scans. Growth per day not measured yet. |
| Windows Update online search | ~50 s, so it never runs on the fast poll |
| Installer (NSIS) | 2.93 MiB |

### What needs admin

| Works without admin | Needs admin |
|---|---|
| DO jobs, your own BITS jobs, PID→service, C: free space, folder scan, Windows Update search | Other users' BITS jobs (Chrome/Edge run as SYSTEM), per-process network bytes (ETW), USN journal, hiding/pausing updates |

---

## Install

Download `WinWatch_<version>_x64-setup.exe` from [Releases](https://github.com/hzaid01/Disk-Monitor/releases/latest) (or build it, see below) and run it. It installs for all users (one UAC prompt), starts the collector, and adds it to sign-in. Uninstalling removes the sign-in task. The database stays in `%LOCALAPPDATA%\WinWatch` until you delete it.

**Updates (from v0.1.1):** when WinWatch opens, it checks GitHub for a newer release. If there is one, an **Install update** button appears at the bottom of the side bar. It downloads the signed installer, closes WinWatch, updates it (one UAC prompt, because WinWatch is installed for all users) and starts it again. v0.1.0 has no updater: install v0.1.1 by hand once.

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

# Run the collector by hand (opens the UI too unless --background)
cargo run --release -p winwatch-collector -- --interval 60
#   --once         one sample, then exit
#   --scan         one folder scan of C:, then exit
#   --db PATH      another database (default %LOCALAPPDATA%\WinWatch\winwatch.db)

# Run the desktop app in dev mode (hot reload)
cd ui
npm install
npm run tauri dev

# Build the signed installer (release collector + UI) and latest.json
cd ui
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw "$HOME\.tauri\winwatch-updater.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
npm run release
# Output in target\release\bundle\nsis\: WinWatch_<version>_x64-setup.exe, .exe.sig, latest.json
```

**Making a release:** bump `version` in `ui/src-tauri/tauri.conf.json` (and the Cargo.toml / package.json files), run the build above, then create a GitHub release tagged `v<version>` with the installer and `latest.json` attached. The app finds updates through `releases/latest/download/latest.json`, so the newest release must be marked *Latest*. The private signing key stays outside the repo (`~\.tauri\winwatch-updater.key`): keep a backup, because without it no installed copy can be updated again.

Run from an **elevated** terminal to see Chrome/Edge (SYSTEM) BITS jobs, per-process network and file changes, and to use the admin actions.

> Rust build output in `target/` grows to several GB (Tauri and the `windows` crate are large). `cargo clean` deletes it safely, and the next build recreates it.

---

## Project status

The project was built phase by phase and is now complete. The full plan is in [PLAN.md](PLAN.md) and the running log is in [MEMORY.md](MEMORY.md).

| Phase | What | State |
|---|---|---|
| 0 | Spike: test every Windows API on a real machine | ✅ Done |
| 1 | Workspace, `core` types, parsers, SQLite schema | ✅ Done |
| 2 | Collector loop writing SQLite | ✅ Done (1-hour run, 0 errors) |
| 3 | Naming rules + 10 s fast poll | ✅ Done |
| 4 | Per-process network via ETW | ✅ Done |
| 5 | Disk timeline via USN journal | ✅ Done |
| 6 | Folder scan compare | ✅ Done |
| 7 | UI (Tauri + Astryx) on real data | ✅ Done |
| 8 | Actions | ✅ Done |
| 9 | Tray icon, installer | ✅ Done; installed and tested by the author |
| 10 | Final verification on real downloads | ✅ Done: Windows Update naming, a real disk drop, tests and code guards |

### Known limits

- Windows has no API to cancel a single Delivery Optimization download. For Windows Update, WinWatch skips the update, pauses updates, or limits bandwidth instead.
- Chrome or Edge may start a cancelled BITS job again later.
- `MSFT_DeliveryOptimizationFile` is the WMI class behind `Get-DeliveryOptimizationStatus`, but Microsoft doesn't document the class itself.
- Clicking **Open WinWatch** in the tray while the UI is already open starts a second window.
- Dropped on purpose, because good free tools already exist: Task-Manager-style performance history and a WizTree-style folder browser.

---

## FAQ

**How do I see what is downloading in the background on Windows?**
Open WinWatch. The *Now* screen lists every background download with a readable name (Windows Update, Microsoft Office update, Microsoft Edge update, Microsoft Store app, Chrome Component Updater), its size, progress and source.

**Why is my C: drive filling up by itself?**
The *Timeline* screen marks every hour in which C: lost 500 MB or more and lists the files that grew and the downloads that moved in that hour. The *Big files* screen lists every file of 100 MB or more.

**Can I stop a Windows Update download?**
Windows has no API to cancel one Delivery Optimization download. WinWatch can skip a pending update, pause updates, or limit the background download speed. It can cancel BITS downloads directly.

**Is WinWatch a WizTree or TreeSize replacement?**
No. WizTree and TreeSize show folder sizes right now. WinWatch shows what changed over time and which download caused it.

**Does it send data anywhere?**
No. Everything stays in a local SQLite database in `%LOCALAPPDATA%\WinWatch`.

**Does it use a lot of RAM?**
No. WinWatch uses only about 20 MB of RAM, checked by the author on two laptops. The background collector measured 5-17 MB in the tests below. See [Measured numbers](#measured-numbers).

---

## Tech stack

Rust · [`windows`](https://crates.io/crates/windows) 0.62 (COM/Win32) · [`wmi`](https://crates.io/crates/wmi) · [`rusqlite`](https://crates.io/crates/rusqlite) (bundled, WAL) · [Tauri 2](https://tauri.app) · React 19 · Astryx design system · recharts · [`ferrisetw`](https://crates.io/crates/ferrisetw) (ETW) · [`tray-icon`](https://crates.io/crates/tray-icon) · NSIS installer

## Docs in this repo

- [windows-monitor-claude-code-prompt.md](windows-monitor-claude-code-prompt.md): original spec
- [PLAN.md](PLAN.md): phase plan, scope decisions, verification checklists
- [SPIKE_RESULTS.md](SPIKE_RESULTS.md): which Windows APIs work, with and without admin, plus measured costs
- [MEMORY.md](MEMORY.md): running log of facts and decisions

## License

Licensed under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option.
