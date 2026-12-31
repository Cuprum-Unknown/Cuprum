//! Inventory of writable resource copies in v2 runtimes.
use super::*;

pub(crate) fn is_resource(entry: &crate::profiles::ProfileEntry) -> bool {
    entry.source.as_deref() == Some("legacy:preserved-directory")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ResourceEntry {
    Directory,
    File(String),
}

pub(super) fn resource_inventory(
    root: &Path,
) -> Result<BTreeMap<PathBuf, ResourceEntry>, ProfileError> {
    require_directory(root)?;
    let mut result = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let directory = root.join(&relative);
        for entry in at(&directory, fs::read_dir(&directory))? {
            let child = at(&directory, entry)?;
            let path = child.path();
            let relative = relative.join(child.file_name());
            let metadata = at(&path, fs::symlink_metadata(&path))?;
            if paths::is_link(&metadata)
                || relative
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            {
                return Err(invalid(
                    &path,
                    "mutable resources must not contain links or plugin DLLs",
                ));
            }
            let evidence = if metadata.is_dir() {
                pending.push(relative.clone());
                ResourceEntry::Directory
            } else if metadata.is_file() {
                ResourceEntry::File(at(&path, store::hash_file(&path))?)
            } else {
                return Err(invalid(
                    &path,
                    "cannot verify a special file in the runtime resource directory",
                ));
            };
            result.insert(relative, evidence);
        }
    }
    Ok(result)
}

pub(super) fn copy_resource_with_inventory(
    source: &Path,
    dest: &Path,
) -> Result<BTreeMap<PathBuf, ResourceEntry>, ProfileError> {
    require_directory(source)?;
    at(dest, fs::create_dir(dest))?;
    let mut result = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let src_dir = source.join(&relative);
        for entry in at(&src_dir, fs::read_dir(&src_dir))? {
            let child = at(&src_dir, entry)?;
            let src_path = child.path();
            let rel = relative.join(child.file_name());
            let dst_path = dest.join(&rel);
            let metadata = at(&src_path, fs::symlink_metadata(&src_path))?;
            if paths::is_link(&metadata)
                || rel
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            {
                return Err(invalid(
                    &src_path,
                    "mutable resources must not contain links or plugin DLLs",
                ));
            }
            let evidence = if metadata.is_dir() {
                at(&dst_path, fs::create_dir(&dst_path))?;
                pending.push(rel.clone());
                ResourceEntry::Directory
            } else if metadata.is_file() {
                let hash = copy_and_hash_regular(&src_path, &dst_path)?;
                ResourceEntry::File(hash)
            } else {
                return Err(invalid(
                    &src_path,
                    "cannot verify a special file in the runtime resource directory",
                ));
            };
            result.insert(rel, evidence);
        }
    }
    Ok(result)
}

pub(super) fn copy_and_hash_regular(from: &Path, to: &Path) -> Result<String, ProfileError> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};

    let mut input = at(from, fs::File::open(from))?;
    let mut permissions = at(from, input.metadata())?.permissions();
    crate::links::ensure_writable(&mut permissions);
    let mut output = at(
        to,
        fs::OpenOptions::new().write(true).create_new(true).open(to),
    )?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 128 * 1024];
    let copy_result = (|| -> Result<(), ProfileError> {
        loop {
            let read = match input.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return at(from, Err(error)),
            };
            hasher.update(&buffer[..read]);
            at(to, output.write_all(&buffer[..read]))?;
        }
        at(to, output.set_permissions(permissions))
    })();
    drop(output);
    if let Err(error) = copy_result {
        let _ = crate::links::remove_file(to);
        return Err(error);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}
