//! Everything the program asks of the desktop around it: a dialog, another
//! program, the Trash. A test that presses at random keeps this door shut.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub static SHUT: AtomicBool = AtomicBool::new(false);

fn shut() -> bool {
    SHUT.load(Ordering::Relaxed)
}

/// Opens a file or an address in the program the system has for it.
pub fn open(what: impl AsRef<OsStr>) -> std::io::Result<()> {
    if shut() { Ok(()) } else { open::that_detached(what) }
}

/// What was chosen in a dialog of the system's.
pub fn chosen<T>(ask: impl FnOnce(rfd::FileDialog) -> Option<T>) -> Option<T> {
    if shut() { None } else { ask(rfd::FileDialog::new()) }
}

/// Moves a file to the system's trash.
pub fn trash(file: &Path) -> Result<(), trash::Error> {
    if shut() { Ok(()) } else { trash::delete(file) }
}

/// Another window of this program, on a folder.
pub fn window(dir: &Path) -> std::io::Result<()> {
    if shut() {
        return Ok(());
    }
    let mut window = std::process::Command::new(std::env::current_exe()?).arg(dir).spawn()?;
    drop(std::thread::spawn(move || window.wait()));
    Ok(())
}
