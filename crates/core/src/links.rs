//! Exclusive copying and read-only Store hard-linking for runtime deployment.
use std::io;
use std::path::{Path, PathBuf};
mod copy;
use crate::paths::is_link;
pub(crate) use copy::{
    copy_file, copy_file_synced, copy_tree, ensure_writable, materialize_file, materialize_tree,
    remove_dir_all, remove_file,
};
#[cfg(windows)]
pub(crate) use copy::{is_writable_text, set_readonly};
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
#[cfg(unix)]
pub(crate) fn same_file(target: &Path, source: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let target = fs::symlink_metadata(target)?;
    let source = fs::symlink_metadata(source)?;
    Ok(source.is_file() && target.dev() == source.dev() && target.ino() == source.ino())
}

#[cfg(windows)]
pub(crate) fn same_file(target: &Path, source: &Path) -> io::Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};

    #[derive(PartialEq, Eq)]
    enum FileIdentity {
        Extended { volume: u64, id: [u8; 16] },
        Legacy { volume: u32, high: u32, low: u32 },
    }

    #[derive(Default)]
    #[repr(C)]
    struct FileIdInfo {
        volume: u64,
        id: [u8; 16],
    }

    #[derive(Default)]
    #[repr(C)]
    struct ByHandleFileInfo {
        attributes: u32,
        creation: [u32; 2],
        last_access: [u32; 2],
        last_write: [u32; 2],
        volume_serial: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: std::os::windows::io::RawHandle,
            class: i32,
            data: *mut FileIdInfo,
            size: u32,
        ) -> i32;
        fn GetFileInformationByHandle(
            file: std::os::windows::io::RawHandle,
            data: *mut ByHandleFileInfo,
        ) -> i32;
    }

    fn file_id(path: &Path) -> io::Result<Option<FileIdentity>> {
        const FILE_ID_INFO_CLASS: i32 = 18;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let pre = fs::symlink_metadata(path)?;
        if !pre.is_file() || is_link(&pre) {
            return Ok(None);
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || is_link(&metadata) {
            return Ok(None);
        }
        let mut id = FileIdInfo::default();
        // SAFETY: The open handle and the writable FILE_ID_INFO buffer live across this call.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FILE_ID_INFO_CLASS,
                &mut id,
                std::mem::size_of::<FileIdInfo>() as u32,
            )
        };
        if ok != 0 {
            return Ok(Some(FileIdentity::Extended {
                volume: id.volume,
                id: id.id,
            }));
        }
        let error = io::Error::last_os_error();
        if !matches!(error.raw_os_error(), Some(1 | 50)) {
            return Err(error);
        }
        let mut legacy = ByHandleFileInfo::default();
        // SAFETY: The open handle and writable BY_HANDLE_FILE_INFORMATION live across this call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut legacy) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(FileIdentity::Legacy {
            volume: legacy.volume_serial,
            high: legacy.index_high,
            low: legacy.index_low,
        }))
    }

    let Some(source_id) = file_id(source)? else {
        return Ok(false);
    };
    let Some(target_id) = file_id(target)? else {
        return Ok(false);
    };
    Ok(target_id == source_id)
}
