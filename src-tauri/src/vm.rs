//! Starts and stops the Android VM (QEMU) and builds its command line.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// Portrait phone, 720 x 1280.
    Phone,
    /// Landscape tablet, 1280 x 800.
    Tablet,
}

impl Profile {
    pub fn size(self) -> (u32, u32) {
        match self {
            Profile::Phone => (720, 1280),
            Profile::Tablet => (1280, 800),
        }
    }
    pub fn dpi(self) -> u32 {
        match self {
            Profile::Phone => 320,
            Profile::Tablet => 213,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accel {
    /// Windows Hypervisor Platform when available, else software.
    Auto,
    /// Windows Hypervisor Platform only.
    Whpx,
    /// Linux KVM (development on Linux).
    Kvm,
    /// Software emulation: works everywhere, much slower.
    Tcg,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub profile: Profile,
    pub memory_mb: u32,
    pub cpus: u32,
    pub accel: Accel,
}

impl Default for Settings {
    fn default() -> Self {
        Self { profile: Profile::Phone, memory_mb: 3072, cpus: default_cpus(), accel: Accel::Auto }
    }
}

fn default_cpus() -> u32 {
    std::thread::available_parallelism().map(|n| (n.get() as u32 / 2).clamp(2, 4)).unwrap_or(2)
}

impl Settings {
    /// Keeps values in a range QEMU and the host can take.
    pub fn sanitized(&self) -> Settings {
        let host_cpus = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(2);
        Settings { profile: self.profile, memory_mb: self.memory_mb.clamp(1536, 8192), cpus: self.cpus.clamp(1, host_cpus.max(1).min(8)), accel: self.accel }
    }
}

/// Files the VM boots from.
#[derive(Debug, Clone)]
pub struct Images {
    pub qemu: PathBuf,
    /// QEMU's firmware folder (bios-256k.bin, vgabios, keymaps).
    pub firmware: Option<PathBuf>,
    pub kernel: PathBuf,
    pub initrd: PathBuf,
    pub iso: PathBuf,
    pub userdata: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ports {
    pub vnc_display: u16,
    pub websocket: u16,
    pub qmp: u16,
    pub adb: u16,
}

impl Ports {
    /// Picks free ports on 127.0.0.1.
    pub fn pick() -> std::io::Result<Ports> {
        let free = || -> std::io::Result<u16> { Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port()) };
        // VNC wants a display number: port 5900 + n.
        let mut vnc_display = None;
        for n in 40..100u16 {
            if TcpListener::bind(("127.0.0.1", 5900 + n)).is_ok() {
                vnc_display = Some(n);
                break;
            }
        }
        let vnc_display = vnc_display.ok_or_else(|| std::io::Error::other("no free VNC port between 5940 and 5999"))?;
        Ok(Ports { vnc_display, websocket: free()?, qmp: free()?, adb: free()? })
    }
}

/// The kernel command line for Android-x86.
pub fn kernel_cmdline(s: &Settings) -> String {
    let (w, h) = s.profile.size();
    // LAE=1 turns on ADB over TCP (scripts/5-lae in our initrd).
    // HWACCEL=0: software rendering; there is no 3D GPU in the VM.
    // VIRT_WIFI=0: keep the network card as Ethernet (DHCP from QEMU), so
    // apps get internet and the ADB forward reaches Android without Wi-Fi setup.
    format!("root=/dev/ram0 quiet SRC= DATA=vda LAE=1 HWACCEL=0 VIRT_WIFI=0 SETUPWIZARD=0 DPI={} video={w}x{h} androidboot.selinux=permissive console=ttyS0", s.profile.dpi())
}

/// QEMU arguments for one accelerator. Pure, so it is easy to test.
pub fn qemu_args(s: &Settings, img: &Images, ports: &Ports, accel: Accel) -> Vec<String> {
    let (w, h) = s.profile.size();
    let mut a: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    push(&["-name", "Light Android Emulator"]);
    if let Some(fw) = &img.firmware {
        push(&["-L", &fw.to_string_lossy()]);
    }
    match accel {
        Accel::Whpx | Accel::Auto => push(&["-accel", "whpx,kernel-irqchip=off", "-cpu", "qemu64,+ssse3,+sse4.1,+sse4.2,+popcnt,+cx16"]),
        Accel::Kvm => push(&["-accel", "kvm", "-cpu", "host"]),
        Accel::Tcg => push(&["-accel", "tcg,thread=multi", "-cpu", "max"]),
    }
    let smp = s.cpus.to_string();
    let mem = s.memory_mb.to_string();
    let append = kernel_cmdline(s);
    let data = format!("file={},if=virtio,format=qcow2,cache=writeback", qemu_path(&img.userdata));
    let iso = format!("file={},media=cdrom,readonly=on", qemu_path(&img.iso));
    // virtio-vga, not the standard VGA: Android-x86's kernel crashes in the
    // bochs DRM driver a minute or two after boot.
    let vga = format!("virtio-vga,xres={w},yres={h}");
    let net = format!("user,id=net0,hostfwd=tcp:127.0.0.1:{}-:5555", ports.adb);
    let vnc = format!("127.0.0.1:{},websocket=127.0.0.1:{}", ports.vnc_display, ports.websocket);
    let qmp = format!("tcp:127.0.0.1:{},server=on,wait=off", ports.qmp);
    push(&["-smp", &smp, "-m", &mem]);
    push(&["-kernel", &img.kernel.to_string_lossy(), "-initrd", &img.initrd.to_string_lossy(), "-append", &append]);
    push(&["-drive", &data, "-drive", &iso]);
    push(&["-device", &vga]);
    push(&["-device", "qemu-xhci", "-device", "usb-tablet"]);
    // romfile= : no network boot ROM needed (and none is bundled).
    push(&["-netdev", &net, "-device", "virtio-net-pci,netdev=net0,romfile="]);
    // Android suspends to RAM once the screen goes dark, and resuming from
    // S3 in a VM restarts it from the BIOS. Without S3/S4 it stays awake.
    push(&["-global", "PIIX4_PM.disable_s3=1", "-global", "PIIX4_PM.disable_s4=1"]);
    push(&["-vnc", &vnc, "-qmp", &qmp, "-display", "none", "-serial", "null", "-monitor", "none"]);
    a
}

/// QEMU splits -drive options on commas; a comma in a path is written twice.
pub fn qemu_path(p: &Path) -> String {
    p.to_string_lossy().replace(',', ",,")
}

/// Whether QEMU's output says the hardware accelerator could not start.
pub fn accel_failed(log: &str) -> bool {
    let l = log.to_ascii_lowercase();
    l.contains("whpx") && (l.contains("no accelerator") || l.contains("failed") || l.contains("not supported") || l.contains("unavailable") || l.contains("error"))
        || l.contains("invalid accelerator")
        || l.contains("no accelerator found")
}

pub struct Vm {
    child: Child,
    pub ports: Ports,
    pub accel: Accel,
    pub log: Arc<Mutex<String>>,
    pub started: Instant,
    pub size: (u32, u32),
    /// Why the hardware accelerator was skipped, when QEMU fell back to software.
    pub fallback: Option<String>,
}

/// The useful line of a QEMU error, without the program path in front.
pub fn short_error(log: &str) -> String {
    let line = log
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .find(|l| l.to_ascii_lowercase().contains("whpx") || l.to_ascii_lowercase().contains("accel"))
        .or_else(|| log.lines().map(str::trim).filter(|l| !l.is_empty()).next_back())
        .unwrap_or("");
    let line = match line.find(".exe: ") {
        Some(i) => &line[i + 6..],
        None => line.strip_prefix("qemu-system-x86_64: ").unwrap_or(line),
    };
    line.chars().take(200).collect()
}

fn spawn(img: &Images, args: &[String], log: Arc<Mutex<String>>) -> std::io::Result<Child> {
    let mut cmd = Command::new(&img.qemu);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = img.qemu.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let log = log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                let mut l = log.lock();
                if l.len() < 64 * 1024 {
                    l.push_str(&line);
                    l.push('\n');
                }
            }
        });
    }
    Ok(child)
}

