//! Inline package preview. The shell owns scrolling; long lists are paged.

use crate::app_state::{CupkgSource, Ui};
use crate::components::{
    button, danger_button, focus_ring, panel, pix, scaled, text_input, wrap_row,
};
use crate::palette::*;
use cuprum_core::hub::CupkgPlan;
use nsh_core::prelude::*;
use std::sync::Arc;

const PAGE_SIZE: usize = 8;

fn actions(z: &Signal<u8>) -> View {
    wrap_row(z, 8.0)
}

pub(super) fn imports(ui: &Ui) -> View {
    let z = ui.zoom;
    let import = ui.clone();
    let index = ui.clone();
    actions(&z)
        .child(button(
            &z,
            move || t!("cupkg.import"),
            true,
            move || import.pick_cupkg(CupkgSource::Import),
        ))
        .child(button(
            &z,
            move || t!("cupkg.index"),
            true,
            move || index.pick_cupkg(CupkgSource::Index),
        ))
}

pub(super) fn export(ui: &Ui, name: &str) -> Text {
    let z = ui.zoom;
    let ui = ui.clone();
    let name = name.to_owned();
    button(
        &z,
        move || t!("cupkg.export"),
        true,
        move || ui.pick_cupkg(CupkgSource::Export(name.clone())),
    )
}

pub(super) fn editor(ui: &Ui) -> AnyElement {
    let ui = ui.clone();
    let z = ui.zoom;
    let draft = ui.profiles.cupkg;
    dynamic(move || {
        let Some((source, path)) = draft.source.get() else {
            return view();
        };
        let title = match source {
            CupkgSource::Index | CupkgSource::Meta(_) => "cupkg.index",
            CupkgSource::Export(_) => "cupkg.export",
            CupkgSource::Import => "cupkg.import",
        };
        let mut body = view().flex_col().gap(scaled(&z, 8.0)).child(pix(
            path.display().to_string(),
            12.0,
            TEXT_MUTED,
            &z,
        ));
        if let CupkgSource::Meta(key) = &source {
            body = body.child(pix(key.clone(), 12.0, TEXT, &z));
        }
        let export = matches!(source, CupkgSource::Export(_));
        if ui.profiles.is_busy() {
            let online = draft.cancel.get().is_some();
            let key = match (ui.cupkg_applying(), export, online) {
                (false, _, _) => "cupkg.checking",
                (true, true, _) => "cupkg.applying",
                (true, false, true) => "cupkg.downloading",
                (true, false, false) => "cupkg.importing",
            };
            body = body.child(pix(move || t!(key), 12.0, TEXT_MUTED, &z));
            if online {
                let cancelling = draft.cancelling.get();
                let label = if cancelling {
                    "cupkg.cancelling"
                } else {
                    "common.cancel"
                };
                body = body.child(actions(&z).child(button(
                    &z,
                    move || t!(label),
                    !cancelling,
                    move || draft.request_cancel(),
                )));
            }
        } else {
            if !export {
                body = body.child(pix(move || t!("cupkg.trust"), 12.0, WARN, &z));
            }
            if source == CupkgSource::Index {
                body = body.child(versions(&ui));
            } else {
                if !export {
                    body = body.child(name_input(&ui));
                }
                body = body.child(preview(&ui, export));
            }
            body = body.child(actions(&z).child(button(
                &z,
                move || t!("common.cancel"),
                true,
                move || draft.reset(),
            )));
        }
        panel(&z, move || t!(title), body)
    })
}

fn name_input(ui: &Ui) -> View {
    let z = ui.zoom;
    let draft = ui.profiles.cupkg;
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(pix(move || t!("cupkg.name"), 12.0, TEXT, &z))
        .child(
            text_input(&z)
                .label(move || t!("cupkg.name"))
                .value(draft.name)
                .on_change(move |name: &str| draft.rename(name))
                .placeholder(move || t!("profiles.name_placeholder")),
        )
}

