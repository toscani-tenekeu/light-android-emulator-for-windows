pub mod adb;
pub mod hw;
pub mod payload;
pub mod runtime;
pub mod vm;

mod logger;

// A release build without tauri/custom-protocol opens http://localhost:1420
// (the Vite dev server) instead of the bundled UI. Refuse to build it.
#[cfg(all(dev, not(debug_assertions)))]
compile_error!("release builds need --features tauri/custom-protocol, or the app loads http://localhost:1420");

use parking_lot::Mutex;
use serde::Serialize;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

use vm::{Accel, Settings, Vm};

const REPO_URL: &str = "https://github.com/toscani-tenekeu/light-android-emulator-for-windows";

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VmState {
    /// stopped | starting | booting | running | stopping | error
    pub phase: String,
    /// whpx | kvm | tcg, once QEMU runs.
    pub accel: Option<String>,
    pub ws_port: Option<u16>,
    pub width: u32,
    pub height: u32,
    pub message: Option<String>,
    pub boot_seconds: Option<u64>,
    /// QEMU's reason for skipping hardware speed-up, when it fell back.
    pub accel_error: Option<String>,
}

#[derive(Default)]
struct Inner {
    runtime: Option<PathBuf>,
    vm: Option<Vm>,
    state: VmState,
}

#[derive(Default)]
struct AppState {
    inner: Arc<Mutex<Inner>>,
    /// Bumped on each start and stop, so an old watcher thread ends.
    generation: Arc<AtomicU64>,
}

fn emit_state(app: &AppHandle, inner: &Arc<Mutex<Inner>>, f: impl FnOnce(&mut VmState)) {
    let snapshot = {
        let mut g = inner.lock();
        f(&mut g.state);
        g.state.clone()
    };
    let _ = app.emit("vm-state", snapshot);
}

fn accel_name(a: Accel) -> String {
    match a {
        Accel::Whpx | Accel::Auto => "whpx",
        Accel::Kvm => "kvm",
        Accel::Tcg => "tcg",
    }
    .into()
}

fn load_settings() -> Settings {
    std::fs::read_to_string(runtime::settings_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    repo: String,
    data_dir: String,
    host_cpus: u32,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        repo: REPO_URL.into(),
        data_dir: runtime::base_dir().to_string_lossy().into_owned(),
        host_cpus: std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(2),
    }
}

#[tauri::command]
fn get_settings() -> Settings {
    load_settings().sanitized()
}

#[tauri::command]
fn set_settings(settings: Settings) -> Result<Settings, String> {
    let s = settings.sanitized();
    let file = runtime::settings_file();
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&file, serde_json::to_string_pretty(&s).unwrap()).map_err(|e| e.to_string())?;
    Ok(s)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    done: u64,
    total: u64,
}

/// Makes sure the runtime is on disk, unpacking it from the exe the first time.
#[tauri::command]
async fn prepare_runtime(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.inner.lock().runtime.is_some() {
        return Ok(());
    }
    let dir = match runtime::locate()? {
        runtime::Source::Folder(d) => d,
        runtime::Source::Payload(p, dir) => {
            if !payload::is_complete(&dir, &p.id) {
                let app2 = app.clone();
                let dir2 = dir.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    payload::extract(&p, &dir2, move |done, total| {
                        let _ = app2.emit("runtime-progress", Progress { done, total });
                    })
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| format!("Couldn't unpack Android: {e}. Check that the disk has about 2 GB free."))?;
            }
            runtime::remove_old_runtimes(&dir);
            dir
        }
    };
    runtime::images(&dir)?;
    state.inner.lock().runtime = Some(dir);
    Ok(())
}

#[tauri::command]
fn vm_state(state: State<'_, AppState>) -> VmState {
    let g = state.inner.lock();
    let mut s = g.state.clone();
    if s.phase.is_empty() {
        s.phase = "stopped".into();
    }
    s
}

