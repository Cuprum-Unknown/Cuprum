use std::fs::File;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

pub(super) fn open(path: &Path) -> io::Result<File> {
    // CreateFileW: request read, write, and delete access, and let the OS
    // delete on close. Disallow other handles while the scratch file is open.
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const DELETE: u32 = 0x0001_0000;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    File::options()
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .write(true)
        .share_mode(0)
        .create_new(true)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(path)
}
