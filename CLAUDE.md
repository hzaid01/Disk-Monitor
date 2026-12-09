# WinWatch — Claude instructions

Windows tool in Rust that (1) names every background download/update and (2) shows a C: disk growth timeline (with a folder-scan compare to explain drops).

**Status (2026-12-09): the project is complete and tested.** All phases (0-10) are done, and the author installed and tested it on a real Windows machine. Do not start new features or phases unless the user asks. Keep README.md, MEMORY.md and this file consistent with that status.

- Spec: [windows-monitor-claude-code-prompt.md](windows-monitor-claude-code-prompt.md) — source of truth, except: user actions (stop download, free space) were added 2026-11-30 and override the spec's "read-only" and non-goals. See PLAN.md "Scope".
- Plan: [PLAN.md](PLAN.md) — phases 0–8, work them in order.
- Memory: [MEMORY.md](MEMORY.md) — read at session start; update at the end of every phase.

## Hard rules

- Observer by default. Changes (stop a download, free space) only in Phase 8 actions, only after a user click + confirm dialog. Files are deleted permanently (no Recycle Bin, user decision); dialog must say "cannot be undone"; never touch system folders/files (blocklist in `core`). Never stop services, kill processes, or send data off the machine.
- Work one phase at a time. Stop after each and report what was run and the real output.
- Never claim something works without running it. Resource numbers are measured, never estimated.
- Build only the two core features. Task-Manager-style performance history and a WizTree-style folder browser were dropped on 2026-11-30 (free tools already do them) — don't add them back.
- Rust only. Exception: a small .NET ETW helper, only if `ferrisetw` fails (Phase 4).

## Layout (once created)

- `core/` — types, SQLite schema, naming rules. No OS calls, no UI.
- `collector/` — background process, writes SQLite (WAL).
- `ui/` — Tauri 2 Windows app, React + Astryx frontend (`ui/src`), Rust side in `ui/src-tauri`. Follow `ui/AGENTS.md` for UI work. Dev: `cd ui && npm run tauri dev`.
- `fixtures/` — real captured DO/BITS output, used by unit tests.

## Commands

- Test: `cargo test --workspace`
- Release: `cargo build --release`
- Admin-only checks (BITS `-AllUsers`, ETW, USN) need an elevated terminal.

## Style

Smallest change that fully works. No new dependency for a few lines. One PowerShell spawn per poll cycle, never one per cmdlet.
