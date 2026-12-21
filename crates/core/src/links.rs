//! Exclusive copying for runtime deployment.
use std::io;
use std::path::{Path, PathBuf};
mod copy;
use crate::paths::is_link;
pub(crate) use copy::{copy_file, copy_tree};
const MAX_COPY_ENTRIES: usize = 4096;
#[derive(Debug)]
pub enum LinkError {
    ChangedTarget(PathBuf),
    Recovery {
        source: Box<LinkError>,
        recovery: Box<LinkError>,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ChangedTarget(path) => {
                write!(formatter, "{} has changed outside Cuprum", path.display())
            }
            Self::Recovery { source, recovery } => {
                write!(formatter, "{source}; recovery failed: {recovery}")
            }
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for LinkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

fn io_error(path: &Path, source: io::Error) -> LinkError {
    LinkError::Io {
        path: path.to_path_buf(),
        source,
    }
}

use std::fs;
#[cfg(windows)]
use std::fs::File;
#[cfg(unix)]
pub(crate) fn same_file(target: &Path, source: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let target = fs::symlink_metadata(target)?;
    let source = fs::symlink_metadata(source)?;
    Ok(source.is_file() && target.dev() == source.dev() && target.ino() == source.ino())
}

#[cfg(windows)]
pub(crate) fn same_file(target: &Path, source: &Path) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;

    #[derive(Default, PartialEq, Eq)]
    #[repr(C)]
    struct FileId {
        volume: u64,
        id: [u8; 16],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: std::os::windows::io::RawHandle,
            class: i32,
            data: *mut FileId,
            size: u32,
        ) -> i32;
    }

    fn file_id(path: &Path) -> io::Result<FileId> {
        const FILE_ID_INFO_CLASS: i32 = 18;
        let file = File::open(path)?;
        let mut id = FileId::default();
        // SAFETY: The open handle and the writable FILE_ID_INFO buffer live across this call.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FILE_ID_INFO_CLASS,
                &mut id,
                std::mem::size_of::<FileId>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(id)
    }

    let metadata = fs::symlink_metadata(source)?;
    Ok(metadata.is_file() && !is_link(&metadata) && file_id(target)? == file_id(source)?)
}
