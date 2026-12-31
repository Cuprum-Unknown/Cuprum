//! Win32 integration: registry, folder picker, icons and the NSIS engine.

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
    IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, DrawIconEx, HICON, IMAGE_FLAGS, LR_DEFAULTCOLOR,
    MB_ICONERROR, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::paint::wide;

pub const APP_ID: &str = "com.naroxeno.cuprum";

pub fn init_process() {
    // SAFETY: DPI awareness and COM initialization are process-wide setup calls.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

pub fn uninit_process() {
    // SAFETY: balances CoInitializeEx from init_process on the same UI thread.
    unsafe { CoUninitialize() };
}

pub fn system_dpi() -> i32 {
    // SAFETY: GetDpiForSystem takes no arguments.
    unsafe { GetDpiForSystem() as i32 }
}

pub fn message_box(text: &str) {
    let body = wide(text);
    let caption = wide("Cuprum");
    // SAFETY: both strings are live null-terminated UTF-16 buffers.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(caption.as_ptr()),
            MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONERROR.0),
        );
    }
}

pub fn load_font(bytes: &[u8]) -> bool {
    let mut count = 0u32;
    // SAFETY: bytes stays alive; GDI copies the font into a private resource and
    // writes the loaded font count through the non-null stack pointer `count`.
    unsafe {
        let handle = windows::Win32::Graphics::Gdi::AddFontMemResourceEx(
            bytes.as_ptr().cast::<c_void>(),
            bytes.len() as u32,
            None,
            std::ptr::addr_of_mut!(count).cast_const(),
        );
        !handle.0.is_null()
    }
}

fn reg_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let subkey = wide(subkey);
    let value = wide(value);
    let mut size = 0u32;
    let flags = RRF_RT_REG_SZ;
    // SAFETY: all pointers are live for each call; the buffer is sized from the registry.
    unsafe {
        let status = RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            None,
            Some(&mut size),
        );
        if status.is_err() || size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        let mut written = size;
        let status = RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            Some(&mut written),
        );
        if status.is_err() {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

pub fn default_install_dir() -> String {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .map(|home| home.join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"));
    base.join("Programs")
        .join("Cuprum")
        .to_string_lossy()
        .into_owned()
}

pub fn existing_install_dir() -> Option<String> {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}");
    let dir = reg_string(HKEY_CURRENT_USER, &key, "InstallLocation")?;
    if dir.is_empty() { None } else { Some(dir) }
}

pub fn old_inno_installed() -> bool {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}_is1");
    reg_string(HKEY_CURRENT_USER, &key, "UninstallString").is_some()
        || reg_string(HKEY_LOCAL_MACHINE, &key, "UninstallString").is_some()
}

pub fn pick_folder(hwnd: HWND, current: &str, title: &str) -> Option<String> {
    // SAFETY: COM is initialized on this UI thread; dialog and shell item interfaces
    // are used according to their COM contracts, and CoTaskMemFree releases the name.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Ok(options) = dialog.GetOptions() {
            let _ = dialog.SetOptions(
                options
                    | FOS_PICKFOLDERS
                    | FOS_FORCEFILESYSTEM
                    | FOS_PATHMUSTEXIST
                    | FOS_NOCHANGEDIR,
            );
        }
        let title_w = wide(title);
        let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));
        if !current.is_empty() {
            let current_w = wide(current);
            let item: windows::core::Result<IShellItem> =
                SHCreateItemFromParsingName(PCWSTR(current_w.as_ptr()), None);
            if let Ok(item) = item {
                let _ = dialog.SetDefaultFolder(&item);
                let _ = dialog.SetFolder(&item);
            }
        }
        dialog.Show(Some(hwnd)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast::<c_void>()));
        let text = text?;
        if text.is_empty() { None } else { Some(text) }
    }
}

