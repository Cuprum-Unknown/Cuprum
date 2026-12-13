//! Windows snapshots require a local path and reject reparse points and hard links.
use super::invalid;
use std::{
    fs::{File, Metadata},
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Component, Path, Prefix},
};

pub(super) fn check_path(path: &Path) -> io::Result<()> {
    if let Some(Component::Prefix(prefix)) = path.components().next()
        && !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    {
        return Err(invalid(path, "expected a local snapshot path"));
    }
    Ok(())
}

pub(super) fn open(path: &Path) -> io::Result<File> {
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

pub(super) fn check_file(path: &Path, file: &File, _: &Metadata, _: &Metadata) -> io::Result<()> {
    if link_count(file).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?
        != 1
    {
        return Err(invalid(path, "linked file"));
    }
    Ok(())
}

fn link_count(file: &File) -> io::Result<u32> {
    use std::os::windows::io::{AsRawHandle, RawHandle};

    #[repr(C)]
    #[derive(Default)]
    struct FileInfo {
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
        fn GetFileInformationByHandle(handle: RawHandle, info: *mut FileInfo) -> i32;
    }
    let mut info = FileInfo::default();
    // SAFETY: The file stays open and the writable BY_HANDLE_FILE_INFORMATION lives through the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.links)
}
