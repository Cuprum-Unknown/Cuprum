//! Exclusive copying and read-only Store hard-linking with cleanup on failure.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use super::{LinkError, MAX_COPY_ENTRIES, io_error, is_link};

pub(crate) fn is_writable_text(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("cfg")
                || ext.eq_ignore_ascii_case("ini")
                || ext.eq_ignore_ascii_case("json")
                || ext.eq_ignore_ascii_case("toml")
                || ext.eq_ignore_ascii_case("xml")
                || ext.eq_ignore_ascii_case("txt")
        })
}

pub(crate) fn set_readonly(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if is_link(&meta) || !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "cannot mark non-regular file read-only",
        ));
    }
    let mut permissions = meta.permissions();
    if !permissions.readonly() {
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

pub(crate) fn ensure_writable(permissions: &mut fs::Permissions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o200);
    }
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    {
        permissions.set_readonly(false);
    }
}

pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::remove_file(path)
    }
    #[cfg(windows)]
    {
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                let meta = fs::symlink_metadata(path)?;
                if !is_link(&meta) && meta.is_file() && meta.permissions().readonly() {
                    let mut permissions = meta.permissions();
                    ensure_writable(&mut permissions);
                    fs::set_permissions(path, permissions)?;
                    fs::remove_file(path)
                } else {
                    Err(error)
                }
            }
            result => result,
        }
    }
}

pub(crate) fn remove_dir_all(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::remove_dir_all(path)
    }
    #[cfg(windows)]
    {
        match fs::remove_dir_all(path) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                clear_readonly_tree(path)?;
                fs::remove_dir_all(path)
            }
            result => result,
        }
    }
}

#[cfg(windows)]
fn clear_readonly_tree(root: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(root)?;
    if is_link(&meta) {
        return Ok(());
    }
    if meta.is_file() {
        let mut permissions = meta.permissions();
        if permissions.readonly() {
            ensure_writable(&mut permissions);
            fs::set_permissions(root, permissions)?;
        }
        return Ok(());
    }
    if !meta.is_dir() {
        return Ok(());
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            if is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                pending.push(path);
            } else if meta.is_file() {
                let mut permissions = meta.permissions();
                if permissions.readonly() {
                    ensure_writable(&mut permissions);
                    fs::set_permissions(&path, permissions)?;
                }
            }
        }
    }
    Ok(())
}

fn should_fallback_to_copy(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound
    ) {
        return false;
    }
    if matches!(
        error.kind(),
        io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported
    ) {
        return true;
    }
    #[cfg(unix)]
    {
        matches!(error.raw_os_error(), Some(1 | 18 | 31 | 38 | 45 | 95))
    }
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(1 | 17 | 50 | 1142))
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

pub(crate) fn copy_file(source: &Path, target: &Path) -> Result<(), LinkError> {
    copy_file_inner(source, target, false)
}

pub(crate) fn copy_file_synced(source: &Path, target: &Path) -> Result<(), LinkError> {
    copy_file_inner(source, target, true)
}

fn copy_file_inner(source: &Path, target: &Path, sync: bool) -> Result<(), LinkError> {
    let source_meta = fs::symlink_metadata(source).map_err(|error| io_error(source, error))?;
    if is_link(&source_meta) || !source_meta.is_file() {
        return Err(LinkError::ChangedTarget(source.to_path_buf()));
    }
    let mut input = File::open(source).map_err(|error| io_error(source, error))?;
    let mut permissions = input
        .metadata()
        .map_err(|error| io_error(source, error))?
        .permissions();
    ensure_writable(&mut permissions);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| io_error(target, error))?;
    let result = io::copy(&mut input, &mut output)
        .and_then(|_| if sync { output.sync_all() } else { Ok(()) })
        .and_then(|_| output.set_permissions(permissions))
        .map_err(|error| io_error(target, error));
    drop(output);
    if let Err(error) = result {
        return Err(with_cleanup(error, target, remove_file(target)));
    }
    Ok(())
}

pub(crate) fn materialize_file(source: &Path, target: &Path) -> Result<(), LinkError> {
    let source_meta = fs::symlink_metadata(source).map_err(|error| io_error(source, error))?;
    if is_link(&source_meta) || !source_meta.is_file() {
        return Err(LinkError::ChangedTarget(source.to_path_buf()));
    }
    if is_writable_text(source) || is_writable_text(target) {
        return copy_file(source, target);
    }
    match fs::hard_link(source, target) {
        Ok(()) => {
            if let Err(error) = set_readonly(target).map_err(|err| io_error(target, err)) {
                return Err(with_cleanup(error, target, remove_file(target)));
            }
            Ok(())
        }
        Err(error) if should_fallback_to_copy(&error) => copy_file(source, target),
        Err(error) => Err(io_error(target, error)),
    }
}

pub(crate) fn copy_tree(source: &Path, target: &Path) -> Result<Vec<String>, LinkError> {
    walk_tree(source, target, copy_file)
}