fn versions(ui: &Ui) -> View {
    let z = ui.zoom;
    let draft = ui.profiles.cupkg;
    let error = draft.error.get();
    if !error.is_empty() {
        return retry(ui, error);
    }
    let mut list = view().flex_col().gap(scaled(&z, 8.0));
    draft.versions.with(|keys| {
        if keys.is_empty() {
            return list.child(pix(move || t!("cupkg.empty"), 12.0, TEXT_MUTED, &z));
        }
        list = list.child(pix(move || t!("cupkg.versions"), 12.0, TEXT, &z));
        for index in page_range(keys.len(), draft.page.get()) {
            let choose = ui.clone();
            let key = keys[index].clone();
            list = list.child(actions(&z).child(button(&z, key.clone(), true, move || {
                choose.choose_cupkg_version(&key);
            })));
        }
        list.child(pager(ui, keys.len()))
    })
}

fn retry(ui: &Ui, error: String) -> View {
    let z = ui.zoom;
    let retry = ui.clone();
    let mut body = view().flex_col().gap(scaled(&z, 8.0));
    if !error.is_empty() {
        body = body.child(pix(error, 12.0, DANGER, &z).role(AccessibilityRole::Alert));
    }
    body.child(actions(&z).child(button(
        &z,
        move || t!("cupkg.preview"),
        true,
        move || retry.preview_cupkg(None),
    )))
}

fn preview(ui: &Ui, export: bool) -> AnyElement {
    let ui = ui.clone();
    let z = ui.zoom;
    let draft = ui.profiles.cupkg;
    dynamic(move || {
        let Some(plan) = draft.plan.get() else {
            return retry(&ui, draft.error.get());
        };
        let mut body = summary(&ui, &plan, export);
        let count = plan.items.len() + plan.translations().len();
        if !plan.translations().is_empty() {
            body = body.child(pix(move || t!("lang.optional"), 12.0, WARN, &z));
        }
        for index in page_range(count, draft.page.get()) {
            if index < plan.items.len() {
                body = body.child(item_row(&ui, &plan, index, export));
            } else {
                let item = &plan.translations()[index - plan.items.len()];
                let mut row = actions(&z).child(
                    pix(
                        format!(
                            "{} · {} · {}",
                            t!("nav.languages"),
                            item.file,
                            &item.sha256[..12]
                        ),
                        12.0,
                        TEXT,
                        &z,
                    )
                    .max_w(percentage(1.0)),
                );
                if export {
                    let key = if item.included {
                        "cupkg.exclude"
                    } else {
                        "lang.grant"
                    };
                    let toggle = ui.clone();
                    let shown = plan.clone();
                    row = row.child(button(
                        &z,
                        move || t!(key),
                        plan.blockers.is_empty(),
                        move || toggle.preview_cupkg(Some((shown.clone(), index))),
                    ));
                }
                body = body.child(row);
            }
        }
        let enabled = plan.blockers.is_empty();
        if !enabled {
            body = body.child(retry(&ui, String::new()));
        }
        let confirm = ui.clone();
        let import_key = if plan.hosts.is_empty() {
            "cupkg.confirm_import"
        } else {
            "cupkg.confirm_download"
        };
        let apply = move || confirm.confirm_cupkg(plan.clone());
        let action = if export {
            button(&z, move || t!("cupkg.confirm_export"), enabled, apply)
        } else {
            danger_button(&z, move || t!(import_key), enabled, apply).focus_visible(focus_ring(&z))
        };
        body.child(pager(&ui, count))
            .child(
                actions(&z).child(action.accessibility_state(AccessibilityState {
                    disabled: !enabled,
                    ..AccessibilityState::default()
                })),
            )
    })
}

