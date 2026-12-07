//! Serialize mod deployment writes for the application data root.

use std::{fs, io, path::Path};

pub(super) fn lock(root: &Path) -> io::Result<fs::File> {
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("Thunderstore.lock"))?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}
