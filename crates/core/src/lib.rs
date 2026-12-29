//! Cuprum domain logic. No UI, no window state, no nsh dependency.

mod atomic;

pub mod bridge;
pub mod catalogs;
pub mod cur;
pub mod easytier;
pub mod game_icon;
pub mod github_gist;
pub mod hub;
pub mod install;
pub mod launch;
pub mod links;
pub mod logs;
pub mod metadata;
pub mod mods;
pub mod multiplayer;
pub mod network;
pub mod packages;
pub mod paths;
pub mod platform;
pub mod profiles;
pub mod room;
pub mod secret_store;
pub mod settings;
pub mod source_choice;
pub mod sources;
pub mod steam;
pub mod store;
pub mod thunderstore;
pub mod transactions;
pub mod version;

#[cfg(test)]
mod test_support;
