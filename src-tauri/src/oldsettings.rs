//! The Electron build's settings (0.4 and before) for the first Tauri start. The page keeps its settings in
//! localStorage (core/settings.js); Electron stores that as LevelDB in <data>\Local Storage\leveldb under the file://
//! origin, WebView2 in its own folder. They are read from a copy (a running Electron holds a lock, and opening a
//! LevelDB writes to it) and handed to the page by the start script, which sets them only while the Tauri side has
//! none: a later change in the Tauri app is never replaced.
use rusty_leveldb::{Options, DB};
use std::path::Path;

// 0.1 kept only the theme (core/settings.js reads it when sori-settings is missing)
const KEYS: [&str; 2] = ["sori-settings", "sori-theme"];

/// the start-script line that seeds localStorage from the Electron build, or "" when there is nothing to carry over
pub fn seed(data: &Path) -> String {
    let found = read(&data.join("Local Storage").join("leveldb"));
    if found.is_empty() {
        return String::new();
    }
    let sets: String = found
        .iter()
        .filter_map(|(k, v)| {
            Some(format!(
                "localStorage.setItem('{k}', {});",
                serde_json::to_string(v).ok()?
            ))
        })
        .collect();
    let empty = KEYS
        .map(|k| format!("localStorage.getItem('{k}') === null"))
        .join(" && ");
    format!(
        "try {{ if ({empty}) {{ {sets} }} }} catch (e) {{ /* storage unavailable: defaults */ }}\n"
    )
}

/// the Sori keys found in an Electron localStorage LevelDB folder, as text; none when the folder is missing or
/// unreadable. The folder itself is never opened, only a copy of it
pub fn read(dir: &Path) -> Vec<(&'static str, String)> {
    if !dir.is_dir() {
        return Vec::new();
    }
    // a name of its own each call (two reads at once must not share a copy)
    let mut r = [0u8; 8];
    if getrandom::fill(&mut r).is_err() {
        return Vec::new();
    }
    let id: String = r.iter().map(|x| format!("{x:02x}")).collect();
    let copy = std::env::temp_dir().join(format!("sori-electron-storage-{id}"));
    let got = copy_dir(dir, &copy)
        .ok()
        .and_then(|()| {
            let opts = Options {
                create_if_missing: false,
                ..Options::default()
            };
            let mut db = DB::open(&copy, opts).ok()?;
            Some(
                KEYS.iter()
                    .filter_map(|&k| Some((k, decode(&db.get(&key(k))?)?)))
                    .collect(),
            )
        })
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(&copy);
    got
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_dir_all(to); // a copy a killed run left
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if e.file_type()?.is_file() && e.file_name() != "LOCK" {
            std::fs::copy(e.path(), to.join(e.file_name()))?;
        }
    }
    Ok(())
}

// Chromium's localStorage key: '_' origin, a 0 byte, then the key with its encoding byte (1: Latin-1)
fn key(k: &str) -> Vec<u8> {
    [b"_file://\0\x01".as_slice(), k.as_bytes()].concat()
}

// a value's first byte is its encoding: 0 UTF-16LE (any text beyond Latin-1, e.g. Korean paths), 1 Latin-1
fn decode(v: &[u8]) -> Option<String> {
    match v.split_first()? {
        (0, rest) => {
            let (pairs, []) = rest.as_chunks::<2>() else {
                return None; // an odd byte count: not UTF-16
            };
            let units: Vec<u16> = pairs.iter().map(|&p| u16::from_le_bytes(p)).collect();
            String::from_utf16(&units).ok()
        }
        (1, rest) => Some(rest.iter().map(|&b| char::from(b)).collect()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    // made by the Electron build itself (a hidden window setting these keys), not written by hand
    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/electron-storage")
            .join(name)
    }

    #[test]
    fn reads_utf16_and_latin1_values_and_the_newest_write() -> Result<(), String> {
        let got = read(&fixture("utf16"));
        let s = got
            .iter()
            .find(|(k, _)| *k == "sori-settings")
            .ok_or("no sori-settings")?;
        let v: Value = serde_json::from_str(&s.1).map_err(|e| e.to_string())?;
        assert_eq!(v["zoom"], 110, "the second write wins over the first");
        assert_eq!(v["recent"][0], "D:\\녹음\\보컬1.vproj", "UTF-16 text");
        assert_eq!(v["keys"]["split"][0], "Ctrl+K");
        assert!(
            got.contains(&("sori-theme", "dark".into())),
            "a Latin-1 value"
        );
        let got = read(&fixture("latin1"));
        let s = got
            .iter()
            .find(|(k, _)| *k == "sori-settings")
            .ok_or("no sori-settings")?;
        let v: Value = serde_json::from_str(&s.1).map_err(|e| e.to_string())?;
        assert_eq!(v["laneH"], 128);
        Ok(())
    }

    #[test]
    fn leaves_the_folder_as_it_was_and_seeds_only_an_empty_storage() -> Result<(), String> {
        let list = |d: &Path| -> Result<Vec<(String, u64)>, String> {
            let mut v = Vec::new();
            for e in std::fs::read_dir(d).map_err(|e| e.to_string())? {
                let e = e.map_err(|e| e.to_string())?;
                v.push((
                    e.file_name().to_string_lossy().into_owned(),
                    e.metadata().map_err(|e| e.to_string())?.len(),
                ));
            }
            v.sort();
            Ok(v)
        };
        // <data>\Local Storage\leveldb as Electron lays it out
        let data = std::env::temp_dir().join(format!("sori-seed-test-{}", std::process::id()));
        let ldb = data.join("Local Storage").join("leveldb");
        copy_dir(&fixture("utf16"), &ldb).map_err(|e| e.to_string())?;
        let before = list(&ldb)?;
        let line = seed(&data);
        let after = list(&ldb)?;
        let _ = std::fs::remove_dir_all(&data);
        assert_eq!(after, before, "the Electron folder untouched");
        assert!(
            line.starts_with("try { if (localStorage.getItem('sori-settings') === null && ")
                && line.contains("localStorage.setItem('sori-theme', \"dark\");")
                // the JSON's \\ escaped once more inside the script's string
                && line.contains(r#"D:\\\\녹음\\\\보컬1.vproj"#),
            "{line}"
        );
        assert_eq!(seed(&data.join("no-such")), "", "no Electron data: nothing");
        Ok(())
    }

    #[test]
    fn a_broken_value_is_skipped() {
        assert_eq!(decode(&[0, 0x41]), None, "odd UTF-16 length");
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(&[1, 0xE9]), Some("é".into()));
        assert_eq!(decode(&[0, 0x00, 0xD8]), None, "a lone surrogate");
    }
}
