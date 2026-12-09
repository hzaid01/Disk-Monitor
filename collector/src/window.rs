//! The WinWatch window in plain Win32 (rewritten 2026-12-09 from Tauri/WebView2): Now, Timeline, Big files.
//! It runs inside the collector process, on the tray thread, so it is admin like the collector and adds a few MB
//! instead of a browser (spike: 300-row ListView + 1,000-point chart = 17 MB working set; WebView2 UI: 520–656 MB).
//! Slow reads and actions run on short worker threads and come back through QUEUE + WM_DATA.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, GetDpiForSystem, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use winwatch_collector::{self as wc, PendingUpdate};
use winwatch_core::{BigFile, Download, Timeline};

const WM_DATA: u32 = WM_APP + 1;
const NAV: [(i32, &str); 3] = [(101, "Now"), (102, "Timeline"), (103, "Big files")];
const STOP: i32 = 201;
const SKIP: i32 = 202;
const PAUSE: i32 = 203;
const CHECK: i32 = 204;
const DELETE: i32 = 205;
const CACHE: i32 = 206;
const LIMIT: i32 = 301;
/// Background speed limits offered, KB/s; 0 = no limit. See wc::set_do_bandwidth_kbs for why not a percent.
const LIMITS: [(u32, &str); 5] = [(0, "No speed limit"), (500, "Limit: 0.5 MB/s"), (1000, "Limit: 1 MB/s"), (2000, "Limit: 2 MB/s"), (5000, "Limit: 5 MB/s")];

static MAIN: AtomicIsize = AtomicIsize::new(0);
static QUEUE: Mutex<Vec<Msg>> = Mutex::new(Vec::new());
static DB: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

enum Msg {
    Downloads(Result<(Vec<Download>, bool), String>),
    Updates(Result<Vec<PendingUpdate>, String>),
    Limit(Option<(u32, u8)>),
    Timeline(Result<Timeline, String>),
    Cache(Option<i64>),
    Big(Result<Vec<BigFile>, String>),
    Done(String),
}

#[derive(Clone)]
enum Row {
    Info,
    Dl(Download),
    Upd(PendingUpdate),
    Path(String, i64),
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Now,
    Timeline,
    Big,
}

struct Ui {
    hwnd: HWND,
    list: HWND,
    summary: HWND,
    status: HWND,
    combo: HWND,
    nav: Vec<HWND>,
    buttons: Vec<(i32, HWND)>,
    dpi: i32,
    page: Page,
    rows: Vec<Row>,
    admin: bool,
    downloads: Option<Result<(Vec<(Download, f64)>, bool), String>>,
    prev: HashMap<String, (i64, Instant)>,
    updates: Option<Result<Vec<PendingUpdate>, String>>,
    limit: Option<(u32, u8)>,
    timeline: Option<Result<Timeline, String>>,
    cache: Option<i64>,
    big: Option<Result<Vec<BigFile>, String>>,
    ticks: u32,
}

/// Opens the window, or brings it to the front. Must run on the tray thread (it pumps the messages).
pub fn show(db: PathBuf) {
    let _ = DB.set(db);
    let open = HWND(MAIN.load(Ordering::SeqCst) as _);
    if !open.is_invalid() {
        unsafe {
            let _ = ShowWindow(open, SW_RESTORE);
            let _ = SetForegroundWindow(open);
        }
        return;
    }
    if let Err(e) = create() {
        crate::log(format_args!("cannot open the window: {e}"));
    }
}

