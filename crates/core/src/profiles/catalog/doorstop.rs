//! Doorstop 4 configuration shared by Steam and Cuprum.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use super::{ProfileError, at, invalid, lock_file};
use crate::{atomic, paths};

const FILE: &str = "doorstop_config.ini";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoorstopLaunch {
    pub executable: PathBuf,
    pub preloader: PathBuf,
}

impl DoorstopLaunch {
    pub(super) fn target(&self) -> Result<String, ProfileError> {
        let target = self
            .preloader
            .to_str()
            .ok_or_else(|| invalid(&self.preloader, "Doorstop path is not valid Unicode"))?;
        doorstop_path(target).ok_or_else(|| {
            invalid(
                &self.preloader,
                "Doorstop cannot use this path on this platform",
            )
        })
    }
}

#[cfg(windows)]
fn doorstop_path(path: &str) -> Option<String> {
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{unc}"));
    }
    Some(path.strip_prefix(r"\\?\").unwrap_or(path).to_owned())
}

#[cfg(target_os = "linux")]
fn doorstop_path(path: &str) -> Option<String> {
    proton_path(path)
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn proton_path(path: &str) -> Option<String> {
    if !path.starts_with('/') || path.contains(['\\', '"', ':']) {
        return None;
    }
    Some(format!("Z:{}", path.replace('/', "\\")))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn doorstop_path(_path: &str) -> Option<String> {
    None
}

#[cfg(windows)]
pub(super) fn native_target(path: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

#[cfg(target_os = "linux")]
pub(super) fn native_target(path: &str) -> Option<PathBuf> {
    path.strip_prefix(r"Z:\")
        .map(|tail| PathBuf::from(format!("/{}", tail.replace('\\', "/"))))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn native_target(_path: &str) -> Option<PathBuf> {
    None
}

pub(crate) fn setup_digest(game: &Path) -> Result<[u8; 32], ProfileError> {
    use sha2::{Digest, Sha256};
    let file = paths::resolve_child(game, FILE);
    let bytes =
        read_file(&file)?.ok_or_else(|| invalid(&file, "missing Doorstop configuration"))?;
    Settings::parse(&file, &decode(&file, &bytes)?)?;
    Ok(Sha256::digest(&bytes).into())
}

pub(super) fn active_target(game: &Path) -> Result<Option<String>, ProfileError> {
    let file = paths::resolve_child(game, FILE);
    let Some(bytes) = read_file(&file)? else {
        return Ok(None);
    };
    let text = decode(&file, &bytes)?;
    let settings = Settings::parse(&file, &text)?;
    Ok(settings
        .enabled
        .eq_ignore_ascii_case("true")
        .then(|| settings.target.to_owned()))
}

pub(super) fn select_checked(
    game: &Path,
    target: &str,
    expected: Option<&str>,
    check: impl FnOnce() -> Result<(), ProfileError>,
) -> Result<(), ProfileError> {
    if target.trim() != target || target.contains(['\r', '\n', '\0', '"']) {
        return Err(invalid(game, "invalid Doorstop preload path"));
    }
    let lock = game.join(".cuprum-doorstop.lock");
    let _guard = at(&lock, lock_file(&lock))?;

    let file = paths::resolve_child(game, FILE);
    let bytes = read_file(&file)?
        .ok_or_else(|| invalid(&file, "install Doorstop 4 before selecting a profile"))?;
    let text = decode(&file, &bytes)?;
    let settings = Settings::parse(&file, &text)?;
    if let Some(expected) = expected
        && (!settings.enabled.eq_ignore_ascii_case("true") || settings.target != expected)
    {
        return Err(ProfileError::PlanChanged);
    }
    if settings.enabled.eq_ignore_ascii_case("true") && settings.target == target {
        return Ok(());
    }
    let mut replacement = String::with_capacity(text.len() + target.len());
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let value = if index == settings.enabled_line {
            format!("enabled=true{}", line_ending(line))
        } else if index == settings.target_line {
            format!("target_assembly={target}{}", line_ending(line))
        } else {
            replacement.push_str(line);
            continue;
        };
        replacement.push_str(&value);
    }

    check()?;
    if read_file(&file)?.as_deref() != Some(bytes.as_slice()) {
        return Err(ProfileError::PlanChanged);
    }
    if at(game, crate::install::game_running(game))? {
        return Err(invalid(game, "close the game before selecting a profile"));
    }

    let backup = game.join("doorstop_config.ini.cuprum-original");
    if read_file(&backup)?.is_none() {
        at(&backup, atomic::replace(&backup, &bytes))?;
    }

    // Doorstop calls GetPrivateProfileString. The UTF-16 LE BOM lets it read Unicode paths.
    let mut encoded = vec![0xff, 0xfe];
    encoded.extend(replacement.encode_utf16().flat_map(u16::to_le_bytes));
    at(&file, atomic::replace(&file, &encoded))
}

struct Settings<'a> {
    enabled_line: usize,
    enabled: &'a str,
    target_line: usize,
    target: &'a str,
}

impl<'a> Settings<'a> {
    fn parse(path: &Path, text: &'a str) -> Result<Self, ProfileError> {
        let mut general = false;
        let mut enabled = None;
        let mut target = None;
        for (index, line) in text.lines().enumerate() {
            let line = line.trim_start_matches('\u{feff}').trim();
            if let Some(section) = line.strip_prefix('[').and_then(|line| line.split_once(']')) {
                general = section.0.trim().eq_ignore_ascii_case("general");
            } else if general && let Some((key, value)) = line.split_once('=') {
                let slot = match key.trim().to_ascii_lowercase().as_str() {
                    "enabled" => &mut enabled,
                    "target_assembly" => &mut target,
                    _ => continue,
                };
                if slot
                    .replace((index, value.trim().trim_matches('"')))
                    .is_some()
                {
                    return Err(invalid(path, "duplicate key in Doorstop configuration"));
                }
            }
        }
        let Some(((enabled_line, enabled), (target_line, target))) = enabled.zip(target) else {
            return Err(invalid(
                path,
                "Doorstop 4 configuration requires [General] enabled and target_assembly",
            ));
        };
        Ok(Self {
            enabled_line,
            enabled,
            target_line,
            target,
        })
    }
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>, ProfileError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !paths::is_link(&meta) => at(path, fs::read(path)).map(Some),
        Ok(_) => Err(invalid(
            path,
            "Doorstop configuration must be a regular file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => at(path, Err(error)),
    }
}

fn decode(path: &Path, bytes: &[u8]) -> Result<String, ProfileError> {
    if let Some(bytes) = bytes.strip_prefix(&[0xff, 0xfe]) {
        if !bytes.len().is_multiple_of(2) {
            return Err(invalid(path, "truncated UTF-16 Doorstop configuration"));
        }
        let units: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        return String::from_utf16(&units)
            .map_err(|_| invalid(path, "invalid UTF-16 Doorstop configuration"));
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    String::from_utf8(bytes.to_vec())
        .map_err(|_| invalid(path, "Doorstop configuration requires UTF-8 or UTF-16 LE"))
}

fn line_ending(line: &str) -> &str {
    if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}
