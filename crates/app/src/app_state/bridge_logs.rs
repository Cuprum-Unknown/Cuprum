//! Lightweight Bridge v1.1 live BepInEx log polling, clipboard copy, and `.log` export.

use std::fs;
use std::time::Duration;

use nsh_core::element::ClipboardWrite;
use nsh_core::file_dialog::FileFilter;
use nsh_core::prelude::*;

use super::state::Ui;
use crate::shell::nav;

const FAST_POLL_MS: u64 = 250;
const IDLE_POLL_MS: u64 = 1_500;

impl Ui {
    pub(crate) fn watch_bridge_logs(&self) {
        let buffer = self.hub().bridge_logs();
        let ui = self.clone();
        self.spawn_worker(async move {
            let mut last_revision = ui.bridge_logs.get_untracked().revision;
            loop {
                let updated = {
                    let guard = buffer
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let rev = guard.revision();
                    if rev != last_revision {
                        Some((rev, guard.snapshot()))
                    } else {
                        None
                    }
                };
                if let Some((rev, snapshot)) = updated {
                    last_revision = rev;
                    ui.bridge_logs.set(snapshot);
                }
                let on_logs_page = ui.page.get_untracked() == nav::LOGS;
                let connected = ui.bridge.with_untracked(|b| b.status.session.is_some());
                let delay = if on_logs_page && connected {
                    FAST_POLL_MS
                } else {
                    IDLE_POLL_MS
                };
                timer(Duration::from_millis(delay)).await;
            }
        });
    }

    pub fn clear_bridge_logs(&self) {
        let buffer = self.hub().bridge_logs();
        let snapshot = {
            let mut guard = buffer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.clear();
            guard.snapshot()
        };
        self.bridge_logs.set(snapshot);
        self.notice.set(t!("logs.cleared_notice"));
    }

    pub fn copy_bridge_logs(&self, text: String) {
        if text.is_empty() {
            return;
        }
        let notice = self.notice;
        let write = set_clipboard_text(text);
        self.spawn_worker(async move {
            let key = match write.await {
                ClipboardWrite::Written | ClipboardWrite::Requested => "logs.copy_done",
                ClipboardWrite::Failed => "logs.copy_failed",
            };
            notice.set(t!(key));
        });
    }

    pub fn export_bridge_logs(&self, text: String) {
        if text.is_empty() {
            return;
        }
        let notice = self.notice;
        let picked = file_dialog()
            .file_name("cuprum-bepinex.log")
            .filter(FileFilter::new("Log", ["log", "txt"]))
            .title(t!("logs.export_title"))
            .save_file();
        self.spawn_worker(async move {
            match picked.await {
                Ok(Some(mut path)) => {
                    if path.extension().is_none() {
                        path.set_extension("log");
                    }
                    let save_path = path.clone();
                    match blocking(move || fs::write(&save_path, text.as_bytes())).await {
                        Ok(Ok(())) => {
                            notice.set(t!("logs.export_done", path = path.display().to_string()));
                        }
                        Ok(Err(error)) => {
                            notice.set(t!("logs.export_failed", error = error.to_string()));
                        }
                        Err(error) => {
                            notice.set(t!("logs.export_failed", error = error.to_string()));
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    notice.set(t!("common.file_picker_failed", error = error.to_string()));
                }
            }
        });
    }
}
