//! Windows defaults: local app data root and Steam roots.

use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use winreg::HKEY;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

pub fn app_data_root() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("C:\\"));
    base.join("Cuprum")
}

pub fn steam_candidate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(path) =
        registry_steam_root(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath")
    {
        push_unique(&mut roots, path);
    }
    if let Some(path) = registry_steam_root(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\WOW6432Node\\Valve\\Steam",
        "InstallPath",
    ) {
        push_unique(&mut roots, path);
    }
    if let Some(path) =
        registry_steam_root(HKEY_LOCAL_MACHINE, "SOFTWARE\\Valve\\Steam", "InstallPath")
    {
        push_unique(&mut roots, path);
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(folder) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
            push_unique(&mut roots, PathBuf::from(folder).join("Steam"));
        }
    }
    roots
}

fn registry_steam_root(root: HKEY, key: &str, value: &str) -> Option<PathBuf> {
    let key = RegKey::predef(root).open_subkey(key).ok()?;
    let path: String = key.get_value(value).ok()?;
    let path = path.trim();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

fn push_unique(roots: &mut Vec<PathBuf>, path: PathBuf) {
    let candidate = path.to_string_lossy().to_string();
    if !roots
        .iter()
        .any(|known| known.to_string_lossy().eq_ignore_ascii_case(&candidate))
    {
        roots.push(path);
    }
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(
        hwnd: *mut std::ffi::c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
}

pub fn elevated() -> bool {
    // SAFETY: the call takes no arguments and only reads the current token.
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn open_url(url: &str) -> io::Result<Option<Child>> {
    const SW_SHOWNORMAL: i32 = 1;
    if url.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "URL contains a NUL byte",
        ));
    }
    let operation: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `operation` and `target` are live null-terminated UTF-16 strings;
    // null pointers for hwnd/parameters/directory are documented optional arguments.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result > 32 {
        Ok(None)
    } else {
        Err(io::Error::other(format!(
            "ShellExecuteW failed with code {result}"
        )))
    }
}

pub fn steam_executable() -> PathBuf {
    for root in steam_candidate_roots() {
        if let Some(executable) = crate::paths::find_child(&root, "steam.exe") {
            return executable;
        }
    }
    PathBuf::from("steam.exe")
}

pub fn steam_app_launch(app_id: &str) -> io::Result<Child> {
    Command::new(steam_executable())
        .arg("-applaunch")
        .arg(app_id)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}