pub fn create_icon(ico: &[u8], wanted: i32) -> Option<HICON> {
    if ico.len() < 6 || ico[2] != 1 || ico[3] != 0 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut entries = Vec::new();
    for index in 0..count {
        let offset = 6 + index * 16;
        if offset + 16 > ico.len() {
            break;
        }
        let width = if ico[offset] == 0 {
            256
        } else {
            i32::from(ico[offset])
        };
        let height = if ico[offset + 1] == 0 {
            256
        } else {
            i32::from(ico[offset + 1])
        };
        let size = u32::from_le_bytes([
            ico[offset + 8],
            ico[offset + 9],
            ico[offset + 10],
            ico[offset + 11],
        ]);
        let start = u32::from_le_bytes([
            ico[offset + 12],
            ico[offset + 13],
            ico[offset + 14],
            ico[offset + 15],
        ]);
        let Ok(start) = usize::try_from(start) else {
            continue;
        };
        let Ok(size) = usize::try_from(size) else {
            continue;
        };
        if let Some(end) = start.checked_add(size)
            && end <= ico.len()
        {
            let distance = (width - wanted).abs();
            entries.push((distance, width, height, &ico[start..end]));
        }
    }
    entries.sort_by_key(|entry| entry.0);
    for (_, width, height, data) in entries {
        // SAFETY: data is a validated icon image inside the embedded ICO buffer.
        let icon = unsafe {
            CreateIconFromResourceEx(
                data,
                true,
                0x0003_0000,
                width,
                height,
                IMAGE_FLAGS(LR_DEFAULTCOLOR.0),
            )
        };
        if let Ok(icon) = icon {
            return Some(icon);
        }
    }
    None
}

pub fn draw_icon(hdc: windows::Win32::Graphics::Gdi::HDC, icon: HICON, x: i32, y: i32, size: i32) {
    // SAFETY: hdc and icon are valid GDI handles owned by the window.
    unsafe {
        let _ = DrawIconEx(
            hdc,
            x,
            y,
            icon,
            size,
            size,
            0,
            None,
            windows::Win32::UI::WindowsAndMessaging::DI_NORMAL,
        );
    }
}

pub fn destroy_icon(icon: HICON) {
    // SAFETY: icon was created by create_icon and is no longer selected anywhere.
    unsafe {
        let _ = DestroyIcon(icon);
    }
}

fn progress_name() -> String {
    format!("cuprum-setup-progress-{}.txt", std::process::id())
}

pub fn progress_path() -> PathBuf {
    std::env::temp_dir().join(progress_name())
}

pub fn read_progress() -> Option<u8> {
    let text = std::fs::read_to_string(progress_path()).ok()?;
    let digits: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u8>().ok().map(|value| value.min(100))
}

pub fn extract_core(bytes: &[u8]) -> Result<PathBuf, String> {
    let path = std::env::temp_dir().join(format!("cuprum-setup-core-{}.exe", std::process::id()));
    std::fs::write(&path, bytes).map_err(|error| format!("{error}"))?;
    Ok(path)
}

pub fn remove_file(path: &Path) {
    let _ = std::fs::remove_file(path);
}

pub fn spawn_core(core: &Path, dir: &str, desktop: bool) -> Result<Child, String> {
    let mut command = Command::new(core);
    command.arg("/S");
    if desktop {
        command.arg("/DESKTOP=1");
    }
    command.arg(format!("/PROGRESS={}", progress_name()));
    command.raw_arg(format!("/D={dir}"));
    command.spawn().map_err(|error| error.to_string())
}

pub fn run_silent(bytes: &[u8], args: &[OsString]) -> Result<i32, String> {
    if bytes.is_empty() {
        return Err("embedded installer core is missing".to_owned());
    }
    let core = extract_core(bytes)?;
    let mut command = Command::new(&core);
    let mut dir_arg: Option<&OsString> = None;
    for arg in args {
        if let Some(text) = arg.to_str()
            && text
                .get(..3)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("/D="))
        {
            dir_arg = Some(arg);
        } else {
            command.arg(arg);
        }
    }
    if let Some(dir) = dir_arg {
        command.raw_arg(dir);
    }
    let status = command.status();
    remove_file(&core);
    match status {
        Ok(status) => Ok(status.code().unwrap_or(1)),
        Err(error) => Err(error.to_string()),
    }
}

pub fn launch_app(dir: &str) -> bool {
    let trimmed = dir.trim_end_matches('\\');
    let exe = PathBuf::from(format!("{trimmed}\\Cuprum.exe"));
    Command::new(exe).current_dir(trimmed).spawn().is_ok()
}

pub fn has_silent_arg(args: &[OsString]) -> bool {
    args.iter()
        .skip(1)
        .any(|arg| OsStr::new("/s").eq_ignore_ascii_case(arg))
}
