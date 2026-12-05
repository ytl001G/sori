//! A file command must not race the app (src/cli/sori.js openInApp): a project open there would be overwritten by
//! its next save. Asks the running Sori over its local pipe (src/cli/pipe.js) which file it has open; the Node CLI
//! runs the command in the app then, this one refuses and names the Node CLI.
use crate::{Code, Fail};
use std::path::Path;

/// Err when the running app has `file` open (or does not answer)
pub fn check(file: &Path) -> Result<(), Fail> {
    let res = match sori_core::live::ask("state", 3000) {
        Ok(None) => return Ok(()),
        Ok(Some(v)) => v,
        Err(why) => {
            let message = format!("Sori is running but did not answer ({why}); it may be showing a dialog. Try again");
            return Err(Fail::new(Code::AppNotResponding, message));
        }
    };
    // an answer that is not ok (the page timed out, ...) says nothing about the open file: as no answer
    if res["ok"] != true {
        if res["error"] == "NO_WINDOW" {
            return Ok(());
        }
        let why = res["error"].as_str().unwrap_or("no reply");
        let message = format!("Sori is running but could not answer ({why}). Try again");
        return Err(Fail::new(Code::AppNotResponding, message));
    }
    let norm = |s: &str| {
        let p = crate::project::resolve(Path::new(""), s).display().to_string();
        if cfg!(windows) {
            p.to_lowercase()
        } else {
            p
        }
    };
    let open = res["app"]["filePath"].as_str().filter(|fp| !fp.is_empty());
    if open.is_none_or(|fp| norm(fp) != norm(&file.display().to_string())) {
        return Ok(());
    }
    let message = format!(
        "{} is open in Sori: run this command with the Node command line (node src/cli/sori.js), which runs it in \
         the app as one undo step",
        file.display()
    );
    Err(Fail::new(Code::NodeOnly, message))
}
