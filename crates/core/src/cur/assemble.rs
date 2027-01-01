//! Deterministic, script-free file-level assembly for CUR v3 recipes.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{ConflictPolicy, InstallTarget, PackageKind, Recipe, SourceKind, glob};
use crate::install::{
    self, PackageFile, StagedFile, is_dll_file, is_safe_component, verify_sha256,
};
use crate::paths::is_link;

const MAX_ASSEMBLED_FILES: usize = 4096;
pub(crate) const MAX_SINGLE_FILE_BYTES: u64 = 512 * 1024 * 1024;
const FORBIDDEN_NON_CODE_EXTENSIONS: &[&str] =
    &["dll", "exe", "bat", "cmd", "ps1", "sh", "so", "dylib"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledPayload {
    pub files_by_target: BTreeMap<InstallTarget, Vec<PackageFile>>,
    pub plugin_directory: Option<String>,
}

impl AssembledPayload {
    pub fn plugin_files(&self) -> &[PackageFile] {
        self.files_by_target
            .get(&InstallTarget::Plugins)
            .map_or(&[], Vec::as_slice)
    }
}

/// Verifies every declared source's SHA-256, extracts archives into `scratch/src/<id>`,
/// and applies `recipe.install` rules sequentially without running any scripts.
pub fn assemble(
    recipe: &Recipe,
    source_files: &BTreeMap<String, PathBuf>,
    scratch: &Path,
) -> Result<AssembledPayload, String> {
    recipe.validate()?;
    if recipe.package.kind == PackageKind::Metapack {
        return Ok(AssembledPayload {
            files_by_target: BTreeMap::new(),
            plugin_directory: None,
        });
    }

    let mut staged_sources = BTreeMap::<String, Vec<StagedFile>>::new();
    for source in &recipe.sources {
        let path = source_files
            .get(&source.id)
            .ok_or_else(|| format!("Missing local file for CUR source {}", source.id))?;
        let meta = fs::symlink_metadata(path)
            .map_err(|error| format!("Cannot read source {}: {error}", source.id))?;
        if is_link(&meta) || !meta.is_file() {
            return Err(format!("CUR source {} must be a regular file", source.id));
        }
        verify_sha256(path, &source.sha256).map_err(|error| {
            format!("Source {} checksum verification failed: {error}", source.id)
        })?;
        let files = match source.kind {
            SourceKind::Archive => {
                let format = source
                    .format
                    .ok_or_else(|| format!("Archive source {} missing format", source.id))?;
                let extract_dir = scratch.join("src").join(&source.id);
                let staged =
                    install::stage_archive_with_format(path, format.archive_format(), &extract_dir)
                        .map_err(|error| {
                            format!("Failed to extract source {}: {error}", source.id)
                        })?;
                staged.files
            }
            SourceKind::File => {
                let size = meta.len();
                if size > MAX_SINGLE_FILE_BYTES {
                    return Err(format!(
                        "File source {} exceeds the {MAX_SINGLE_FILE_BYTES} byte limit",
                        source.id
                    ));
                }
                let filename = source
                    .filename
                    .as_deref()
                    .ok_or_else(|| format!("File source {} missing filename", source.id))?;
                let copy_dir = scratch.join("src").join(&source.id);
                fs::create_dir_all(&copy_dir).map_err(|error| {
                    format!("Cannot prepare staging for {}: {error}", source.id)
                })?;
                let copied = copy_dir.join(filename);
                fs::copy(path, &copied)
                    .map_err(|error| format!("Cannot stage file source {}: {error}", source.id))?;
                vec![StagedFile {
                    relative: PathBuf::from(filename),
                    path: copied,
                    size,
                }]
            }
        };
        staged_sources.insert(source.id.clone(), files);
    }

    let mut targets: BTreeMap<InstallTarget, BTreeMap<String, PackageFile>> = BTreeMap::new();
    let mut total_files = 0usize;

    for (index, rule) in recipe.install.iter().enumerate() {
        let source_entries = staged_sources.get(&rule.from).ok_or_else(|| {
            format!(
                "Install rule #{} references missing source {}",
                index + 1,
                rule.from
            )
        })?;

        let mut matched: Vec<(String, &StagedFile)> = Vec::new();
        for file in source_entries {
            let rel = normalize_posix(&file.relative)?;
            let stripped = match rule.strip_prefix.as_deref() {
                Some(prefix) => {
                    let Some(rest) = rel.strip_prefix(prefix).and_then(|s| s.strip_prefix('/'))
                    else {
                        continue;
                    };
                    if rest.is_empty() {
                        continue;
                    }
                    rest.to_owned()
                }
                None => rel,
            };
            let included = rule.include.is_empty()
                || rule.include.iter().any(|pat| glob::matches(pat, &stripped));
            if !included {
                continue;
            }
            if rule.exclude.iter().any(|pat| glob::matches(pat, &stripped)) {
                continue;
            }
            matched.push((stripped, file));
        }

        if matched.is_empty() {
            if rule.optional {
                continue;
            }
            return Err(format!(
                "Install rule #{} (from '{}') matched no files",
                index + 1,
                rule.from
            ));
        }
        if rule.rename.is_some() && matched.len() != 1 {
            return Err(format!(
                "Install rule #{} uses rename but matched {} files (expected 1)",
                index + 1,
                matched.len()
            ));
        }

        let bucket = targets.entry(rule.target).or_default();
        for (stripped, file) in matched {
            let dest_rel = match (&rule.into, &rule.rename) {
                (Some(into), Some(rename)) => format!("{into}/{rename}"),
                (None, Some(rename)) => rename.clone(),
                (Some(into), None) => format!("{into}/{stripped}"),
                (None, None) => stripped,
            };
            validate_dest_path(&dest_rel)?;
            let key = dest_rel.to_ascii_lowercase();
            let entry = PackageFile {
                relative: PathBuf::from(&dest_rel),
                staged: file.path.clone(),
                size: file.size,
            };
            match bucket.entry(key) {
                std::collections::btree_map::Entry::Occupied(mut occupied) => {
                    match rule.on_conflict {
                        ConflictPolicy::Error => {
                            return Err(format!(
                                "Duplicate assembled path in {:?}: {dest_rel}",
                                rule.target
                            ));
                        }
                        ConflictPolicy::Replace => {
                            occupied.insert(entry);
                        }
                    }
                }
                std::collections::btree_map::Entry::Vacant(vacant) => {
                    total_files += 1;
                    if total_files > MAX_ASSEMBLED_FILES {
                        return Err(format!(
                            "Assembled CUR package exceeds {MAX_ASSEMBLED_FILES} files"
                        ));
                    }
                    vacant.insert(entry);
                }
            }
        }
    }

    let mut files_by_target = BTreeMap::new();
    for (target, bucket) in targets {
        let mut files: Vec<PackageFile> = bucket.into_values().collect();
        files.sort_by(|a, b| a.relative.cmp(&b.relative));
        validate_target_files(target, &files)?;
        files_by_target.insert(target, files);
    }

    validate_kind_invariants(recipe.package.kind, &files_by_target)?;

    Ok(AssembledPayload {
        files_by_target,
        plugin_directory: recipe.plugin_directory().map(str::to_owned),
    })
}

fn validate_target_files(target: InstallTarget, files: &[PackageFile]) -> Result<(), String> {
    match target {
        InstallTarget::Config | InstallTarget::Sprites | InstallTarget::Lang => {
            for file in files {
                if has_forbidden_non_code_extension(&file.relative) {
                    return Err(format!(
                        "Executable or library file is not allowed in {target:?}: {}",
                        file.relative.display()
                    ));
                }
            }
        }
        InstallTarget::Plugins | InstallTarget::Patchers => {
            for file in files {
                if is_dll_file(&file.relative) {
                    verify_pe_magic(&file.staged, &file.relative)?;
                }
            }
        }
    }
    Ok(())
}

fn is_script_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lua") || ext.eq_ignore_ascii_case("js"))
}

