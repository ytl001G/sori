//! Sori's file formats in Rust: the audio packing of .vproj v4 (`audiopack`), WAV export and reading (`wav`), and
//! the .vproj container (`vproj`), written to give the same bytes as the JS app (src/core) for the same input.
#![forbid(unsafe_code)] // plain file formats: nothing here needs memory checks turned off
#![warn(clippy::too_many_lines)]

pub mod audiopack;
pub mod js;
pub mod live;
pub mod safewrite;
pub mod vproj;
pub mod wav;

use std::fmt;

/// A file that cannot be read (the message is the app's Korean wording) or a disk error.
#[derive(Debug)]
pub enum Error {
    Format(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Format(m) => f.write_str(m),
            Error::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
