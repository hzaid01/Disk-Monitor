use serde::Serialize;
use winwatch_collector as wc;
use winwatch_core::Download;

type Res<T> = Result<T, String>;

/// Appends one line per user action to %LOCALAPPDATA%\WinWatch\actions.log (PLAN Phase 8), then passes the result on.
fn logged(action: &str, target: &str, r: Res<()>) -> Res<()> {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("WinWatch");
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = format!("{secs}\t{action}\t{target}\t{}\n", r.as_ref().map_or_else(|e| format!("error: {e}"), |_| "ok".into()));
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
    bandwidth_pct: Option<u8>,
}

#[tauri::command]
async fn status() -> Res<Status> {
    blocking(|| Ok(Status { is_admin: wc::is_admin(), bandwidth_pct: wc::do_bandwidth_pct().ok() })).await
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
async fn set_bandwidth(pct: u8) -> Res<()> {
    blocking(move || logged("set_bandwidth", &pct.to_string(), wc::set_do_bandwidth_pct(pct))).await
}

#[tauri::command]
async fn clear_do_cache() -> Res<()> {
    blocking(|| logged("clear_do_cache", "", wc::clear_do_cache())).await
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
        .invoke_handler(tauri::generate_handler![
            status,
            list_downloads,
            list_updates,
            cancel_bits,
            set_update_hidden,
            pause_updates,
            open_update_settings,
            set_bandwidth,
            clear_do_cache,
            relaunch_as_admin
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
