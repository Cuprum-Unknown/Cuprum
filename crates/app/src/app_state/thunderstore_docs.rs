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

#[derive(Default)]
struct DocQueue {
    active: Option<ThunderstoreDocument>,
    queued: Option<ThunderstoreDocument>,
    running: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct ThunderstoreDocuments {
    entries: Signal<VecDeque<(ThunderstoreDocument, DocumentState)>>,
    queue: Stored<DocQueue>,
}

impl ThunderstoreDocuments {
    pub fn new() -> Self {
        Self {
            entries: signal(VecDeque::new()),
            queue: stored(DocQueue::default()),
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
        let should_spawn = self.queue.with(|queue| {
            if self.contains(&document) || queue.active.as_ref() == Some(&document) {
                queue.queued = None;
                return false;
            }
            queue.queued = Some(document);
            if queue.running {
                return false;
            }
            queue.running = true;
            true
        });
        if !should_spawn {
            return;
        }
        ui.spawn_worker(async move {
            loop {
                let next = self.queue.with(|queue| {
                    let next = queue.queued.take();
                    queue.active.clone_from(&next);
                    if next.is_none() {
                        queue.running = false;
                    }
                    next
                });
                let Some(document) = next else {
                    break;
                };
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
                self.queue.with(|queue| queue.active = None);
            }
        });
    }

    fn contains(self, document: &ThunderstoreDocument) -> bool {
        self.entries
            .with_untracked(|entries| entries.iter().any(|(key, _)| key == document))
    }
}
