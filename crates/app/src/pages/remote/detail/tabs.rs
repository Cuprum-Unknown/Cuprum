//! Tab content views for a CUR package detail: description, relations, and sources/install targets.

use std::sync::Arc;

use cuprum_core::cur::{
    ArchiveKind, HostTrust, InstallRule, InstallTarget, PackageKind, Recipe, RepoCatalog,
    SourceKind, SourceOrigin, SourceSpec, hosts::classify_https_source,
};
use nsh_core::prelude::*;

use crate::app_state::{Ui, bytes_label};
use crate::components::{focus_ring, markdown, pix, scaled, wrap_row};
use crate::palette::*;

use super::super::CurPageState;
use super::{DetailTab, relation_count};

pub(super) fn tab_body(
    ui: &Ui,
    state: CurPageState,
    catalog: Arc<RepoCatalog>,
    chosen_recipe: Memo<Option<Recipe>>,
    active_tab: Signal<DetailTab>,
) -> View {
    let z = ui.zoom;
    let ui = ui.clone();
    view().flex_col().min_w(px(0.0)).child(dynamic(move || {
        let recipe = chosen_recipe.get()?;
        let content = match active_tab.get() {
            DetailTab::Description => description_tab(&ui, state, &recipe),
            DetailTab::Relations => relations_tab(&ui, state, &catalog, &recipe),
            DetailTab::Sources => sources_tab(&ui, &recipe),
        };
        Some(content.p(scaled(&z, 12.0)))
    }))
}

fn description_tab(ui: &Ui, state: CurPageState, recipe: &Recipe) -> View {
    let z = ui.zoom;
    let pkg = &recipe.package;
    let mut body = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 10.0));

    if let Some(summary) = &pkg.summary {
        let text = summary.clone();
        body = body.child(pix(move || text.clone(), 12.0, TEXT_MUTED, &z));
    }

    if let Some(desc) = &pkg.description {
        body = body.child(markdown(ui.clone(), desc.clone().into()));
    } else if pkg.summary.is_none() {
        body = body.child(pix(move || t!("cur.no_description"), 12.0, TEXT_MUTED, &z));
    }

    if !pkg.tags.is_empty() {
        let mut tags_row = wrap_row(&z, 6.0);
        for tag in &pkg.tags {
            let label = format!("#{tag}");
            let search_term = tag.clone();
            tags_row = tags_row.child(
                pix(move || label.clone(), 11.0, TEXT_MUTED, &z)
                    .px(scaled(&z, 5.0))
                    .py(scaled(&z, 2.0))
                    .bg(theme_color(SURFACE_RAISED))
                    .border(scaled(&z, 1.0))
                    .border_color(theme_color(BORDER_DIM))
                    .cursor(Cursor::Pointer)
                    .hover(|s| {
                        s.border_color(theme_color(ACCENT))
                            .text_color(theme_color(TEXT))
                    })
                    .on_press(move || {
                        state.search(&search_term);
                        if !state.wide.get() {
                            state.selection.back();
                        }
                    }),
            );
        }
        body = body.child(
            view()
                .flex_col()
                .gap(scaled(&z, 4.0))
                .pt(scaled(&z, 6.0))
                .border_t(scaled(&z, 1.0))
                .border_t_color(theme_color(BORDER_DIM))
                .child(pix(move || t!("cur.tags_heading"), 11.0, TEXT_DIM, &z))
                .child(tags_row),
        );
    }

    body
}

