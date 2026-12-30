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
    Divider,
    Text,
    TextMuted,
    TextDim,
    Accent,
    AccentSurface,
    AccentPress,
    OnAccent,
    InverseBg,
    InverseFg,
    Success,
    Info,
    Warn,
    Danger,
    OnDanger,
    Link,
    Request,
}

pub(crate) use ColorRole::{
    Accent as ACCENT, AccentPress as ACCENT_PRESS, AccentSurface as ACCENT_SURFACE, Bg as BG,
    Border as BORDER, BorderDim as BORDER_DIM, Danger as DANGER, Divider as DIVIDER, Info as INFO,
    InverseBg as INVERSE_BG, InverseFg as INVERSE_FG, Link as LINK, OnAccent as ON_ACCENT,
    OnDanger as ON_DANGER, Raised as SURFACE_RAISED, Request as REQUEST, Success as SUCCESS,
    Surface as SURFACE, Text as TEXT, TextDim as TEXT_DIM, TextMuted as TEXT_MUTED, Warn as WARN,
};

const COLOR_KEYS: [&str; 22] = [
    "bg",
    "surface",
    "surface_raised",
    "border",
    "border_dim",
    "divider",
    "text",
    "text_muted",
    "text_dim",
    "accent",
    "accent_surface",
    "accent_press",
    "on_accent",
    "inverse_bg",
    "inverse_fg",
    "success",
    "info",
    "warn",
    "danger",
    "on_danger",
    "link",
    "request",
];

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    colors: [u32; COLOR_KEYS.len()],
}

impl Default for Palette {
    fn default() -> Self {
        Self::built_in(include_str!("../assets/themes/console.toml"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Theme {
    Console,
    OneDark,
    Custom,
}

impl Theme {
    pub(crate) const BUILT_INS: [Self; 2] = [Self::Console, Self::OneDark];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::OneDark => "one-dark",
            Self::Custom => "custom",
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Console => "Console".into(),
            Self::OneDark => "One Dark".into(),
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
            .unwrap_or(Self::Console)
    }

    pub(crate) fn palette(self, custom: Option<Palette>) -> Palette {
        match self {
            Self::Console => Palette::default(),
            Self::OneDark => Palette::built_in(include_str!("../assets/themes/one-dark.toml")),
            Self::Custom => custom.unwrap_or_default(),
        }
    }
}

impl Palette {
    pub(crate) fn custom(raw: &str) -> Result<Self, String> {
        Self::parse(raw, Some(Self::default()))
    }

    pub(crate) fn is_console(self) -> bool {
        self.colors[BG as usize] == Palette::default().colors[BG as usize]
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
        Ok(Self { colors: palette })
    }
}

pub(crate) fn apply_theme(palette: Palette) {
    global::<Palette>().set(palette);
}

pub(crate) fn current_palette() -> Palette {
    global::<Palette>().get()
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

    fn contrast(palette: Palette, a: ColorRole, b: ColorRole) -> f64 {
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
        let la = luminance(a) + 0.05;
        let lb = luminance(b) + 0.05;
        la.max(lb) / la.min(lb)
    }

    #[test]
    fn built_in_palettes_have_distinct_backgrounds_and_legacy_fallback() {
        let backgrounds = Theme::BUILT_INS.map(|theme| theme.palette(None).colors[BG as usize]);
        assert_eq!(backgrounds, [0x000000, 0x21252B]);
        for theme in Theme::BUILT_INS {
            assert!(Theme::selected(theme.id(), None) == theme);
        }
        for legacy in ["light", "patina", "copper", "tokyonight", "unknown", ""] {
            assert!(Theme::selected(legacy, None) == Theme::Console);
        }
    }

    #[test]
    fn text_and_controls_meet_wcag_aa_contrast_in_all_themes() {
        for theme in Theme::BUILT_INS {
            let palette = theme.palette(None);
            for bg in [BG, SURFACE, SURFACE_RAISED] {
                for fg in [TEXT, TEXT_MUTED, ACCENT, SUCCESS, INFO, WARN, DANGER, LINK] {
                    let ratio = contrast(palette, bg, fg);
                    assert!(
                        ratio >= 4.5,
                        "{}: {} on {} has contrast {ratio:.2}",
                        theme.id(),
                        COLOR_KEYS[fg as usize],
                        COLOR_KEYS[bg as usize]
                    );
                }
                for edge in [BORDER, BORDER_DIM] {
                    let ratio = contrast(palette, bg, edge);
                    assert!(
                        ratio >= 3.0,
                        "{}: {} on {} has non-text contrast {ratio:.2}",
                        theme.id(),
                        COLOR_KEYS[edge as usize],
                        COLOR_KEYS[bg as usize]
                    );
                }
            }
            for (bg, fg) in [
                (ACCENT_SURFACE, ON_ACCENT),
                (ACCENT_PRESS, ON_ACCENT),
                (INVERSE_BG, INVERSE_FG),
                (DANGER, ON_DANGER),
            ] {
                let ratio = contrast(palette, bg, fg);
                assert!(
                    ratio >= 4.5,
                    "{}: {} on {} has contrast {ratio:.2}",
                    theme.id(),
                    COLOR_KEYS[fg as usize],
                    COLOR_KEYS[bg as usize]
                );
            }
        }
    }

    #[test]
    fn custom_overrides_are_validated_and_inherit_console() {
        let palette = Palette::custom("[colors]\naccent = \"#abcdef\"").unwrap();
        assert_eq!(palette.colors[ACCENT as usize], 0xABCDEF);
        assert_eq!(
            palette.colors[BG as usize],
            Palette::default().colors[BG as usize]
        );
        assert!(Palette::custom("[colors]\naccnet = \"#abcdef\"").is_err());
        assert!(Palette::custom("[colors]\naccent = \"#+fffff\"").is_err());
        assert!(Theme::selected("custom", None) == Theme::Console);
    }

    #[test]
    fn existing_color_bindings_read_the_new_theme() {
        let runtime = nsh_core::element::reactive::Runtime::default();
        let _entered = runtime.enter();
        let background = theme_color(BG);
        let (_owner, selected) = nsh_core::element::reactive::create_root(|| signal(false));
        let control = theme_color_with(move || if selected.get() { ACCENT } else { TEXT });
        assert_eq!(background(), AdaptiveColor::from(rgb(0x000000)));
        apply_theme(Theme::OneDark.palette(None));
        assert_eq!(background(), AdaptiveColor::from(rgb(0x21252B)));
        assert_eq!(control(), AdaptiveColor::from(rgb(0xE6EBF5)));
        selected.set(true);
        assert_eq!(control(), AdaptiveColor::from(rgb(0x89CA78)));
    }
}
