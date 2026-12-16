//! Where the runtime (QEMU + Android) and the user's data live on disk.
//!
//! - `<base>/runtime/<payload id>/` : unpacked from the exe, read-only use
//! - `<base>/data/userdata.qcow2`   : Android's /data, kept across versions
//! - `<base>/settings.json`         : the app's settings
//!
//! `<base>` is `%LOCALAPPDATA%\LightAndroidEmulator` on Windows.
//! Set `LAE_RUNTIME` to an unpacked runtime folder to skip the payload
//! (development builds on Linux use this).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::payload::{self, Payload};
use crate::vm::Images;

pub fn base_dir() -> PathBuf {
    if let Ok(p) = std::env::var("LAE_HOME") {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    {
        if let Ok(p) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(p).join("LightAndroidEmulator");
        }
    }
    let home = std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".local/share"));
    home.join("light-android-emulator")
}

pub fn settings_file() -> PathBuf {
    base_dir().join("settings.json")
}

pub fn userdata_file() -> PathBuf {
    base_dir().join("data").join("userdata.qcow2")
}

pub enum Source {
    /// A folder that already holds the runtime.
    Folder(PathBuf),
    /// The payload inside this exe, and the folder it unpacks to.
    Payload(Payload, PathBuf),
}

/// Finds the runtime this app should use.
pub fn locate() -> Result<Source, String> {
    if let Ok(dir) = std::env::var("LAE_RUNTIME") {
        return Ok(Source::Folder(PathBuf::from(dir)));
    }
    // Started by the one-file starter: the payload is at the end of its .exe.
    let exe = match std::env::var_os("LAE_PAYLOAD_EXE") {
        Some(p) => PathBuf::from(p),
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    match payload::find(&exe).map_err(|e| e.to_string())? {
        Some(p) => {
            let dir = base_dir().join("runtime").join(&p.id);
            Ok(Source::Payload(p, dir))
        }
        None => {
            // A runtime folder next to the exe (portable layout) also works.
            let beside = exe.parent().map(|d| d.join("runtime")).filter(|d| d.join("android").exists());
            beside.map(Source::Folder).ok_or_else(|| "This copy of the app has no Android runtime inside. Download the full .exe from the releases page.".to_string())
        }
    }
}

/// Removes runtimes of other versions, to free their disk space.
pub fn remove_old_runtimes(keep: &Path) {
    let Some(parent) = keep.parent() else { return };
    let Ok(entries) = fs::read_dir(parent) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p != keep && p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        }
    }
}

/// The files of an unpacked runtime, with the user's data disk in place.
pub fn images(runtime: &Path) -> Result<Images, String> {
    let android = runtime.join("android");
    let qemu_dir = runtime.join("qemu");
    let exe = if cfg!(windows) { "qemu-system-x86_64.exe" } else { "qemu-system-x86_64" };
    let (qemu, firmware) = if qemu_dir.join(exe).exists() {
        (qemu_dir.join(exe), Some(qemu_dir.join("share").join("qemu")).filter(|p| p.exists()))
    } else if cfg!(windows) {
        return Err(format!("QEMU is missing from {}", qemu_dir.display()));
    } else {
        // Development on Linux: the system's QEMU.
        (PathBuf::from(exe), None)
    };
    let need = |name: &str| -> Result<PathBuf, String> {
        let p = android.join(name);
        if p.exists() {
            Ok(p)
        } else {
            Err(format!("{} is missing from the runtime", p.display()))
        }
    };
    let userdata = ensure_userdata(&need("userdata.qcow2")?).map_err(|e| format!("Couldn't prepare Android's storage: {e}"))?;
    Ok(Images { qemu, firmware, kernel: need("kernel")?, initrd: need("initrd.img")?, iso: need("android.iso")?, userdata })
}

/// Copies the empty data disk on first start.
fn ensure_userdata(template: &Path) -> io::Result<PathBuf> {
    let dest = userdata_file();
    if !dest.exists() {
        fs::create_dir_all(dest.parent().unwrap())?;
        let tmp = dest.with_extension("tmp");
        fs::copy(template, &tmp)?;
        fs::rename(&tmp, &dest)?;
    }
    Ok(dest)
}

/// Wipes Android's storage: apps, accounts and files. The next start makes a fresh one.
pub fn wipe_userdata() -> io::Result<()> {
    let f = userdata_file();
    if f.exists() {
        fs::remove_file(f)?;
    }
    Ok(())
}
