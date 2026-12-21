//! Optional release text, rendered without loading resources from its content.

use cuprum_core::thunderstore::{DocumentKind, Version};
use nsh_base::{MarkdownOptions, text_view};
use nsh_core::prelude::*;

use crate::app_state::{DocumentState, RemoteRow, ThunderstoreDocument, Ui};
use crate::components::{PIXEL_FONT, button, choice_button, pix, scaled};
use crate::palette::*;

pub(super) fn release_text(
    ui: &Ui,
    item: ReadSignal<RemoteRow>,
    version: Memo<Option<Version>>,
    kind: Signal<Option<DocumentKind>>,
) -> (View, View) {
    let z = ui.zoom;
    let documents = ui.thunderstore_docs;
    let key = computed(move || {
        let version = version.with(|value| value.as_ref().map(|v| v.version_number.clone()))?;
        item.with(|row| {
            let package = row.thunderstore.as_ref()?;
            Some(ThunderstoreDocument {
                namespace: package.owner.clone(),
                package: package.name.clone(),
                version,
                kind: kind.get()?,
            })
        })
    });
    let loader = ui.clone();
    effect(move || {
        if let Some(key) = key.get() {
            documents.request(&loader, key);
        }
    });
    let ui = ui.clone();
    let tabs = release_tabs(z, version, kind);
    let content = view().flex_col().min_w(px(0.0)).child(dynamic(move || {
        let release = version.get()?;
        let mut body = view()
            .flex_col()
            .min_w(px(0.0))
            .gap(scaled(&z, 12.0))
            .p(scaled(&z, 12.0));
        if let Some(key) = key.get() {
            if key.kind == DocumentKind::Readme && !release.description.trim().is_empty() {
                body = body.child(pix(release.description, 12.0, TEXT_MUTED, &z));
            }
            let ui = ui.clone();
            body = body.child(dynamic(move || {
                document(&ui, key.clone(), documents.state(&key))
            }));
        } else if release.dependencies.is_empty() {
            body = body.child(pix(
                move || t!("browser.no_dependencies"),
                12.0,
                TEXT_MUTED,
                &z,
            ));
        } else {
            for dependency in release.dependencies {
                body = body.child(pix(dependency, 12.0, TEXT, &z));
            }
        }
        Some(body)
    }));
    (tabs, content)
}

fn release_tabs(
    z: Signal<u8>,
    version: Memo<Option<Version>>,
    kind: Signal<Option<DocumentKind>>,
) -> View {
    let mut tabs = view()
        .flex_row()
        .flex_wrap()
        .gap(scaled(&z, 4.0))
        .overflow_hidden();
    for (target, label) in [
        (Some(DocumentKind::Readme), "browser.readme"),
        (Some(DocumentKind::Changelog), "browser.changelog"),
        (None, "browser.dependencies"),
    ] {
        let tab = choice_button(
            &z,
            move || {
                if target.is_none() {
                    let count = version.with(|v| v.as_ref().map_or(0, |v| v.dependencies.len()));
                    t!("browser.dependencies", count = count)
                } else {
                    t!(label)
                }
            },
            move || kind.get() == target,
            move || kind.set(target),
        );
        tabs = tabs.child(view().flex_row().flex_shrink_0().child(tab).child(when(
            is_patina,
            move || {
                view()
                    .absolute()
                    .pointer_events(PointerEvents::None)
                    .left(scaled(&z, -2.0))
                    .top(scaled(&z, 6.0))
                    .w(scaled(&z, 1.0))
                    .h(scaled(&z, 14.0))
                    .bg(theme_color(BORDER_DIM))
            },
        )));
    }
    view().flex_col().p(scaled(&z, 8.0)).child(tabs)
}

fn document(ui: &Ui, key: ThunderstoreDocument, state: DocumentState) -> View {
    let z = ui.zoom;
    let mut result = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 6.0));
    match state {
        DocumentState::Loading => {
            result = result.child(pix(
                move || t!("browser.document_loading"),
                11.0,
                TEXT_MUTED,
                &z,
            ))
        }
        DocumentState::Ready(None) => {
            result = result.child(pix(
                move || t!("browser.document_missing"),
                11.0,
                TEXT_MUTED,
                &z,
            ))
        }
        DocumentState::Ready(Some(body)) => {
            result = result.child(
                text_view()
                    .markdown(Some(body))
                    .options(MarkdownOptions {
                        html: false,
                        links: false,
                        images: false,
                        math: false,
                        ..MarkdownOptions::default()
                    })
                    .selectable(true)
                    .font_family(PIXEL_FONT.family)
                    .text_size(scaled(&z, 12.0))
                    .line_height(scaled(&z, 19.0))
                    .text_color(theme_color(TEXT)),
            );
        }
        DocumentState::Failed(error) => {
            let retry = ui.clone();
            let retry = button(
                &z,
                move || t!("browser.retry"),
                true,
                move || {
                    retry.thunderstore_docs.retry(&retry, key.clone());
                },
            );
            result = result.child(super::super::feedback::failure(
                z,
                move || t!("browser.document_failed"),
                move || error.to_string(),
                Some(retry),
            ));
        }
    }
    result
}
