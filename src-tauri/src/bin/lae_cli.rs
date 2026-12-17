//! Development helper, no UI: boots the VM from a runtime folder, waits for
//! Android, and optionally installs an APK.
//!
//!   LAE_RUNTIME=/path/to/runtime lae-cli [--tcg] [--apk app.apk] [--keep]
//!   LAE_PAYLOAD_EXE=LightAndroidEmulator.exe lae-cli ...   (unpacks the .exe's payload first)
//!   LAE_RUNTIME=... lae-cli --tcg --smoke   (only checks that QEMU starts and keeps running)

use lae_lib::{adb, payload, runtime, vm};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = match runtime::locate().expect("set LAE_RUNTIME or LAE_PAYLOAD_EXE") {
        runtime::Source::Folder(d) => d,
        runtime::Source::Payload(p, d) => {
            if !payload::is_complete(&d, &p.id) {
                let t = Instant::now();
                payload::extract(&p, &d, |done, total| eprint!("\runpacking {} / {} MB", done >> 20, total >> 20)).expect("unpack");
                eprintln!("\nunpacked in {} s", t.elapsed().as_secs());
            }
            d
        }
    };
    let mut settings = vm::Settings::default();
    if args.iter().any(|a| a == "--tcg") {
        settings.accel = vm::Accel::Tcg;
    }
    if let Some(n) = args.iter().position(|a| a == "--cores").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()) {
        settings.cpus = n;
    }
    let apk = args.iter().position(|a| a == "--apk").and_then(|i| args.get(i + 1)).cloned();
    let images = runtime::images(std::path::Path::new(&dir)).expect("runtime");
    let t = Instant::now();
    let vm = vm::Vm::start(&settings, &images).expect("start");
    println!("QEMU up with {:?}, VNC websocket on 127.0.0.1:{}, ADB on {}", vm.accel, vm.ports.websocket, vm.adb_addr());
    println!("hardware speed-up check: {:?}", lae_lib::hw::status());
    if args.iter().any(|a| a == "--smoke") {
        // QEMU opens its control port before it builds the devices, so a
        // missing ROM file still ends it a moment later: give it time.
        let mut vm = vm;
        std::thread::sleep(Duration::from_secs(15));
        if !vm.is_running() {
            eprintln!("QEMU stopped: {}", vm.log.lock().trim());
            std::process::exit(1);
        }
        let status = vm.qmp(&[serde_json::json!({"execute": "query-status"})]).expect("QMP");
        println!("QEMU still running after 15 s: {status:?}");
        vm.stop(Duration::from_secs(2));
        return;
    }
    let mut adb = loop {
        if let Ok(mut a) = adb::Adb::connect(vm.adb_addr(), Duration::from_secs(3)) {
            let _ = a.set_timeout(Duration::from_secs(60));
            if a.shell("getprop sys.boot_completed").map(|o| o.trim() == "1").unwrap_or(false) {
                break a;
            }
        }
        if t.elapsed() > Duration::from_secs(1800) {
            panic!("Android didn't finish booting in 30 minutes: {}", vm.log.lock());
        }
        std::thread::sleep(Duration::from_secs(3));
    };
    println!("Android booted in {} s: {}", t.elapsed().as_secs(), adb.shell("getprop ro.build.version.release").unwrap().trim());
    if let Some(apk) = apk {
        let mut f = std::fs::File::open(&apk).expect("apk");
        let size = f.metadata().unwrap().len();
        match adb.install(&mut f, size, |_, _| {}) {
            Ok(()) => println!("Installed {apk}"),
            Err(e) => println!("Install failed: {e}"),
        }
        println!("Third-party packages: {:?}", adb::parse_packages(&adb.shell("pm list packages -3").unwrap()));
    }
    if args.iter().any(|a| a == "--keep") {
        println!("Press Enter to stop");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    vm.stop(Duration::from_secs(10));
}