fn relations_tab(
    ui: &Ui,
    state: CurPageState,
    catalog: &Arc<RepoCatalog>,
    recipe: &Recipe,
) -> View {
    let z = ui.zoom;
    let rel = &recipe.relations;
    if relation_count(recipe) == 0 {
        return view().child(pix(move || t!("cur.no_relations"), 12.0, TEXT_MUTED, &z));
    }
    let mut body = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 12.0));

    if !rel.depends.is_empty() {
        let mut group = section_box(&z, "cur.relations_depends");
        for dep in &rel.depends {
            group = group.child(dependency_row(ui, state, catalog, dep, TEXT));
        }
        body = body.child(group);
    }

    if !rel.optdepends.is_empty() {
        let mut group = section_box(&z, "cur.relations_optdepends");
        for opt in &rel.optdepends {
            let reason = opt.reason.clone();
            group = group.child(
                view()
                    .flex_col()
                    .gap(scaled(&z, 2.0))
                    .child(dependency_row(ui, state, catalog, &opt.requirement, TEXT))
                    .child(pix(move || reason.clone(), 11.0, TEXT_MUTED, &z)),
            );
        }
        body = body.child(group);
    }

    if !rel.provides.is_empty() {
        let mut group = section_box(&z, "cur.relations_provides");
        for item in &rel.provides {
            let text = item.clone();
            group = group.child(pix(move || text.clone(), 11.0, TEXT_MUTED, &z));
        }
        body = body.child(group);
    }

    if !rel.conflicts.is_empty() {
        let mut group = section_box(&z, "cur.relations_conflicts");
        for item in &rel.conflicts {
            group = group.child(dependency_row(ui, state, catalog, item, WARN));
        }
        body = body.child(group);
    }

    if !rel.replaces.is_empty() {
        let mut group = section_box(&z, "cur.relations_replaces");
        for item in &rel.replaces {
            group = group.child(dependency_row(ui, state, catalog, item, TEXT_MUTED));
        }
        body = body.child(group);
    }

    body
}

fn dependency_row(
    ui: &Ui,
    state: CurPageState,
    catalog: &Arc<RepoCatalog>,
    requirement: &str,
    color: ColorRole,
) -> View {
    let z = ui.zoom;
    let pkg_id = requirement_package_id(requirement);
    let in_catalog = catalog.summary(pkg_id).is_some();
    let req_text = requirement.to_owned();
    let installed_signal = ui.cur_installed;
    let pkg_id_owned = pkg_id.to_owned();
    let pkg_id_status = pkg_id.to_owned();

    let mut row = wrap_row(&z, 6.0);
    if in_catalog {
        row = row.child(
            pix(move || req_text.clone(), 11.0, LINK, &z)
                .underline()
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_visible(focus_ring(&z))
                .role(AccessibilityRole::Button)
                .on_press(move || state.selection.open(pkg_id_owned.clone())),
        );
    } else {
        row = row.child(pix(move || req_text.clone(), 11.0, color, &z));
    }
    row.child(dynamic(move || {
        installed_signal.with(|map| {
            let entry = map.get(&pkg_id_status)?;
            let version = entry.version.clone();
            let enabled = entry.enabled;
            let text_color = if enabled { ACCENT } else { WARN };
            Some(pix(
                move || {
                    if enabled {
                        t!("nexus.installed", version = version)
                    } else {
                        t!("cur.installed_disabled", version = version)
                    }
                },
                10.0,
                text_color,
                &z,
            ))
        })
    }))
}

fn sources_tab(ui: &Ui, recipe: &Recipe) -> View {
    let z = ui.zoom;
    let mut body = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 12.0));

    if recipe.package.kind == PackageKind::Metapack && recipe.sources.is_empty() {
        return body.child(
            view()
                .p(scaled(&z, 10.0))
                .bg(theme_color(SURFACE_RAISED))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(move || t!("cur.recipe_metapack"), 12.0, TEXT_MUTED, &z)),
        );
    }

    if !recipe.sources.is_empty() {
        let mut group = section_box(&z, "cur.sources_heading");
        for source in &recipe.sources {
            group = group.child(source_card(ui, source));
        }
        body = body.child(group);
    }

    if !recipe.install.is_empty() {
        let mut group = section_box(&z, "cur.install_heading");
        for rule in &recipe.install {
            group = group.child(install_rule_row(&z, rule));
        }
        body = body.child(group);
    }

    body
}

