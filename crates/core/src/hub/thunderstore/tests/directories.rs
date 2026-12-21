use super::*;

pub(super) fn archive(fixture: &Fixture, package: &Package) -> PathBuf {
    let archive = fixture.root.join("addon.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    let manifest = serde_json::to_vec(&serde_json::json!({
        "name": package.name,
        "version_number": package.versions[0].version_number,
        "dependencies": package.versions[0].dependencies,
    }))
    .unwrap();
    for (path, bytes) in [
        ("manifest.json", manifest.as_slice()),
        ("Addon.dll", DLL),
        ("Structures/Abandoned Medbay.ms2.json", b"{}".as_slice()),
        ("Structures/nested/Lab.txt", b"lab".as_slice()),
        ("Images/Map.PNG", b"image".as_slice()),
    ] {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    archive
}

#[test]
fn unrelated_data_directories_require_a_root_dll_and_only_supported_assets() {
    let payload = |paths: &[&str]| {
        plugin_payload(&StagedArchive {
            staging_root: PathBuf::new(),
            files: paths
                .iter()
                .map(|name| install::StagedFile {
                    relative: PathBuf::from(name),
                    path: PathBuf::from(name),
                    size: 1,
                })
                .collect(),
        })
    };
    for unsupported in [
        "Structures/hidden.DLL",
        "Structures/bin/tool.exe",
        "Structures/code.so",
        "Structures/load.ps1",
        "Structures/code.js",
        "Structures/file.unknown",
        "Structures/Config/data.json",
        "PaTcHeRs/file.txt",
        "core/file.txt",
        "BepInEx/other/file.txt",
        "doorstop_libs/file.txt",
        "monomod/file.txt",
        "config/settings.json",
        "root.txt",
        "plugins/other.dll",
    ] {
        assert!(
            payload(&["Main.dll", "Structures/data.txt", unsupported]).is_err(),
            "{unsupported}"
        );
    }
    assert!(payload(&["plugins/Main.dll", "Structures/data.txt"]).is_err());
    assert!(payload(&["Structures/data.json"]).is_err());
    assert!(payload(&["Main.dll", "Structures/Data.txt", "structures/data.TXT"]).is_err());
}

#[test]
fn directory_mapping_is_scoped_to_the_complete_package_identity() {
    let mut fixture = Fixture::new();
    crate::hub::profile_catalog::activate_profile_fixture(&fixture.hub, &Profile::new("Default"));
    let package = catalogue_package("Jimmyking", "Custom_Structures", "1.4.0", &[]);
    let other = catalogue_package("Other", &package.name, "1.4.0", &[]);
    let zip = archive(&fixture, &package);
    let hub = &mut fixture.hub;
    let staged = hub.stage_download(&zip, &hub.staging_root()).unwrap();
    let plan = |p: &Package| hub.plan_thunderstore(p, &p.versions[0], &staged).unwrap();
    let plugins = hub.plugins_dir().unwrap();
    assert_eq!(plan(&other).target, plugins.join(other.mod_id()));
    let mapped = plan(&package);
    assert_eq!(mapped.target, plugins.join("CustomStructures"));
    assert_eq!(mapped.mod_id, package.mod_id());
    assert_eq!(mapped.source, package.source());
    let layout = profiles::Deployment::Directory;
    for source in ["local", &other.source()] {
        assert_eq!(
            layout.target(&mapped.mod_id, source, &plugins),
            plugins.join(&mapped.mod_id)
        );
    }
    hub.check_thunderstore_plan(&mapped, &plugins).unwrap();
    hub.apply_generation_package(&mapped).unwrap();

    let plugins = hub.plugins_dir().unwrap();
    let path = plugins.join("CustomStructures");
    assert!(!plugins.join(package.mod_id()).exists());
    let data = path.join("Structures/nested/Lab.txt");
    assert_eq!(fs::read(&data).unwrap(), b"lab");
    let item = crate::mods::build_mod(&path, &[]).unwrap();
    assert_eq!(hub.set_mod_enabled(&item, false).unwrap(), 1);
    assert!(!path.exists());
    assert!(
        hub.scan_mods()
            .unwrap()
            .iter()
            .any(|item| item.disabled && item.source_path == path)
    );
    let targets = hub.local_targets();
    assert_eq!(
        hub.set_selected_mods_enabled(std::slice::from_ref(&targets[&path]), true)
            .unwrap(),
        1
    );
    assert_eq!(fs::read(&data).unwrap(), b"lab");
    assert_eq!(hub.delete_mod(&item).unwrap(), 1);
    assert!(!hub.plugins_dir().unwrap().join("CustomStructures").exists());
}

#[test]
fn mapped_directory_never_replaces_unmanaged_data_during_joint_install() {
    let mut fixture = Fixture::new();
    crate::hub::profile_catalog::activate_profile_fixture(&fixture.hub, &Profile::new("Default"));
    let package = catalogue_package("Jimmyking", "Custom_Structures", "1.4.0", &[]);
    save_catalogue(&fixture, std::slice::from_ref(&package));
    let zip = archive(&fixture, &package);
    let hub = &mut fixture.hub;
    let plugins = hub.plugins_dir().unwrap();
    let occupied = plugins.join("customstructures");
    fs::create_dir(&occupied).unwrap();
    fs::write(occupied.join("keep.txt"), b"mine").unwrap();
    let plan = hub
        .preview_thunderstore_transaction(&package.full_name, "1.4.0")
        .unwrap();
    let result = hub.apply_joint_with(&plan, |hub| {
        let staged = hub.stage_download(&zip, &hub.staging_root())?;
        let install = hub.plan_thunderstore(&package, &package.versions[0], &staged)?;
        packages::import_package(&install, &hub.store)?;
        Ok(())
    });
    assert!(
        matches!(
            result,
            Err(HubError::Profile(profiles::ProfileError::OccupiedTarget(_)))
        ),
        "{result:?}"
    );
    assert_eq!(hub.plugins_dir().unwrap(), plugins);
    assert_eq!(fs::read(occupied.join("keep.txt")).unwrap(), b"mine");
    assert!(hub.active_profile().unwrap().1.entries.is_empty());
}
