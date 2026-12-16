//! The runtime (QEMU and the Android image) travels inside the app's own .exe.
//!
//! `tools/pack.py` appends a zstd-compressed tar archive to the end of the
//! built executable, followed by a fixed 40-byte footer:
//!
//! ```text
//! magic  "LAE-PAY1"   8 bytes
//! offset u64 LE       where the archive starts in the file
//! length u64 LE       archive size in bytes
//! id     16 ASCII     payload id (hex), names the folder it unpacks to
//! ```
//!
//! Windows ignores bytes after the last PE section, so the exe runs as usual.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"LAE-PAY1";
pub const FOOTER_LEN: u64 = 40;
/// Marker written last, once every file of a payload is on disk.
pub const COMPLETE_MARK: &str = ".complete";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload {
    pub file: PathBuf,
    pub offset: u64,
    pub length: u64,
    pub id: String,
}

/// Reads the footer of `file`, if it carries a payload.
pub fn find(file: &Path) -> io::Result<Option<Payload>> {
    let mut f = File::open(file)?;
    let size = f.metadata()?.len();
    if size < FOOTER_LEN {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(size - FOOTER_LEN))?;
    let mut footer = [0u8; FOOTER_LEN as usize];
    f.read_exact(&mut footer)?;
    parse_footer(&footer, size).map(|(offset, length, id)| Some(Payload { file: file.to_path_buf(), offset, length, id })).or(Ok(None))
}

/// Checks a footer against the size of the file it ends.
pub fn parse_footer(footer: &[u8], file_size: u64) -> Result<(u64, u64, String), &'static str> {
    if footer.len() != FOOTER_LEN as usize || &footer[0..8] != MAGIC {
        return Err("no payload footer");
    }
    let offset = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    let length = u64::from_le_bytes(footer[16..24].try_into().unwrap());
    let id = &footer[24..40];
    if !id.iter().all(|c| c.is_ascii_hexdigit()) {
        return Err("bad payload id");
    }
    match offset.checked_add(length).and_then(|end| end.checked_add(FOOTER_LEN)) {
        Some(end) if end == file_size => {}
        _ => return Err("payload size does not match the file"),
    }
    Ok((offset, length, String::from_utf8_lossy(id).into_owned()))
}

/// Builds the footer bytes (used by tests; `tools/pack.py` writes the same).
pub fn footer(offset: u64, length: u64, id: &str) -> Vec<u8> {
    assert!(id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit()));
    let mut v = Vec::with_capacity(FOOTER_LEN as usize);
    v.extend_from_slice(MAGIC);
    v.extend_from_slice(&offset.to_le_bytes());
    v.extend_from_slice(&length.to_le_bytes());
    v.extend_from_slice(id.as_bytes());
    v
}

/// Counts the compressed bytes read, for the progress bar.
struct Counting<R> {
    inner: R,
    read: u64,
    total: u64,
    last_report: u64,
    report: Box<dyn FnMut(u64, u64) + Send>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        if self.read - self.last_report >= 4 << 20 || (n == 0 && self.read != self.last_report) {
            self.last_report = self.read;
            (self.report)(self.read, self.total);
        }
        Ok(n)
    }
}

/// Unpacks the payload into `dest` (made fresh) and marks it complete.
/// `progress(done, total)` is called as compressed bytes are read.
pub fn extract(p: &Payload, dest: &Path, progress: impl FnMut(u64, u64) + Send + 'static) -> io::Result<()> {
    if dest.exists() {
        fs::remove_dir_all(dest)?;
    }
    let partial = dest.with_extension("partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;

    let mut f = File::open(&p.file)?;
    f.seek(SeekFrom::Start(p.offset))?;
    let reader = Counting { inner: BufReader::with_capacity(1 << 20, f.take(p.length)), read: 0, total: p.length, last_report: 0, report: Box::new(progress) };
    let decoder = ruzstd::decoding::StreamingDecoder::new(reader).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let mut archive = tar::Archive::new(BufReader::with_capacity(1 << 20, decoder));
    for entry in archive.entries()? {
        let mut entry = entry?;
        // unpack_in refuses paths that would leave `partial`.
        if !entry.unpack_in(&partial)? {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "payload holds a path outside its folder"));
        }
    }
    fs::write(partial.join(COMPLETE_MARK), &p.id)?;
    fs::rename(&partial, dest)?;
    Ok(())
}

/// True when `dir` holds a fully unpacked payload with this id.
pub fn is_complete(dir: &Path, id: &str) -> bool {
    fs::read_to_string(dir.join(COMPLETE_MARK)).map(|s| s == id).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn footer_round_trip() {
        let f = footer(100, 50, "0123456789abcdef");
        assert_eq!(parse_footer(&f, 190), Ok((100, 50, "0123456789abcdef".into())));
        assert!(parse_footer(&f, 191).is_err());
        let mut bad = f.clone();
        bad[0] = b'X';
        assert!(parse_footer(&bad, 190).is_err());
    }

    #[test]
    fn finds_nothing_in_a_plain_file() {
        let dir = std::env::temp_dir().join("lae-test-plain");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plain.bin");
        fs::write(&file, vec![7u8; 100]).unwrap();
        assert_eq!(find(&file).unwrap(), None);
    }

    /// Builds tar.zst with the `zstd` command when it is installed.
    #[test]
    fn extracts_an_appended_archive() {
        let dir = std::env::temp_dir().join("lae-test-extract");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/sub")).unwrap();
        fs::write(dir.join("src/a.txt"), b"hello").unwrap();
        fs::write(dir.join("src/sub/b.bin"), vec![1u8; 300_000]).unwrap();
        let mut tar_bytes = Vec::new();
        {
            let mut b = tar::Builder::new(&mut tar_bytes);
            b.append_dir_all(".", dir.join("src")).unwrap();
            b.finish().unwrap();
        }
        let tar_path = dir.join("p.tar");
        fs::write(&tar_path, &tar_bytes).unwrap();
        let ok = std::process::Command::new("zstd").args(["-q", "-f", "-3"]).arg(&tar_path).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            eprintln!("zstd not installed: skipping");
            return;
        }
        let zst = fs::read(dir.join("p.tar.zst")).unwrap();
        let exe = dir.join("app.exe");
        let mut f = File::create(&exe).unwrap();
        f.write_all(b"MZ fake program bytes").unwrap();
        let offset = 21u64;
        f.write_all(&zst).unwrap();
        f.write_all(&footer(offset, zst.len() as u64, "00000000000000aa")).unwrap();
        drop(f);

        let p = find(&exe).unwrap().expect("payload");
        assert_eq!(p.id, "00000000000000aa");
        let out = dir.join("out");
        extract(&p, &out, |_, _| {}).unwrap();
        assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(out.join("sub/b.bin")).unwrap().len(), 300_000);
        assert!(is_complete(&out, "00000000000000aa"));
        assert!(!is_complete(&out, "00000000000000bb"));
    }
}
