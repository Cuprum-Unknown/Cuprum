//! Presentation for the dedicated bridge component on the local mods page.

use std::path::{Path, PathBuf};

use cuprum_core::bridge::BRIDGE_GUID;
use cuprum_core::bridge::install::{CORE_FILE, PLUGIN_FILE};
use cuprum_core::hub::BridgeInstallStatus;
use nsh_base::tooltip;
use nsh_core::EllipsizeMode;
use nsh_core::prelude::*;

use crate::app_state::{LocalModRow, Ui, bridge_color, bridge_text};
use crate::components::{button, danger_button, pix, pix_c, scaled, wrap_row};
use crate::palette::*;

pub(super) fn is_bridge_row(row: &LocalModRow, status: Option<&BridgeInstallStatus>) -> bool {
    if row
        .item
        .guid
        .as_deref()
        .is_some_and(|guid| guid.eq_ignore_ascii_case(BRIDGE_GUID))
    {
        return true;
    }
    if let Some(status) = status
        && status.installed
        && row.item.source_path == status.target
        && has_bridge_pair(&status.target, &row.item.dll_paths, row.item.disabled)
    {
        return true;
    }
    row.item
        .source_path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("CuprumBridge"))
        && has_bridge_pair(
            &row.item.source_path,
            &row.item.dll_paths,
            row.item.disabled,
        )
}

fn has_bridge_pair(target: &Path, files: &[PathBuf], disabled: bool) -> bool {
    let suffix = if disabled { ".disabled" } else { "" };
    files.len() == 2
        && files.contains(&target.join(format!("{PLUGIN_FILE}{suffix}")))
        && files.contains(&target.join(format!("{CORE_FILE}{suffix}")))
}