fn source_card(ui: &Ui, source: &SourceSpec) -> View {
    let z = ui.zoom;
    let kind_text = match source.kind {
        SourceKind::Archive => {
            let fmt = match source.format {
                Some(ArchiveKind::Zip) => "ZIP",
                Some(ArchiveKind::SevenZ) => "7z",
                Some(ArchiveKind::Rar) => "RAR",
                None => "archive",
            };
            t!("cur.source_archive", format = fmt)
        }
        SourceKind::File => t!("cur.source_file"),
    };
    let size_text = source.size_bytes.map(bytes_label);
    let source_id = source.id.clone();

    let mut card = view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .p(scaled(&z, 8.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            wrap_row(&z, 6.0)
                .child(pix(move || source_id.clone(), 11.0, TEXT, &z))
                .child(pix(move || kind_text.clone(), 10.0, TEXT_MUTED, &z))
                .child(size_text.map(|sz| pix(move || sz.clone(), 10.0, TEXT_DIM, &z))),
        );

    match &source.origin {
        SourceOrigin::Https { url } => {
            let (host_label, trust_key, trust_color) = match classify_https_source(url) {
                Some((parsed, HostTrust::Tier1)) => (
                    parsed.host_str().unwrap_or_default().to_owned(),
                    "cur.host_trusted",
                    ACCENT,
                ),
                Some((parsed, HostTrust::Tier2External)) => (
                    parsed.host_str().unwrap_or_default().to_owned(),
                    "cur.host_external",
                    WARN,
                ),
                _ => (url.clone(), "cur.host_external", DANGER),
            };
            card = card.child(
                wrap_row(&z, 6.0)
                    .child(pix(move || t!(trust_key), 10.0, trust_color, &z))
                    .child(pix(move || host_label.clone(), 11.0, TEXT_MUTED, &z)),
            );
        }
        SourceOrigin::Manual {
            page_url,
            filename_hint,
            note,
        } => {
            let open_ui = ui.clone();
            let url = page_url.clone();
            let hint = filename_hint.clone();
            let mut row = wrap_row(&z, 6.0)
                .child(pix(move || t!("cur.source_manual"), 10.0, WARN, &z))
                .child(pix(move || hint.clone(), 11.0, TEXT, &z))
                .child(
                    pix(move || t!("cur.source_open_page"), 11.0, LINK, &z)
                        .underline()
                        .cursor(Cursor::Pointer)
                        .role(AccessibilityRole::Link)
                        .focusable(true)
                        .focus_visible(focus_ring(&z))
                        .on_press(move || open_ui.open_link(&url)),
                );
            if let Some(note_text) = note {
                let text = note_text.clone();
                row = row.child(pix(move || text.clone(), 11.0, TEXT_MUTED, &z));
            }
            card = card.child(row);
        }
    }

    card
}

fn install_rule_row(z: &Signal<u8>, rule: &InstallRule) -> View {
    let target_label = match rule.target {
        InstallTarget::Plugins => match &rule.directory {
            Some(dir) => t!("cur.recipe_directory", dir = dir),
            None => t!("cur.target_plugins"),
        },
        InstallTarget::Patchers => t!("cur.target_patchers"),
        InstallTarget::Config => t!("cur.target_config"),
        InstallTarget::Sprites => t!("cur.target_sprites"),
        InstallTarget::Lang => t!("cur.target_lang"),
    };
    let subpath = rule.into.clone().or_else(|| rule.rename.clone());
    let optional = rule.optional;
    let from = rule.from.clone();

    wrap_row(z, 6.0)
        .child(pix(move || target_label.clone(), 11.0, TEXT, z))
        .child(subpath.map(|path| pix(move || format!("→ {path}"), 10.0, TEXT_MUTED, z)))
        .child(pix(move || format!("({from})"), 10.0, TEXT_DIM, z))
        .child(optional.then(|| pix(move || t!("cur.target_optional"), 10.0, TEXT_DIM, z)))
}

fn section_box(z: &Signal<u8>, title_key: &'static str) -> View {
    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(z, 6.0))
        .child(pix(move || t!(title_key), 12.0, TEXT, z).role(AccessibilityRole::Header))
}

pub(super) fn requirement_package_id(requirement: &str) -> &str {
    requirement
        .split(['@', '=', '<', '>'])
        .next()
        .unwrap_or(requirement)
}
