//! A small ADB client that talks straight to `adbd` over TCP, so the app
//! needs no `adb.exe`. The VM's adbd listens on port 5555 and QEMU forwards
//! it to a port on the host's 127.0.0.1.
//!
//! Protocol: https://android.googlesource.com/platform/packages/modules/adb/+/HEAD/protocol.txt

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub const A_CNXN: u32 = 0x4e584e43;
pub const A_AUTH: u32 = 0x48545541;
pub const A_OPEN: u32 = 0x4e45504f;
pub const A_OKAY: u32 = 0x59414b4f;
pub const A_CLSE: u32 = 0x45534c43;
pub const A_WRTE: u32 = 0x45545257;
pub const A_VERSION: u32 = 0x0100_0001;
const MAX_PAYLOAD: u32 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub command: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub data: Vec<u8>,
}

impl Message {
    pub fn new(command: u32, arg0: u32, arg1: u32, data: Vec<u8>) -> Self {
        Self { command, arg0, arg1, data }
    }

    pub fn encode(&self) -> Vec<u8> {
        let checksum: u32 = self.data.iter().map(|&b| b as u32).fold(0u32, |a, b| a.wrapping_add(b));
        let mut v = Vec::with_capacity(24 + self.data.len());
        for w in [self.command, self.arg0, self.arg1, self.data.len() as u32, checksum, self.command ^ 0xffff_ffff] {
            v.extend_from_slice(&w.to_le_bytes());
        }
        v.extend_from_slice(&self.data);
        v
    }

    pub fn read_from(r: &mut impl Read) -> io::Result<Message> {
        let mut h = [0u8; 24];
        r.read_exact(&mut h)?;
        let w = |i: usize| u32::from_le_bytes(h[i * 4..i * 4 + 4].try_into().unwrap());
        let (command, arg0, arg1, len, magic) = (w(0), w(1), w(2), w(3), w(5));
        if magic != command ^ 0xffff_ffff {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad ADB message header"));
        }
        if len > 16 * 1024 * 1024 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "ADB message too large"));
        }
        let mut data = vec![0u8; len as usize];
        r.read_exact(&mut data)?;
        Ok(Message { command, arg0, arg1, data })
    }
}

pub struct Adb {
    stream: TcpStream,
    max_payload: usize,
    next_id: u32,
}

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

impl Adb {
    /// Connects and does the CNXN handshake. Fails when the device asks for
    /// key authentication (the VM's image is set up without it).
    pub fn connect(addr: SocketAddr, timeout: Duration) -> io::Result<Adb> {
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        stream.set_nodelay(true)?;
        let mut adb = Adb { stream, max_payload: 4096, next_id: 1 };
        adb.send(&Message::new(A_CNXN, A_VERSION, MAX_PAYLOAD, b"host::\0".to_vec()))?;
        loop {
            let m = Message::read_from(&mut adb.stream)?;
            match m.command {
                A_CNXN => {
                    adb.max_payload = (m.arg1 as usize).clamp(4096, MAX_PAYLOAD as usize);
                    return Ok(adb);
                }
                A_AUTH => return Err(err("the device asked for ADB key authentication")),
                _ => continue,
            }
        }
    }