pub(super) fn bridge_section(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let snapshot = ui.bridge;
    let feedback = ui.bridge_install_text;
    let status = ui.bridge_install;
    let state = ui.clone();
    let row_controls = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .px(scaled(&z, 9.0))
        .py(scaled(&z, 8.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .border_l(scaled(&z, 2.0))
        .border_l_color(theme_color(LINK))
        .child(
            wrap_row(&z, 8.0)
                .items_center()
                .child(pix(move || t!("local.bridge_title"), 12.0, TEXT, &z).max_w(percentage(1.0)))
                .child(
                    pix(move || t!("local.bridge_component"), 10.0, LINK, &z)
                        .max_w(percentage(1.0)),
                ),
        )
        .child(pix(move || install_state(&state), 11.0, TEXT, &z))
        .child(pix_c(
            move || bridge_text(snapshot.get()),
            10.0,
            theme_color_with(move || bridge_color(&snapshot.get())),
            &z,
        ))
        .child(pix(
            move || t!("local.bridge_description"),
            10.0,
            TEXT_MUTED,
            &z,
        ))
        .child(pix(
            move || t!("local.bridge_bulk_scope"),
            10.0,
            TEXT_MUTED,
            &z,
        ))
        .child(when(
            move || status.get().is_some(),
            move || {
                let path = move || {
                    status
                        .get()
                        .map_or_else(String::new, |s| s.target.display().to_string())
                };
                pix(path, 10.0, TEXT_MUTED, &z)
                    .number_of_lines(1)
                    .text_overflow(EllipsizeMode::Middle)
                    .tooltip(tooltip().child(pix(path, 11.0, TEXT, &z)))
            },
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(scaled(&z, 6.0))
                .child(install_button(&z, ui))
                .child(dynamic(move || bridge_row_actions(&z, &row_controls))),
        )
        .child(when(
            move || !feedback.get().is_empty(),
            move || pix(move || feedback.get(), 10.0, TEXT_MUTED, &z),
        ))
}

fn bridge_row_actions(z: &Signal<u8>, ui: &Ui) -> View {
    let status = ui.bridge_install.get();
    let row = ui
        .local_rows
        .get()
        .into_iter()
        .find(|row| is_bridge_row(row, status.as_ref()) && row.target.is_some());
    let Some(row) = row else {
        return view();
    };
    let busy = ui.mod_files_busy() || ui.profiles.is_busy() || ui.bridge_install_busy.get();
    let enable = row.item.disabled;
    let toggle_label = if enable {
        "common.enable"
    } else {
        "common.disable"
    };
    let toggle_key = row.focus_key();
    let toggle_ui = ui.clone();
    let remove_key = row.focus_key();
    let remove_ui = ui.clone();
    wrap_row(z, 6.0)
        .child(button(
            z,
            move || t!(toggle_label),
            !busy,
            move || toggle_ui.set_mod_enabled(toggle_key.clone(), enable),
        ))
        .child(danger_button(
            z,
            move || t!("common.remove"),
            !busy,
            move || remove_ui.request_delete_mod(remove_key.clone()),
        ))
}

fn install_state(ui: &Ui) -> String {
    let status = ui.bridge_install.get();
    let disabled = ui
        .local_rows
        .get()
        .iter()
        .any(|row| row.item.disabled && is_bridge_row(row, status.as_ref()));
    let label = ui.bridge_install_label();
    if disabled {
        t!("local.bridge_installed_disabled", installed = label)
    } else {
        label
    }
}

fn install_button(z: &Signal<u8>, ui: &Ui) -> impl IntoElement {
    let z = *z;
    let busy = ui.bridge_install_busy;
    let controls = ui.clone();
    let status = ui.bridge_install;
    let action = ui.clone();
    when(
        move || busy.get(),
        move || button(&z, move || t!("local.bridge_installing"), false, || {}),
    )
    .otherwise(move || {
        let controls = controls.clone();
        let action = action.clone();
        let label = move || {
            if status.get().is_some_and(|status| status.installed) {
                t!("local.bridge_reinstall")
            } else {
                t!("local.bridge_install")
            }
        };
        when(
            move || !controls.mod_files_busy() && !controls.profiles.is_busy(),
            move || {
                let action = action.clone();
                button(&z, label, true, move || action.start_bridge_install())
            },
        )
        .otherwise(move || button(&z, label, false, || {}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuprum_core::mods::{InstalledMod, ModStatus};

    fn make_row(
        path: &str,
        dlls: Vec<PathBuf>,
        guid: Option<&str>,
        managed: bool,
        disabled: bool,
    ) -> LocalModRow {
        LocalModRow {
            key: path.into(),
            loaded: false,
            managed,
            legacy_github: false,
            target: None,
            item: InstalledMod {
                name: "CuprumBridge.Core".into(),
                source_path: path.into(),
                author: None,
                guid: guid.map(str::to_owned),
                disabled,
                status: ModStatus::Unlisted,
                metadata_id: None,
                thunderstore_package: None,
                thunderstore_deprecated: false,
                dll_paths: dlls,
                declared_dependencies: vec![],
                missing_dependencies: vec![],
                incompatible_with: vec![],
                modified_at: None,
                expected_modified_at: None,
                nexus_url: None,
                description: None,
                installed_version: None,
                assembly_version: None,
                bepinex_version: None,
                expected_version: None,
            },
        }
    }

    #[test]
    fn groups_only_the_complete_pair_under_the_install_target() {
        let target = Path::new("BepInEx/plugins/CuprumBridge");
        let plugin = target.join(PLUGIN_FILE);
        let core = target.join(CORE_FILE);

        assert!(has_bridge_pair(
            target,
            &[plugin.clone(), core.clone()],
            false
        ));
        assert!(!has_bridge_pair(
            target,
            std::slice::from_ref(&plugin),
            false
        ));
        assert!(!has_bridge_pair(
            target,
            &[plugin.clone(), core, target.join("Other.dll")],
            false
        ));
        assert!(!has_bridge_pair(
            target,
            &[plugin, PathBuf::from(CORE_FILE)],
            false
        ));
        assert!(has_bridge_pair(
            target,
            &[
                target.join(format!("{PLUGIN_FILE}.disabled")),
                target.join(format!("{CORE_FILE}.disabled"))
            ],
            true
        ));
    }

    #[test]
    fn matches_both_unmanaged_and_cur_managed_bridge_rows() {
        let target = PathBuf::from("BepInEx/plugins/CuprumBridge");
        let pair = vec![target.join(PLUGIN_FILE), target.join(CORE_FILE)];
        let status = BridgeInstallStatus {
            installed: true,
            version: Some("0.1.0".into()),
            target: target.clone(),
        };

        let unmanaged = make_row(
            "BepInEx/plugins/CuprumBridge",
            pair.clone(),
            None,
            false,
            false,
        );
        assert!(is_bridge_row(&unmanaged, Some(&status)));

        let cur_managed_by_pair = make_row("BepInEx/plugins/CuprumBridge", pair, None, true, false);
        assert!(is_bridge_row(&cur_managed_by_pair, Some(&status)));
        assert!(is_bridge_row(&cur_managed_by_pair, None));

        let cur_managed_by_guid = make_row(
            "BepInEx/plugins/OtherDir",
            vec![],
            Some(BRIDGE_GUID),
            true,
            false,
        );
        assert!(is_bridge_row(&cur_managed_by_guid, None));

        let unrelated = make_row(
            "BepInEx/plugins/SomeMod",
            vec![PathBuf::from("BepInEx/plugins/SomeMod/SomeMod.dll")],
            Some("com.example.somemod"),
            true,
            false,
        );
        assert!(!is_bridge_row(&unrelated, Some(&status)));
    }
}
