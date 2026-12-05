//! Writing a file so a crash, power loss or failure never leaves it half written or zeroed, as src/core/safewrite.js:
//! the data goes to a temp file of its own, is flushed to disk, then is renamed over the target; a failure removes
//! the temp. The temp is named `<file>.<pid>.<n>.tmp`, the pattern the JS app's stale-temp cleanup removes.
//! shortcut: no stale-temp cleanup here (it needs a process-alive check); port safewrite.js dropStale when the
//! Rust side writes without the JS app.
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static N: AtomicU64 = AtomicU64::new(0);

fn tmp_of(file: &Path) -> PathBuf {
    let n = N.fetch_add(1, Ordering::Relaxed) + 1;
    let mut s = file.as_os_str().to_owned();
    s.push(format!(".{}.{n}.tmp", std::process::id()));
    PathBuf::from(s)
}

/// Windows refuses a rename for a moment while another write replaces the same file or a scanner holds it
fn busy(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) // ERROR_SHARING_VIOLATION
}

fn rename_retry(a: &Path, b: &Path) -> io::Result<()> {
    for i in 0.. {
        match fs::rename(a, b) {
            Err(e) if busy(&e) && i < 8 => std::thread::sleep(Duration::from_millis(15 * (i + 1))),
            r => return r,
        }
    }
    unreachable!()
}

/// Writes `data` to `file` atomically: temp file, fsync, rename.
pub fn write_atomic(file: &Path, data: &[u8]) -> io::Result<()> {
    write_atomic_with(file, |f| f.write_all(data))
}

/// The same, with the bytes streamed by `fill` (a large file never sits whole in memory).
pub fn write_atomic_with(file: &Path, fill: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    let tmp = tmp_of(file);
    let r = (|| {
        let mut f = fs::File::create(&tmp)?;
        fill(&mut f)?;
        f.sync_all()?;
        drop(f);
        rename_retry(&tmp, file)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp); // the first error is the one to report
    }
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_and_replaces_without_leaving_temps() {
        let dir = std::env::temp_dir().join(format!("sori-core-safewrite-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.vproj");
        super::write_atomic(&f, b"one").unwrap();
        super::write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temp left");
        assert!(super::write_atomic(&dir.join("no/such/dir.vproj"), b"x").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
