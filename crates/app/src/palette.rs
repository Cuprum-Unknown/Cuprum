//! Semantic colors, TOML palettes, and reactive bindings for the app surface.

use nsh_core::prelude::*;
use toml::Table;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColorRole {
    Bg,
    Surface,
    Raised,
    Border,
    BorderDim,
    Text,
    TextMuted,
    TextDim,
    Accent,
    AccentSurface,
    AccentPress,
    Warn,
    Danger,
    Link,
    Request,
}

pub(crate) use ColorRole::{
    Accent as ACCENT, AccentPress as ACCENT_PRESS, AccentSurface as ACCENT_SURFACE, Bg as BG,
    Border as BORDER, BorderDim as BORDER_DIM, Danger as DANGER, Link as LINK,
    Raised as SURFACE_RAISED, Request as REQUEST, Surface as SURFACE, Text as TEXT,
    TextDim as TEXT_DIM, TextMuted as TEXT_MUTED, Warn as WARN,
};

const COLOR_KEYS: [&str; 15] = [
    "bg",
    "surface",
    "surface_raised",
    "border",
    "border_dim",
    "text",
    "text_muted",
    "text_dim",
    "accent",
    "accent_surface",
    "accent_press",
    "warn",
    "danger",
    "link",
    "request",
];

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    colors: [u32; COLOR_KEYS.len()],
    patina: bool,
}

