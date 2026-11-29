//! Serializes documentation requests and caches them by exact release.

use std::collections::VecDeque;

use cuprum_core::thunderstore::{DocumentKind, fetch_document};
use nsh_core::prelude::*;

use super::Ui;

const CACHE_ENTRIES: usize = 24;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ThunderstoreDocument {
    pub namespace: String,
    pub package: String,
    pub version: String,
    pub kind: DocumentKind,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum DocumentState {
    Loading,
    Ready(Option<SharedString>),
    Failed(SharedString),
}

#[derive(Clone, Copy)]
pub(crate) struct ThunderstoreDocuments {
    entries: Signal<VecDeque<(ThunderstoreDocument, DocumentState)>>,
    active: Signal<Option<ThunderstoreDocument>>,
    queued: Signal<Option<ThunderstoreDocument>>,
    running: Signal<bool>,
}

impl ThunderstoreDocuments {
    pub fn new() -> Self {
        Self {
            entries: signal(VecDeque::new()),
            active: signal(None),
            queued: signal(None),
            running: signal(false),
        }
    }

    pub fn state(self, document: &ThunderstoreDocument) -> DocumentState {
        self.entries.with(|entries| {
            entries
                .iter()
                .find(|(key, _)| key == document)
                .map_or(DocumentState::Loading, |(_, state)| state.clone())
        })
    }

    pub fn retry(self, ui: &Ui, document: ThunderstoreDocument) {
        self.entries.update(|entries| {
            entries.retain(|(key, state)| {
                key != &document || !matches!(state, DocumentState::Failed(_))
            });
        });
        self.request(ui, document);
    }

    pub fn request(self, ui: &Ui, document: ThunderstoreDocument) {
        if self.contains(&document) || self.active.get_untracked().as_ref() == Some(&document) {
            self.queued.set(None);
            return;
        }
        self.queued.set(Some(document));
        if self.running.get_untracked() {
            return;
        }
        self.running.set(true);
        ui.spawn_worker(async move {
            while let Some(document) = self.queued.get_untracked() {
                self.queued.set(None);
                self.active.set(Some(document.clone()));
                let key = document.clone();
                let response = blocking(move || {
                    fetch_document(&key.namespace, &key.package, &key.version, key.kind)
                })
                .await;
                let state = match response {
                    Ok(Ok(text)) => DocumentState::Ready(text.map(SharedString::from)),
                    Ok(Err(error)) => DocumentState::Failed(error.to_string().into()),
                    Err(error) => DocumentState::Failed(error.to_string().into()),
                };
                self.entries.update(move |entries| {
                    if entries.len() == CACHE_ENTRIES {
                        entries.pop_front();
                    }
                    entries.push_back((document, state));
                });
                self.active.set(None);
            }
            self.running.set(false);
        });
    }

    fn contains(self, document: &ThunderstoreDocument) -> bool {
        self.entries
            .with_untracked(|entries| entries.iter().any(|(key, _)| key == document))
    }
}
