//! Light Android Emulator starter.
//!
//! The release is one .exe: this small program, the app itself (embedded at
//! build time) and the Android engine and image (appended after the program
//! as a payload). The app needs WebView2Loader.dll beside it, so it cannot run
//! straight out of the .exe. This starter unpacks the app (a few MB, once per
//! version) to %LOCALAPPDATA%\LightAndroidEmulator\app\<id>, then starts it and
//! tells it where the big payload is. The app unpacks that itself, with a
//! progress screen. The portable build does the same in a `data` folder
//! next to the .exe.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

static BUNDLE: &[u8] = include_bytes!(env!("LAE_APP_BUNDLE_PATH"));
const APP_EXE: &str = if cfg!(windows) { "LightAndroidEmulator.exe" } else { "light-android-emulator" };

/// The portable build has a `portable.txt` file next to the .exe. It then
/// keeps everything (app, Android, its data) in a `data` folder beside it.
fn portable_dir(me: &Path) -> Option<PathBuf> {
    let dir = me.parent()?;
    dir.join("portable.txt").is_file().then(|| dir.join("data"))
}

fn base_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("LAE_HOME") {
        return PathBuf::from(p);
    }
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(p).join("LightAndroidEmulator");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/share/light-android-emulator")
}

/// FNV-1a over the embedded bundle: a new build gets its own folder.
fn bundle_id() -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in BUNDLE {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{}-{:016x}", env!("CARGO_PKG_VERSION"), h)
}

fn unpack(dest: &Path) -> std::io::Result<()> {
    let partial = dest.with_extension("partial");
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial)?;
    let dec = ruzstd::decoding::StreamingDecoder::new(Cursor::new(BUNDLE))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let mut ar = tar::Archive::new(dec);
    for entry in ar.entries()? {
        let mut entry = entry?;
        entry.unpack_in(&partial)?;
    }
    let _ = std::fs::remove_dir_all(dest);
    std::fs::rename(&partial, dest)?;
    Ok(())
}

fn remove_old(apps: &Path, keep: &str) {
    if let Ok(list) = std::fs::read_dir(apps) {
        for e in list.flatten() {
            if e.file_name().to_string_lossy() != keep {
                // An older version may still be open; leave it if it is locked.
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

fn fail(msg: &str) -> ! {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect::<Vec<u16>>();
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
        }
        let text = wide(msg);
        let title = wide("Light Android Emulator");
        unsafe { MessageBoxW(core::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10) };
    }
    eprintln!("{msg}");
    std::process::exit(1)
}

fn main() {
    let me = std::env::current_exe().unwrap_or_else(|e| fail(&format!("Can't find this program's own file: {e}")));
    let base = portable_dir(&me).unwrap_or_else(base_dir);
    let apps = base.join("app");
    let id = bundle_id();
    let dir = apps.join(&id);
    if !dir.join(".complete").exists() {
        if let Err(e) = std::fs::create_dir_all(&apps).and_then(|_| unpack(&dir)).and_then(|_| std::fs::write(dir.join(".complete"), b"")) {
            fail(&format!("Couldn't unpack the app into {}.\n\n{e}", apps.display()));
        }
        remove_old(&apps, &id);
    }
    let mut cmd = Command::new(dir.join(APP_EXE));
    cmd.env("LAE_PAYLOAD_EXE", &me).env("LAE_HOME", &base).args(std::env::args_os().skip(1)).current_dir(&dir);
    if let Err(e) = cmd.spawn() {
        fail(&format!("Couldn't start the app.\n\n{e}"));
    }
}
