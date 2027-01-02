//! Shared app state, Hub-backed actions and background work.

mod bepinex;
mod bridge;
mod bridge_install;
mod bridge_logs;
mod covers;
mod cupkg;
mod cur;
mod delete;
mod dev_mods;
mod github;
mod install;
mod local_import;
mod localization;
mod mods;
mod multiplayer;
mod multiplayer_bridge;
mod multiplayer_rules;
mod nexus;
mod profiles;
mod remote;
mod reports;
mod rollback;
mod rows;
mod state;
mod task_issues;
mod task_logs;
mod tasks;
mod thunderstore_docs;

pub(crate) use bridge::{bridge_color, bridge_text};
pub(crate) use cupkg::CupkgSource;
pub(crate) use cur::{CurInstalled, CurPackageState, CurSourceKey};
pub(crate) use mods::prune_selection;
pub(crate) use multiplayer::{MpBusy, MultiplayerUi, busy_key};
pub(crate) use multiplayer_rules::{
    GamePhase, HOST_ADDRESS, detected_port, game_address, game_status_key, host_port,
    port_mismatch, port_source_key,
};
pub(crate) use profiles::ProfileRow;
pub(crate) use remote::{RemoteFilter, RemoteRow};
pub(crate) use reports::{Operation, Stage};
pub(crate) use rows::{CATALOGUE_PAGE_SIZE, LocalModRow, NexusModRow, catalogue_page_count};
pub(crate) use state::Ui;
pub(crate) use task_logs::{
    BatchPreview, BatchPreviewState, BatchQueueItem, BatchSource, is_auto_applicable,
};
pub(crate) use tasks::{
    TaskAction, TaskCard, TaskKind, TaskProgress, TaskSection, attention_count, bytes_label, cards,
};
pub(crate) use thunderstore_docs::{DocumentState, ThunderstoreDocument};