fn create() -> windows::core::Result<()> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE); // sharp text on scaled screens
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES });
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: w!("WinWatchWindow"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as _),
            ..Default::default()
        };
        RegisterClassW(&class); // fails harmlessly when already registered by an earlier open
        let dpi = GetDpiForSystem() as i32;
        let s = |v: i32| v * dpi / 96;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("WinWatchWindow"),
            w!("WinWatch"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            s(1100),
            s(720),
            None,
            None,
            Some(inst.into()),
            None,
        )?;
        let child = |class: PCWSTR, text: &str, style: u32, id: i32| {
            CreateWindowExW(WINDOW_EX_STYLE::default(), class, &HSTRING::from(text), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), 0, 0, 0, 0, Some(hwnd), Some(HMENU(id as _)), Some(inst.into()), None)
        };
        let nav = NAV.iter().map(|(id, t)| child(w!("BUTTON"), t, BS_PUSHBUTTON as u32, *id)).collect::<windows::core::Result<Vec<_>>>()?;
        let mut buttons = Vec::new();
        for (id, t) in [(STOP, "Stop download"), (SKIP, "Skip / bring back update"), (PAUSE, "Pause all updates"), (CHECK, "Check for updates"), (DELETE, "Delete permanently…"), (CACHE, "Clear update cache")] {
            buttons.push((id, child(w!("BUTTON"), t, BS_PUSHBUTTON as u32, id)?));
        }
        let summary = child(w!("STATIC"), "", 0, 0)?;
        let status = child(w!("STATIC"), "", 0, 0)?;
        let combo = child(w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0, LIMIT)?;
        let list = child(WC_LISTVIEWW, "", LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_BORDER.0, 0)?;
        let ex = (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as usize;
        SendMessageW(list, LVM_SETEXTENDEDLISTVIEWSTYLE, Some(WPARAM(ex)), Some(LPARAM(ex as isize)));
        for (_, t) in LIMITS {
            SendMessageW(combo, CB_ADDSTRING, None, Some(LPARAM(HSTRING::from(t).as_ptr() as isize)));
        }
        // The Windows UI font (Segoe UI) instead of the old bitmap system font.
        let mut m = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, m.cbSize, Some(&mut m as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let font = CreateFontIndirectW(&m.lfMessageFont);
        for c in nav.iter().chain(buttons.iter().map(|b| &b.1)).chain([&summary, &status, &combo, &list]) {
            SendMessageW(*c, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
        MAIN.store(hwnd.0 as isize, Ordering::SeqCst);
        QUEUE.lock().unwrap().clear(); // answers meant for an earlier, closed window
        let ui = Ui {
            hwnd,
            list,
            summary,
            status,
            combo,
            nav,
            buttons,
            dpi,
            page: Page::Now,
            rows: Vec::new(),
            admin: wc::is_admin(),
            downloads: None,
            prev: HashMap::new(),
            updates: None,
            limit: None,
            timeline: None,
            cache: None,
            big: None,
            ticks: 0,
        };
        UI.with(|c| *c.borrow_mut() = Some(ui));
        with(|u| {
            u.layout();
            u.render();
            u.refresh();
        });
        worker(|| Msg::Limit(wc::do_bandwidth().ok()));
        worker(|| Msg::Updates(wc::read_updates()));
        SetTimer(Some(hwnd), 1, 10_000, None);
        // A process started hidden (the sign-in task) has its first ShowWindow replaced by that; the second one counts.
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// Runs `f` with the window state, unless it is already borrowed further up the stack (a dialog's message loop).
fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|c| c.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

fn worker(f: impl FnOnce() -> Msg + Send + 'static) {
    std::thread::spawn(move || {
        let msg = f();
        QUEUE.lock().unwrap().push(msg);
        let h = MAIN.load(Ordering::SeqCst);
        if h != 0 {
            let _ = unsafe { PostMessageW(Some(HWND(h as _)), WM_DATA, WPARAM(0), LPARAM(0)) };
        }
    });
}

/// Appends one line per user action to actions.log next to the DB (PLAN Phase 8), and returns what to show the user.
fn logged(action: &str, target: &str, r: wc::Result<()>, ok: &str) -> Msg {
    use std::io::Write;
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let result = r.as_ref().map_or_else(|e| format!("error: {}", e.replace(['\r', '\n'], " ")), |_| "ok".into());
    if let Some(dir) = DB.get().and_then(|d| d.parent()) {
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("actions.log")).and_then(|mut f| writeln!(f, "{secs}\t{action}\t{target}\t{result}"));
    }
    Msg::Done(r.map_or_else(|e| format!("Failed: {e}"), |_| ok.to_string()))
}

fn confirm(owner: HWND, title: &str, text: &str) -> bool {
    unsafe { MessageBoxW(Some(owner), &HSTRING::from(text), &HSTRING::from(title), MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) == IDOK }
}

fn tell(owner: HWND, text: &str) {
    unsafe { MessageBoxW(Some(owner), &HSTRING::from(text), w!("WinWatch"), MB_OK | MB_ICONINFORMATION) };
}

extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => command((wp.0 & 0xffff) as i32, ((wp.0 >> 16) & 0xffff) as u32, h),
        WM_DATA => drain(),
        WM_TIMER if wp.0 == 2 => unsafe {
            let _ = KillTimer(Some(h), 2);
            drain();
        },
        WM_TIMER => {
            drain();
            with(|u| {
                u.ticks += 1;
                // Downloads every 10 s; the history screens change slowly, every minute is enough.
                if u.page == Page::Now || u.ticks % 6 == 0 {
                    u.refresh();
                }
            });
        }
        WM_SIZE => {
            with(|u| u.layout());
        }
        WM_PAINT => paint(h),
        WM_CLOSE => unsafe {
            let _ = DestroyWindow(h); // frees the window; the collector and its tray keep running
        },
        WM_DESTROY => {
            MAIN.store(0, Ordering::SeqCst);
            UI.with(|c| c.try_borrow_mut().map(|mut b| b.take()).ok());
        }
        _ => return unsafe { DefWindowProcW(h, m, wp, lp) },
    }
    LRESULT(0)
}

fn drain() {
    let done = with(|u| {
        let msgs = std::mem::take(&mut *QUEUE.lock().unwrap());
        for m in msgs {
            match m {
                Msg::Downloads(r) => {
                    let now = Instant::now();
                    let prev = std::mem::take(&mut u.prev);
                    u.downloads = Some(r.map(|(dl, all)| {
                        let rows = dl
                            .into_iter()
                            .map(|d| {
                                let bps = prev.get(&d.source_id).map_or(0.0, |(b, t)| (d.bytes_done - b).max(0) as f64 / now.duration_since(*t).as_secs_f64().max(1.0));
                                u.prev.insert(d.source_id.clone(), (d.bytes_done, now));
                                (d, bps)
                            })
                            .collect();
                        (rows, all)
                    }));
                }
                Msg::Updates(r) => u.updates = Some(r),
                Msg::Limit(l) => {
                    u.limit = l;
                    u.show_limit();
                }
                Msg::Timeline(r) => u.timeline = Some(r),
                Msg::Cache(c) => u.cache = c,
                Msg::Big(r) => u.big = Some(r),
                Msg::Done(text) => {
                    set_text(u.status, &text);
                    u.refresh();
                    worker(|| Msg::Limit(wc::do_bandwidth().ok()));
                }
            }
        }
        u.render();
        unsafe {
            let _ = InvalidateRect(Some(u.hwnd), None, true);
        }
    });
    if done.is_none() {
        // A dialog holds the state: try again shortly instead of losing the data.
        let h = MAIN.load(Ordering::SeqCst);
        unsafe {
            let _ = SetTimer(Some(HWND(h as _)), 2, 500, None);
        }
    }
}

fn set_text(h: HWND, t: &str) {
    unsafe {
        let _ = SetWindowTextW(h, &HSTRING::from(t));
    }
}

fn command(id: i32, code: u32, owner: HWND) {
    if let Some((_, page)) = NAV.iter().zip([Page::Now, Page::Timeline, Page::Big]).find(|((i, _), _)| *i == id).map(|(n, p)| (n, p)) {
        with(|u| {
            u.page = page;
            u.layout();
            u.render();
            u.refresh();
            unsafe {
                let _ = InvalidateRect(Some(u.hwnd), None, true);
            }
        });
        return;
    }
    if id == LIMIT {
        if code == CBN_SELCHANGE {
            limit_changed(owner);
        }
        return;
    }
    // Copy what the action needs, then let go of the state before any dialog opens.
    let Some((row, page)) = with(|u| (u.selected(), u.page)) else { return };
    match id {
        STOP => match row {
            Some(Row::Dl(d)) if d.source == "bits" => {
                let name = winwatch_core::name(&d);
                if confirm(owner, "Stop download?", &format!("Stop \"{name}\"?\n\nThis cancels the BITS download ({} done) and deletes its partial file. {name} may start it again later.", size(d.bytes_done))) {
                    worker(move || logged("cancel_bits", &d.source_id, wc::cancel_bits(&d.source_id), &format!("\"{name}\" stopped.")));
                }
            }
            Some(Row::Dl(_)) => tell(owner, "Windows has no way to stop one Delivery Optimization download.\nUse \"Pause all updates\" or a speed limit instead."),
            _ => tell(owner, "Select a download in the list first."),
        },
        SKIP => match row {
            Some(Row::Upd(up)) => {
                let (hide, title) = (!up.is_hidden, up.title.clone());
                let text = if hide { "Windows will stop offering and downloading this update. You can bring it back from this list at any time." } else { "Windows will offer and download this update again." };
                if confirm(owner, if hide { "Skip update?" } else { "Bring back update?" }, &format!("{title}\n\n{text}")) {
                    worker(move || logged(if hide { "skip_update" } else { "bring_back_update" }, &up.id, wc::set_update_hidden(&up.id, hide), if hide { "Update skipped." } else { "Update brought back." }));
                    worker(|| Msg::Updates(wc::read_updates()));
                }
            }
            _ => tell(owner, "Select a Windows update in the list first (they load about a minute after opening)."),
        },
        PAUSE => {
            if confirm(owner, "Pause Windows updates?", "Asks Windows Update to pause automatic updates. WinWatch then opens Windows Update settings so you can check it is paused, and resume from there later.") {
                worker(|| {
                    let r = wc::pause_updates();
                    let _ = wc::open_update_settings();
                    logged("pause_updates", "", r, "Pause requested. Check the Windows Update settings page that just opened.")
                });
            }
        }
        CHECK => {
            with(|u| {
                u.updates = None;
                u.render();
            });
            worker(|| Msg::Updates(wc::read_updates()));
        }
        DELETE => match row {
            Some(Row::Path(path, bytes)) => {
                if let Some(why) = winwatch_core::protected(&path) {
                    return tell(owner, &format!("WinWatch never deletes {why}:\n{path}"));
                }
                let wsl = if path.to_lowercase().ends_with("\\ext4.vhdx") { "This is a WSL disk: deleting it deletes your Linux install. Shrink it with WSL tools instead.\n\n" } else { "" };
                let what = if page == Page::Big || bytes <= 0 { String::new() } else { format!(" (grew {})", size(bytes)) };
                if confirm(owner, "Delete permanently?", &format!("{wsl}{path}{what}\n\nwill be deleted permanently. It does not go to the Recycle Bin and cannot be undone.")) {
                    worker(move || logged("delete", &path, wc::delete_path(&path), &format!("Deleted {path}.")));
                }
            }
            _ => tell(owner, "Select a file or folder in the list first."),
        },
        CACHE => {
            let cache = with(|u| u.cache).flatten().unwrap_or(0);
            if confirm(owner, "Clear update cache?", &format!("Windows keeps {} of already-downloaded update files (Delivery Optimization cache) to share with other PCs. Clearing it frees that space; Windows downloads them again if it needs them.", size(cache))) {
                worker(|| {
                    let r = wc::clear_do_cache();
                    let left = wc::do_cache_bytes().map_or_else(|_| "unknown".into(), size);
                    logged("clear_do_cache", "", r, &format!("Update cache cleared, {left} left (files in use stay)."))
                });
                worker(|| Msg::Cache(wc::do_cache_bytes().ok()));
            }
        }
        _ => {}
    }
}

fn limit_changed(owner: HWND) {
    let Some((combo, current)) = with(|u| (u.combo, u.limit)) else { return };
    let i = unsafe { SendMessageW(combo, CB_GETCURSEL, None, None) }.0 as usize;
    let Some(&(kbs, label)) = LIMITS.get(i) else { return }; // the extra "N% set elsewhere" entry does nothing
    let text = if kbs == 0 { "Remove the background download speed limit?".to_string() } else { format!("Limit background downloads to {}?", &label[7..]) };
    if current.is_some_and(|c| c.0 == kbs && c.1 == 100) || !confirm(owner, "Speed limit", &format!("{text}\n\nApplies to Windows Update, Store and Office downloads that run in the background (Delivery Optimization).")) {
        with(|u| u.show_limit());
        return;
    }
    worker(move || logged("set_bandwidth_kbs", &kbs.to_string(), wc::set_do_bandwidth_kbs(kbs), if kbs == 0 { "Speed limit removed." } else { "Speed limit set." }));
}

impl Ui {
    fn s(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    fn chart_rect(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        RECT { left: self.s(12), top: self.s(76), right: r.right - self.s(12), bottom: self.s(76 + 170) }
    }

    fn layout(&self) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        let (w, h, s) = (r.right, r.bottom, |v| self.s(v));
        let mv = |c: HWND, x, y, cw, ch, show: bool| unsafe {
            let _ = MoveWindow(c, x, y, cw, ch, true);
            let _ = ShowWindow(c, if show { SW_SHOW } else { SW_HIDE });
        };
        for (i, b) in self.nav.iter().enumerate() {
            mv(*b, s(12) + i as i32 * s(110), s(10), s(104), s(30), true);
        }
        mv(self.combo, w - s(12) - s(180), s(12), s(180), s(200), self.page == Page::Now);
        mv(self.summary, s(12), s(48), w - s(24), s(22), true);
        let top = if self.page == Page::Timeline { s(76 + 180) } else { s(76) };
        mv(self.list, s(12), top, w - s(24), (h - s(56) - top).max(s(60)), true);
        let shown: &[i32] = match self.page {
            Page::Now => &[STOP, SKIP, PAUSE, CHECK],
            Page::Timeline => &[DELETE, CACHE],
            Page::Big => &[DELETE],
        };
        let mut x = s(12);
        for (id, b) in &self.buttons {
            let on = shown.contains(id);
            let bw = s(if *id == SKIP { 190 } else { 150 });
            mv(*b, x, h - s(42), bw, s(30), on);
            if on {
                x += bw + s(8);
            }
        }
        mv(self.status, x + s(8), h - s(36), (w - x - s(20)).max(0), s(22), true);
    }

    fn show_limit(&self) {
        // A percent limit set elsewhere (Windows Settings or an older WinWatch) gets its own entry so the list doesn't lie.
        unsafe {
            if SendMessageW(self.combo, CB_GETCOUNT, None, None).0 as usize > LIMITS.len() {
                SendMessageW(self.combo, CB_DELETESTRING, Some(WPARAM(LIMITS.len())), None);
            }
            let i = match self.limit {
                Some((0, pct)) if (1..100).contains(&pct) => {
                    SendMessageW(self.combo, CB_ADDSTRING, None, Some(LPARAM(HSTRING::from(format!("Limit: {pct}% of measured speed")).as_ptr() as isize)));
                    LIMITS.len() as isize
                }
                Some((kbs, _)) => LIMITS.iter().position(|l| l.0 == kbs).map_or(-1, |i| i as isize),
                None => -1,
            };
            SendMessageW(self.combo, CB_SETCURSEL, Some(WPARAM(i as usize)), None);
        }
    }

    fn selected(&self) -> Option<Row> {
        let i = unsafe { SendMessageW(self.list, LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))) }.0;
        usize::try_from(i).ok().and_then(|i| self.rows.get(i).cloned())
    }

    fn refresh(&self) {
        match self.page {
            Page::Now => worker(|| {
                Msg::Downloads((|| {
                    let mut all = wc::read_do()?;
                    all.retain(|d| d.state != "Complete");
                    let (bits, all_users) = wc::read_bits()?;
                    all.extend(bits.into_iter().filter(|d| !matches!(d.state.as_str(), "Transferred" | "Acknowledged" | "Cancelled")));
                    Ok((all, all_users))
                })())
            }),
            Page::Timeline => {
                let db = DB.get().cloned().unwrap_or_default();
                worker(move || {
                    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) - 7 * 86_400;
                    Msg::Timeline(winwatch_core::open_ro(&db).and_then(|c| winwatch_core::timeline(&c, since, 500_000_000)).map_err(|e| e.to_string()))
                });
                if self.cache.is_none() {
                    worker(|| Msg::Cache(wc::do_cache_bytes().ok()));
                }
            }
            Page::Big => {
                let db = DB.get().cloned().unwrap_or_default();
                worker(move || Msg::Big(winwatch_core::open_ro(&db).and_then(|c| winwatch_core::big_files(&c, 50, 7)).map_err(|e| e.to_string())));
            }
        }
    }

    fn columns(&self, cols: &[(&str, i32)]) {
        unsafe {
            while SendMessageW(self.list, LVM_DELETECOLUMN, Some(WPARAM(0)), None).0 != 0 {}
            for (i, (t, cx)) in cols.iter().enumerate() {
                let text = HSTRING::from(*t);
                let c = LVCOLUMNW { mask: LVCF_TEXT | LVCF_WIDTH, cx: self.s(*cx), pszText: PWSTR(text.as_ptr() as _), ..Default::default() };
                SendMessageW(self.list, LVM_INSERTCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&c as *const _ as isize)));
            }
        }
    }

    fn render(&mut self) {
        let mut rows: Vec<(Row, [String; 4])> = Vec::new();
        let info = |t: &str| (Row::Info, [t.to_string(), String::new(), String::new(), String::new()]);
        let summary;
        match self.page {
            Page::Now => {
                self.columns(&[("Download or update", 330), ("Started by / size", 220), ("Progress", 300), ("Speed", 110)]);
                let admin = if self.admin { "" } else { "  ·  Not running as administrator: Chrome/Edge downloads are hidden and actions need admin." };
                summary = match &self.downloads {
                    None => format!("Reading downloads…{admin}"),
                    Some(Err(e)) => format!("Could not read downloads: {e}"),
                    Some(Ok((dl, _))) => {
                        // DO "Caching" = a leftover partial file, not a running download (seen 2026-12-01); shown again once its bytes move.
                        let idle = |d: &Download, bps: f64| d.source == "do" && d.state == "Caching" && bps == 0.0;
                        let cached: Vec<_> = dl.iter().filter(|(d, b)| idle(d, *b)).collect();
                        let shown: Vec<_> = dl.iter().filter(|(d, b)| !idle(d, *b)).collect();
                        for (d, bps) in &shown {
                            let progress = if d.bytes_total > 0 {
                                format!("{} of {} · {}% · {}", size(d.bytes_done), size(d.bytes_total), d.bytes_done * 100 / d.bytes_total, d.state)
                            } else {
                                format!("{} so far · {}", size(d.bytes_done), d.state)
                            };
                            let src = if d.source == "bits" { "BITS" } else { "Delivery Optimization" };
                            rows.push((Row::Dl(d.clone()), [winwatch_core::name(d), format!("{} ({src})", if d.caller.is_empty() { &d.url_host } else { &d.caller }), progress, speed(*bps)]));
                        }
                        if shown.is_empty() {
                            rows.push(info("Nothing is downloading."));
                        }
                        let total: f64 = shown.iter().map(|x| x.1).sum();
                        let left = if cached.is_empty() { String::new() } else { format!("  ·  {} unfinished files ({}) wait in the update cache", cached.len(), size(cached.iter().map(|x| x.0.bytes_done).sum())) };
                        format!("{} downloading at {} total{left}{admin}", shown.iter().filter(|x| x.1 > 0.0).count(), speed(total))
                    }
                };
                rows.push(info(""));
                match &self.updates {
                    None => rows.push(info("Pending Windows updates: asking Windows Update (about a minute)…")),
                    Some(Err(e)) => rows.push(info(&format!("Pending Windows updates: could not check ({e})"))),
                    Some(Ok(us)) if us.is_empty() => rows.push(info("Pending Windows updates: none")),
                    Some(Ok(us)) => {
                        rows.push(info("Pending Windows updates:"));
                        for up in us {
                            let state = if up.is_hidden { "Skipped" } else if up.is_downloaded { "Downloaded" } else { "Not downloaded" };
                            let sz = if up.max_download_bytes > 0 { size(up.max_download_bytes as i64) } else { "—".into() };
                            rows.push((Row::Upd(up.clone()), [up.title.clone(), sz, state.into(), String::new()]));
                        }
                    }
                }
            }
            Page::Timeline => {
                self.columns(&[("What changed", 640), ("Change", 110), ("Downloading at the time", 280)]);
                let cache = self.cache.map_or(String::new(), |c| format!("  ·  Update cache (Delivery Optimization): {}", size(c)));
                summary = match &self.timeline {
                    None => format!("Reading history…{cache}"),
                    Some(Err(e)) => format!("No history yet: the collector has not written {} ({e})", DB.get().map(|d| d.display().to_string()).unwrap_or_default()),
                    Some(Ok(t)) => {
                        for d in &t.drops {
                            rows.push((Row::Info, [format!("C: lost {}   {} → {}", size(d.bytes), when(d.from), when(d.to)), String::new(), d.downloads.join(", "), String::new()]));
                            if d.files.is_empty() {
                                rows.push(info("    File names need WinWatch to run as administrator. The folder scan below still shows what grew."));
                            }
                            for (p, b) in &d.files {
                                rows.push((Row::Path(p.clone(), *b), [format!("    {p}"), signed(*b), String::new(), String::new()]));
                            }
                        }
                        if t.drops.is_empty() {
                            rows.push(info("No hour in the last 7 days where C: lost 500 MB or more."));
                        }
                        rows.push(info(""));
                        match &t.scan {
                            None => rows.push(info("Folder scan compare: WinWatch scans C: once a day; it shows here after the second scan.")),
                            Some(sc) => {
                                rows.push(info(&format!("Folders that changed between the last two scans ({} → {}):", when(sc.from), when(sc.to))));
                                if sc.folders.is_empty() {
                                    rows.push(info("    No folder changed by 1 MB or more."));
                                }
                                for (p, b) in &sc.folders {
                                    rows.push((Row::Path(p.clone(), *b), [format!("    {p}"), signed(*b), String::new(), String::new()]));
                                }
                            }
                        }
                        let now = t.free.last().map_or(String::new(), |f| format!("C: free now {}", size(f.1)));
                        format!("{now}  ·  last 7 days, shaded = hours that lost 500 MB or more{cache}")
                    }
                };
            }
            Page::Big => {
                self.columns(&[("File", 720), ("Size", 110), ("Change over the last scans", 200)]);
                summary = match &self.big {
                    None => "Reading…".into(),
                    Some(Err(e)) => format!("No scan yet ({e})"),
                    Some(Ok(files)) => {
                        for f in files {
                            let change = f.bytes - f.history.first().copied().unwrap_or(f.bytes);
                            let note = if winwatch_core::protected(&f.path).is_some() { "  (system file, protected)" } else { "" };
                            rows.push((Row::Path(f.path.clone(), f.bytes), [format!("{}{note}", f.path), size(f.bytes), if change > 0 { signed(change) } else { "—".into() }, String::new()]));
                        }
                        if files.is_empty() { "No folder scan yet. WinWatch scans C: once a day; it takes a few minutes.".into() } else { "Files of 100 MB or more on C:, from the daily folder scan.".into() }
                    }
                };
            }
        }
        set_text(self.summary, &summary);
        // Keep the selection on the same row index across a refresh, so a 10 s poll doesn't drop what the user picked.
        let sel = unsafe { SendMessageW(self.list, LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))) }.0;
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, Some(WPARAM(0)), None);
            SendMessageW(self.list, LVM_DELETEALLITEMS, None, None);
            for (i, (_, cells)) in rows.iter().enumerate() {
                for (col, text) in cells.iter().enumerate() {
                    let t = HSTRING::from(text.as_str());
                    let mut it = LVITEMW { mask: LVIF_TEXT, iItem: i as i32, iSubItem: col as i32, pszText: PWSTR(t.as_ptr() as _), ..Default::default() };
                    let msg = if col == 0 { LVM_INSERTITEMW } else { LVM_SETITEMTEXTW };
                    SendMessageW(self.list, msg, Some(WPARAM(if col == 0 { 0 } else { i })), Some(LPARAM(&mut it as *mut _ as isize)));
                }
            }
            if sel >= 0 && (sel as usize) < rows.len() {
                let mut st = LVITEMW { stateMask: LVIS_SELECTED, state: LVIS_SELECTED, ..Default::default() };
                SendMessageW(self.list, LVM_SETITEMSTATE, Some(WPARAM(sel as usize)), Some(LPARAM(&mut st as *mut _ as isize)));
            }
            SendMessageW(self.list, WM_SETREDRAW, Some(WPARAM(1)), None);
        }
        self.rows = rows.into_iter().map(|r| r.0).collect();
    }
}