fn validate_kind_invariants(
    kind: PackageKind,
    files_by_target: &BTreeMap<InstallTarget, Vec<PackageFile>>,
) -> Result<(), String> {
    let total: usize = files_by_target.values().map(Vec::len).sum();
    match kind {
        PackageKind::Mod | PackageKind::Patch | PackageKind::Fork => {
            let has_entrypoint = [InstallTarget::Plugins, InstallTarget::Patchers]
                .into_iter()
                .filter_map(|t| files_by_target.get(&t))
                .flatten()
                .any(|file| is_dll_file(&file.relative) || is_script_file(&file.relative));
            if !has_entrypoint {
                return Err(format!(
                    "CUR {kind:?} package must assemble at least one plugin/patcher DLL or script (.lua/.js)"
                ));
            }
        }
        PackageKind::Assets => {
            if total == 0 {
                return Err("CUR assets package assembled zero files".into());
            }
            for file in files_by_target.values().flatten() {
                if has_forbidden_non_code_extension(&file.relative) {
                    return Err(format!(
                        "CUR assets package must not contain executable or DLL files: {}",
                        file.relative.display()
                    ));
                }
            }
        }
        PackageKind::Localization => {
            let lang_files = files_by_target
                .get(&InstallTarget::Lang)
                .map_or(&[][..], Vec::as_slice);
            if total != 1 || lang_files.len() != 1 {
                return Err(
                    "CUR localization package must assemble exactly one top-level JSON file".into(),
                );
            }
            let only = &lang_files[0];
            if only.relative.components().count() != 1
                || !only
                    .relative
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                return Err(format!(
                    "CUR localization file must be a single .json file: {}",
                    only.relative.display()
                ));
            }
        }
        PackageKind::Metapack => {}
    }
    Ok(())
}

