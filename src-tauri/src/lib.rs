use pos_core::Core;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;

struct AppCore(Arc<Core>);

#[tauri::command]
async fn call(core: State<'_, AppCore>, cmd: String, args: Value) -> Result<Value, String> {
    let c = core.0.clone();
    tauri::async_runtime::spawn_blocking(move || c.call(&cmd, args))
        .await
        .map_err(|e| e.to_string())
}

fn log_line(core: &Core, msg: &str) {
    let dir = core.data_dir.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("updates.log")) {
        let _ = writeln!(f, "{} v{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), core.app_version, msg);
    }
}

fn machine_id() -> String {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
        if let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags("SOFTWARE\\Microsoft\\Cryptography", KEY_READ | KEY_WOW64_64KEY) {
            if let Ok(v) = k.get_value::<String, _>("MachineGuid") {
                return v;
            }
        }
        String::new()
    }
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/etc/machine-id").unwrap_or_default()
    }
}

fn auto_backup_dir() -> Option<std::path::PathBuf> {
    if let Ok(d) = std::env::var("SHOPPOS_AUTO_BACKUP_DIR") {
        return if d.is_empty() { None } else { Some(d.into()) };
    }
    #[cfg(windows)]
    {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        Some(std::path::PathBuf::from(format!("{drive}\\ShopPOS Backups")))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn hidden(cmd: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(cmd);
    c.creation_flags(0x0800_0000);
    c
}

const PK_ZONE: &str = "Pakistan Standard Time";

fn current_zone() -> String {
    #[cfg(windows)]
    {
        hidden("tzutil").arg("/g").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

#[tauri::command]
async fn clock_check(auto_zone: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[allow(unused_mut)]
        let mut zone = current_zone();
        #[allow(unused_mut)]
        let mut zone_changed = false;
        #[cfg(windows)]
        if auto_zone && !zone.is_empty() && zone != PK_ZONE {
            let ok = hidden("tzutil").args(["/s", PK_ZONE]).status().map(|s| s.success()).unwrap_or(false);
            if ok {
                zone_changed = true;
                zone = current_zone();
            }
        }
        #[cfg(not(windows))]
        let _ = auto_zone;
        let test = std::env::var("SHOPPOS_TEST_CLOCK_OFFSET").ok().and_then(|v| v.parse::<i64>().ok());
        let offset = test.or_else(pos_core::clock::internet_offset_seconds);
        json!({ "zone": zone, "zone_ok": zone.is_empty() || zone == PK_ZONE, "zone_changed": zone_changed, "offset": offset, "windows": cfg!(windows) || test.is_some() })
    })
    .await
    .map_err(|e| e.to_string())
}

const FIX_SCRIPT: &str = r#"param([int]$Adjust = 0)
$ErrorActionPreference = "Continue"
tzutil /s "Pakistan Standard Time"
Set-Service w32time -StartupType Automatic
Start-Service w32time
w32tm /config /manualpeerlist:"time.windows.com,0x9 time.google.com,0x9 pool.ntp.org,0x9" /syncfromflags:manual /reliable:no /update
Set-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\W32Time\TimeProviders\NtpClient" -Name SpecialPollInterval -Value 3600 -ErrorAction SilentlyContinue
Restart-Service w32time
Start-Sleep 2
w32tm /resync /force
$synced = ($LASTEXITCODE -eq 0)
if (-not $synced -and $Adjust -ne 0) { Set-Date -Adjust (New-TimeSpan -Seconds $Adjust) | Out-Null }
$action = New-ScheduledTaskAction -Execute "C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe" -Argument '-NoProfile -WindowStyle Hidden -Command "Start-Service w32time; w32tm /resync /force"'
$boot = New-ScheduledTaskTrigger -AtStartup
$hourly = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(2) -RepetitionInterval (New-TimeSpan -Hours 1) -RepetitionDuration (New-TimeSpan -Days 3650)
$principal = New-ScheduledTaskPrincipal -UserId "SYSTEM" -LogonType ServiceAccount -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 5)
Register-ScheduledTask -TaskName "ShopPOS Time Sync" -Action $action -Trigger @($boot, $hourly) -Principal $principal -Settings $settings -Force | Out-Null
"#;

#[tauri::command]
fn clock_fix(offset: i64) -> Result<Value, String> {
    #[cfg(windows)]
    {
        let path = std::env::temp_dir().join("shoppos-fix-clock.ps1");
        std::fs::write(&path, FIX_SCRIPT).map_err(|e| e.to_string())?;
        let inner = format!("-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\" -Adjust {}", path.display(), offset.clamp(-3_000_000_000, 3_000_000_000));
        let outer = format!("Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -ArgumentList '{}'", inner.replace('\'', "''"));
        hidden("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &outer]).spawn().map_err(|e| e.to_string())?;
        Ok(json!({ "started": true }))
    }
    #[cfg(not(windows))]
    {
        let _ = (offset, FIX_SCRIPT);
        Ok(json!({ "started": false }))
    }
}

fn license_dir(core: &Core) -> std::path::PathBuf {
    core.data_dir.parent().map(|p| p.join("ShopPOS License")).unwrap_or_else(|| core.data_dir.join("license"))
}

#[tauri::command]
fn license_status(core: State<'_, AppCore>) -> Value {
    pos_core::license::status(&license_dir(&core.0), &machine_id())
}

#[tauri::command]
fn license_activate(core: State<'_, AppCore>, code: String) -> Result<Value, String> {
    pos_core::license::activate(&license_dir(&core.0), &machine_id(), &code).map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_run(app: AppHandle, core: State<'_, AppCore>) -> Result<Value, String> {
    let core = core.0.clone();
    if core.is_open() {
        return Ok(json!({ "status": "skipped", "message": "Updates are only applied at startup" }));
    }
    if std::env::var("SHOPPOS_NO_UPDATE").is_ok_and(|v| v == "1") {
        return Ok(json!({ "status": "disabled" }));
    }
    let endpoint: Option<tauri::Url> = std::env::var("SHOPPOS_UPDATE_URL").ok().and_then(|u| u.parse().ok());
    let make = |secs: u64| -> Result<tauri_plugin_updater::Updater, String> {
        let mut b = app.updater_builder().timeout(Duration::from_secs(secs));
        if let Some(u) = &endpoint {
            b = b.endpoints(vec![u.clone()]).map_err(|e| e.to_string())?;
        }
        b.build().map_err(|e| e.to_string())
    };
    let quick = match make(6) {
        Ok(u) => u,
        Err(e) => {
            log_line(&core, &format!("updater setup failed: {e}"));
            return Ok(json!({ "status": "error", "message": e }));
        }
    };
    match quick.check().await {
        Ok(Some(_)) => {}
        Ok(None) => {
            log_line(&core, "no update");
            return Ok(json!({ "status": "none" }));
        }
        Err(e) => {
            log_line(&core, &format!("update check failed: {e}"));
            return Ok(json!({ "status": "offline", "message": e.to_string() }));
        }
    }
    let update = match make(900)?.check().await {
        Ok(Some(u)) => u,
        Ok(None) => return Ok(json!({ "status": "none" })),
        Err(e) => {
            log_line(&core, &format!("update check failed: {e}"));
            return Ok(json!({ "status": "offline", "message": e.to_string() }));
        }
    };
    let version = update.version.clone();
    log_line(&core, &format!("downloading {version}"));
    let _ = app.emit("update-progress", json!({ "phase": "download", "version": version }));
    let app2 = app.clone();
    let mut got: u64 = 0;
    let res = update
        .download_and_install(
            move |chunk, total| {
                got += chunk as u64;
                let _ = app2.emit("update-progress", json!({ "phase": "download", "received": got, "total": total }));
            },
            || {},
        )
        .await;
    match res {
        Ok(()) => {
            log_line(&core, &format!("installed {version}, restarting"));
            let _ = app.emit("update-progress", json!({ "phase": "restart", "version": version }));
            app.restart();
        }
        Err(e) => {
            log_line(&core, &format!("update {version} rejected or failed: {e}"));
            Ok(json!({ "status": "failed", "version": version, "message": e.to_string() }))
        }
    }
}

fn serve_file(core: &Core, path: &str) -> Response<Vec<u8>> {
    let rel = percent_encoding::percent_decode_str(path.trim_start_matches('/')).decode_utf8_lossy().to_string();
    let rel = rel.replace('\\', "/");
    let ok_prefix = rel.starts_with("photos/") || rel.starts_with("branding/");
    if !ok_prefix || rel.split('/').any(|p| p == ".." || p.is_empty()) {
        return Response::builder().status(StatusCode::FORBIDDEN).body(Vec::new()).unwrap();
    }
    match std::fs::read(core.data_dir.join(&rel)) {
        Ok(bytes) => {
            let ct = match rel.rsplit('.').next().unwrap_or("") {
                "png" => "image/png",
                "webp" => "image/webp",
                "gif" => "image/gif",
                "bmp" => "image/bmp",
                _ => "image/jpeg",
            };
            Response::builder().header("Content-Type", ct).header("Cache-Control", "max-age=31536000, immutable").body(bytes).unwrap()
        }
        Err(_) => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).unwrap(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_dir = pos_core::default_data_dir();
    let core = Arc::new(Core::new(&data_dir, env!("CARGO_PKG_VERSION")));
    let for_files = core.clone();
    let for_backup = core.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppCore(core))
        .register_uri_scheme_protocol("shopfile", move |_ctx, req| serve_file(&for_files, req.uri().path()))
        .setup(move |app| {
            let c = for_backup.clone();
            c.set_auto_backup_dir(auto_backup_dir());
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(300));
                if c.is_open() {
                    let _ = c.dispatch("backup_if_due", &Value::Null);
                }
            });
            let _ = app.handle();
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let tauri::WindowEvent::Destroyed = ev {
                if let Some(core) = w.app_handle().try_state::<AppCore>() {
                    core.0.close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![call, update_run, license_status, license_activate, clock_check, clock_fix])
        .run(tauri::generate_context!())
        .expect("error while running ShopPOS");
}
