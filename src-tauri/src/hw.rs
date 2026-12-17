//! Checks whether hardware speed-up can work on this PC, and if not, which
//! piece is missing. Task Manager's "Virtualization: Enabled" only means the
//! CPU feature is on in the BIOS. QEMU also needs the Windows Hypervisor
//! Platform feature installed and the Windows hypervisor running.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HwStatus {
    /// ready | firmware_off | feature_off | hypervisor_off | unsupported
    pub state: String,
    /// Virtualization switched on in the BIOS/UEFI, as Task Manager shows it.
    /// None when Windows can't tell (for example inside a VM).
    pub firmware: Option<bool>,
    /// Windows Hypervisor Platform is installed (WinHvPlatform.dll is there).
    pub feature: bool,
    /// The Windows hypervisor is running, so QEMU can use it.
    pub hypervisor: bool,
}

/// Picks the first missing piece. Pure, so it is easy to test.
pub fn classify(firmware: Option<bool>, feature: bool, hypervisor: bool) -> String {
    if hypervisor {
        "ready"
    } else if !feature {
        // Checked before the BIOS: when the hypervisor is off, Windows can't
        // always report the BIOS switch, and the feature is the usual cause.
        if firmware == Some(false) { "firmware_off" } else { "feature_off" }
    } else if firmware == Some(false) {
        "firmware_off"
    } else {
        "hypervisor_off"
    }
    .into()
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    const PF_VIRT_FIRMWARE_ENABLED: u32 = 21;
    const PF_SECOND_LEVEL_ADDRESS_TRANSLATION: u32 = 20;
    const WHV_CAPABILITY_CODE_HYPERVISOR_PRESENT: u32 = 0;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn IsProcessorFeaturePresent(feature: u32) -> i32;
    }

    type WHvGetCapability = unsafe extern "system" fn(code: u32, buffer: *mut c_void, size: u32, written: *mut u32) -> i32;

    pub fn firmware() -> Option<bool> {
        // With the Windows hypervisor running, Windows reports the BIOS flag
        // as off; second-level address translation then shows it is usable.
        let fw = unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) } != 0;
        let slat = unsafe { IsProcessorFeaturePresent(PF_SECOND_LEVEL_ADDRESS_TRANSLATION) } != 0;
        if fw { Some(true) } else if slat { None } else { Some(false) }
    }

    /// (feature installed, hypervisor present)
    pub fn whp() -> (bool, bool) {
        let name: Vec<u16> = "WinHvPlatform.dll\0".encode_utf16().collect();
        let module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return (false, false);
        }
        let f = unsafe { GetProcAddress(module, c"WHvGetCapability".as_ptr() as *const u8) };
        if f.is_null() {
            return (true, false);
        }
        let get: WHvGetCapability = unsafe { std::mem::transmute(f) };
        let mut present: i32 = 0;
        let mut written: u32 = 0;
        let hr = unsafe { get(WHV_CAPABILITY_CODE_HYPERVISOR_PRESENT, &mut present as *mut i32 as *mut c_void, 4, &mut written) };
        (true, hr >= 0 && present != 0)
    }
}

pub fn status() -> HwStatus {
    #[cfg(windows)]
    {
        let firmware = sys::firmware();
        let (feature, hypervisor) = sys::whp();
        HwStatus { state: classify(firmware, feature, hypervisor), firmware, feature, hypervisor }
    }
    #[cfg(not(windows))]
    {
        let kvm = std::path::Path::new("/dev/kvm").exists();
        HwStatus { state: if kvm { "ready" } else { "unsupported" }.into(), firmware: None, feature: kvm, hypervisor: kvm }
    }
}

#[cfg(test)]
mod tests {
    use super::classify;

    #[test]
    fn names_the_missing_piece() {
        assert_eq!(classify(Some(true), false, false), "feature_off");
        assert_eq!(classify(Some(true), true, false), "hypervisor_off");
        assert_eq!(classify(Some(false), true, false), "firmware_off");
        assert_eq!(classify(Some(false), false, false), "firmware_off");
        assert_eq!(classify(None, false, false), "feature_off");
        assert_eq!(classify(None, true, true), "ready");
    }
}
