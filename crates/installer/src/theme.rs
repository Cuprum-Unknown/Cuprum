//! Cuprum `Console` (UNI-HEALTH) visual tokens converted to Win32 BGR `COLORREF`s.
//!
//! Mirrors `crates/app/assets/themes/console.toml`.

pub const BG: u32 = color(0x000000);
pub const SURFACE: u32 = color(0x09090B);
pub const SURFACE_RAISED: u32 = color(0x131316);

pub const BORDER: u32 = color(0x96969E);
pub const BORDER_DIM: u32 = color(0x63636B);
pub const DIVIDER: u32 = color(0x1F1F24);

pub const TEXT: u32 = color(0xF4F4F5);
pub const TEXT_MUTED: u32 = color(0x9B9BA3);
pub const TEXT_DIM: u32 = color(0x52525A);

pub const ACCENT: u32 = color(0x32E67F);
pub const ACCENT_SURFACE: u32 = color(0x2AD171);
pub const ACCENT_PRESS: u32 = color(0x20B35E);
pub const ON_ACCENT: u32 = color(0x000000);

pub const INVERSE_BG: u32 = color(0x1B1D20);
pub const INVERSE_FG: u32 = color(0xFFFFFF);

pub const SUCCESS: u32 = color(0x3BE882);
pub const INFO: u32 = color(0x38D6F0);
pub const WARN: u32 = color(0xF5C042);
pub const DANGER: u32 = color(0xFF5555);
pub const ON_DANGER: u32 = color(0x000000);

/// Workspace 36px static pixel grid hairlines and intersection dots on `#000000`.
pub const GRID_LINE: u32 = color(0x0A0A0B);
pub const GRID_DOT: u32 = color(0x242426);

/// Subtle static matrix glyph tones inside the hero banner background.
pub const MATRIX_DIM: u32 = color(0x161619);
pub const MATRIX_MID: u32 = color(0x2C2C32);
pub const MATRIX_ACCENT: u32 = color(0x195E36);

const fn color(hex: u32) -> u32 {
    ((hex >> 16) & 0xff) | (hex & 0xff00) | ((hex & 0xff) << 16)
}