/// The Timeline chart: C: free space over 7 days, hours that lost ≥ 500 MB shaded.
fn paint(h: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        UI.with(|c| {
            let Ok(b) = c.try_borrow() else { return };
            let Some(u) = b.as_ref() else { return };
            let Some(Ok(t)) = (u.page == Page::Timeline).then_some(()).and(u.timeline.as_ref()) else { return };
            let r = u.chart_rect();
            let frame = CreateSolidBrush(COLORREF(0x00E0E0E0));
            let _ = FrameRect(dc, &r, frame);
            let _ = DeleteObject(frame.into());
            if t.free.len() < 2 {
                let _ = TextOutW(dc, r.left + u.s(8), r.top + u.s(8), &HSTRING::from("The chart fills in while WinWatch runs."));
                return;
            }
            let (t0, t1) = (t.free[0].0, t.free[t.free.len() - 1].0.max(t.free[0].0 + 1));
            let lo = t.free.iter().map(|f| f.1).min().unwrap_or(0) - 500_000_000;
            let hi = t.free.iter().map(|f| f.1).max().unwrap_or(0) + 500_000_000;
            let (pad, w, hh) = (u.s(60), r.right - r.left - u.s(60) - u.s(8), r.bottom - r.top - u.s(30));
            let x = |ts: i64| r.left + pad + ((ts - t0) as f64 / (t1 - t0) as f64 * w as f64) as i32;
            let y = |b: i64| r.top + u.s(8) + ((hi - b) as f64 / (hi - lo) as f64 * hh as f64) as i32;
            let shade = CreateSolidBrush(COLORREF(0x00CCE5FF)); // light orange (BGR)
            for d in &t.drops {
                let _ = FillRect(dc, &RECT { left: x(d.from), top: r.top + 1, right: x(d.to).max(x(d.from) + 2), bottom: r.bottom - u.s(22) }, shade);
            }
            let _ = DeleteObject(shade.into());
            let pen = CreatePen(PS_SOLID, u.s(2), COLORREF(0x00E37101)); // blue (BGR)
            let old = SelectObject(dc, pen.into());
            let pts: Vec<POINT> = t.free.iter().map(|f| POINT { x: x(f.0), y: y(f.1) }).collect();
            let _ = Polyline(dc, &pts);
            SelectObject(dc, old);
            let _ = DeleteObject(pen.into());
            SetBkMode(dc, TRANSPARENT);
            let label = |px: i32, py: i32, s: String| {
                let _ = TextOutW(dc, px, py, &HSTRING::from(s));
            };
            label(r.left + u.s(4), y(hi - 500_000_000) - u.s(8), size(hi - 500_000_000));
            label(r.left + u.s(4), y(lo + 500_000_000) - u.s(8), size(lo + 500_000_000));
            label(r.left + pad, r.bottom - u.s(20), when(t0));
            label(r.right - u.s(90), r.bottom - u.s(20), when(t1));
        });
        let _ = EndPaint(h, &ps);
    }
}

