//! Set the target of a Cuprum directory junction through the Windows file handle.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};

const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00a4;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xa000_0003;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const MAX_REPARSE_SIZE: usize = 16 * 1024;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(
        device: *mut c_void,
        control: u32,
        input: *const c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
}

pub(super) fn create(entry: &Path, target: &Path) -> io::Result<()> {
    std::fs::create_dir(entry)?;
    let result = set(entry, target);
    if result.is_err() {
        let _ = std::fs::remove_dir(entry);
    }
    result
}

pub(super) fn set(entry: &Path, target: &Path) -> io::Result<()> {
    let buffer = mount_point(target)?;
    let file = OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(entry)?;
    let mut returned = 0;
    // SAFETY: the handle and input buffer live through the synchronous call. This control
    // consumes only the given input bytes, with no output or OVERLAPPED structure.
    let status = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr().cast(),
            buffer.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if status == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn mount_point(target: &Path) -> io::Result<Vec<u8>> {
    let target = target.canonicalize()?;
    let Some(Component::Prefix(prefix)) = target.components().next() else {
        return Err(unsupported_target());
    };
    let mut print_name: Vec<u16> = target.as_os_str().encode_wide().collect();
    match prefix.kind() {
        Prefix::VerbatimDisk(_) => {
            print_name.drain(..4);
        }
        Prefix::Disk(_) => (),
        _ => return Err(unsupported_target()),
    }
    let mut substitute: Vec<u16> = "\\??\\".encode_utf16().collect();
    substitute.extend_from_slice(&print_name);
    let print_bytes = print_name.len() * 2;
    let substitute_bytes = substitute.len() * 2;
    let data_len = 8 + substitute_bytes + 2 + print_bytes + 2;
    if 8 + data_len > MAX_REPARSE_SIZE {
        return Err(unsupported_target());
    }

    // Offsets in the mount-point reparse buffer are byte offsets into PathBuffer.
    let mut buffer = Vec::with_capacity(8 + data_len);
    buffer.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    for number in [
        data_len,
        0,
        0,
        substitute_bytes,
        substitute_bytes + 2,
        print_bytes,
    ] {
        buffer.extend((number as u16).to_le_bytes());
    }
    for code in substitute
        .into_iter()
        .chain([0])
        .chain(print_name)
        .chain([0])
    {
        buffer.extend(code.to_le_bytes());
    }
    Ok(buffer)
}

fn unsupported_target() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "junction target must be an absolute local drive path",
    )
}