fn verify_pe_magic(path: &Path, display: &Path) -> Result<(), String> {
    let mut file =
        File::open(path).map_err(|error| format!("Cannot open {}: {error}", display.display()))?;
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic)
        .map_err(|_| format!("{} is not a valid Windows PE DLL", display.display()))?;
    if magic != *b"MZ" {
        return Err(format!(
            "{} is not a valid Windows PE DLL",
            display.display()
        ));
    }
    Ok(())
}

fn has_forbidden_non_code_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            FORBIDDEN_NON_CODE_EXTENSIONS
                .iter()
                .any(|bad| ext.eq_ignore_ascii_case(bad))
        })
}

fn normalize_posix(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for comp in path.components() {
        let std::path::Component::Normal(seg) = comp else {
            return Err(format!("Unsafe staged path: {}", path.display()));
        };
        let text = seg
            .to_str()
            .ok_or_else(|| format!("Non-UTF-8 staged path: {}", path.display()))?;
        parts.push(text);
    }
    if parts.is_empty() {
        return Err("Empty staged path".into());
    }
    Ok(parts.join("/"))
}

fn validate_dest_path(path: &str) -> Result<(), String> {
    if path.is_empty() || !path.split('/').all(is_safe_component) {
        return Err(format!("Unsafe assembled destination path: {path}"));
    }
    Ok(())
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "assembly unit tests use disposable fixtures"
)]
mod tests {
    use super::*;
    use crate::store::sha256_hex;
    use crate::test_support::temp_dir;
    use std::io::Write;

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) -> String {
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap();
        sha256_hex(&fs::read(path).unwrap())
    }

    #[test]
    fn assembles_nested_zip_plus_overlay_file_with_replace_policy() {
        let dir = temp_dir("cur-assemble-overlay");
        let zip_path = dir.join("upstream.zip");
        let zip_sha = write_zip(
            &zip_path,
            &[
                ("BetterHUD-1.4/BetterHUD.dll", b"MZ\x90\x00plugin"),
                ("BetterHUD-1.4/Locale/zh-CN.json", b"{\"old\":true}"),
                ("BetterHUD-1.4/Debug.pdb", b"symbols"),
            ],
        );
        let overlay_path = dir.join("zh-CN.json");
        let overlay_bytes = br#"{"new":true}"#;
        fs::write(&overlay_path, overlay_bytes).unwrap();
        let overlay_sha = sha256_hex(overlay_bytes);

        let toml = format!(
            r#"
[package]
id = "cur:local/alice/better-hud"
version = "1.4.0"
revision = 2
kind = "mod"
name = "Better HUD"
upstream = "https://github.com/author/BetterHUD"
license = "MIT"

[[sources]]
id = "up"
kind = "archive"
format = "zip"
sha256 = "{zip_sha}"
[sources.origin]
type = "https"
url = "https://github.com/author/BetterHUD/releases/download/v1.4.0/BetterHUD.zip"

[[sources]]
id = "zh"
kind = "file"
filename = "zh-CN.json"
sha256 = "{overlay_sha}"
[sources.origin]
type = "manual"
page_url = "https://example.org/zh"
filename_hint = "zh-CN.json"

[[install]]
from = "up"
strip_prefix = "BetterHUD-1.4"
exclude = ["**/*.pdb"]
target = "plugins"
directory = "BetterHUD"

[[install]]
from = "zh"
target = "plugins"
directory = "BetterHUD"
into = "Locale"
rename = "zh-CN.json"
on_conflict = "replace"
"#
        );
        let recipe = Recipe::parse_toml(&toml).unwrap();
        let sources =
            BTreeMap::from([("up".to_owned(), zip_path), ("zh".to_owned(), overlay_path)]);
        let assembled = assemble(&recipe, &sources, &dir.join("scratch")).unwrap();
        assert_eq!(assembled.plugin_directory.as_deref(), Some("BetterHUD"));
        let plugins = assembled.plugin_files();
        assert_eq!(plugins.len(), 2);
        assert_eq!(plugins[0].relative, Path::new("BetterHUD.dll"));
        assert_eq!(plugins[1].relative, Path::new("Locale/zh-CN.json"));
        assert_eq!(fs::read(&plugins[1].staged).unwrap(), overlay_bytes);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_conflict_when_policy_is_error_and_blocks_dll_in_assets() {
        let dir = temp_dir("cur-assemble-errors");
        let dll_path = dir.join("Mod.dll");
        fs::write(&dll_path, b"MZ\x90\x00").unwrap();
        let sha = sha256_hex(b"MZ\x90\x00");

        let assets_with_dll = format!(
            r#"
[package]
id = "cur:local/alice/bad-assets"
version = "1.0.0"
kind = "assets"
name = "Bad Assets"
upstream = "https://github.com/alice/bad"
license = "MIT"

[[sources]]
id = "s1"
kind = "file"
filename = "Mod.dll"
sha256 = "{sha}"
[sources.origin]
type = "https"
url = "https://github.com/alice/bad/releases/download/v1/Mod.dll"

[[install]]
from = "s1"
target = "plugins"
"#
        );
        let recipe = Recipe::parse_toml(&assets_with_dll).unwrap();
        let sources = BTreeMap::from([("s1".to_owned(), dll_path.clone())]);
        let err = assemble(&recipe, &sources, &dir.join("s1")).unwrap_err();
        assert!(err.contains("assets"), "unexpected error: {err}");

        // Case-insensitive conflict detection with default on_conflict = "error"
        let zip_path = dir.join("case.zip");
        let zip_sha = write_zip(
            &zip_path,
            &[("a/Mod.dll", b"MZ\x90\x00"), ("b/mod.dll", b"MZ\x90\x00")],
        );
        let conflict_toml = format!(
            r#"
[package]
id = "cur:local/alice/conflict"
version = "1.0.0"
kind = "mod"
name = "Conflict"
upstream = "https://github.com/alice/conflict"
license = "MIT"

[[sources]]
id = "z"
kind = "archive"
format = "zip"
sha256 = "{zip_sha}"
[sources.origin]
type = "https"
url = "https://github.com/alice/conflict/releases/download/v1/case.zip"

[[install]]
from = "z"
strip_prefix = "a"
target = "plugins"

[[install]]
from = "z"
strip_prefix = "b"
target = "plugins"
"#
        );
        let recipe = Recipe::parse_toml(&conflict_toml).unwrap();
        let sources = BTreeMap::from([("z".to_owned(), zip_path)]);
        let err = assemble(&recipe, &sources, &dir.join("s2")).unwrap_err();
        assert!(err.contains("Duplicate"), "unexpected error: {err}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn assembles_pure_assets_pack_and_flat_single_dll() {
        let dir = temp_dir("cur-assemble-flat");
        let png_path = dir.join("icon.png");
        fs::write(&png_path, b"\x89PNG\r\n\x1a\n").unwrap();
        let png_sha = sha256_hex(b"\x89PNG\r\n\x1a\n");

        let assets_toml = format!(
            r#"
[package]
id = "cur:local/alice/textures"
version = "1.0.0"
kind = "assets"
name = "Textures"
upstream = "https://github.com/alice/textures"
license = "CC0-1.0"

[[sources]]
id = "img"
kind = "file"
filename = "icon.png"
sha256 = "{png_sha}"
[sources.origin]
type = "https"
url = "https://raw.githubusercontent.com/alice/textures/main/icon.png"

[[install]]
from = "img"
target = "plugins"
directory = "AliceTextures"
"#
        );
        let recipe = Recipe::parse_toml(&assets_toml).unwrap();
        let assembled = assemble(
            &recipe,
            &BTreeMap::from([("img".to_owned(), png_path)]),
            &dir.join("s1"),
        )
        .unwrap();
        assert_eq!(assembled.plugin_directory.as_deref(), Some("AliceTextures"));
        assert_eq!(assembled.plugin_files().len(), 1);
        assert_eq!(assembled.plugin_files()[0].relative, Path::new("icon.png"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn assembles_pure_script_mods_and_rejects_non_code_mods() {
        let dir = temp_dir("cur-assemble-scripts");
        for (ext, content) in [("lua", b"print('hi')".as_slice()), ("js", b"console.log(1)")] {
            let file_name = format!("main.{ext}");
            let script_path = dir.join(&file_name);
            fs::write(&script_path, content).unwrap();
            let sha = sha256_hex(content);
            let toml = format!(
                r#"
[package]
id = "cur:local/bark/demo-{ext}"
version = "1.0.0"
kind = "mod"
name = "Bark Demo {ext}"
upstream = "https://github.com/bark/demo"
license = "MIT"

[[sources]]
id = "script"
kind = "file"
filename = "{file_name}"
sha256 = "{sha}"
[sources.origin]
type = "https"
url = "https://github.com/bark/demo/releases/download/v1/{file_name}"

[[install]]
from = "script"
target = "plugins"
directory = "BarkDemo"
"#
            );
            let recipe = Recipe::parse_toml(&toml).unwrap();
            let assembled = assemble(
                &recipe,
                &BTreeMap::from([("script".to_owned(), script_path)]),
                &dir.join(format!("s-{ext}")),
            )
            .unwrap();
            assert_eq!(assembled.plugin_files().len(), 1);
            assert_eq!(assembled.plugin_files()[0].relative, Path::new(&file_name));
        }

        let txt_path = dir.join("readme.txt");
        fs::write(&txt_path, b"not code").unwrap();
        let txt_sha = sha256_hex(b"not code");
        let bad_toml = format!(
            r#"
[package]
id = "cur:local/bark/not-code"
version = "1.0.0"
kind = "mod"
name = "Not Code"
upstream = "https://github.com/bark/not-code"
license = "MIT"

[[sources]]
id = "txt"
kind = "file"
filename = "readme.txt"
sha256 = "{txt_sha}"
[sources.origin]
type = "https"
url = "https://github.com/bark/not-code/releases/download/v1/readme.txt"

[[install]]
from = "txt"
target = "plugins"
"#
        );
        let bad_recipe = Recipe::parse_toml(&bad_toml).unwrap();
        let err = assemble(
            &bad_recipe,
            &BTreeMap::from([("txt".to_owned(), txt_path)]),
            &dir.join("s-txt"),
        )
        .unwrap_err();
        assert!(err.contains(".lua/.js"), "unexpected error: {err}");
        fs::remove_dir_all(dir).unwrap();
    }
}
