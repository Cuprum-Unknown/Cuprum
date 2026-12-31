//! GDI drawing primitives for the Cuprum Console installer UI.

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DEFAULT_PITCH, DRAW_TEXT_FORMAT, DT_NOPREFIX, DT_SINGLELINE,
    DeleteObject, DrawTextW, FF_DONTCARE, FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION,
    FONT_QUALITY, FW_NORMAL, FillRect, GetTextExtentPoint32W, HBRUSH, HDC, HFONT, HGDIOBJ,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::PCWSTR;

use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub const fn inset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w - dx * 2,
            h: self.h - dy * 2,
        }
    }

    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
    }

    fn win(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct Fonts {
    pub body: HFONT,
    pub title: HFONT,
    pub mono: HFONT,
    pub mono_sm: HFONT,
    pub display: HFONT,
    pub display_big: HFONT,
}

impl Fonts {
    pub fn new(scale: f32) -> Self {
        let cjk = wide("Fusion Pixel 12px Prop zh-Hans");
        let mono = wide("Cuprum Terminus");
        let display = wide("Cuprum Display");
        let make = |family: &[u16], pixels: f32| {
            // SAFETY: family is a live null-terminated UTF-16 string; GDI copies it.
            unsafe {
                CreateFontW(
                    -(pixels * scale).round() as i32,
                    0,
                    0,
                    0,
                    FW_NORMAL.0 as i32,
                    0,
                    0,
                    0,
                    FONT_CHARSET(1),
                    FONT_OUTPUT_PRECISION(0),
                    FONT_CLIP_PRECISION(0),
                    FONT_QUALITY(3),
                    DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
                    PCWSTR(family.as_ptr()),
                )
            }
        };
        Self {
            body: make(&cjk, 12.0),
            title: make(&cjk, 16.0),
            mono: make(&mono, 12.0),
            mono_sm: make(&mono, 11.0),
            display: make(&display, 18.0),
            display_big: make(&display, 28.0),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: all handles were created by CreateFontW and are not selected.
        unsafe {
            for font in [
                self.body,
                self.title,
                self.mono,
                self.mono_sm,
                self.display,
                self.display_big,
            ] {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
        }
    }
}

fn fill_with_brush(hdc: HDC, rect: Rect, brush: HBRUSH) {
    if rect.w <= 0 || rect.h <= 0 || brush.0.is_null() {
        return;
    }
    // SAFETY: hdc and brush are valid handles for FillRect.
    unsafe {
        let win = rect.win();
        let _ = FillRect(hdc, &win, brush);
    }
}

pub fn fill(hdc: HDC, rect: Rect, color: u32) {
    if rect.w <= 0 || rect.h <= 0 {
        return;
    }
    // SAFETY: hdc is valid; the temporary brush is deleted before returning.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(color));
        if !brush.0.is_null() {
            fill_with_brush(hdc, rect, brush);
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }
}

pub fn frame(hdc: HDC, rect: Rect, color: u32, width: i32) {
    if width <= 0 || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    // SAFETY: hdc is valid; the temporary brush is deleted before returning.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(color));
        if brush.0.is_null() {
            return;
        }
        fill_with_brush(hdc, Rect::new(rect.x, rect.y, rect.w, width), brush);
        fill_with_brush(
            hdc,
            Rect::new(rect.x, rect.bottom() - width, rect.w, width),
            brush,
        );
        fill_with_brush(
            hdc,
            Rect::new(rect.x, rect.y + width, width, rect.h - width * 2),
            brush,
        );
        fill_with_brush(
            hdc,
            Rect::new(
                rect.right() - width,
                rect.y + width,
                width,
                rect.h - width * 2,
            ),
            brush,
        );
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

pub fn text(hdc: HDC, text: &str, rect: Rect, color: u32, font: HFONT, flags: u32) {
    let mut buffer: Vec<u16> = text.encode_utf16().collect();
    let mut rc = rect.win();
    // SAFETY: buffer and rc are valid buffers for DrawTextW; the old font is restored.
    unsafe {
        let old = SelectObject(hdc, HGDIOBJ(font.0));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = SetTextColor(hdc, COLORREF(color));
        let _ = DrawTextW(
            hdc,
            &mut buffer,
            &mut rc,
            DRAW_TEXT_FORMAT(flags | DT_NOPREFIX.0),
        );
        let _ = SelectObject(hdc, old);
    }
}

pub fn single_line_text(hdc: HDC, label: &str, rect: Rect, color: u32, font: HFONT, align: u32) {
    text(hdc, label, rect, color, font, DT_SINGLELINE.0 | align);
}

pub fn text_width(hdc: HDC, text: &str, font: HFONT) -> i32 {
    let buffer: Vec<u16> = text.encode_utf16().collect();
    let mut size = SIZE::default();
    // SAFETY: buffer and size are valid buffers for GetTextExtentPoint32W.
    unsafe {
        let old = SelectObject(hdc, HGDIOBJ(font.0));
        let _ = GetTextExtentPoint32W(hdc, &buffer, &mut size);
        let _ = SelectObject(hdc, old);
    }
    size.cx
}

pub fn pixel_mask_8(hdc: HDC, x: i32, y: i32, cell: i32, mask: [u8; 8], color: u32) {
    pixel_rows(
        hdc,
        x,
        y,
        cell,
        mask.into_iter().map(|row| u16::from(row) << 8),
        8,
        color,
    );
}

pub fn pixel_mask_16(hdc: HDC, x: i32, y: i32, cell: i32, mask: [u16; 16], color: u32) {
    pixel_rows(hdc, x, y, cell, mask, 16, color);
}

fn pixel_rows(
    hdc: HDC,
    x: i32,
    y: i32,
    cell: i32,
    rows: impl IntoIterator<Item = u16>,
    width: usize,
    color: u32,
) {
    let cell = cell.max(1);
    // SAFETY: hdc is valid; the temporary brush is deleted before returning.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(color));
        if brush.0.is_null() {
            return;
        }
        for (row_idx, row) in rows.into_iter().enumerate() {
            let mut col = 0;
            while col < width {
                if row & (0x8000 >> col) == 0 {
                    col += 1;
                    continue;
                }
                let start = col;
                while col < width && row & (0x8000 >> col) != 0 {
                    col += 1;
                }
                fill_with_brush(
                    hdc,
                    Rect::new(
                        x + start as i32 * cell,
                        y + row_idx as i32 * cell,
                        (col - start) as i32 * cell,
                        cell,
                    ),
                    brush,
                );
            }
        }
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

/// Static 36pt workspace pixel grid with subtle intersection dots, matching `workspace_grid_shader`.
pub fn workspace_grid(hdc: HDC, rect: Rect, scale: f32) {
    let step = (36.0 * scale).round().max(32.0) as i32;
    let stroke = scale.round().max(1.0) as i32;
    // SAFETY: hdc is valid; both brushes are freed before returning.
    unsafe {
        let line_brush = CreateSolidBrush(COLORREF(theme::GRID_LINE));
        let dot_brush = CreateSolidBrush(COLORREF(theme::GRID_DOT));
        if line_brush.0.is_null() || dot_brush.0.is_null() {
            if !line_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(line_brush.0));
            }
            if !dot_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(dot_brush.0));
            }
            return;
        }
        let mut gx = rect.x + step;
        while gx < rect.right() {
            fill_with_brush(hdc, Rect::new(gx, rect.y, stroke, rect.h), line_brush);
            gx += step;
        }
        let mut gy = rect.y + step;
        while gy < rect.bottom() {
            fill_with_brush(hdc, Rect::new(rect.x, gy, rect.w, stroke), line_brush);
            gy += step;
        }
        let mut gy = rect.y + step;
        while gy < rect.bottom() {
            let mut gx = rect.x + step;
            while gx < rect.right() {
                fill_with_brush(hdc, Rect::new(gx, gy, stroke, stroke), dot_brush);
                gx += step;
            }
            gy += step;
        }
        let _ = DeleteObject(HGDIOBJ(line_brush.0));
        let _ = DeleteObject(HGDIOBJ(dot_brush.0));
    }
}

/// Deterministic static 3x5 pixel glyph texture echoing the main app's Hero Code rain.
pub fn hero_matrix(hdc: HDC, rect: Rect, scale: f32) {
    let px_unit = scale.round().max(1.0) as i32;
    let col_step = (12.0 * scale).round().max(10.0) as i32;
    let row_step = (14.0 * scale).round().max(12.0) as i32;
    let cols = (rect.w / col_step).max(0);
    let rows = (rect.h / row_step).max(0);
    // SAFETY: hdc is valid; all temporary brushes are freed before returning.
    unsafe {
        let dim = CreateSolidBrush(COLORREF(theme::MATRIX_DIM));
        let mid = CreateSolidBrush(COLORREF(theme::MATRIX_MID));
        let accent = CreateSolidBrush(COLORREF(theme::MATRIX_ACCENT));
        if dim.0.is_null() || mid.0.is_null() || accent.0.is_null() {
            for brush in [dim, mid, accent] {
                if !brush.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(brush.0));
                }
            }
            return;
        }
        for c in 0..cols {
            let col_hash = hash2(c as u32, 3);
            if col_hash % 100 < 54 {
                continue;
            }
            let head_row = (hash2(c as u32, 7) % (rows.max(1) as u32 + 2)) as i32;
            let is_accent_col = hash2(c as u32, 11) % 100 >= 72;
            for r in 0..rows {
                let dist = head_row - r;
                if !(0..=3).contains(&dist) {
                    continue;
                }
                let brush = if dist == 0 {
                    if is_accent_col { accent } else { mid }
                } else {
                    dim
                };
                let gx = rect.x + c * col_step + px_unit * 2;
                let gy = rect.y + r * row_step + px_unit * 2;
                let glyph_seed = hash2(c as u32 * 19 + 5, r as u32 * 31 + 13);
                for py in 0..5i32 {
                    for px_col in 0..3i32 {
                        let mirror = px_col.min(2 - px_col);
                        let bit = (glyph_seed >> ((py * 2 + mirror) & 31)) & 1;
                        if bit == 1 {
                            let cell = Rect::new(
                                gx + px_col * px_unit * 2,
                                gy + py * px_unit * 2,
                                px_unit,
                                px_unit,
                            );
                            if cell.right() <= rect.right() && cell.bottom() <= rect.bottom() {
                                fill_with_brush(hdc, cell, brush);
                            }
                        }
                    }
                }
            }
        }
        let _ = DeleteObject(HGDIOBJ(dim.0));
        let _ = DeleteObject(HGDIOBJ(mid.0));
        let _ = DeleteObject(HGDIOBJ(accent.0));
    }
}

