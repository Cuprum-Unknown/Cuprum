//! The pages behind the shell navigation; data comes from the Hub facade.

mod about;
mod bepinex;
mod cupkg;
mod delete;
mod home;
mod local;
mod localization;
mod logs;
mod mod_browser;
mod multiplayer;
mod profiles;
mod remote;
mod settings;

pub use about::about;
pub use bepinex::bepinex_overlay;
pub use delete::delete_overlay;
pub use home::hub_home;
pub use local::local_mods;
pub use localization::localization;
pub use logs::logs;
pub use mod_browser::page as mod_browser;
pub use multiplayer::multiplayer;
pub use profiles::profiles;
pub use remote::cur;
pub use settings::settings;
pub(crate) use settings::{browse_store_folder, language_button, zoom_button};
