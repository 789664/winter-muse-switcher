//! winter-muse-switcher — Tauri command layer.
//!
//! Scope is deliberately tiny: switch accounts, show quota. There is no
//! auto-approve, no message sending, no credential sync, no proxy support;
//! adding any of those changes the threat model (see DESIGN.md).
//!
//! Security invariants enforced here:
//! - one live account webview at a time, each bound to its own data store
//!   (macOS WKWebsiteDataStore / Windows WebView2 user-data folder);
//! - popups are denied because v1 cannot bind them to the account store —
//!   falling back to a shared default store would break isolation;
//! - quota cookies are filtered to the muse.ai domain, Secure only,
//!   before they ever reach the quota module;
//! - account mutations are clone -> save -> swap, so memory never
//!   diverges from disk on save failure.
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
    // Clone -> save -> swap: memory never diverges from disk on save
    // failure (Karina review 2026-12-13).
    let mut accounts = state.accounts.lock().unwrap();
    let mut next = accounts.clone();
    next.push(account.clone());
    storage::save(&data_dir(&app)?, &next)?;
    *accounts = next;
    Ok(account)
}

#[tauri::command]
fn rename_account(app: AppHandle, state: State<AppState>, id: Uuid, name: String) -> Result<(), String> {
    let name = storage::validate_name(&name)?;
    let mut accounts = state.accounts.lock().unwrap();
    let mut next = accounts.clone();
    let a = next.iter_mut().find(|a| a.id == id).ok_or("no such account")?;
    a.name = name;
    storage::save(&data_dir(&app)?, &next)?;
    *accounts = next;
    Ok(())
}

#[tauri::command]
fn remove_account(app: AppHandle, state: State<AppState>, id: Uuid) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(&format!("account-{id}")) {
        let _ = w.close();
    }
    // Clone -> save -> swap before touching profile data, so a save failure
    // leaves memory, disk and profile consistent (Karina review).
    let dir = data_dir(&app)?;
    {
        let mut accounts = state.accounts.lock().unwrap();
        if !accounts.iter().any(|a| a.id == id) { return Err("no such account".into()); }
        let mut next = accounts.clone();
        next.retain(|a| a.id != id);
        storage::save(&dir, &next)?;
        *accounts = next;
    }
    if *state.current.lock().unwrap() == Some(id) {
        *state.current.lock().unwrap() = None;
    }
    // NOT verified on real device (Karina 必修4): macOS WKWebsiteDataStore
    // removal is not implemented yet, so on macOS the web data store may
    // remain after removal; fresh UUIDs prevent identifier reuse, but do
    // not claim data is fully deleted until the real-device checklist runs.
    storage::delete_profile(&dir, id)
        .map_err(|e| format!("account removed but profile cleanup failed: {e}"))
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
    let mut next = accounts.clone();
    if let Some(a) = next.iter_mut().find(|a| a.id == id) {
        a.quota = Some(q);
        a.quota_at = Some(now);
    }
    storage::save(&data_dir(&app)?, &next)?;
    *accounts = next;
    Ok(())
}

#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    let parsed = url::Url::parse(&url).map_err(|e| e.to_string())?;
    if !navigation::external_ok(&parsed) {
        return Err("only http/https links open externally".into());
    }
    // Windows: open crate (ShellExecuteW), never cmd /C start, so "&" and
    // other shell metacharacters in the URL cannot inject commands
    // (Karina 必修3). macOS/Linux pass the URL as a single argument.
    #[cfg(target_os = "windows")]
    {
        open::that(parsed.as_str()).map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = { let mut c = std::process::Command::new("open"); c.arg(parsed.as_str()); c };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = { let mut c = std::process::Command::new("xdg-open"); c.arg(parsed.as_str()); c };
    #[cfg(not(target_os = "windows"))]
    {
        cmd.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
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
