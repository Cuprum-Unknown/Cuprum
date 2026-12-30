//! Publish local artwork before starting any slower catalogue downloads.
use super::{CATALOGUE_PAGE_SIZE, Ui};
use cuprum_core::metadata::CoverCache;
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

const PARALLEL: usize = 4;
const PRELOAD: usize = 8;

#[derive(Default)]
struct CoverWork {
    pending: VecDeque<String>,
    busy: bool,
    revision: u64,
}

#[derive(Clone)]
pub(super) struct CatalogueCovers {
    cache: Option<Arc<CoverCache>>,
    paths: Signal<BTreeMap<String, String>>,
    work: Rc<RefCell<CoverWork>>,
}

impl CatalogueCovers {
    pub(super) fn new(cache: Option<CoverCache>) -> Self {
        Self {
            cache: cache.map(Arc::new),
            paths: signal(BTreeMap::new()),
            work: Rc::new(RefCell::new(CoverWork::default())),
        }
    }

    fn publish(&self, hits: Vec<(String, String)>) {
        if !hits.is_empty() {
            self.paths.update(|paths| paths.extend(hits));
        }
    }
}

fn missing(paths: &BTreeMap<String, String>, sources: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    sources
        .into_iter()
        .filter(|url| !paths.contains_key(url) && seen.insert(url.clone()))
        .collect()
}

fn disk_hits(cache: &CoverCache, sources: &[String]) -> Vec<(String, String)> {
    sources
        .iter()
        .filter_map(|url| cache.cached(url).map(|path| (url.clone(), path)))
        .collect()
}

impl Ui {
    pub fn catalogue_cover_path(&self, source: &str) -> Option<String> {
        self.catalogue_covers
            .paths
            .with(|paths| paths.get(source).cloned())
    }

    pub(super) fn warm_catalogue_covers(&self) {
        let covers = self.catalogue_covers.clone();
        let Some(cache) = covers.cache.clone() else {
            return;
        };
        let store: Vec<_> = self.remote_all.with_untracked(|rows| {
            rows.iter()
                .filter_map(|row| row.thunderstore.as_ref())
                .filter(|package| !package.has_nsfw_content)
                .take(CATALOGUE_PAGE_SIZE)
                .filter_map(|package| package.versions.first()?.icon.clone())
                .collect()
        });
        let community: Vec<_> = self.nexus_rows.with_untracked(|rows| {
            rows.iter()
                .filter(|row| !row.adult)
                .map(|row| (row.downloads_count, row.cover.clone()))
                .collect()
        });
        self.spawn_worker(async move {
            let found = blocking(move || {
                let mut community = community;
                community.sort_by_key(|row| std::cmp::Reverse(row.0));
                let urls: Vec<_> = community
                    .into_iter()
                    .take(CATALOGUE_PAGE_SIZE)
                    .filter_map(|(_, url)| url)
                    .collect();
                (disk_hits(&cache, &store), disk_hits(&cache, &urls))
            })
            .await;
            if let Ok((store, community)) = found {
                let preload: Vec<_> = store
                    .iter()
                    .take(PRELOAD)
                    .chain(community.iter().take(PRELOAD))
                    .map(|(_, path)| path.clone())
                    .collect();
                covers.publish(store);
                covers.publish(community);
                for path in preload {
                    let _ = prefetch_image(path).await;
                }
            }
        });
    }

    pub fn request_catalogue_covers(&self, sources: Vec<String>, download: bool) {
        let covers = self.catalogue_covers.clone();
        let Some(cache) = covers.cache.clone() else {
            return;
        };
        let page = self.page;
        let revision = {
            let mut work = covers.work.borrow_mut();
            work.revision = work.revision.wrapping_add(1);
            work.pending.clear();
            work.revision
        };
        let urls = covers.paths.with_untracked(|paths| missing(paths, sources));
        if urls.is_empty() {
            return;
        }
        self.spawn_worker(async move {
            let local = cache.clone();
            let Ok((urls, hits)) = blocking(move || {
                let hits = disk_hits(&local, &urls);
                (urls, hits)
            })
            .await
            else {
                return;
            };
            covers.publish(hits);
            if !download
                || covers.work.borrow().revision != revision
                || page.get_untracked() != crate::shell::nav::BROWSE
            {
                return;
            }
            {
                let mut work = covers.work.borrow_mut();
                work.pending = covers
                    .paths
                    .with_untracked(|paths| missing(paths, urls))
                    .into();
                if work.busy {
                    return;
                }
                work.busy = true;
            }
            while page.get_untracked() == crate::shell::nav::BROWSE {
                let mut batch = Vec::new();
                {
                    let mut work = covers.work.borrow_mut();
                    while batch.len() < PARALLEL {
                        let Some(url) = work.pending.pop_front() else {
                            break;
                        };
                        if !covers
                            .paths
                            .with_untracked(|paths| paths.contains_key(&url))
                        {
                            batch.push(url);
                        }
                    }
                }
                if batch.is_empty() {
                    break;
                }
                let cache = cache.clone();
                if let Ok(hits) = blocking(move || fetch_batch(&cache, batch)).await {
                    covers.publish(hits);
                }
            }
            covers.work.borrow_mut().busy = false;
        });
    }
}

fn fetch_batch(cache: &CoverCache, batch: Vec<String>) -> Vec<(String, String)> {
    std::thread::scope(|scope| {
        batch
            .into_iter()
            .map(|url| scope.spawn(move || cache.fetch(&url).map(|path| (url, path))))
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|worker| worker.join().ok().flatten())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_and_duplicate_urls_do_not_delay_uncached_covers() {
        let paths = BTreeMap::from([("hit".to_owned(), "file:///cache".to_owned())]);
        let urls = ["hit", "b", "b", "a", "hit"].map(str::to_owned).to_vec();
        assert_eq!(missing(&paths, urls), ["b", "a"]);
        assert!(missing(&paths, vec!["hit".into()]).is_empty());
    }
}
