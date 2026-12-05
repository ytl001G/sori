//! The page's files (window.soriHost.disk), with src/core/disk.js nodeDisk's semantics: a missing file is null from
//! stat, `rm` ignores a missing path, errors carry Node's e.code names (as libuv maps Windows errors). Bytes travel
//! raw: reads answer with a tauri::ipc::Response, writes take the request body with the path in a header.
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;
use tauri::ipc::{InvokeBody, Request, Response};

#[derive(Serialize, Debug)]
pub struct DiskError {
    message: String,
    code: String,
}

// libuv's names for the Windows errors the app decides by (backup.tidy, safewrite, files.js)
fn code_of(e: &io::Error) -> &'static str {
    match e.raw_os_error() {
        Some(2 | 3 | 123 | 161) => "ENOENT",
        Some(5) => "EPERM",
        Some(32 | 33) => "EBUSY",
        Some(80 | 183) => "EEXIST",
        Some(145) => "ENOTEMPTY",
        Some(267) => "ENOTDIR",
        _ => match e.kind() {
            io::ErrorKind::NotFound => "ENOENT",
            io::ErrorKind::PermissionDenied => "EACCES",
            io::ErrorKind::AlreadyExists => "EEXIST",
            _ => "EIO",
        },
    }
}

fn fail<'a>(op: &'a str, p: &'a str) -> impl FnOnce(io::Error) -> DiskError + 'a {
    move |e| {
        let code = code_of(&e);
        DiskError {
            message: format!("{code}: {e}, {op} '{p}'"),
            code: code.into(),
        }
    }
}

fn bad(message: &str) -> DiskError {
    DiskError {
        message: message.into(),
        code: "EINVAL".into(),
    }
}

type Res<T> = Result<T, DiskError>;

#[tauri::command]
pub fn disk_read(path: String) -> Res<Response> {
    fs::read(&path)
        .map(Response::new)
        .map_err(fail("open", &path))
}

/// n bytes from `at` (fewer at the end of the file)
#[tauri::command]
pub fn disk_read_range(path: String, at: u64, n: usize) -> Res<Response> {
    let read = || -> io::Result<Vec<u8>> {
        let mut f = fs::File::open(&path)?;
        f.seek(SeekFrom::Start(at))?;
        let mut b = Vec::with_capacity(n);
        f.take(n as u64).read_to_end(&mut b)?;
        Ok(b)
    };
    read().map(Response::new).map_err(fail("read", &path))
}

// the path header is percent-encoded UTF-8 (header values are ASCII)
fn decode(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn body(req: &Request) -> Res<(String, Vec<u8>)> {
    let path = req
        .headers()
        .get("sori-path")
        .and_then(|v| v.to_str().ok())
        .and_then(decode);
    let path = path.ok_or_else(|| bad("no sori-path header"))?;
    match req.body() {
        InvokeBody::Raw(b) => Ok((path, b.clone())),
        InvokeBody::Json(Value::String(s)) => Ok((path, s.clone().into_bytes())),
        _ => Err(bad("the data is not bytes")),
    }
}

#[tauri::command]
pub fn disk_write_file(request: Request<'_>) -> Res<()> {
    let (p, data) = body(&request)?;
    fs::write(&p, data).map_err(fail("open", &p))
}

#[tauri::command]
pub fn disk_write_atomic(request: Request<'_>) -> Res<()> {
    let (p, data) = body(&request)?;
    sori_core::safewrite::write_atomic(Path::new(&p), &data).map_err(fail("open", &p))
}

fn stat(p: &str) -> Res<Value> {
    match fs::metadata(p) {
        Ok(m) => {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let ms = t.map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            Ok(json!({ "size": m.len(), "mtimeMs": ms, "dir": m.is_dir() }))
        }
        Err(e) if matches!(code_of(&e), "ENOENT" | "ENOTDIR") => Ok(Value::Null),
        Err(e) => Err(fail("stat", p)(e)),
    }
}

// fs.rm(p, { force: true, recursive })
fn rm(p: &str, recursive: bool) -> Res<()> {
    let m = match fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) if code_of(&e) == "ENOENT" => return Ok(()),
        Err(e) => return Err(fail("rm", p)(e)),
    };
    let r = if !m.is_dir() {
        fs::remove_file(p)
    } else if recursive {
        fs::remove_dir_all(p)
    } else {
        return Err(DiskError {
            message: format!("Path is a directory: rm '{p}'"),
            code: "ERR_FS_EISDIR".into(),
        });
    };
    r.map_err(fail("rm", p))
}

fn readdir(p: &str) -> io::Result<Value> {
    let names = fs::read_dir(p)?.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()));
    Ok(json!(names.collect::<io::Result<Vec<_>>>()?))
}

/// the ops without bytes: readText rename rm rmdir mkdir stat readdir
#[tauri::command]
pub fn disk_op(op: String, args: Vec<Value>) -> Res<Value> {
    let s = |i: usize| {
        args.get(i)
            .and_then(Value::as_str)
            .ok_or_else(|| bad("a path is missing"))
    };
    let p = s(0)?;
    let done = |r: io::Result<()>, name: &str| r.map(|_| Value::Null).map_err(fail(name, p));
    match op.as_str() {
        "readText" => fs::read(p)
            .map(|b| json!(String::from_utf8_lossy(&b)))
            .map_err(fail("open", p)),
        "rename" => done(fs::rename(p, s(1)?), "rename"),
        "rm" => rm(p, args.get(1).and_then(Value::as_bool).unwrap_or(false)).map(|_| Value::Null),
        "rmdir" => done(fs::remove_dir(p), "rmdir"),
        "mkdir" => done(fs::create_dir_all(p), "mkdir"),
        "stat" => stat(p),
        "readdir" => readdir(p).map_err(fail("scandir", p)),
        _ => Err(bad(&format!("not a disk op: {op}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_paths() {
        assert_eq!(
            decode("C%3A%5C%EB%8C%80%EB%B3%B8.txt").as_deref(),
            Some("C:\\대본.txt")
        );
        assert_eq!(decode("%E"), None);
        let dir = std::env::temp_dir().join(format!("sori-shell-disk-{}", std::process::id()));
        let d = dir.to_string_lossy().into_owned();
        assert_eq!(stat(&format!("{d}\\none")).unwrap(), Value::Null);
        let e = disk_op("readText".into(), vec![json!(format!("{d}\\none"))]).unwrap_err();
        assert_eq!(e.code, "ENOENT");
        disk_op("mkdir".into(), vec![json!(format!("{d}\\a\\b"))]).unwrap();
        assert_eq!(
            disk_op("rmdir".into(), vec![json!(format!("{d}\\a"))])
                .unwrap_err()
                .code,
            "ENOTEMPTY"
        );
        rm(&d, true).unwrap();
        rm(&d, true).unwrap(); // missing: fine
    }
}
