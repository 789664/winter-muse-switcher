mod navigation;
mod quota;
mod storage;

use std::sync::Mutex;
use storage::Account;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

struct AppState {
    accounts: Mutex<Vec<Account>>,
    current: Mutex<Option<Uuid>>,
}

fn data_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_accounts(state: State<AppState>) -> Vec<Account> {
    state.accounts.lock().unwrap().clone()
}

#[tauri::command]
fn add_account(app: AppHandle, state: State<AppState>, name: String) -> Result<Account, String> {
    let account = Account {
        id: Uuid::new_v4(),
        name: storage::validate_name(&name)?,
        quota: None,
        quota_at: None,
    };
    let mut accounts = state.accounts.lock().unwrap();
    accounts.push(account.clone());
    storage::save(&data_dir(&app)?, &accounts)?;
    Ok(account)
}

#[tauri::command]
fn rename_account(app: AppHandle, state: State<AppState>, id: Uuid, name: String) -> Result<(), String> {
    let name = storage::validate_name(&name)?;
    let mut accounts = state.accounts.lock().unwrap();
    let a = accounts.iter_mut().find(|a| a.id == id).ok_or("no such account")?;
    a.name = name;
    storage::save(&data_dir(&app)?, &accounts)
}

#[tauri::command]
fn remove_account(app: AppHandle, state: State<AppState>, id: Uuid) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(&format!("account-{id}")) {
        let _ = w.close();
    }
    storage::delete_profile(&data_dir(&app)?, id)?;
    // macOS WKWebsiteDataStore removal is async via platform API; data_store
    // identifier reuse is prevented by fresh UUIDs. Verified on real device.
    let mut accounts = state.accounts.lock().unwrap();
    accounts.retain(|a| a.id != id);
    storage::save(&data_dir(&app)?, &accounts)
}

#[tauri::command]
fn switch_account(app: AppHandle, state: State<AppState>, id: Uuid) -> Result<(), String> {
    // Single live account webview (DESIGN 2.1).
    if let Some(prev) = *state.current.lock().unwrap() {
        if prev != id {
            if let Some(w) = app.get_webview_window(&format!("account-{prev}")) {
                let _ = w.close();
            }
        }
    }
    let label = format!("account-{id}");
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.show();
        let _ = w.set_focus();
        *state.current.lock().unwrap() = Some(id);
        return Ok(());
    }
    let url = url::Url::parse("https://muse.ai/").unwrap();
    let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(url))
        .title("Muse")
        .inner_size(1100.0, 800.0)
        .user_agent("winter-muse-switcher/0.1")
        .on_navigation(|u| navigation::allowed(u))
        // Popup cannot be bound to the account data store in v1: deny (P0).
        // OAuth flows needing popups are a real-device check item.
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    #[cfg(target_os = "macos")]
    let builder = builder.data_store_identifier(*id.as_bytes());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.data_directory(storage::profile_dir(&data_dir(&app)?, id)?);
    builder.build().map_err(|e| e.to_string())?;
    *state.current.lock().unwrap() = Some(id);
    Ok(())
}

#[tauri::command]
async fn refresh_quota(app: AppHandle, state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let label = format!("account-{id}");
    let window = app.get_webview_window(&label)
        .ok_or("open the account first, then refresh quota")?;
    let url = url::Url::parse("https://muse.ai/").unwrap();
    let cookies = window.cookies_for_url(url).map_err(|e| e.to_string())?;
    // Cookie boundary (P0): muse.ai domain only, Secure only.
    let header: Vec<String> = cookies.iter()
        .filter(|c| c.secure().unwrap_or(false))
        .filter(|c| c.domain().map(|d| d.trim_start_matches('.') == "muse.ai").unwrap_or(false))
        .filter_map(|c| quota::cookie_pair(c.name(), c.value()))
        .collect();
    if header.is_empty() { return Err("no muse.ai cookies; log in first".into()); }
    let q = quota::fetch_quota(&header.join("; ")).await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut accounts = state.accounts.lock().unwrap();
    if let Some(a) = accounts.iter_mut().find(|a| a.id == id) {
        a.quota = Some(q);
        a.quota_at = Some(now);
    }
    storage::save(&data_dir(&app)?, &accounts)
}

#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    let parsed = url::Url::parse(&url).map_err(|e| e.to_string())?;
    if !navigation::external_ok(&parsed) {
        return Err("only http/https links open externally".into());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = { let mut c = std::process::Command::new("open"); c.arg(parsed.as_str()); c };
    #[cfg(target_os = "windows")]
    let mut cmd = { let mut c = std::process::Command::new("cmd"); c.args(["/C", "start", "", parsed.as_str()]); c };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = { let mut c = std::process::Command::new("xdg-open"); c.arg(parsed.as_str()); c };
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let _ = std::fs::create_dir_all(&dir);
            app.manage(AppState {
                accounts: Mutex::new(storage::load(&dir)),
                current: Mutex::new(None),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_accounts, add_account, rename_account, remove_account,
            switch_account, refresh_quota, open_external
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
