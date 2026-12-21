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
