//! Bounded task log ring buffer, recent transaction history, batch queue, and redacted diagnostics.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};

use cuprum_core::cur::{CurSourceConfig, RepoCatalog, SourceOrigin};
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

#[derive(Clone)]
pub enum BatchPreviewState {
    Loading,
    Ready(BatchPreview),
}

#[derive(Clone)]
pub struct BatchPreviewEntry {
    pub item: BatchQueueItem,
    pub outcome: Result<TransactionPlan, String>,
    pub manual_hints: Vec<String>,
}

impl BatchPreviewEntry {
    pub fn has_changes(&self) -> bool {
        self.outcome.as_ref().is_ok_and(|plan| {
            plan.changes
                .iter()
                .any(|change| change.action != PackageAction::Keep)
        })
    }

    pub fn is_blocked(&self) -> bool {
        match &self.outcome {
            Err(_) => true,
            Ok(plan) => !plan.generation_active || !self.manual_hints.is_empty(),
        }
    }
}

#[derive(Clone)]
pub struct BatchPreview {
    pub profile_name: String,
    pub entries: Vec<BatchPreviewEntry>,
    pub external_hosts: BTreeSet<String>,
    pub has_mismatches: bool,
    pub generation_active: bool,
}

impl BatchPreview {
    pub fn can_execute(&self) -> bool {
        self.generation_active
            && !self.entries.is_empty()
            && self.entries.iter().all(|entry| !entry.is_blocked())
            && self.entries.iter().any(BatchPreviewEntry::has_changes)
    }