impl Vm {
    /// Starts QEMU. With `Accel::Auto` it tries WHPX first and falls back to
    /// software emulation when WHPX is off on this PC.
    pub fn start(s: &Settings, img: &Images) -> Result<Vm, String> {
        let s = s.sanitized();
        let order: Vec<Accel> = match s.accel {
            Accel::Auto if cfg!(windows) => vec![Accel::Whpx, Accel::Tcg],
            Accel::Auto if Path::new("/dev/kvm").exists() => vec![Accel::Kvm, Accel::Tcg],
            Accel::Auto => vec![Accel::Tcg],
            a => vec![a],
        };
        let mut last_error = String::new();
        let mut fallback = None;
        for accel in order {
            let ports = Ports::pick().map_err(|e| e.to_string())?;
            let log = Arc::new(Mutex::new(String::new()));
            let args = qemu_args(&s, img, &ports, accel);
            log::info!("qemu {:?}", args);
            let mut child = spawn(img, &args, log.clone()).map_err(|e| format!("Couldn't start QEMU: {e}"))?;
            // Wait for the control port, or for QEMU to quit with an error.
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut up = false;
            while Instant::now() < deadline {
                if let Ok(Some(status)) = child.try_wait() {
                    last_error = format!("QEMU stopped ({status}): {}", log.lock().trim());
                    break;
                }
                if TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], ports.qmp)), Duration::from_millis(200)).is_ok() {
                    up = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            if up {
                return Ok(Vm { child, ports, accel, log, started: Instant::now(), size: s.profile.size(), fallback });
            }
            let _ = child.kill();
            let _ = child.wait();
            if last_error.is_empty() {
                last_error = format!("QEMU didn't open its control port: {}", log.lock().trim());
            }
            log::warn!("{accel:?} failed: {last_error}");
            if accel != Accel::Tcg {
                fallback = Some(short_error(&log.lock()));
            }
        }
        Err(last_error)
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn adb_addr(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.ports.adb))
    }

    /// Sends QMP commands, one reply each.
    pub fn qmp(&self, commands: &[serde_json::Value]) -> Result<Vec<serde_json::Value>, String> {
        let s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], self.ports.qmp)), Duration::from_secs(3)).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let mut w = s.try_clone().map_err(|e| e.to_string())?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).map_err(|e| e.to_string())?; // greeting
        let mut out = Vec::new();
        let all = std::iter::once(serde_json::json!({"execute": "qmp_capabilities"})).chain(commands.iter().cloned());
        for (i, c) in all.enumerate() {
            writeln!(w, "{c}").map_err(|e| e.to_string())?;
            loop {
                line.clear();
                if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                    // QEMU closes the socket on "quit".
                    return Ok(out);
                }
                let v: serde_json::Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
                if v.get("event").is_some() {
                    continue;
                }
                if i > 0 {
                    out.push(v);
                }
                break;
            }
        }
        Ok(out)
    }

    /// Asks Android to shut down (power button), then makes sure QEMU ends.
    pub fn stop(mut self, graceful: Duration) {
        if self.is_running() {
            let _ = self.qmp(&[serde_json::json!({"execute": "system_powerdown"})]);
            let deadline = Instant::now() + graceful;
            while Instant::now() < deadline && self.is_running() {
                std::thread::sleep(Duration::from_millis(200));
            }
            if self.is_running() {
                let _ = self.qmp(&[serde_json::json!({"execute": "quit"})]);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn reset(&self) -> Result<(), String> {
        self.qmp(&[serde_json::json!({"execute": "system_reset"})]).map(|_| ())
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        // Never leave a QEMU behind when the app ends.
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn images() -> Images {
        Images {
            qemu: "C:/LAE/qemu/qemu-system-x86_64.exe".into(),
            firmware: Some("C:/LAE/qemu/share/qemu".into()),
            kernel: "C:/LAE/android/kernel".into(),
            initrd: "C:/LAE/android/initrd.img".into(),
            iso: "C:/LAE/android/android.iso".into(),
            userdata: "C:/Users/a,b/data/userdata.qcow2".into(),
        }
    }

    #[test]
    fn builds_whpx_args() {
        let ports = Ports { vnc_display: 41, websocket: 6001, qmp: 6002, adb: 6003 };
        let a = qemu_args(&Settings::default(), &images(), &ports, Accel::Whpx);
        let joined = a.join(" ");
        assert!(joined.contains("-accel whpx,kernel-irqchip=off"));
        assert!(joined.contains("-vnc 127.0.0.1:41,websocket=127.0.0.1:6001"));
        assert!(joined.contains("hostfwd=tcp:127.0.0.1:6003-:5555"));
        assert!(joined.contains("-qmp tcp:127.0.0.1:6002,server=on,wait=off"));
        assert!(joined.contains("virtio-vga,xres=720,yres=1280"));
        assert!(joined.contains("a,,b"), "commas in paths are doubled");
        let append = &a[a.iter().position(|x| x == "-append").unwrap() + 1];
        assert!(append.contains("DATA=vda") && append.contains("DPI=320"));
    }

    #[test]
    fn tablet_is_landscape() {
        let s = Settings { profile: Profile::Tablet, ..Settings::default() };
        let ports = Ports { vnc_display: 41, websocket: 1, qmp: 2, adb: 3 };
        let a = qemu_args(&s, &images(), &ports, Accel::Tcg).join(" ");
        assert!(a.contains("xres=1280,yres=800"));
        assert!(a.contains("-accel tcg"));
    }

    #[test]
    fn clamps_settings() {
        let s = Settings { memory_mb: 100, cpus: 99, ..Settings::default() }.sanitized();
        assert_eq!(s.memory_mb, 1536);
        assert!(s.cpus <= 8 && s.cpus >= 1);
    }

    #[test]
    fn shortens_qemu_errors() {
        assert_eq!(
            short_error("C:\\x\\qemu-system-x86_64.exe: WHPX: No accelerator found, hr=80070057\n"),
            "WHPX: No accelerator found, hr=80070057"
        );
        assert_eq!(short_error("qemu-system-x86_64: -accel whpx: failed\nother"), "-accel whpx: failed");
    }

    #[test]
    fn spots_whpx_failures() {
        assert!(accel_failed("qemu-system-x86_64.exe: WHPX: No accelerator found, hr=00000000"));
        assert!(accel_failed("qemu: -accel whpx: failed to initialize whpx: No space left"));
        assert!(!accel_failed("VNC server running on 127.0.0.1:5941"));
    }

    #[test]
    fn picks_ports() {
        let p = Ports::pick().unwrap();
        assert!(p.vnc_display >= 40 && p.vnc_display < 100);
        assert_ne!(p.websocket, p.qmp);
    }
}
