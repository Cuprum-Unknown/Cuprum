//! Compact catalogue rows with one primary action and explicit source alternatives.

use crate::app_state::{CheckState, RemoteRow, Ui};
use crate::components::{action_menu, action_menu_item, button, pix, pix_c, scaled};
use crate::palette::*;
use nsh_core::prelude::*;

fn frame(z: &Signal<u8>, installed: bool) -> View {
    view()
        .flex_col()
        .px(scaled(z, 10.0))
        .py(scaled(z, 9.0))
        .bg(theme_color(SURFACE))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .border_l(scaled(z, 2.0))
        .border_l_color(theme_color(if installed { ACCENT } else { BORDER_DIM }))
}

fn summary_row(z: &Signal<u8>) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(scaled(z, 8.0))
}

pub(super) fn catalogue(z: &Signal<u8>, row: &RemoteRow, ui: &Ui) -> View {
    let z = *z;
    let row = row.clone();
    let installed = row.is_installed();
    let version = row
        .installed
        .as_ref()
        .and_then(|item| item.installed_version.clone());
    let mut metadata = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(scaled(&z, 8.0));
    if installed {
        metadata = metadata.child(pix(
            move || match &version {
                Some(version) => t!("nexus.installed", version = version),
                None => t!("remote.installed_tag"),
            },
            10.0,
            ACCENT,
            &z,
        ));
    }
    let github_state = row.github.as_ref().map(|github| {
        let slug = github.repo.slug();
        let versions = ui.remote_versions;
        computed(move || versions.with(|checks| checks.get(&slug).cloned()))
    });
    if let Some(state) = github_state {
        metadata = metadata.child(pix_c(
            move || {
                let label = match state.get() {
                    None => t!("source.not_checked"),
                    Some(CheckState::Checking) => t!("source.checking"),
                    Some(CheckState::Release(release)) => release.tag,
                    Some(CheckState::Failed(_)) => t!("remote.check_failed"),
                };
                format!("GitHub · {label}")
            },
            10.0,
            theme_color_with(move || {
                if matches!(state.get(), Some(CheckState::Failed(_))) {
                    WARN
                } else {
                    TEXT_MUTED
                }
            }),
            &z,
        ));
    }
    if let Some(nexus) = &row.nexus {
        let version = nexus.version.clone();
        metadata = metadata.child(pix(
            move || format!("Nexus · {version}"),
            10.0,
            TEXT_MUTED,
            &z,
        ));
    }
    let ui = ui.clone();
    frame(&z, installed).child(
        summary_row(&z)
            .child(
                view()
                    .flex_col()
                    .flex_1()
                    .min_w(scaled(&z, 128.0))
                    .gap(scaled(&z, 4.0))
                    .child(pix(row.name().to_owned(), 13.0, TEXT, &z))
                    .child(metadata),
            )
            .child(dynamic(move || {
                operations(&z, &row, &ui, github_state.and_then(|state| state.get()))
            })),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    CheckGithub,
    InstallGithub,
    GithubRepository,
    InstallNexus,
    NexusFiles,
    NexusPage,
}

fn operations(
    z: &Signal<u8>,
    row: &RemoteRow,
    ui: &Ui,
    github_state: Option<CheckState>,
) -> Option<View> {
    let mut available = Vec::new();
    let mut github = None;
    let checking = matches!(github_state, Some(CheckState::Checking));
    if row.github.is_some() {
        let checked = matches!(github_state, Some(CheckState::Release(_)));
        github = Some(if row.is_installed() && !checked {
            Action::CheckGithub
        } else {
            Action::InstallGithub
        });
        available.extend([
            Action::CheckGithub,
            Action::InstallGithub,
            Action::GithubRepository,
        ]);
    }
    let mut nexus = None;
    if let Some(entry) = &row.nexus {
        if entry.download_id.is_some() && ui.nexus_key_saved.get() {
            available.push(Action::InstallNexus);
            nexus = Some(Action::InstallNexus);
        }
        if entry.page_url.is_some() {
            available.extend([Action::NexusFiles, Action::NexusPage]);
            nexus = nexus.or(Some(Action::NexusFiles));
        }
    }
    let primary = github.or(nexus)?;
    let preparing = ui.remote_busy.get().is_some() || ui.pending_install.get().is_some();
    let enabled = |action| match action {
        Action::InstallGithub | Action::InstallNexus => !preparing,
        Action::CheckGithub => !checking,
        _ => true,
    };
    let label = primary.label(row.is_installed(), true, checking);
    let primary_row = row.clone();
    let primary_ui = ui.clone();
    let mut actions = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .ml(auto())
        .gap(scaled(z, 6.0))
        .child(button(
            z,
            move || t!(label),
            enabled(primary),
            move || primary.run(&primary_row, &primary_ui),
        ));
    let mut secondary = available
        .into_iter()
        .filter(|action| *action != primary)
        .peekable();
    if secondary.peek().is_some() {
        let mut menu = action_menu(z, move || t!("local.row_actions"));
        for action in secondary {
            let label = action.label(row.is_installed(), false, checking);
            let row = row.clone();
            let ui = ui.clone();
            let active = enabled(action);
            menu = menu.child(
                action_menu_item(z)
                    .disabled(!active)
                    .on_select(move || action.run(&row, &ui))
                    .child(pix(
                        move || t!(label),
                        11.0,
                        if active { TEXT } else { TEXT_DIM },
                        z,
                    )),
            );
        }
        actions = actions.child(menu);
    }
    Some(actions)
}

impl Action {
    fn label(self, installed: bool, primary: bool, checking: bool) -> &'static str {
        match self {
            Self::CheckGithub if checking => "source.checking",
            Self::CheckGithub if primary => "remote.check_update",
            Self::CheckGithub => "remote.check_version",
            Self::InstallGithub if primary && installed => "remote.update",
            Self::InstallGithub if primary => "remote.install",
            Self::InstallGithub if installed => "remote.update_github",
            Self::InstallGithub => "remote.install_github",
            Self::GithubRepository => "remote.github_repository",
            Self::InstallNexus => "remote.prepare_nexus",
            Self::NexusFiles => "nexus.open_files",
            Self::NexusPage => "nexus.view_mod",
        }
    }

    fn run(self, row: &RemoteRow, ui: &Ui) {
        match self {
            Self::InstallGithub => ui.run_remote(row.clone()),
            Self::CheckGithub | Self::GithubRepository => {
                if let Some(entry) = &row.github {
                    if self == Self::CheckGithub {
                        ui.check_remote_release(entry.repo.clone());
                    } else {
                        ui.open_link(&format!("https://github.com/{}", entry.repo.slug()));
                    }
                }
            }
            Self::InstallNexus | Self::NexusFiles | Self::NexusPage => {
                if let Some(entry) = &row.nexus {
                    match self {
                        Self::InstallNexus => ui.prepare_catalogue_nexus(entry.id.clone()),
                        Self::NexusFiles => ui.open_nexus_download(entry.id.clone()),
                        _ => {
                            if let Some(url) = &entry.page_url {
                                ui.open_link(url);
                            }
                        }
                    }
                }
            }
        }
    }
}
