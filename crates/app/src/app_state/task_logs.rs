//! Bounded task log ring buffer, recent transaction history, batch queue, and redacted diagnostics.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};

use cuprum_core::cur::{CurSourceConfig, RepoCatalog};
use cuprum_core::logs::{LogLevel, TaskLogEntry, redact_paths};
use cuprum_core::transactions::{PackageAction, TransactionPlan};
use nsh_core::prelude::*;

use super::Ui;

const MAX_LOGS_PER_TASK: usize = 200;
const MAX_HISTORY_ITEMS: usize = 12;
const DIAGNOSTIC_INFO_TAIL: usize = 30;

#[derive(Clone, PartialEq, Eq)]
pub struct TaskHistoryItem {
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub summary: String,
    pub can_rollback: bool,
}

#[derive(Clone)]
pub enum BatchSource {
    Thunderstore {
        id: String,
        version: String,
    },
    Cur {
        source: Option<CurSourceConfig>,
        catalog: Arc<RepoCatalog>,
        id: String,
        version: String,
    },
}

#[derive(Clone)]
pub struct BatchQueueItem {
    pub key: String,
    pub name: String,
    pub version: String,
    pub source_label: &'static str,
    pub source: BatchSource,
}

impl PartialEq for BatchQueueItem {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for BatchQueueItem {}

#[derive(Clone, Default)]
pub struct TaskLogStore {
    inner: Arc<Mutex<BTreeMap<String, VecDeque<TaskLogEntry>>>>,
}

impl TaskLogStore {
    pub fn push(&self, entry: TaskLogEntry) {
        let mut map = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let ring = map.entry(entry.task_id.clone()).or_default();
        if ring.len() >= MAX_LOGS_PER_TASK {
            ring.pop_front();
        }
        ring.push_back(entry);
    }

