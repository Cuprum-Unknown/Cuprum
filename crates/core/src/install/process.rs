//! Detects whether the game process is still running. No writes.

use std::io;
use std::path::Path;

pub fn game_running(game_root: &Path) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        linux_game_running(game_root)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = game_root;
        windows_game_running()
    }
    #[cfg(target_os = "macos")]
    {
        let _ = game_root;
        macos_game_running()
    }
}

#[cfg(target_os = "linux")]
fn linux_game_running(game_root: &Path) -> io::Result<bool> {
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
            .is_none()
        {
            continue;
        }
        let Ok(target) = std::fs::read_link(entry.path().join("exe")) else {
            continue;
        };
        if target.starts_with(game_root) {
            return Ok(true);
        }
        if wine_game_process(&entry.path(), game_root) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(target_os = "linux")]
fn wine_game_process(proc_root: &Path, game_root: &Path) -> bool {
    let Ok(cwd) = std::fs::read_link(proc_root.join("cwd")) else {
        return false;
    };
    if !cwd.starts_with(game_root) {
        return false;
    }
    let Ok(cmdline) = std::fs::read(proc_root.join("cmdline")) else {
        return false;
    };
    let Some(first) = cmdline.split(|byte| *byte == 0).next() else {
        return false;
    };
    let first = String::from_utf8_lossy(first);
    let Some(name) = first.rsplit(['\\', '/']).next() else {
        return false;
    };
    name.to_ascii_lowercase().ends_with(".exe") && cwd.join(name).is_file()
}

#[cfg(target_os = "windows")]
fn windows_game_running() -> io::Result<bool> {
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE_VALUE: isize = -1;
    const MAX_PATH: usize = 260;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; MAX_PATH],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
        fn Process32FirstW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    struct HandleGuard(isize);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a valid snapshot handle returned by CreateToolhelp32Snapshot.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    // SAFETY: TH32CS_SNAPPROCESS enumerates processes without dereferencing caller memory.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot == 0 {
        return Err(io::Error::last_os_error());
    }
    let _guard = HandleGuard(snapshot);

    let mut entry = ProcessEntry32W {
        dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
        cnt_usage: 0,
        th32_process_id: 0,
        th32_default_heap_id: 0,
        th32_module_id: 0,
        cnt_threads: 0,
        th32_parent_process_id: 0,
        pc_pri_class_base: 0,
        dw_flags: 0,
        sz_exe_file: [0; MAX_PATH],
    };

    // SAFETY: `snapshot` is valid and `entry.dw_size` is initialized to `size_of::<ProcessEntry32W>()`.
    let mut has_entry = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while has_entry {
        let len = entry
            .sz_exe_file
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(MAX_PATH);
        let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
        if name.eq_ignore_ascii_case("casualtiesunknown.exe") {
            return Ok(true);
        }
        // SAFETY: `snapshot` and `entry` remain valid for the duration of the loop.
        has_entry = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    Ok(false)
}

#[cfg(target_os = "macos")]
fn macos_game_running() -> io::Result<bool> {
    let status = std::process::Command::new("pgrep")
        .args(["-f", "CasualtiesUnknown"])
        .status()?;
    Ok(status.success())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[allow(clippy::unwrap_used, reason = "fixture setup is part of the test")]
    fn fixture(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("cuprum-wine-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("game")).unwrap();
        fs::create_dir_all(root.join("proc")).unwrap();
        root
    }

    #[test]
    fn a_wine_game_is_detected_by_its_working_directory_and_cmdline() {
        let root = fixture("game");
        let game = root.join("game");
        fs::write(game.join("CasualtiesUnknown.exe"), b"x").unwrap();
        symlink(&game, root.join("proc").join("cwd")).unwrap();
        fs::write(
            root.join("proc").join("cmdline"),
            b"S:\\steamapps\\common\\Casualties Unknown\\CasualtiesUnknown.exe\0",
        )
        .unwrap();
        assert!(wine_game_process(&root.join("proc"), &game));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_wine_helper_is_not_mistaken_for_the_game() {
        let root = fixture("helper");
        let game = root.join("game");
        fs::write(game.join("CasualtiesUnknown.exe"), b"x").unwrap();
        symlink(&game, root.join("proc").join("cwd")).unwrap();
        fs::write(
            root.join("proc").join("cmdline"),
            b"c:\\windows\\system32\\steam.exe\0",
        )
        .unwrap();
        assert!(!wine_game_process(&root.join("proc"), &game));
        let _ = fs::remove_dir_all(&root);
    }
}
