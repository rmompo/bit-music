//! Temporary diagnostic for slow or frozen starts: `bm-gui-startup.log`, next
//! to the executable and rewritten on every run, with one line per startup
//! step and the time since the program began.

use std::fmt::Display;
use std::fs::File;
use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

const FILE_NAME: &str = "bm-gui-startup.log";

static LOG: Mutex<Option<(Instant, File)>> = Mutex::new(None);

/// Starts the log. Until then (as in the tests) `note` does nothing, and so
/// it does when the file can't be created.
pub fn start() {
    let folder = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|p| p.to_path_buf()));
    if let Some(file) = folder.and_then(|f| File::create(f.join(FILE_NAME)).ok()) {
        *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), file));
    }
}

pub fn note(text: impl Display) {
    if let Some((since, file)) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(file, "{:>7} ms  {text}", since.elapsed().as_millis());
    }
}
