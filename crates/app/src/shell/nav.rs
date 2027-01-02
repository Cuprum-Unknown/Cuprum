//! Sidebar contents as flat semantic sections: identity, grouping and content renderer.

use nsh_core::prelude::*;

use super::icon_masks;
use crate::app_state::Ui;
use crate::pages;

pub const HOME: &str = "home";
pub const LOCAL: &str = "local";
pub const BROWSE: &str = "browse";
pub const CUR: &str = "cur";
pub const PROFILES: &str = "profiles";
pub const LANGUAGES: &str = "languages";
pub const MULTIPLAYER: &str = "multiplayer";
pub const LOGS: &str = "logs";
pub const SETTINGS: &str = "settings";
pub const ABOUT: &str = "about";
pub const LAUNCH: &str = "launch";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Top,
    Mods,
    Tools,
    Footer,
}

impl NavSection {
    pub fn label_key(self) -> Option<&'static str> {
        match self {
            Self::Top | Self::Footer => None,
            Self::Mods => Some("nav.section_mods"),
            Self::Tools => Some("nav.section_tools"),
        }
    }
}

pub struct NavEntry {
    pub id: &'static str,
    pub key: &'static str,
    pub icon: [u16; 16],
    pub section: NavSection,
    pub kind: NavKind,
}

pub enum NavKind {
    Page(fn(&Ui) -> AnyElement),
    Action(fn(&Ui)),
}

fn launch(ui: &Ui) {
    ui.launch_game();
}

fn home(ui: &Ui) -> AnyElement {
    pages::hub_home(ui).into_element()
}

fn local(ui: &Ui) -> AnyElement {
    pages::local_mods(ui).into_element()
}

fn browse(ui: &Ui) -> AnyElement {
    pages::mod_browser(ui).into_element()
}

fn cur(ui: &Ui) -> AnyElement {
    pages::cur(ui).into_element()
}

fn profiles(ui: &Ui) -> AnyElement {
    pages::profiles(ui).into_element()
}

fn languages(ui: &Ui) -> AnyElement {
    pages::localization(ui).into_element()
}

fn multiplayer(ui: &Ui) -> AnyElement {
    pages::multiplayer(ui).into_element()
}

fn logs(ui: &Ui) -> AnyElement {
    pages::logs(ui).into_element()
}

fn settings(ui: &Ui) -> AnyElement {
    pages::settings(ui).into_element()
}

fn about(ui: &Ui) -> AnyElement {
    pages::about(ui).into_element()
}

pub static NAV: [NavEntry; 10] = [
    NavEntry {
        id: HOME,
        key: "nav.hub_home",
        icon: icon_masks::HOME_16,
        section: NavSection::Top,
        kind: NavKind::Page(home),
    },
    NavEntry {
        id: LOCAL,
        key: "nav.local_mods",
        icon: icon_masks::LOCAL_16,
        section: NavSection::Mods,
        kind: NavKind::Page(local),
    },
    NavEntry {
        id: BROWSE,
        key: "nav.mod_browser",
        icon: icon_masks::REMOTE_16,
        section: NavSection::Mods,
        kind: NavKind::Page(browse),
    },
    NavEntry {
        id: CUR,
        key: "nav.cur",
        icon: icon_masks::CUR_16,
        section: NavSection::Mods,
        kind: NavKind::Page(cur),
    },
    NavEntry {
        id: PROFILES,
        key: "nav.profiles",
        icon: icon_masks::PROFILES_16,
        section: NavSection::Mods,
        kind: NavKind::Page(profiles),
    },
    NavEntry {
        id: LANGUAGES,
        key: "nav.languages",
        icon: icon_masks::LANGUAGES_16,
        section: NavSection::Tools,
        kind: NavKind::Page(languages),
    },
    NavEntry {
        id: MULTIPLAYER,
        key: "nav.multiplayer",
        icon: icon_masks::MULTIPLAYER_16,
        section: NavSection::Tools,
        kind: NavKind::Page(multiplayer),
    },
    NavEntry {
        id: LOGS,
        key: "nav.logs",
        icon: icon_masks::LOGS_16,
        section: NavSection::Tools,
        kind: NavKind::Page(logs),
    },
    NavEntry {
        id: SETTINGS,
        key: "nav.settings",
        icon: icon_masks::SETTINGS_16,
        section: NavSection::Footer,
        kind: NavKind::Page(settings),
    },
    NavEntry {
        id: ABOUT,
        key: "nav.about",
        icon: icon_masks::ABOUT_16,
        section: NavSection::Footer,
        kind: NavKind::Page(about),
    },
];

pub static LAUNCH_ENTRY: NavEntry = NavEntry {
    id: LAUNCH,
    key: "topbar.launch",
    icon: icon_masks::LAUNCH_16,
    section: NavSection::Footer,
    kind: NavKind::Action(launch),
};

pub fn visible_in_sidebar(entry: &NavEntry, developer_mode: bool) -> bool {
    entry.id != LOGS || developer_mode
}

pub fn title(id: &str) -> String {
    match NAV.iter().find(|entry| entry.id == id) {
        Some(entry) => {
            let key = entry.key;
            t!(key)
        }
        None => t!("nav.settings"),
    }
}
