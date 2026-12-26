use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::install::PackageFile;

struct Case {
    root: PathBuf,
    appdata: PathBuf,
    plugins: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "cuprum-packages-{name}-{}-{stamp}",
            std::process::id()
        ));
        let appdata = root.join("appdata");
        let game = root.join("game");
        let plugins = game.join("Plugins");
        fs::create_dir_all(&plugins).unwrap();
        Self {
            root,
            appdata,
            plugins,
        }
    }

    fn plan(
        &self,
        mod_id: &str,
        version: &str,
        target: PathBuf,
        previous: Option<PathBuf>,
        files: Vec<(&str, &[u8])>,
        single: bool,
    ) -> PackagePlan {
        let staging = self.root.join("staging").join(mod_id);
        let mut packaged = Vec::new();
        for (relative, bytes) in files {
            let staged = staging.join(relative);
            fs::create_dir_all(staged.parent().unwrap()).unwrap();
            fs::write(&staged, bytes).unwrap();
            packaged.push(PackageFile {
                staged,
                relative: PathBuf::from(relative),
                size: bytes.len() as u64,
            });
        }
        PackagePlan {
            mod_id: mod_id.to_owned(),
            version: version.to_owned(),
            source: "test".to_owned(),
            dependencies: Vec::new(),
            target_existed: target.exists(),
            target,
            previous,
            managed_previous: None,
            replacement: None,
            staging,
            files: packaged,
            single,
            plugin_directory: None,
            layout_version: None,
            warnings: Vec::new(),
        }
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn package_preview_uses_the_prepared_target_state() {
    let case = Case::new("preview-target");
    let target = case.plugins.join("Sample.dll");
    let plan = case.plan(
        "sample",
        "1.0",
        target.clone(),
        None,
        vec![("Sample.dll", b"dll")],
        true,
    );
    assert_eq!(plan.preview().files[0].action, FileAction::Create);

    fs::write(&target, b"other").unwrap();

    assert_eq!(plan.preview().files[0].action, FileAction::Create);
    let replacement = case.plan(
        "sample",
        "1.0",
        target,
        None,
        vec![("Sample.dll", b"dll")],
        true,
    );
    assert_eq!(replacement.preview().files[0].action, FileAction::Replace);
}

#[test]
fn import_rechecks_staging_and_stored_payload_before_reuse() {
    let case = Case::new("reuse");
    let store = Store::new(case.appdata.join("Store"));
    let plan = case.plan(
        "sample",
        "1.0",
        case.plugins.join("Sample.dll"),
        None,
        vec![("Sample.dll", b"original")],
        true,
    );
    let first = import_package(&plan, &store).unwrap();
    assert_eq!(first, import_package(&plan, &store).unwrap());
    fs::write(&plan.files[0].staged, b"conflict").unwrap();
    assert!(matches!(
        import_package(&plan, &store),
        Err(PackageError::PayloadConflict { .. })
    ));
    fs::write(&plan.files[0].staged, b"original").unwrap();
    fs::write(
        store.resolve("sample", "1.0").unwrap().join("Sample.dll"),
        b"modified",
    )
    .unwrap();
    assert!(matches!(
        import_package(&plan, &store),
        Err(PackageError::StoreChanged(_))
    ));
}