impl Default for Palette {
    fn default() -> Self {
        Self::built_in(include_str!("../assets/themes/copper.toml"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Theme {
    Copper,
    Patina,
    Console,
    OneDark,
    TokyoNight,
    Custom,
}

impl Theme {
    pub(crate) const BUILT_INS: [Self; 5] = [
        Self::Copper,
        Self::Patina,
        Self::Console,
        Self::OneDark,
        Self::TokyoNight,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Copper => "copper",
            Self::Patina => "patina",
            Self::Console => "console",
            Self::OneDark => "one-dark",
            Self::TokyoNight => "tokyonight",
            Self::Custom => "custom",
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Copper => "Copper".into(),
            Self::Patina => "Patina".into(),
            Self::Console => "Console".into(),
            Self::OneDark => "One Dark".into(),
            Self::TokyoNight => "Tokyo Night".into(),
            Self::Custom => t!("settings.theme_custom"),
        }
    }

    pub(crate) fn available(custom: Option<Palette>) -> impl Iterator<Item = Self> {
        Self::BUILT_INS
            .into_iter()
            .chain(custom.map(|_| Self::Custom))
    }

    pub(crate) fn selected(id: &str, custom: Option<Palette>) -> Self {
        Self::available(custom)
            .find(|theme| theme.id() == id)
            .unwrap_or(Self::Copper)
    }

    pub(crate) fn palette(self, custom: Option<Palette>) -> Palette {
        match self {
            Self::Copper => Palette::default(),
            Self::Patina => Palette {
                patina: true,
                ..Palette::built_in(include_str!("../assets/themes/patina.toml"))
            },
            Self::Console => Palette::built_in(include_str!("../assets/themes/console.toml")),
            Self::OneDark => Palette::built_in(include_str!("../assets/themes/one-dark.toml")),
            Self::TokyoNight => Palette::built_in(include_str!("../assets/themes/tokyonight.toml")),
            Self::Custom => custom.unwrap_or_default(),
        }
    }
}

impl Palette {
    pub(crate) fn custom(raw: &str) -> Result<Self, String> {
        Self::parse(raw, Some(Self::default()))
    }

    #[expect(
        clippy::expect_used,
        reason = "built-in theme definitions are bundled with the app"
    )]
    fn built_in(raw: &str) -> Self {
        Self::parse(raw, None).expect("embedded theme contains a complete palette")
    }

    fn parse(raw: &str, fallback: Option<Self>) -> Result<Self, String> {
        let document = raw.parse::<Table>().map_err(|error| error.to_string())?;
        let colors = document
            .get("colors")
            .and_then(|value| value.as_table())
            .filter(|_| document.len() == 1)
            .ok_or_else(|| "Expected a single [colors] table.".to_owned())?;
        let mut palette = fallback.map_or([0; COLOR_KEYS.len()], |palette| palette.colors);
        for (key, value) in colors {
            let index = COLOR_KEYS
                .iter()
                .position(|name| name == key)
                .ok_or_else(|| format!("Unknown color colors.{key}."))?;
            let hex = value
                .as_str()
                .and_then(|value| value.strip_prefix('#'))
                .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .ok_or_else(|| format!("Expected #RRGGBB for colors.{key}."))?;
            palette[index] = u32::from_str_radix(hex, 16).map_err(|error| error.to_string())?;
        }
        if fallback.is_none() && colors.len() != COLOR_KEYS.len() {
            return Err("A built-in theme must define every color.".to_owned());
        }
        Ok(Self {
            colors: palette,
            patina: false,
        })
    }
}

pub(crate) fn apply_theme(palette: Palette) {
    global::<Palette>().set(palette);
}

pub(crate) fn is_patina() -> bool {
    global::<Palette>().get().patina
}

pub(crate) fn chrome() -> ColorRole {
    if is_patina() { SURFACE_RAISED } else { SURFACE }
}

pub(crate) fn chrome_hover() -> ColorRole {
    if is_patina() { SURFACE } else { SURFACE_RAISED }
}

pub(crate) fn control_edge() -> ColorRole {
    if is_patina() { BORDER_DIM } else { BORDER }
}

pub(crate) fn theme_color(role: ColorRole) -> impl Fn() -> AdaptiveColor + Clone {
    theme_color_with(move || role)
}

pub(crate) fn theme_color_with(
    role: impl Fn() -> ColorRole + Clone + 'static,
) -> impl Fn() -> AdaptiveColor + Clone {
    let palette = global::<Palette>();
    move || rgb(palette.get().colors[role() as usize]).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_palettes_have_distinct_backgrounds() {
        let backgrounds = Theme::BUILT_INS.map(|theme| theme.palette(None).colors[BG as usize]);
        assert_eq!(backgrounds, [0x0C1011, 0xEEEFEA, 0, 0x282C34, 0x1A1B26]);
        for theme in Theme::BUILT_INS {
            assert!(Theme::selected(theme.id(), None) == theme);
        }
    }

    #[test]
    fn text_stays_legible_on_interactive_surfaces() {
        for theme in [Theme::Patina, Theme::Copper] {
            let palette = theme.palette(None);
            let luminance = |role: ColorRole| {
                let rgb = palette.colors[role as usize];
                let linear = |shift: u32| {
                    let channel = f64::from((rgb >> shift) & 255) / 255.0;
                    if channel <= 0.04045 {
                        channel / 12.92
                    } else {
                        ((channel + 0.055) / 1.055).powf(2.4)
                    }
                };
                0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
            };
            for bg in [BG, SURFACE, SURFACE_RAISED, ACCENT_SURFACE, ACCENT_PRESS] {
                for fg in [
                    TEXT, TEXT_MUTED, TEXT_DIM, ACCENT, WARN, DANGER, LINK, REQUEST,
                ] {
                    let a = luminance(bg) + 0.05;
                    let b = luminance(fg) + 0.05;
                    let ratio = a.max(b) / a.min(b);
                    assert!(
                        ratio >= 4.5,
                        "{} on {} has contrast {ratio:.2}",
                        COLOR_KEYS[fg as usize],
                        COLOR_KEYS[bg as usize]
                    );
                }
            }
        }
    }
    #[test]
    fn custom_overrides_are_validated_and_inherit_copper() {
        let palette = Palette::custom("[colors]\naccent = \"#abcdef\"").unwrap();
        assert_eq!(palette.colors[ACCENT as usize], 0xABCDEF);
        assert_eq!(
            palette.colors[BG as usize],
            Palette::default().colors[BG as usize]
        );
        assert!(Palette::custom("[colors]\naccnet = \"#abcdef\"").is_err());
        assert!(Palette::custom("[colors]\naccent = \"#+fffff\"").is_err());
        assert!(Theme::selected("custom", None) == Theme::Copper);
    }

    #[test]
    fn existing_color_bindings_read_the_new_theme() {
        let runtime = nsh_core::element::reactive::Runtime::default();
        let _entered = runtime.enter();
        let background = theme_color(BG);
        let (_owner, selected) = nsh_core::element::reactive::create_root(|| signal(false));
        let control = theme_color_with(move || if selected.get() { ACCENT } else { TEXT });
        assert_eq!(background(), AdaptiveColor::from(rgb(0x0C1011)));
        let shell = theme_color_with(chrome);
        apply_theme(Theme::Patina.palette(None));
        assert_eq!(shell(), AdaptiveColor::from(rgb(0xDFE2DA)));
        apply_theme(Theme::TokyoNight.palette(None));
        assert!(chrome() == SURFACE);
        assert_eq!(background(), AdaptiveColor::from(rgb(0x1A1B26)));
        assert_eq!(control(), AdaptiveColor::from(rgb(0xC0CAF5)));
        selected.set(true);
        assert_eq!(control(), AdaptiveColor::from(rgb(0x7AA2F7)));
    }
}
