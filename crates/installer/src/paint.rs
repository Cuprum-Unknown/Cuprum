//! GDI helpers for the installer window.

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DEFAULT_PITCH, DRAW_TEXT_FORMAT, DT_NOPREFIX, DT_SINGLELINE,
    DeleteObject, DrawTextW, FF_DONTCARE, FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION,
    FONT_QUALITY, FW_NORMAL, FillRect, GetTextExtentPoint32W, HDC, HFONT, HGDIOBJ, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::PCWSTR;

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
}

impl Fonts {
    pub fn new(scale: f32) -> Self {
        let family = wide("Fusion Pixel 12px Prop zh-Hans");
        // SAFETY: family is a live null-terminated UTF-16 string; GDI copies it.
        unsafe {
            let make = |pixels: f32| {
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
            };
            Self {
                body: make(12.0),
                title: make(20.0),
            }
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: both handles were created by CreateFontW and are not selected.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.body.0));
            let _ = DeleteObject(HGDIOBJ(self.title.0));
        }
    }
}

pub fn fill(hdc: HDC, rect: Rect, color: u32) {
    // SAFETY: hdc and rect are valid for the duration of the call.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(color));
        if !brush.0.is_null() {
            let win = rect.win();
            let _ = FillRect(hdc, &win, brush);
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }
}

pub fn frame(hdc: HDC, rect: Rect, color: u32, width: i32) {
    fill(hdc, Rect::new(rect.x, rect.y, rect.w, width), color);
    fill(
        hdc,
        Rect::new(rect.x, rect.bottom() - width, rect.w, width),
        color,
    );
    fill(
        hdc,
        Rect::new(rect.x, rect.y + width, width, rect.h - width * 2),
        color,
    );
    fill(
        hdc,
        Rect::new(
            rect.right() - width,
            rect.y + width,
            width,
            rect.h - width * 2,
        ),
        color,
    );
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

pub fn single_line_text(hdc: HDC, text: &str, rect: Rect, color: u32, font: HFONT, align: u32) {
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
            DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_NOPREFIX.0 | align),
        );
        let _ = SelectObject(hdc, old);
    }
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

pub fn pixel_x(hdc: HDC, x: i32, y: i32, size: i32, color: u32) {
    let cell = (size / 6).max(1);
    let pattern = ["X....X", ".X..X.", "..XX..", "..XX..", ".X..X.", "X....X"];
    for (row, line) in pattern.iter().enumerate() {
        for (col, glyph) in line.chars().enumerate() {
            if glyph == 'X' {
                fill(
                    hdc,
                    Rect::new(x + col as i32 * cell, y + row as i32 * cell, cell, cell),
                    color,
                );
            }
        }
    }
}

pub fn pixel_check(hdc: HDC, rect: Rect, color: u32) {
    // Matches the main app's 8x6 pixel checkmark glyph, centered inside the checkbox frame.
    const PATTERN: [&str; 6] = [
        ".......X", "......XX", ".....XX.", "XX..XX..", ".XXXX...", "..XX....",
    ];
    let cell = (rect.w / 10).max(1);
    let x = rect.x + (rect.w - 8 * cell) / 2;
    let y = rect.y + (rect.h - 6 * cell) / 2;
    for (row, line) in PATTERN.iter().enumerate() {
        for (col, glyph) in line.chars().enumerate() {
            if glyph == 'X' {
                fill(
                    hdc,
                    Rect::new(x + col as i32 * cell, y + row as i32 * cell, cell, cell),
                    color,
                );
            }
        }
    }
}