pub(crate) fn materialize_tree(source: &Path, target: &Path) -> Result<Vec<String>, LinkError> {
    walk_tree(source, target, materialize_file)
}

fn walk_tree(
    source: &Path,
    target: &Path,
    place_file: fn(&Path, &Path) -> Result<(), LinkError>,
) -> Result<Vec<String>, LinkError> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    if let Err(mut error) = fill_tree(source, target, place_file, &mut files, &mut dirs) {
        for path in files.iter().rev().map(|path| target.join(path)) {
            error = with_cleanup(error, &path, remove_file(&path));
        }
        for path in dirs.iter().rev() {
            error = with_cleanup(error, path, fs::remove_dir(path));
        }
        return Err(error);
    }
    Ok(files)
}

fn fill_tree(
    source: &Path,
    target: &Path,
    place_file: fn(&Path, &Path) -> Result<(), LinkError>,
    files: &mut Vec<String>,
    dirs: &mut Vec<PathBuf>,
) -> Result<(), LinkError> {
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let from = source.join(&relative);
        let to = target.join(&relative);
        fs::create_dir(&to).map_err(|error| io_error(&to, error))?;
        dirs.push(to);
        for entry in fs::read_dir(&from).map_err(|error| io_error(&from, error))? {
            let entry = entry.map_err(|error| io_error(&from, error))?;
            let path = entry.path();
            let child = relative.join(entry.file_name());
            let metadata = fs::symlink_metadata(&path).map_err(|error| io_error(&path, error))?;
            if is_link(&metadata) || !(metadata.is_file() || metadata.is_dir()) {
                return Err(LinkError::ChangedTarget(path));
            }
            if metadata.is_dir() {
                pending.push(child);
            } else {
                if files.len() >= MAX_COPY_ENTRIES {
                    return Err(io_error(&from, io::Error::other("too many files to copy")));
                }
                let name = child
                    .to_str()
                    .ok_or_else(|| LinkError::ChangedTarget(path.clone()))?;
                place_file(&path, &target.join(&child))?;
                files.push(name.to_owned());
            }
        }
    }
    Ok(())
}

fn with_cleanup(error: LinkError, path: &Path, cleanup: io::Result<()>) -> LinkError {
    match cleanup {
        Err(recovery) if recovery.kind() != io::ErrorKind::NotFound => LinkError::Recovery {
            source: Box::new(error),
            recovery: Box::new(io_error(path, recovery)),
        },
        _ => error,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "disposable link fixtures")]
mod tests {
    use super::*;
    use crate::links::same_file;
    use crate::test_support::temp_dir;

    #[test]
    fn materialize_tree_hardlinks_immutable_files_readonly_and_copies_writable_text() {
        let root = temp_dir("links-materialize");
        let src = root.join("store");
        let dst = root.join("runtime");
        fs::create_dir_all(src.join("assets")).unwrap();
        fs::write(src.join("Plugin.dll"), b"binary").unwrap();
        fs::write(src.join("assets/icon.png"), b"png").unwrap();
        for name in [
            "config.cfg",
            "settings.INI",
            "data.json",
            "manifest.toml",
            "layout.xml",
            "readme.txt",
        ] {
            fs::write(src.join(name), name.as_bytes()).unwrap();
        }

        materialize_tree(&src, &dst).unwrap();

        for rel in ["Plugin.dll", "assets/icon.png"] {
            let from = src.join(rel);
            let to = dst.join(rel);
            assert!(same_file(&to, &from).unwrap(), "{rel} should be hardlinked");
            assert!(
                fs::symlink_metadata(&to).unwrap().permissions().readonly(),
                "{rel} should be read-only"
            );
            assert!(
                fs::write(&to, b"tamper").is_err(),
                "in-place write to {rel} must be blocked"
            );
            assert_eq!(fs::read(&from).unwrap(), fs::read(&to).unwrap());
        }

        for name in [
            "config.cfg",
            "settings.INI",
            "data.json",
            "manifest.toml",
            "layout.xml",
            "readme.txt",
        ] {
            let from = src.join(name);
            let to = dst.join(name);
            assert!(!same_file(&to, &from).unwrap(), "{name} should be copied");
            assert!(!fs::symlink_metadata(&to).unwrap().permissions().readonly());
            fs::write(&to, b"edited").unwrap();
            assert_eq!(fs::read(&from).unwrap(), name.as_bytes());
        }

        // Copying from a read-only Store file still yields an independent writable copy.
        let independent = root.join("independent.dll");
        copy_file(&src.join("Plugin.dll"), &independent).unwrap();
        assert!(!same_file(&independent, &src.join("Plugin.dll")).unwrap());
        fs::write(&independent, b"writable").unwrap();
        assert_eq!(fs::read(src.join("Plugin.dll")).unwrap(), b"binary");

        // Never overwrite an occupied destination.
        assert!(materialize_file(&src.join("Plugin.dll"), &dst.join("Plugin.dll")).is_err());

        remove_dir_all(&root).unwrap();
    }
}
