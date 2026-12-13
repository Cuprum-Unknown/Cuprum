//! Unix snapshots reject hard links and detect replacement during open.
use super::invalid;
use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
};

pub(super) fn check_path(_: &Path) -> io::Result<()> {
    Ok(())
}

pub(super) fn open(path: &Path) -> io::Result<File> {
    File::open(path)
}

pub(super) fn check_file(
    path: &Path,
    _: &File,
    before: &Metadata,
    opened: &Metadata,
) -> io::Result<()> {
    if opened.nlink() != 1 || before.dev() != opened.dev() || before.ino() != opened.ino() {
        return Err(invalid(path, "linked or replaced file"));
    }
    Ok(())
}
