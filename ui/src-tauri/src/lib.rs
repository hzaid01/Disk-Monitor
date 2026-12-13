use serde::Serialize;
use winwatch_collector as wc;
use winwatch_core::Download;

type Res<T> = Result<T, String>;

/// Appends one line per user action to %LOCALAPPDATA%\WinWatch\actions.log (PLAN Phase 8), then passes the result on.
fn logged(action: &str, target: &str, r: Res<()>) -> Res<()> {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("WinWatch");
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = format!("{secs}\t{action}\t{target}\t{}\n", r.as_ref().map_or_else(|e| format!("error: {}", e.replace(['\r', '\n'], " ")), |_| "ok".into()));
    let _ = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::OpenOptions::new().create(true).append(true).open(dir.join("actions.log")))
        .and_then(|mut f| f.write_all(line.as_bytes()));
    r
}

/// Windows/COM calls block; keep them off the UI thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct Row {
    name: String,
    #[serde(flatten)]
    d: Download,
}

#[derive(Serialize)]
struct Downloads {
    rows: Vec<Row>,
    all_users: bool, // false = not admin, other users' (SYSTEM: Chrome/Edge) BITS jobs are hidden
}

#[derive(Serialize)]
struct Status {
    is_admin: bool,
    bandwidth: Option<(u32, u8)>, // (KB/s, percent), 0 = not set
}

#[tauri::command]
async fn status() -> Res<Status> {
    blocking(|| Ok(Status { is_admin: wc::is_admin(), bandwidth: wc::do_bandwidth().ok() })).await
}

#[tauri::command]
async fn list_downloads() -> Res<Downloads> {
    blocking(|| {
        let mut all = wc::read_do()?;
        all.retain(|d| d.state != "Complete");
        let (bits, all_users) = wc::read_bits()?;
        all.extend(bits.into_iter().filter(|d| !matches!(d.state.as_str(), "Transferred" | "Acknowledged" | "Cancelled")));
        let rows = all.into_iter().map(|d| Row { name: winwatch_core::name(&d), d }).collect();
        Ok(Downloads { rows, all_users })
    })
    .await
}

fn db_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"WinWatch\winwatch.db")
}

/// Read-only: the UI never writes the collector's DB.
fn read_db<T: Send + 'static>(f: impl FnOnce(&winwatch_core::Connection) -> winwatch_core::DbResult<T> + Send + 'static) -> impl Future<Output = Res<T>> {
    blocking(move || {
        let conn = winwatch_core::open_ro(db_path()).map_err(|e| format!("No history yet: the WinWatch collector has not written {} ({e})", db_path().display()))?;
        f(&conn).map_err(|e| e.to_string())
    })
}

const DAY: i64 = 86_400;

#[tauri::command]
async fn timeline() -> Res<winwatch_core::Timeline> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) - 7 * DAY;
    read_db(move |c| winwatch_core::timeline(c, since, 500_000_000)).await
}

#[tauri::command]
async fn big_files() -> Res<Vec<winwatch_core::BigFile>> {
    // The list comes from the last daily scan: drop files deleted since then (by WinWatch or anyone else).
    read_db(|c| winwatch_core::big_files(c, 50, 7).map(|fs| fs.into_iter().filter(|f| std::path::Path::new(&f.path).exists()).collect())).await
}

#[tauri::command]
async fn do_cache_bytes() -> Res<i64> {
    blocking(wc::do_cache_bytes).await
}

#[tauri::command]
async fn list_updates() -> Res<Vec<wc::PendingUpdate>> {
    blocking(wc::read_updates).await
}

#[tauri::command]
async fn cancel_bits(id: String) -> Res<()> {
    blocking(move || logged("cancel_bits", &id, wc::cancel_bits(&id))).await
}

#[tauri::command]
async fn set_update_hidden(id: String, hidden: bool) -> Res<()> {
    blocking(move || logged(if hidden { "skip_update" } else { "bring_back_update" }, &id, wc::set_update_hidden(&id, hidden))).await
}

#[tauri::command]
async fn pause_updates() -> Res<()> {
    blocking(|| logged("pause_updates", "", wc::pause_updates())).await
}

#[tauri::command]
async fn open_update_settings() -> Res<()> {
    blocking(wc::open_update_settings).await
}

#[tauri::command]
async fn set_bandwidth(kbs: u32) -> Res<()> {
    blocking(move || logged("set_bandwidth_kbs", &kbs.to_string(), wc::set_do_bandwidth_kbs(kbs))).await
}

#[tauri::command]
async fn clear_do_cache() -> Res<()> {
    blocking(|| logged("clear_do_cache", "", wc::clear_do_cache())).await
}

#[tauri::command]
async fn delete_path(path: String) -> Res<()> {
    blocking(move || logged("delete", &path, wc::delete_path(&path))).await
}

#[tauri::command]
fn relaunch_as_admin(app: tauri::AppHandle) -> Res<()> {
    wc::relaunch_as_admin()?;
    app.exit(0);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            status,
            list_downloads,
            list_updates,
            timeline,
            big_files,
            do_cache_bytes,
            cancel_bits,
            set_update_hidden,
            pause_updates,
            open_update_settings,
            set_bandwidth,
            clear_do_cache,
            delete_path,
            relaunch_as_admin
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
