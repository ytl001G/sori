//! The .vproj container (src/core/fileio.js), little endian:
//! `"VPRJ" | u32 version | u32 jsonLen | JSON (utf8) | padding to 4 | packed source blobs`.
//! Versions 1-3 (float32 sound) load; saves are version 4. A backup (`pool: true`) names each blob by its sha1
//! instead of carrying it.
mod model;
mod read;
mod sources;
mod write;

pub use model::{Blob, Clip, Grid, Line, Marker, Packed, Project, Script, Source, Track};
pub use read::{load, load_owned};
pub use sources::Pool;
pub use write::{save_project, save_thin, write_project};

use std::path::Path;

/// Reads a .vproj file (not a backup piece: those need `load` with a pool).
pub fn open(path: &Path) -> crate::Result<Project> {
    load_owned(std::fs::read(path)?, None)
}

/// Saves the project to `path` atomically (temp file, fsync, rename), streamed: never the whole file in memory.
pub fn save(path: &Path, p: &Project) -> crate::Result<()> {
    Ok(crate::safewrite::write_atomic_with(path, |f| write_project(p, f))?)
}
