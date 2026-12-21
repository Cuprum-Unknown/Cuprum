//! One local text search for both catalogues. Never keep offsets into a refreshed directory.
use crate::app_state::{NexusModRow, RemoteRow};
use nsh_core::element::async_computed;
use nsh_core::prelude::*;
use std::{collections::HashSet, sync::Arc, time::Duration};

fn normalize(query: &str) -> String {
    query.trim().to_lowercase()
}

#[derive(PartialEq)]
struct Document {
    id: String,
    fields: [String; 3],
}

impl Document {
    fn nexus(row: &NexusModRow) -> Self {
        Self {
            id: row.id.clone(),
            fields: [
                row.name.clone(),
                row.author.clone(),
                row.description.clone(),
            ],
        }
    }

    fn store(row: &RemoteRow) -> Option<Self> {
        let package = row.thunderstore.as_ref()?;
        Some(Self {
            id: row.key.clone(),
            fields: [
                package.full_name.clone(),
                package
                    .versions
                    .first()
                    .map(|v| v.description.clone())
                    .unwrap_or_default(),
                String::new(),
            ],
        })
    }
}

#[derive(PartialEq)]
struct Index {
    nexus: Vec<Document>,
    store: Vec<Document>,
}

pub(super) struct Matches {
    pub nexus: HashSet<String>,
    pub store: HashSet<String>,
}

impl Index {
    fn search(&self, query: &str) -> Matches {
        let select = |docs: &[Document]| {
            docs.iter()
                .filter(|doc| {
                    doc.fields
                        .iter()
                        .any(|text| text.to_lowercase().contains(query))
                })
                .map(|doc| doc.id.clone())
                .collect()
        };
        Matches {
            nexus: select(&self.nexus),
            store: select(&self.store),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Search {
    active: Memo<bool>,
    results: Resource<Option<Matches>, String>,
}

impl Search {
    pub fn new(query: Signal<String>, rows: Signal<Vec<RemoteRow>>) -> Self {
        // Copy only searchable fields once per catalogue revision, never full package histories.
        let index = computed(move || {
            rows.with(|rows| {
                Arc::new(Index {
                    nexus: rows
                        .iter()
                        .filter_map(|r| r.nexus.as_ref().map(Document::nexus))
                        .collect(),
                    store: rows.iter().filter_map(Document::store).collect(),
                })
            })
        });
        let term = computed(move || query.with(|q| normalize(q)));
        let active = computed(move || term.with(|q| !q.is_empty()));
        let results = async_computed(move || {
            // Read signals before returning the future so NSH replaces superseded searches.
            let query = term.get();
            let source = (!query.is_empty()).then(|| index.get());
            async move {
                let Some(source) = source else {
                    return Ok(None);
                };
                timer(Duration::from_millis(100)).await;
                blocking(move || source.search(&query))
                    .await
                    .map(Some)
                    .map_err(|err| err.to_string())
            }
        });
        Self { active, results }
    }

    pub fn with<R>(self, f: impl FnOnce(Option<&Matches>) -> R) -> R {
        if !self.active.get() {
            return f(None);
        }
        self.results
            .with(|previous| f(previous.and_then(Option::as_ref)))
    }

    pub fn pending(self) -> bool {
        self.active.get() && self.results.loading()
    }

    pub fn failed(self) -> bool {
        self.active.get() && !self.results.loading() && self.results.with_error(|e| e.is_some())
    }

    pub fn feedback(self, z: Signal<u8>) -> impl IntoElement {
        when(
            move || self.failed(),
            move || {
                super::feedback::failure(
                    z,
                    move || t!("browser.search_failed"),
                    move || self.results.error().unwrap_or_default(),
                    Some(crate::components::button(
                        &z,
                        move || t!("browser.retry"),
                        true,
                        move || self.results.refetch(),
                    )),
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, fields: [&str; 3]) -> Document {
        Document {
            id: id.into(),
            fields: fields.map(str::to_owned),
        }
    }

    #[test]
    fn both_catalogues_match_text_without_mixing_their_ids() {
        let index = Index {
            nexus: vec![doc("1", ["Night Vision", "Aster", "Shows the map"])],
            store: vec![doc("1", ["North-Radar", "夜视地图", ""])],
        };
        let by_author = index.search(&normalize("   ASTER  "));
        assert!(by_author.nexus.contains("1"));
        assert!(by_author.store.is_empty());
        let by_description = index.search("地图");
        assert!(by_description.store.contains("1"));
        assert!(by_description.nexus.is_empty());
        assert!(index.search("map").nexus.contains("1"));
        assert!(index.search("north-radar").store.contains("1"));
        assert!(!index.search("visionaster").nexus.contains("1"));
        assert!(normalize("  ").is_empty());
    }

    #[component]
    fn Probe() -> impl IntoElement {
        let query = signal("old".to_string());
        let search = Search::new(query, signal(Vec::new()));
        search.results.mutate(Some(Matches {
            nexus: HashSet::from(["previous".to_owned()]),
            store: HashSet::new(),
        }));
        query.set("new".into());
        query.set("newer".into());
        assert!(search.with(|hits| hits.is_some_and(|h| h.nexus.contains("previous"))));
        query.set("   ".into());
        assert!(search.with(|hits| hits.is_none()));
        assert!(!search.pending());
        assert!(!search.failed());
        RAN.set(true);
        view()
    }

    thread_local! { static RAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    #[test]
    fn typing_retains_previous_hits_and_clearing_is_immediate() {
        let mut core = nsh_core::Core::new(nsh_core::ApproxTextEngine, size(px(320.), px(480.)));
        core.mount_root(&nsh_core::element::Root::of::<Probe>());
        core.commit();
        assert!(RAN.get(), "search probe did not finish");
    }
}