    pub fn has_blocked(&self) -> bool {
        !self.generation_active || self.entries.iter().any(BatchPreviewEntry::is_blocked)
    }
}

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
        self.batch_preview.set(None);
        if self.batch_queue.with(Vec::is_empty) {
            self.batch_confirm_open.set(false);
        }
    }

    pub fn remove_from_batch_queue(&self, key: &str) {
        self.batch_queue
            .update(|queue| queue.retain(|item| item.key != key));
        self.batch_preview.set(None);
        if self.batch_queue.with(Vec::is_empty) {
            self.batch_confirm_open.set(false);
        }
    }

    pub fn in_batch_queue(&self, key: &str) -> bool {
        self.batch_queue
            .with(|queue| queue.iter().any(|item| item.key == key))
    }

    pub fn clear_batch_queue(&self) {
        self.batch_queue.set(Vec::new());
        self.batch_preview.set(None);
        self.batch_confirm_open.set(false);
    }

    pub fn dismiss_batch_modal(&self) {
        self.batch_confirm_open.set(false);
        self.batch_preview.set(None);
    }

    /// Runs real dependency, conflict, manual-source, and Tier-2 host verification
    /// for all queued items before the user can confirm batch installation.
    pub fn preview_batch_queue(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        let items = self.batch_queue.get();
        if items.is_empty() {
            return;
        }
        let expected_keys: Vec<String> = items.iter().map(|i| i.key.clone()).collect();
        self.batch_preview.set(Some(BatchPreviewState::Loading));
        self.batch_confirm_open.set(true);
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.spawn_worker(async move {
            let preview = blocking(move || build_batch_preview(&ctx, items)).await;
            let still_matches = ui.batch_confirm_open.get()
                && ui.batch_queue.with(|q| {
                    q.len() == expected_keys.len()
                        && q.iter()
                            .zip(&expected_keys)
                            .all(|(item, key)| &item.key == key)
                });
            if !still_matches {
                return;
            }
            match preview {
                Ok(result) => ui.batch_preview.set(Some(BatchPreviewState::Ready(result))),
                Err(error) => {
                    ui.batch_confirm_open.set(false);
                    ui.batch_preview.set(None);
                    ui.notice.set(error.to_string());
                }
            }
        });
    }

    pub fn execute_batch_queue(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        let Some(BatchPreviewState::Ready(preview)) = self.batch_preview.get() else {
            return;
        };
        if !preview.can_execute() {
            return;
        }
        let approved_hosts = preview.external_hosts.clone();
        let allow_force = preview.has_mismatches;
        let items: Vec<BatchQueueItem> = preview
            .entries
            .into_iter()
            .filter(BatchPreviewEntry::has_changes)
            .map(|entry| entry.item)
            .collect();
        if items.is_empty() {
            self.clear_batch_queue();
            return;
        }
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
                let step_hosts = approved_hosts.clone();
                let outcome = blocking(move || -> Result<(), String> {
                    cuprum_core::logs::with_task_log_scope(step_id, || match item.source {
                        BatchSource::Thunderstore { id, version } => {
                            let plan = step_ctx
                                .preview_thunderstore_transaction(&id, &version)
                                .map_err(|e| e.to_string())?;
                            if !allow_force && plan.pending_mismatches().next().is_some() {
                                return Err(t!("remote.force_warning"));
                            }
                            if !plan.changes.iter().any(|c| c.action != PackageAction::Keep) {
                                return Ok(());
                            }
                            step_ctx
                                .apply_thunderstore_transaction_control(
                                    &plan,
                                    &mut |p| tracker.report(p),
                                    &step_cancel,
                                )
                                .map_err(|e| e.to_string())
                        }
                        BatchSource::Cur {
                            source,
                            catalog,
                            id,
                            version,
                        } => {
                            let plan = match &source {
                                Some(cfg) => {
                                    step_ctx.preview_cur_repo_recipe(cfg, &catalog, &id, &version)
                                }
                                None => step_ctx.preview_cur_snapshot(&catalog, &id, &version),
                            }
                            .map_err(|e| e.to_string())?;
                            if !plan
                                .cur_external_hosts
                                .iter()
                                .all(|host| step_hosts.contains(host))
                            {
                                return Err(t!("batch.host_changed"));
                            }
                            if plan
                                .cur_recipes
                                .iter()
                                .any(|recipe| !recipe.manual_sources().is_empty())
                            {
                                return Err(t!("batch.manual_blocked"));
                            }
                            if !allow_force && plan.pending_mismatches().next().is_some() {
                                return Err(t!("remote.force_warning"));
                            }
                            if !plan.changes.iter().any(|c| c.action != PackageAction::Keep) {
                                return Ok(());
                            }
                            step_ctx
                                .apply_cur_transaction(
                                    &plan,
                                    &BTreeMap::new(),
                                    &mut |p| tracker.report(p),
                                    &step_cancel,
                                )
                                .map_err(|e| e.to_string())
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

fn build_batch_preview(
    ctx: &cuprum_core::hub::HubContext,
    items: Vec<BatchQueueItem>,
) -> BatchPreview {
    let mut profile_name = String::new();
    let mut entries = Vec::with_capacity(items.len());
    let mut external_hosts = BTreeSet::new();
    let mut has_mismatches = false;
    let mut generation_active = true;

    for item in items {
        let outcome = match &item.source {
            BatchSource::Thunderstore { id, version } => ctx
                .preview_thunderstore_transaction(id, version)
                .map_err(|error| error.to_string()),
            BatchSource::Cur {
                source,
                catalog,
                id,
                version,
            } => match source {
                Some(cfg) => ctx.preview_cur_repo_recipe(cfg, catalog, id, version),
                None => ctx.preview_cur_snapshot(catalog, id, version),
            }
            .map_err(|error| error.to_string()),
        };

        let mut manual_hints = Vec::new();
        if let Ok(plan) = &outcome {
            if profile_name.is_empty() {
                profile_name.clone_from(&plan.before.name);
            }
            if !plan.generation_active {
                generation_active = false;
            }
            external_hosts.extend(plan.cur_external_hosts.iter().cloned());
            if plan.pending_mismatches().next().is_some() {
                has_mismatches = true;
            }
            for source in plan
                .cur_recipes
                .iter()
                .flat_map(|recipe| recipe.manual_sources())
            {
                let hint = match &source.origin {
                    SourceOrigin::Manual { filename_hint, .. } => filename_hint.clone(),
                    SourceOrigin::Https { .. } => source.id.clone(),
                };
                manual_hints.push(hint);
            }
        }
        entries.push(BatchPreviewEntry {
            item,
            outcome,
            manual_hints,
        });
    }

    BatchPreview {
        profile_name,
        entries,
        external_hosts,
        has_mismatches,
        generation_active,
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

    #[test]
    fn batch_preview_blocks_manual_sources_errors_and_noops() {
        let before = Profile::new("Default");
        let mut after = before.clone();
        after.entries.push(ProfileEntry {
            mod_id: "DemoMod".into(),
            version: "1.0.0".into(),
            enabled: true,
            ..Default::default()
        });
        let mut active_plan = TransactionPlan::between(&before, &after).unwrap();
        active_plan.generation_active = true;
        let mut noop_plan = TransactionPlan::between(&before, &before).unwrap();
        noop_plan.generation_active = true;

        let make_item = |key: &str| BatchQueueItem {
            key: key.into(),
            name: key.into(),
            version: "1.0.0".into(),
            source_label: "CUR",
            source: BatchSource::Thunderstore {
                id: key.into(),
                version: "1.0.0".into(),
            },
        };

        let clean = BatchPreview {
            profile_name: "Default".into(),
            entries: vec![BatchPreviewEntry {
                item: make_item("ok"),
                outcome: Ok(active_plan.clone()),
                manual_hints: Vec::new(),
            }],
            external_hosts: BTreeSet::new(),
            has_mismatches: false,
            generation_active: true,
        };
        assert!(clean.can_execute());
        assert!(!clean.has_blocked());

        let with_manual = BatchPreview {
            entries: vec![BatchPreviewEntry {
                item: make_item("manual"),
                outcome: Ok(active_plan.clone()),
                manual_hints: vec!["mod.zip".into()],
            }],
            ..clean.clone()
        };
        assert!(!with_manual.can_execute());
        assert!(with_manual.has_blocked());

        let with_err = BatchPreview {
            entries: vec![BatchPreviewEntry {
                item: make_item("err"),
                outcome: Err("conflict".into()),
                manual_hints: Vec::new(),
            }],
            ..clean.clone()
        };
        assert!(!with_err.can_execute());
        assert!(with_err.has_blocked());

        let noop_only = BatchPreview {
            entries: vec![BatchPreviewEntry {
                item: make_item("noop"),
                outcome: Ok(noop_plan),
                manual_hints: Vec::new(),
            }],
            ..clean
        };
        assert!(!noop_only.can_execute());
        assert!(!noop_only.has_blocked());
    }
}
