//! Nexus metadata refresh, download links and description helpers.

use super::state::Ui;
use cuprum_core::hub::{HubError, MetadataRefresh};
use nsh_core::prelude::*;

impl Ui {
    pub fn refresh_metadata(&self, force: bool) {
        if self.nexus_refreshing.get() {
            return;
        }
        self.nexus_refreshing.set(true);
        self.nexus_error.set(String::new());
        let hub = self.hub.clone();
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let fetched = ctx.fetch_metadata(force)?;
                let (refresh, metadata, scan_ctx) = {
                    let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let refresh = hub.commit_metadata(fetched);
                    let metadata = hub.metadata().to_vec();
                    let scan_ctx = hub.snapshot();
                    (refresh, metadata, scan_ctx)
                };
                let mods = scan_ctx.scan_mods().ok();
                Ok::<_, HubError>((refresh, metadata, mods))
            })
            .await;
            match result {
                Ok(Ok((refresh, metadata, mods))) => {
                    if let Some(mods) = mods {
                        ui.mods.set(mods);
                    }
                    ui.rebuild_nexus(&metadata);
                    ui.rebuild_local_rows();
                    ui.nexus_refreshing.set(false);
                    match refresh {
                        MetadataRefresh::Updated(count) => ui
                            .notice
                            .set(t!("notice.catalogue_refreshed", count = count)),
                        MetadataRefresh::NotModified => {
                            ui.notice.set(t!("notice.catalogue_current"))
                        }
                    }
                }
                Ok(Err(error)) => {
                    ui.nexus_error.set(error.to_string());
                    ui.nexus_refreshing.set(false);
                    ui.notice
                        .set(t!("notice.catalogue_refresh_failed", error = error));
                }
                Err(error) => {
                    ui.nexus_error.set(t!("notice.catalogue_worker_stopped"));
                    ui.nexus_refreshing.set(false);
                    ui.notice
                        .set(t!("notice.catalogue_refresh_failed", error = error));
                }
            }
        });
    }

    pub fn open_nexus_download(&self, mod_id: String) {
        let result = {
            let hub = self.hub();
            hub.open_nexus_download_page(&mod_id)
        };
        match result {
            Ok(()) => self.notice.set(t!("notice.opened_nexus")),
            Err(error) => self
                .notice
                .set(t!("notice.open_nexus_failed", error = error)),
        }
    }
}

impl Ui {
    pub fn set_nexus_dashboard_preferences(&self, list: bool, adult: bool) {
        let result = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.dashboard_list_view = list;
            settings.dashboard_show_adult_mods = adult;
            hub.save_settings(&settings).map(|()| settings)
        };
        match result {
            Ok(settings) => {
                self.settings.set(settings);
            }
            Err(error) => self
                .notice
                .set(t!("notice.save_settings_failed", error = error)),
        }
    }
}

pub(super) fn description_text(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    let mut source_break = false;
    while let Some(first) = rest.chars().next() {
        let marker = match first {
            '[' => ']',
            '<' => '>',
            _ => '\0',
        };
        if marker != '\0'
            && let Some(end) = rest.find(marker).filter(|end| *end < 512)
        {
            let tag = rest[1..end].trim().trim_end_matches('/').trim();
            if tag.eq_ignore_ascii_case("br") {
                if source_break && output.ends_with('\n') {
                    output.pop();
                }
                if !output.ends_with("\n\n") {
                    output.push('\n');
                }
                source_break = false;
                rest = rest[end + 1..]
                    .strip_prefix("\r\n")
                    .or_else(|| rest[end + 1..].strip_prefix('\n'))
                    .unwrap_or(&rest[end + 1..]);
                continue;
            }
            let name = tag
                .trim_start_matches('/')
                .split(['=', ' '])
                .next()
                .unwrap_or("");
            if matches!(
                name.to_ascii_lowercase().as_str(),
                "b" | "i"
                    | "u"
                    | "s"
                    | "center"
                    | "left"
                    | "right"
                    | "quote"
                    | "code"
                    | "list"
                    | "*"
                    | "color"
                    | "size"
                    | "font"
                    | "url"
                    | "img"
                    | "spoiler"
                    | "p"
                    | "a"
            ) {
                rest = &rest[end + 1..];
                continue;
            }
        }
        source_break = first == '\n';
        if first != '\r' && !(first == '\n' && output.ends_with("\n\n")) {
            output.push(first);
        }
        rest = &rest[first.len_utf8()..];
    }
    output
        .trim()
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::description_text;

    #[test]
    fn description_preserves_author_paragraphs_as_plain_text() {
        assert_eq!(
            description_text(
                "[size=4][b]Title[/b][/size]\n<br />\n<br />Use [url=https://example.com]this guide[/url] &amp; keep [custom]."
            ),
            "Title\n\nUse this guide & keep [custom]."
        );
    }
}