fn summary(ui: &Ui, plan: &CupkgPlan, export: bool) -> View {
    let z = ui.zoom;
    let name = plan.name.clone();
    let count = plan.items.len();
    let hosts = plan.hosts.join(", ");
    let mut body = view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(
            move || {
                if export {
                    t!("cupkg.save_profile", name = name)
                } else {
                    t!("cupkg.new_profile", name = name)
                }
            },
            12.0,
            WARN,
            &z,
        ))
        .child(pix(
            move || {
                if hosts.is_empty() {
                    t!("cupkg.offline")
                } else {
                    t!("cupkg.hosts", hosts = hosts)
                }
            },
            12.0,
            TEXT_MUTED,
            &z,
        ));
    let excluded = plan.excluded_resources().collect::<Vec<_>>();
    if !excluded.is_empty() {
        let names = excluded.join(", ");
        body = body.child(pix(
            move || t!("cupkg.excluded_resources", names = names),
            12.0,
            WARN,
            &z,
        ));
    }
    if !plan.blockers.is_empty() {
        let reasons = plan.blockers.join("\n");
        body = body.child(
            pix(
                move || format!("{}\n{reasons}", t!("cupkg.blocked")),
                12.0,
                DANGER,
                &z,
            )
            .role(AccessibilityRole::Alert),
        );
    }
    if export && count == 0 {
        return body;
    }
    body.child(pix(
        move || t!("cupkg.count", count = count),
        12.0,
        TEXT,
        &z,
    ))
}

fn item_row(ui: &Ui, plan: &Arc<CupkgPlan>, index: usize, export: bool) -> View {
    let z = ui.zoom;
    let item = &plan.items[index];
    let enabled = if item.enabled {
        "local.enabled"
    } else {
        "status.disabled"
    };
    let reason = if item.automatic {
        "cupkg.dependency"
    } else {
        "cupkg.direct"
    };
    let content = if item.embedded {
        "cupkg.embedded"
    } else if plan.requires_download(index) {
        "cupkg.download_required"
    } else {
        "cupkg.reference"
    };
    let identity = format!("{} · {} · {}", item.label, item.source, item.version);
    let mut row = view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .pb(scaled(&z, 8.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .child(pix(identity, 12.0, TEXT, &z))
        .child(pix(
            move || format!("{} · {} · {}", t!(enabled), t!(reason), t!(content)),
            12.0,
            TEXT_MUTED,
            &z,
        ));
    if export && plan.blockers.is_empty() && item.source == "local" {
        let toggle = ui.clone();
        let shown = plan.clone();
        let key = if item.embedded {
            "cupkg.exclude"
        } else {
            "cupkg.embed"
        };
        row = row.child(actions(&z).child(button(
            &z,
            move || t!(key),
            true,
            move || toggle.preview_cupkg(Some((shown.clone(), index))),
        )));
    }
    row
}

fn page_range(count: usize, page: usize) -> std::ops::Range<usize> {
    let start = page.min(count.saturating_sub(1) / PAGE_SIZE) * PAGE_SIZE;
    start..count.min(start + PAGE_SIZE)
}

fn pager(ui: &Ui, count: usize) -> Option<View> {
    let z = ui.zoom;
    let page = ui.profiles.cupkg.page;
    let pages = count.div_ceil(PAGE_SIZE);
    if pages <= 1 {
        return None;
    }
    let current = page.get().min(pages - 1);
    Some(
        actions(&z)
            .child(button(
                &z,
                move || t!("common.previous"),
                current > 0,
                move || page.set(current.saturating_sub(1)),
            ))
            .child(pix(
                format!("{} / {pages}", current + 1),
                12.0,
                TEXT_MUTED,
                &z,
            ))
            .child(button(
                &z,
                move || t!("common.next"),
                current + 1 < pages,
                move || page.set(current + 1),
            )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_keeps_absolute_item_indices_and_clamps_after_replanning() {
        assert_eq!(page_range(0, 0), 0..0);
        assert_eq!(page_range(12, 1), 8..12);
        assert_eq!(page_range(8, 1), 0..8);
    }
}