const fn hash2(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(1_597_334_677) ^ y.wrapping_mul(3_812_015_801);
    h = h.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    h = (h ^ (h >> 16)).wrapping_mul(2_246_822_519);
    h ^ (h >> 13)
}

/// Discrete segmented solid block progress meter (`[██████░░░░░░]`).
pub fn discrete_meter(
    hdc: HDC,
    rect: Rect,
    segments: usize,
    fraction: f32,
    filled_color: u32,
    empty_color: u32,
    gap: i32,
) {
    if segments == 0 || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let gap = gap.max(1);
    let filled = ((fraction.clamp(0.0, 1.0) * segments as f32).round() as usize).min(segments);
    let total_gap = gap * (segments as i32 - 1);
    let usable = (rect.w - total_gap).max(segments as i32);
    // SAFETY: hdc is valid; both brushes are freed before returning.
    unsafe {
        let on_brush = CreateSolidBrush(COLORREF(filled_color));
        let off_brush = CreateSolidBrush(COLORREF(empty_color));
        if on_brush.0.is_null() || off_brush.0.is_null() {
            if !on_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(on_brush.0));
            }
            if !off_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(off_brush.0));
            }
            return;
        }
        for i in 0..segments {
            let x0 = rect.x + (usable * i as i32) / segments as i32 + gap * i as i32;
            let x1 = rect.x + (usable * (i + 1) as i32) / segments as i32 + gap * i as i32;
            let seg = Rect::new(x0, rect.y, (x1 - x0).max(1), rect.h);
            fill_with_brush(hdc, seg, if i < filled { on_brush } else { off_brush });
        }
        let _ = DeleteObject(HGDIOBJ(on_brush.0));
        let _ = DeleteObject(HGDIOBJ(off_brush.0));
    }
}

/// 4-block stepped pixel loader (driven at ~6 FPS via the install timer).
pub fn pixel_spinner(hdc: HDC, x: i32, y: i32, block: i32, gap: i32, phase: u32) {
    let block = block.max(2);
    let gap = gap.max(1);
    let active = (phase % 4) as i32;
    let trail = ((phase + 3) % 4) as i32;
    for step in 0..4i32 {
        let color = if step == active {
            theme::ACCENT
        } else if step == trail {
            theme::ACCENT_PRESS
        } else {
            theme::DIVIDER
        };
        fill(
            hdc,
            Rect::new(x + step * (block + gap), y, block, block),
            color,
        );
    }
}
