//! Everything the program asks of the desktop around it: a dialog, another
//! program, the Trash. A test that presses at random keeps this door shut.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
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

/// The file that starts this program again.
pub fn program() -> std::io::Result<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    Ok(started_from(std::env::current_exe()?, var("APPDIR"), var("APPIMAGE")))
}

/// An AppImage runs from a folder that is gone once it closes, so there the
/// AppImage itself is the program. A program started by some other AppImage
/// inherits these two as well, and isn't in that folder.
fn started_from(exe: PathBuf, unpacked: Option<PathBuf>, image: Option<PathBuf>) -> PathBuf {
    match (unpacked, image) {
        (Some(dir), Some(image)) if exe.starts_with(&dir) => image,
        _ => exe,
    }
}

/// Another window of this program, on a folder.
pub fn window(dir: &Path) -> std::io::Result<()> {
    if shut() {
        return Ok(());
    }
    let mut window = std::process::Command::new(program()?).arg(dir).spawn()?;
    drop(std::thread::spawn(move || window.wait()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_is_started_by_its_own_file() {
        let from = |exe: &str| started_from(exe.into(), Some("/tmp/.mount_a".into()), Some("/home/me/Aleph.AppImage".into()));
        assert_eq!(from("/tmp/.mount_a/usr/bin/aleph-rust"), Path::new("/home/me/Aleph.AppImage"));
        assert_eq!(from("/usr/bin/aleph-rust"), Path::new("/usr/bin/aleph-rust"));
        assert_eq!(started_from("/usr/bin/aleph-rust".into(), None, None), Path::new("/usr/bin/aleph-rust"));
    }
}