fn size(b: i64) -> String {
    let a = b.unsigned_abs() as f64;
    if a >= 1e9 {
        format!("{:.1} GB", a / 1e9)
    } else if a >= 1e8 {
        format!("{:.0} MB", a / 1e6)
    } else if a >= 1e6 {
        format!("{:.1} MB", a / 1e6)
    } else {
        format!("{:.0} KB", a / 1e3)
    }
}

fn signed(b: i64) -> String {
    format!("{}{}", if b < 0 { "−" } else { "+" }, size(b))
}

fn speed(bps: f64) -> String {
    if bps <= 0.0 { "—".into() } else { format!("{}/s", size(bps as i64)) }
}

/// Unix seconds → local "Wed 11:59".
fn when(ts: i64) -> String {
    let t = ((ts + 11_644_473_600) * 10_000_000) as u64;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&ft, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut local);
    }
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    format!("{} {:02}:{:02}", DAYS[local.wDayOfWeek as usize % 7], local.wHour, local.wMinute)
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats() {
        assert_eq!(super::size(1_576_000_000), "1.6 GB");
        assert_eq!(super::signed(-500_000_000), "−500 MB");
        assert_eq!(super::speed(0.0), "—");
        assert_eq!(super::speed(1_300_000.0), "1.3 MB/s");
    }
}
