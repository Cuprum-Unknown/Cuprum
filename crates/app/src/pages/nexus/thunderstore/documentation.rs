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
) -> View {
    let z = ui.zoom;
    let kind = signal(DocumentKind::Readme);
    let documents = ui.thunderstore_docs;
    let key = computed(move || {
        let version = version.with(|value| value.as_ref().map(|v| v.version_number.clone()))?;
        item.with(|row| {
            let package = row.thunderstore.as_ref()?;
            Some(ThunderstoreDocument {
                namespace: package.owner.clone(),
                package: package.name.clone(),
                version,
                kind: kind.get(),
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
    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(scaled(&z, 6.0))
                .child(document_tab(
                    &z,
                    kind,
                    DocumentKind::Readme,
                    "browser.readme",
                ))
                .child(document_tab(
                    &z,
                    kind,
                    DocumentKind::Changelog,
                    "browser.changelog",
                )),
        )
        .child(dynamic(move || {
            let key = key.get()?;
            let state = documents.state(&key);
            Some(document(&ui, key, state))
        }))
}

fn document_tab(
    z: &Signal<u8>,
    kind: Signal<DocumentKind>,
    target: DocumentKind,
    label: &'static str,
) -> Text {
    choice_button(
        z,
        move || t!(label),
        move || kind.get() == target,
        move || kind.set(target),
    )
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
                    .line_height(scaled(&z, 17.0))
                    .text_color(theme_color(TEXT)),
            );
        }
        DocumentState::Failed(error) => {
            let retry = ui.clone();
            result = result
                .child(pix(
                    move || t!("browser.document_failed", error = error.as_str()),
                    11.0,
                    WARN,
                    &z,
                ))
                .child(view().flex_row().child(button(
                    &z,
                    move || t!("browser.retry"),
                    true,
                    move || {
                        retry.thunderstore_docs.retry(&retry, key.clone());
                    },
                )));
        }
    }
    result
}