    /// Sets how long a read or write may wait. Installs and package commands
    /// can take minutes when Android runs without hardware speed-up.
    pub fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.stream.set_read_timeout(Some(timeout))?;
        self.stream.set_write_timeout(Some(timeout))
    }

    fn send(&mut self, m: &Message) -> io::Result<()> {
        self.stream.write_all(&m.encode())
    }

    fn open(&mut self, service: &str) -> io::Result<(u32, u32)> {
        let local = self.next_id;
        self.next_id += 1;
        let mut name = service.as_bytes().to_vec();
        name.push(0);
        self.send(&Message::new(A_OPEN, local, 0, name))?;
        loop {
            let m = Message::read_from(&mut self.stream)?;
            match m.command {
                A_OKAY if m.arg1 == local => return Ok((local, m.arg0)),
                A_CLSE if m.arg1 == local || m.arg1 == 0 => return Err(err(format!("the device refused '{service}'"))),
                _ => continue,
            }
        }
    }

    /// Reads a stream until the device closes it, acknowledging each write.
    fn read_to_end(&mut self, local: u32, remote: u32) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let m = Message::read_from(&mut self.stream)?;
            if m.arg1 != local {
                continue;
            }
            match m.command {
                A_WRTE => {
                    out.extend_from_slice(&m.data);
                    self.send(&Message::new(A_OKAY, local, remote, vec![]))?;
                }
                A_CLSE => {
                    self.send(&Message::new(A_CLSE, local, remote, vec![]))?;
                    return Ok(out);
                }
                _ => {}
            }
        }
    }

    /// Runs a command and returns what it printed.
    pub fn shell(&mut self, cmd: &str) -> io::Result<String> {
        let (local, remote) = self.open(&format!("shell:{cmd}"))?;
        let out = self.read_to_end(local, remote)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Sends bytes on an open stream, one WRTE at a time, each waiting for
    /// the device's OKAY.
    fn write_stream(&mut self, local: u32, remote: u32, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            let n = data.len().min(self.max_payload);
            self.send(&Message::new(A_WRTE, local, remote, data[..n].to_vec()))?;
            data = &data[n..];
            loop {
                let m = Message::read_from(&mut self.stream)?;
                if m.arg1 != local {
                    continue;
                }
                match m.command {
                    A_OKAY => break,
                    A_CLSE => return Err(err("the device closed the transfer")),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Copies `size` bytes from `input` to `path` on the device (the sync
    /// protocol `adb push` uses). `progress(sent, size)` follows the upload.
    pub fn push(&mut self, input: &mut impl Read, size: u64, path: &str, mut progress: impl FnMut(u64, u64)) -> io::Result<()> {
        let (local, remote) = self.open("sync:")?;
        let spec = format!("{path},{}", 0o100644);
        let mut head = b"SEND".to_vec();
        head.extend_from_slice(&(spec.len() as u32).to_le_bytes());
        head.extend_from_slice(spec.as_bytes());
        self.write_stream(local, remote, &head)?;
        let mut sent = 0u64;
        let mut chunk = vec![0u8; 64 * 1024];
        while sent < size {
            let n = ((size - sent) as usize).min(chunk.len());
            input.read_exact(&mut chunk[..n])?;
            let mut block = Vec::with_capacity(n + 8);
            block.extend_from_slice(b"DATA");
            block.extend_from_slice(&(n as u32).to_le_bytes());
            block.extend_from_slice(&chunk[..n]);
            self.write_stream(local, remote, &block)?;
            sent += n as u64;
            progress(sent, size);
        }
        let mtime = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        let mut done = b"DONE".to_vec();
        done.extend_from_slice(&mtime.to_le_bytes());
        self.write_stream(local, remote, &done)?;
        // The device answers OKAY, or FAIL with a reason.
        let mut reply = Vec::new();
        while reply.len() < 8 {
            let m = Message::read_from(&mut self.stream)?;
            if m.arg1 != local {
                continue;
            }
            match m.command {
                A_WRTE => {
                    reply.extend_from_slice(&m.data);
                    self.send(&Message::new(A_OKAY, local, remote, vec![]))?;
                }
                A_CLSE => break,
                _ => {}
            }
        }
        let _ = self.write_stream(local, remote, b"QUIT\0\0\0\0");
        let _ = self.send(&Message::new(A_CLSE, local, remote, vec![]));
        if reply.starts_with(b"OKAY") {
            Ok(())
        } else {
            let msg = String::from_utf8_lossy(reply.get(8..).unwrap_or(&[])).into_owned();
            Err(err(format!("copying the APK failed: {msg}")))
        }
    }

    /// Installs an APK: copies it to the device, then runs `pm install`.
    /// (The streamed `cmd package install` fails on this Android 9 image.)
    pub fn install(&mut self, input: &mut impl Read, size: u64, progress: impl FnMut(u64, u64)) -> io::Result<()> {
        self.set_timeout(Duration::from_secs(600))?;
        const TMP: &str = "/data/local/tmp/lae-install.apk";
        self.push(input, size, TMP, progress)?;
        let out = self.shell(&format!("pm install -r -t {TMP}; rm -f {TMP}"));
        install_result(&out?)
    }
}

/// Turns `cmd package install` output into a result.
pub fn install_result(out: &str) -> io::Result<()> {
    if out.lines().any(|l| l.trim() == "Success") {
        return Ok(());
    }
    let reason = out.lines().map(str::trim).find(|l| l.starts_with("Failure") || l.contains("INSTALL_")).unwrap_or(out.trim());
    Err(err(friendly_install_error(reason)))
}

/// Plain words for the failures people hit most.
pub fn friendly_install_error(reason: &str) -> String {
    if reason.contains("INSTALL_FAILED_NO_MATCHING_ABIS") {
        "This app is built only for ARM phones, and this emulator runs x86 Android. Look for an x86 or universal APK of it.".into()
    } else if reason.contains("INSTALL_FAILED_OLDER_SDK") {
        "This app needs a newer Android than the emulator's Android 9.".into()
    } else if reason.contains("INSTALL_FAILED_INSUFFICIENT_STORAGE") {
        "The emulator's storage is full.".into()
    } else if reason.contains("INSTALL_PARSE_FAILED") || reason.contains("INSTALL_FAILED_INVALID_APK") {
        "This file isn't a valid APK.".into()
    } else if reason.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
        "A different version of this app is already installed with another signature. Uninstall it first.".into()
    } else if reason.is_empty() {
        "Android gave no reason.".into()
    } else {
        reason.to_string()
    }
}

/// Parses `pm list packages` output.
pub fn parse_packages(out: &str) -> Vec<String> {
    let mut v: Vec<String> = out.lines().filter_map(|l| l.trim().strip_prefix("package:")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    v.sort();
    v
}

/// True for package names Android accepts, so they are safe in a shell line.
pub fn valid_package(name: &str) -> bool {
    !name.is_empty() && name.len() < 256 && name.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_round_trip() {
        let m = Message::new(A_OPEN, 1, 0, b"shell:ls\0".to_vec());
        let bytes = m.encode();
        assert_eq!(bytes.len(), 24 + 9);
        assert_eq!(&bytes[0..4], b"OPEN");
        let back = Message::read_from(&mut &bytes[..]).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn rejects_bad_magic() {
        let mut bytes = Message::new(A_OKAY, 1, 2, vec![]).encode();
        bytes[20] ^= 1;
        assert!(Message::read_from(&mut &bytes[..]).is_err());
    }

    #[test]
    fn reads_install_output() {
        assert!(install_result("Success\n").is_ok());
        let e = install_result("Failure [INSTALL_FAILED_NO_MATCHING_ABIS: Failed to extract native libraries, res=-113]\n").unwrap_err();
        assert!(e.to_string().contains("ARM"));
        assert!(install_result("Failure [INSTALL_FAILED_FOO]").unwrap_err().to_string().contains("INSTALL_FAILED_FOO"));
    }

    #[test]
    fn lists_packages() {
        assert_eq!(parse_packages("package:org.b\npackage:com.a\n\n"), vec!["com.a", "org.b"]);
    }

    #[test]
    fn checks_package_names() {
        assert!(valid_package("com.example.app_2"));
        assert!(!valid_package("com.example;reboot"));
        assert!(!valid_package("com..x"));
        assert!(!valid_package(""));
    }
}