#[tauri::command]
fn start_vm(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let inner = state.inner.clone();
    let runtime_dir = {
        let g = inner.lock();
        if g.vm.is_some() {
            return Ok(());
        }
        g.runtime.clone().ok_or("Android isn't ready yet.")?
    };
    let settings = load_settings().sanitized();
    let gen = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let generation = state.generation.clone();
    let (w, h) = settings.profile.size();
    emit_state(&app, &inner, |s| *s = VmState { phase: "starting".into(), width: w, height: h, ..Default::default() });

    std::thread::spawn(move || {
        let images = match runtime::images(&runtime_dir) {
            Ok(i) => i,
            Err(e) => return emit_state(&app, &inner, |s| *s = VmState { phase: "error".into(), message: Some(e), ..Default::default() }),
        };
        let vm = match Vm::start(&settings, &images) {
            Ok(vm) => vm,
            Err(e) => {
                log::error!("start failed: {e}");
                return emit_state(&app, &inner, |s| *s = VmState { phase: "error".into(), message: Some(e), ..Default::default() });
            }
        };
        let accel = vm.accel;
        let ws = vm.ports.websocket;
        let adb_addr = vm.adb_addr();
        let started = Instant::now();
        {
            let mut g = inner.lock();
            g.vm = Some(vm);
        }
        let accel_error = inner.lock().vm.as_ref().and_then(|v| v.fallback.clone());
        let note = (settings.accel == Accel::Auto && accel == Accel::Tcg && cfg!(windows))
            .then(|| "Hardware speed-up isn't available, so Android runs in slow software mode. Settings shows why.".to_string());
        emit_state(&app, &inner, |s| {
            s.phase = "booting".into();
            s.accel = Some(accel_name(accel));
            s.ws_port = Some(ws);
            s.message = note;
            s.accel_error = accel_error;
        });

        // Watch the VM: boot completion, then whether it is still running.
        let mut booted = false;
        loop {
            if generation.load(Ordering::SeqCst) != gen {
                return;
            }
            let running = inner.lock().vm.as_mut().map(|v| v.is_running()).unwrap_or(false);
            if !running {
                let log = inner.lock().vm.take().map(|v| v.log.lock().clone()).unwrap_or_default();
                log::warn!("QEMU ended: {log}");
                let message = (!log.trim().is_empty() && !booted).then(|| format!("Android stopped: {}", log.trim().lines().last().unwrap_or("")));
                emit_state(&app, &inner, |s| *s = VmState { phase: if message.is_some() { "error" } else { "stopped" }.into(), message, ..Default::default() });
                return;
            }
            if !booted {
                if let Ok(mut a) = adb::Adb::connect(adb_addr, Duration::from_secs(3)) {
                    let _ = a.set_timeout(Duration::from_secs(20));
                    if a.shell("getprop sys.boot_completed").map(|o| o.trim() == "1").unwrap_or(false) {
                        booted = true;
                        // Keep the screen awake while the emulator is open.
                        let _ = a.shell("svc power stayon true; settings put system screen_off_timeout 2147483647");
                        let secs = started.elapsed().as_secs();
                        emit_state(&app, &inner, |s| {
                            s.phase = "running".into();
                            s.boot_seconds = Some(secs);
                        });
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(if booted { 1000 } else { 2000 }));
        }
    });
    Ok(())
}

fn stop_inner(app: &AppHandle, state: &AppState) {
    state.generation.fetch_add(1, Ordering::SeqCst);
    let vm = state.inner.lock().vm.take();
    if let Some(vm) = vm {
        emit_state(app, &state.inner, |s| s.phase = "stopping".into());
        vm.stop(Duration::from_secs(8));
    }
    emit_state(app, &state.inner, |s| *s = VmState { phase: "stopped".into(), ..Default::default() });
}

#[tauri::command]
async fn stop_vm(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        stop_inner(&app, &state);
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn reset_vm(state: State<'_, AppState>) -> Result<(), String> {
    let g = state.inner.lock();
    g.vm.as_ref().ok_or("Android isn't running.")?.reset()
}

fn with_adb<T>(state: &AppState, f: impl FnOnce(&mut adb::Adb) -> std::io::Result<T>) -> Result<T, String> {
    let addr = {
        let g = state.inner.lock();
        if g.state.phase != "running" {
            return Err("Android is still starting.".into());
        }
        g.vm.as_ref().ok_or("Android isn't running.")?.adb_addr()
    };
    let mut a = adb::Adb::connect(addr, Duration::from_secs(5)).map_err(|e| format!("Couldn't reach Android: {e}"))?;
    a.set_timeout(Duration::from_secs(120)).map_err(|e| e.to_string())?;
    f(&mut a).map_err(|e| e.to_string())
}

/// Android key codes for the side buttons.
fn keycode(name: &str) -> Option<u32> {
    Some(match name {
        "home" => 3,
        "back" => 4,
        "recents" => 187,
        "volume_up" => 24,
        "volume_down" => 25,
        "power" => 26,
        "menu" => 82,
        _ => return None,
    })
}

#[tauri::command]
async fn press_key(app: AppHandle, key: String) -> Result<(), String> {
    let code = keycode(&key).ok_or("Unknown key")?;
    tauri::async_runtime::spawn_blocking(move || with_adb(&app.state::<AppState>(), |a| a.shell(&format!("input keyevent {code}")).map(|_| ()))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn rotate(app: AppHandle) -> Result<u32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_adb(&app.state::<AppState>(), |a| {
            let now = a.shell("settings get system user_rotation")?.trim().parse::<u32>().unwrap_or(0);
            let next = (now + 1) % 4;
            a.shell(&format!("settings put system accelerometer_rotation 0; settings put system user_rotation {next}"))?;
            Ok(next)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallEvent {
    id: u64,
    name: String,
    /// progress | installing | done | error
    phase: String,
    sent: u64,
    total: u64,
    message: Option<String>,
}

static INSTALL_ID: AtomicU64 = AtomicU64::new(1);

/// Installs an APK in the background; follow it with "install" events.
#[tauri::command]
fn install_apk(app: AppHandle, path: String) -> Result<u64, String> {
    let p = PathBuf::from(&path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(path.clone());
    if !name.to_ascii_lowercase().ends_with(".apk") {
        return Err(format!("{name} isn't an APK file."));
    }
    let id = INSTALL_ID.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let ev = |phase: &str, sent: u64, total: u64, message: Option<String>| InstallEvent { id, name: name.clone(), phase: phase.into(), sent, total, message };
        let result = (|| -> Result<(), String> {
            let mut f = File::open(&p).map_err(|e| format!("Couldn't open {name}: {e}"))?;
            let total = f.metadata().map_err(|e| e.to_string())?.len();
            let app2 = app.clone();
            let mut last = 0u64;
            with_adb(&app.state::<AppState>(), |a| {
                a.install(&mut f, total, |sent, total| {
                    if sent - last >= 1 << 20 || sent == total {
                        last = sent;
                        let _ = app2.emit("install", ev(if sent == total { "installing" } else { "progress" }, sent, total, None));
                    }
                })
            })
        })();
        let _ = app.emit("install", match result {
            Ok(()) => ev("done", 0, 0, None),
            Err(e) => ev("error", 0, 0, Some(e)),
        });
    });
    Ok(id)
}

#[tauri::command]
async fn list_apps(app: AppHandle) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || with_adb(&app.state::<AppState>(), |a| a.shell("pm list packages -3").map(|o| adb::parse_packages(&o)))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn launch_app(app: AppHandle, package: String) -> Result<(), String> {
    if !adb::valid_package(&package) {
        return Err("Bad package name".into());
    }
    tauri::async_runtime::spawn_blocking(move || with_adb(&app.state::<AppState>(), |a| a.shell(&format!("monkey -p {package} -c android.intent.category.LAUNCHER 1")).map(|_| ())))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn uninstall_app(app: AppHandle, package: String) -> Result<(), String> {
    if !adb::valid_package(&package) {
        return Err("Bad package name".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let out = with_adb(&app.state::<AppState>(), |a| a.shell(&format!("pm uninstall {package}")))?;
        if out.contains("Success") {
            Ok(())
        } else {
            Err(format!("Android couldn't remove it: {}", out.trim()))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn pictures_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(p) = std::env::var("USERPROFILE") {
        return PathBuf::from(p).join("Pictures").join("Light Android Emulator");
    }
    runtime::base_dir().join("screenshots")
}

/// Saves the PNG bytes the UI sends (the raw request body).
#[tauri::command]
fn save_screenshot(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected PNG bytes".into());
    };
    if !bytes.starts_with(b"\x89PNG") {
        return Err("expected PNG bytes".into());
    }
    let dir = pictures_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let path = dir.join(format!("Android_{stamp}.png"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
fn reveal(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !url.starts_with(REPO_URL) {
        return Err("not allowed".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// What hardware speed-up needs on this PC, and which piece is missing.
#[tauri::command]
fn hw_status() -> hw::HwStatus {
    hw::status()
}

/// Opens Windows Features, where "Windows Hypervisor Platform" is turned on.
/// It needs admin rights, so Windows asks for them (UAC) first.
#[tauri::command]
fn open_windows_features() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(hwnd: *mut c_void, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
        }
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (op, file) = (wide("runas"), wide("optionalfeatures.exe"));
        const SW_SHOWNORMAL: i32 = 1;
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
        match r {
            r if r > 32 => Ok(()),
            5 => Err("Windows Features needs admin rights. Choose Yes when Windows asks.".into()),
            r => Err(format!("Couldn't open Windows Features (error {r}).")),
        }
    }
    #[cfg(not(windows))]
    Err("Only on Windows".into())
}

/// Erases Android's storage. The VM must be stopped.
#[tauri::command]
fn wipe_data(state: State<'_, AppState>) -> Result<(), String> {
    if state.inner.lock().vm.is_some() {
        return Err("Stop Android first.".into());
    }
    runtime::wipe_userdata().map_err(|e| e.to_string())
}

pub fn run() {
    logger::init(runtime::base_dir().join("log.txt"));
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_settings,
            set_settings,
            prepare_runtime,
            vm_state,
            start_vm,
            stop_vm,
            reset_vm,
            press_key,
            rotate,
            install_apk,
            list_apps,
            launch_app,
            uninstall_app,
            save_screenshot,
            reveal,
            open_url,
            open_windows_features,
            hw_status,
            wipe_data,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app");
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // Shut Android down with the window.
            let state = app.state::<AppState>();
            stop_inner(app, &state);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_side_buttons() {
        assert_eq!(keycode("home"), Some(3));
        assert_eq!(keycode("back"), Some(4));
        assert_eq!(keycode("reboot"), None);
    }
}