    pub fn entries(&self, task_id: &str) -> Vec<TaskLogEntry> {
        let map = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.get(task_id)
            .map(|ring| ring.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// Returns true only when a single-package transaction is safe to execute directly
/// without stopping for a manual confirmation dialog (pure additive install, 0 conflicts,
/// no external Tier-2 hosts, no manual files, active v2 generation).
pub fn is_auto_applicable(plan: &TransactionPlan) -> bool {
    if !plan.generation_active
        || !plan.cur_external_hosts.is_empty()
        || plan.pending_mismatches().next().is_some()
        || plan
            .cur_recipes
            .iter()
            .any(|recipe| !recipe.manual_sources().is_empty())
    {
        return false;
    }
    let mut active_changes = 0usize;
    for change in &plan.changes {
        match change.action {
            PackageAction::Keep => {}
            PackageAction::Install => active_changes += 1,
            PackageAction::Upgrade
            | PackageAction::Downgrade
            | PackageAction::Remove
            | PackageAction::Replace
            | PackageAction::Change => return false,
        }
    }
    active_changes > 0
}

impl Ui {
    pub fn record_task_history(
        &self,
        id: impl Into<String>,
        title: impl Into<String>,
        ok: bool,
        summary: impl Into<String>,
        can_rollback: bool,
    ) {
        let item = TaskHistoryItem {
            id: id.into(),
            title: title.into(),
            ok,
            summary: summary.into(),
            can_rollback,
        };
        self.task_history.update(|history| {
            history.insert(0, item);
            if history.len() > MAX_HISTORY_ITEMS {
                history.truncate(MAX_HISTORY_ITEMS);
            }
        });
    }

    pub fn format_task_diagnostics(
        &self,
        task_id: &str,
        title: &str,
        extra: Option<&str>,
    ) -> String {
        let settings = self.settings.get();
        let active_profile = self.profiles.rows.with(|rows| {
            rows.iter()
                .find(|row| row.active)
                .map(|row| row.name.clone())
                .unwrap_or_else(|| "None".to_owned())
        });
        let entries = self.task_logs.entries(task_id);
        let mut lines = vec![
            format!("Cuprum v{}", env!("CARGO_PKG_VERSION")),
            format!("OS: {}/{}", std::env::consts::OS, std::env::consts::ARCH),
            format!("Profile: {active_profile}"),
            format!("Task: {title} ({task_id})"),
        ];
        if let Some(extra) = extra
            && !extra.trim().is_empty()
        {
            lines.push(String::new());
            lines.push(extra.to_owned());
        }
        let warn_errors: Vec<&str> = entries
            .iter()
            .filter(|entry| matches!(entry.level, LogLevel::Warn | LogLevel::Error))
            .map(|entry| entry.line.as_str())
            .collect();
        if !warn_errors.is_empty() {
            lines.push(String::new());
            lines.push("--- WARN / ERROR ---".to_owned());
            lines.extend(warn_errors.into_iter().map(str::to_owned));
        }
        let infos: Vec<&str> = entries
            .iter()
            .filter(|entry| matches!(entry.level, LogLevel::Info | LogLevel::Activity))
            .map(|entry| entry.line.as_str())
            .collect();
        let tail_start = infos.len().saturating_sub(DIAGNOSTIC_INFO_TAIL);
        if tail_start < infos.len() {
            lines.push(String::new());
            lines.push("--- RECENT INFO ---".to_owned());
            lines.extend(infos[tail_start..].iter().map(|s| (*s).to_owned()));
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from);
        let game = (!settings.game_path.trim().is_empty()).then(|| Path::new(&settings.game_path));
        redact_paths(&lines.join("\n"), home.as_deref(), game)
    }

    pub fn toggle_batch_queue(&self, item: BatchQueueItem) {
        self.batch_queue.update(|queue| {
            if let Some(index) = queue.iter().position(|existing| existing.key == item.key) {
                queue.remove(index);
            } else {
                queue.push(item);
            }
        });
    }

    pub fn in_batch_queue(&self, key: &str) -> bool {
        self.batch_queue
            .with(|queue| queue.iter().any(|item| item.key == key))
    }

    pub fn clear_batch_queue(&self) {
        self.batch_queue.set(Vec::new());
        self.batch_confirm_open.set(false);
    }

    pub fn execute_batch_queue(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        let items = self.batch_queue.get();
        if items.is_empty() {
            return;
        }
        self.batch_confirm_open.set(false);
        self.clear_batch_queue();
        let total = items.len();
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.joint_cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let cancel = self.joint_cancel.clone();
        self.remote_busy
            .set(Some(super::state::RemoteWork::JointApply));
        self.spawn_worker(async move {
            let task_id = "batch-transaction".to_owned();
            let mut succeeded = 0usize;
            let mut failed: Vec<String> = Vec::new();
            for item in items {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let label = format!("{} {}", item.name, item.version);
                let mut tracker = super::tasks::DownloadTracker::start(label.clone());
                let step_ctx = ctx.clone();
                let step_cancel = cancel.clone();
                let step_id = task_id.clone();
                let outcome = blocking(move || {
                    cuprum_core::logs::with_task_log_scope(step_id, || match item.source {
                        BatchSource::Thunderstore { id, version } => {
                            let plan = step_ctx.preview_thunderstore_transaction(&id, &version)?;
                            step_ctx.apply_thunderstore_transaction_control(
                                &plan,
                                &mut |p| tracker.report(p),
                                &step_cancel,
                            )
                        }
                        BatchSource::Cur {
                            source,
                            catalog,
                            id,
                            version,
                        } => {
                            let plan = match &source {
                                Some(cfg) => step_ctx
                                    .preview_cur_repo_recipe(cfg, &catalog, &id, &version)?,
                                None => step_ctx.preview_cur_snapshot(&catalog, &id, &version)?,
                            };
                            step_ctx.apply_cur_transaction(
                                &plan,
                                &BTreeMap::new(),
                                &mut |p| tracker.report(p),
                                &step_cancel,
                            )
                        }
                    })
                })
                .await;
                match outcome {
                    Ok(Ok(())) => succeeded += 1,
                    Ok(Err(error)) => failed.push(format!("{label}: {error}")),
                    Err(error) => failed.push(format!("{label}: {error}")),
                }
            }
            ui.remote_busy.set(None);
            ui.refresh_mods();
            ui.profiles_refresh();
            if failed.is_empty() {
                let msg = t!("batch.completed", count = succeeded, total = total);
                ui.record_task_history(
                    &task_id,
                    t!("batch.title"),
                    true,
                    msg.clone(),
                    succeeded > 0,
                );
                ui.notice.set(msg);
            } else {
                let summary = failed.join("\n");
                ui.record_task_history(&task_id, t!("batch.title"), false, summary, succeeded > 0);
                ui.task_failed_with("batch.title", "task.reason_failed");
                ui.notice.set(t!(
                    "batch.partial_failed",
                    ok = succeeded,
                    fail = failed.len()
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuprum_core::profiles::{Profile, ProfileEntry};

    #[test]
    fn auto_apply_allows_only_clean_additive_installs() {
        let before = Profile::new("Default");
        let mut after = before.clone();
        after.entries.push(ProfileEntry {
            mod_id: "DemoMod".into(),
            version: "1.0.0".into(),
            enabled: true,
            ..Default::default()
        });
        let mut plan = TransactionPlan::between(&before, &after).unwrap();
        plan.generation_active = true;
        assert!(is_auto_applicable(&plan));

        // External host blocks auto-apply
        plan.cur_external_hosts.insert("example.org".into());
        assert!(!is_auto_applicable(&plan));
        plan.cur_external_hosts.clear();

        // Upgrade / overwrite blocks auto-apply
        let mut upgraded = after.clone();
        upgraded.entries[0].version = "1.1.0".into();
        let mut up_plan = TransactionPlan::between(&after, &upgraded).unwrap();
        up_plan.generation_active = true;
        assert!(!is_auto_applicable(&up_plan));
    }

    #[test]
    fn task_log_store_caps_per_task_entries() {
        let store = TaskLogStore::default();
        for i in 0..250 {
            store.push(TaskLogEntry {
                task_id: "t1".into(),
                level: LogLevel::Info,
                line: format!("line {i}"),
            });
        }
        let entries = store.entries("t1");
        assert_eq!(entries.len(), MAX_LOGS_PER_TASK);
        assert_eq!(entries.first().unwrap().line, "line 50");
        assert_eq!(entries.last().unwrap().line, "line 249");
    }
}
