//! Shared rules for finding plugin files and mapping paths in staged archives.

use std::path::{Component, Path, PathBuf};

use super::archive::{StagedArchive, StagedFile};
use super::plan::Layout;

pub(super) fn usable_files(staged: &StagedArchive) -> Vec<&StagedFile> {
    staged
        .files
        .iter()
        .filter(|file| !is_skipped(&file.relative))
        .collect()
}

pub(super) fn is_single_dll(files: &[&StagedFile]) -> bool {
    files.len() == 1
        && files[0]
            .relative
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
}

pub(super) fn detect_layout(files: &[&StagedFile]) -> Layout {
    if files
        .iter()
        .any(|file| has_component(&file.relative, "BepInEx"))
    {
        Layout::BepInEx
    } else {
        Layout::Mod
    }
}

pub(super) fn has_plugins_prefix(files: &[&StagedFile]) -> bool {
    files.iter().any(|file| {
        first_component(&file.relative).is_some_and(|name| name.eq_ignore_ascii_case("plugins"))
    })
}

fn has_component(path: &Path, wanted: &str) -> bool {
    path.components().any(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(wanted)
    })
}

fn first_component(path: &Path) -> Option<String> {
    path.components()
        .next()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
}

pub(super) fn common_root(files: &[&StagedFile]) -> Option<String> {
    let first = first_component(&files.first()?.relative)?;
    let all_share = files.iter().all(|file| {
        file.relative.components().count() > 1
            && first_component(&file.relative).is_some_and(|name| name == first)
    });
    all_share.then_some(first)
}

pub(super) fn relative_for(
    file: &StagedFile,
    layout: Layout,
    wrapper: Option<&str>,
    plugins_layout: bool,
) -> Option<PathBuf> {
    match layout {
        Layout::BepInEx => strip_after_plugins(&file.relative),
        Layout::Mod if plugins_layout => {
            let has_prefix = first_component(&file.relative)
                .is_some_and(|name| name.eq_ignore_ascii_case("plugins"));
            has_prefix.then(|| strip_first(&file.relative)).flatten()
        }
        Layout::Dll => None,
        Layout::Mod => match wrapper {
            Some(wrapper) if first_component(&file.relative).as_deref() == Some(wrapper) => {
                strip_first(&file.relative)
            }
            _ => Some(file.relative.clone()),
        },
    }
}

fn strip_after_plugins(path: &Path) -> Option<PathBuf> {
    let components: Vec<Component<'_>> = path.components().collect();
    let bepinex = components.iter().position(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("BepInEx")
    })?;
    let plugins = components.get(bepinex + 1)?;
    if !plugins
        .as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case("plugins")
    {
        return None;
    }
    collect_after(&components, bepinex + 2)
}

fn strip_first(path: &Path) -> Option<PathBuf> {
    let components: Vec<Component<'_>> = path.components().collect();
    collect_after(&components, 1)
}

fn collect_after(components: &[Component<'_>], start: usize) -> Option<PathBuf> {
    if start >= components.len() {
        return None;
    }
    let mut relative = PathBuf::new();
    for component in &components[start..] {
        relative.push(component.as_os_str());
    }
    Some(relative)
}

fn is_skipped(path: &Path) -> bool {
    if path.components().any(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("__MACOSX")
    }) {
        return true;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return true;
    };
    if name.eq_ignore_ascii_case(".DS_Store")
        || name.eq_ignore_ascii_case("Thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
    {
        return true;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
}
