//! Drawing for the installer window.

use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_TOP, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, EndPaint, HDC, HGDIOBJ,
    PAINTSTRUCT, SRCCOPY, SelectObject,
};

use super::{Blocked, Focus, Hit, Layout, Page, State};
use crate::paint::{self, Rect};
use crate::platform;
use crate::text;

impl State {
    fn draw(&self, hdc: HDC) {
        let l = self.layout();
        let m = |value: i32| self.px(value);
        let body = self.fonts.body;
        let title_font = self.fonts.title;
        paint::fill(hdc, Rect::new(0, 0, l.w, l.h), text::WINDOW_BG);

        // Title bar
        paint::fill(hdc, l.title, text::WINDOW_BG);
        if let Some(icon) = self.icon_small {
            platform::draw_icon(hdc, icon, m(12), (l.title.h - m(18)) / 2, m(18));
        } else {
            self.draw_mark(hdc, m(12), (l.title.h - m(16)) / 2, m(16));
        }
        paint::single_line_text(
            hdc,
            "Cuprum",
            Rect::new(m(36), 0, m(90), l.title.h),
            text::TEXT,
            body,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let name_w = paint::text_width(hdc, "Cuprum", body);
        let version_x = m(36) + name_w + m(8);
        let version_w = paint::text_width(hdc, &version, body);
        paint::single_line_text(
            hdc,
            &version,
            Rect::new(version_x, 0, version_w + m(4), l.title.h),
            text::MUTED,
            body,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        paint::fill(
            hdc,
            Rect::new(
                version_x + version_w + m(10),
                l.title.h / 2 - m(1),
                m(26),
                m(2),
            ),
            text::COPPER,
        );
        let close_hover = self.hover == Some(Hit::Close);
        if close_hover {
            paint::fill(hdc, l.close, text::ELEVATED);
        }
        paint::pixel_x(
            hdc,
            l.close.x + (l.close.w - m(12)) / 2,
            l.close.y + (l.close.h - m(12)) / 2,
            m(12),
            if close_hover { text::RED } else { text::TEXT },
        );
        paint::fill(
            hdc,
            Rect::new(0, l.title.bottom() - m(1), l.w, m(1)),
            text::FAINT_LINE,
        );

        // Step strip
        paint::fill(hdc, l.tabs, text::SURFACE);
        paint::fill(
            hdc,
            Rect::new(0, l.tabs.bottom() - m(1), l.w, m(1)),
            text::FAINT_LINE,
        );
        let active = self.tab_index();
        for (index, label) in self.copy.steps.iter().enumerate() {
            let x = m(24) + index as i32 * m(96);
            let color = if index == active {
                text::TEXT
            } else if index < active {
                text::MUTED
            } else {
                text::STRONG_LINE
            };
            paint::single_line_text(
                hdc,
                label,
                Rect::new(x, l.tabs.y, m(88), l.tabs.h),
                color,
                body,
                DT_LEFT.0 | DT_VCENTER.0,
            );
            if index == active {
                paint::fill(
                    hdc,
                    Rect::new(x, l.tabs.bottom() - m(3), m(32), m(2)),
                    text::GREEN,
                );
            }
        }

        // Panel
        paint::fill(hdc, l.panel, text::SURFACE);
        paint::frame(hdc, l.panel, text::STRONG_LINE, m(1).max(1));

        match self.page {
            Page::Options => self.draw_options(hdc, &l, body, title_font),
            Page::License => self.draw_license(hdc, &l, body),
            Page::Installing => self.draw_installing(hdc, &l, body, title_font),
            Page::Done => self.draw_done(hdc, &l, body, title_font),
            Page::Failed => self.draw_failed(hdc, &l, body, title_font),
            Page::Blocked(kind) => self.draw_blocked(hdc, &l, body, title_font, kind),
        }
    }

    fn draw_mark(&self, hdc: HDC, x: i32, y: i32, size: i32) {
        let cell = (size / 12).max(1);
        for (row, line) in text::MARK.iter().enumerate() {
            for (col, glyph) in line.chars().enumerate() {
                let color = match glyph {
                    'G' => text::GREEN,
                    'C' => text::COPPER,
                    _ => continue,
                };
                paint::fill(
                    hdc,
                    Rect::new(x + col as i32 * cell, y + row as i32 * cell, cell, cell),
                    color,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &self,
        hdc: HDC,
        rect: Rect,
        label: &str,
        primary: bool,
        focus: Focus,
        hit: Hit,
        font: windows::Win32::Graphics::Gdi::HFONT,
    ) {
        let m = |value: i32| self.px(value);
        let disabled = primary && self.page == Page::Options && !self.agree;
        let hover = !disabled && self.hover == Some(hit);
        let pressed = !disabled && self.pressed == Some(hit);
        let border = if disabled {
            text::FAINT_LINE
        } else if primary {
            text::GREEN
        } else {
            text::STRONG_LINE
        };
        let background = if disabled {
            text::SURFACE
        } else {
            match (primary, pressed, hover) {
                (true, true, _) => text::SURFACE,
                (true, false, true) => text::GREEN_HOVER,
                (true, false, false) => text::GREEN_BG,
                (false, true, _) => text::SURFACE,
                (false, false, true) => text::ELEVATED,
                (false, false, false) => text::SURFACE,
            }
        };
        paint::fill(hdc, rect, background);
        paint::frame(hdc, rect, border, m(1).max(1));
        if !disabled && self.focus == focus {
            paint::frame(hdc, rect.inset(-m(3), -m(3)), text::GREEN, m(2).max(1));
        }
        let color = if disabled {
            text::STRONG_LINE
        } else if primary {
            text::GREEN
        } else {
            text::TEXT
        };
        paint::single_line_text(hdc, label, rect, color, font, DT_CENTER.0 | DT_VCENTER.0);
    }

    fn draw_options(
        &self,
        hdc: HDC,
        l: &Layout,
        body: windows::Win32::Graphics::Gdi::HFONT,
        title: windows::Win32::Graphics::Gdi::HFONT,
    ) {
        let m = |value: i32| self.px(value);
        let inner = l.inner;
        paint::single_line_text(
            hdc,
            self.copy.install_title,
            Rect::new(inner.x, l.panel.y + m(20), inner.w, m(28)),
            text::TEXT,
            title,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::single_line_text(
            hdc,
            self.copy.install_sub,
            Rect::new(inner.x, l.panel.y + m(54), inner.w, m(18)),
            text::MUTED,
            body,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::single_line_text(
            hdc,
            self.copy.install_dir,
            Rect::new(inner.x, l.panel.y + m(94), inner.w, m(18)),
            text::TEXT,
            body,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::fill(hdc, l.edit, text::ELEVATED);
        let edit_focus = self.focus == Focus::Directory;
        paint::frame(
            hdc,
            l.edit,
            if edit_focus {
                text::GREEN
            } else {
                text::STRONG_LINE
            },
            m(1).max(1),
        );
        if edit_focus {
            paint::frame(hdc, l.edit.inset(-m(2), -m(2)), text::GREEN, m(2).max(1));
        }
        self.draw_button(
            hdc,
            l.browse,
            self.copy.browse,
            false,
            Focus::Browse,
            Hit::Browse,
            body,
        );

        if self.hover == Some(Hit::Desktop) {
            paint::fill(hdc, l.desktop, text::ELEVATED);
        }
        let check_box = Rect::new(
            inner.x,
            l.desktop.y + (l.desktop.h - m(16)) / 2,
            m(16),
            m(16),
        );
        paint::fill(
            hdc,
            check_box,
            if self.desktop {
                text::GREEN_BG
            } else {
                text::ELEVATED
            },
        );
        paint::frame(
            hdc,
            check_box,
            if self.desktop {
                text::GREEN
            } else {
                text::STRONG_LINE
            },
            m(1).max(1),
        );
        if self.desktop {
            paint::pixel_check(
                hdc,
                check_box.x + m(2),
                check_box.y + m(2),
                m(2),
                text::GREEN,
            );
        }
        if self.focus == Focus::Desktop {
            paint::frame(hdc, check_box.inset(-m(3), -m(3)), text::GREEN, m(2).max(1));
        }
        paint::single_line_text(
            hdc,
            self.copy.desktop,
            Rect::new(
                check_box.right() + m(10),
                l.desktop.y,
                l.desktop.w - m(26),
                l.desktop.h,
            ),
            text::TEXT,
            body,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        if let Some(hint) = &self.hint {
            paint::single_line_text(
                hdc,
                hint,
                Rect::new(inner.x, l.panel.y + m(192), inner.w, m(18)),
                text::RED,
                body,
                DT_LEFT.0 | DT_END_ELLIPSIS.0,
            );
        }
        paint::text(
            hdc,
            self.copy.note,
            Rect::new(inner.x, l.panel.y + m(214), inner.w, m(38)),
            text::MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );
        if self.hover == Some(Hit::Agree) {
            paint::fill(hdc, l.agree, text::ELEVATED);
        }
        let agree_box = Rect::new(inner.x, l.agree.y + (l.agree.h - m(16)) / 2, m(16), m(16));
        paint::fill(
            hdc,
            agree_box,
            if self.agree {
                text::GREEN_BG
            } else {
                text::ELEVATED
            },
        );
        paint::frame(
            hdc,
            agree_box,
            if self.agree {
                text::GREEN
            } else {
                text::STRONG_LINE
            },
            m(1).max(1),
        );
        if self.agree {
            paint::pixel_check(
                hdc,
                agree_box.x + m(2),
                agree_box.y + m(2),
                m(2),
                text::GREEN,
            );
        }
        if self.focus == Focus::Agree {
            paint::frame(hdc, agree_box.inset(-m(3), -m(3)), text::GREEN, m(2).max(1));
        }
        paint::single_line_text(
            hdc,
            self.copy.agree_label,
            Rect::new(
                agree_box.right() + m(10),
                l.agree.y,
                l.agree.w - m(26),
                l.agree.h,
            ),
            text::TEXT,
            body,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        self.draw_button(
            hdc,
            l.license,
            self.copy.license_button,
            false,
            Focus::License,
            Hit::License,
            body,
        );
        self.draw_button(
            hdc,
            l.primary,
            self.copy.install_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
        );
        self.draw_button(
            hdc,
            l.secondary,
            self.copy.cancel_button,
            false,
            Focus::Secondary,
            Hit::Secondary,
            body,
        );
    }

    fn draw_license(&self, hdc: HDC, l: &Layout, body: windows::Win32::Graphics::Gdi::HFONT) {
        let m = |value: i32| self.px(value);
        let inner = l.inner;
        paint::single_line_text(
            hdc,
            self.copy.license_title,
            Rect::new(inner.x, l.panel.y + m(20), inner.w, m(24)),
            text::TEXT,
            body,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::fill(hdc, l.license_box, text::ELEVATED);
        paint::frame(hdc, l.license_box, text::STRONG_LINE, m(1).max(1));
        self.draw_button(
            hdc,
            l.primary,
            self.copy.back_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
        );
    }

    fn draw_installing(
        &self,
        hdc: HDC,
        l: &Layout,
        body: windows::Win32::Graphics::Gdi::HFONT,
        title: windows::Win32::Graphics::Gdi::HFONT,
    ) {
        let m = |value: i32| self.px(value);
        let inner = l.inner;
        paint::single_line_text(
            hdc,
            self.copy.installing_title,
            Rect::new(inner.x, l.panel.y + m(20), inner.w, m(28)),
            text::TEXT,
            title,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::single_line_text(
            hdc,
            self.copy.stages[self.stage.min(4)],
            Rect::new(inner.x, l.panel.y + m(72), inner.w - m(60), m(18)),
            text::MUTED,
            body,
            DT_LEFT.0 | DT_TOP.0 | DT_END_ELLIPSIS.0,
        );
        let percent = format!("{}%", (self.progress * 100.0).round() as i32);
        let percent_w = paint::text_width(hdc, &percent, body);
        paint::single_line_text(
            hdc,
            &percent,
            Rect::new(
                inner.right() - percent_w - m(4),
                l.panel.y + m(72),
                percent_w + m(4),
                m(18),
            ),
            text::GREEN,
            body,
            DT_LEFT.0 | DT_TOP.0,
        );
        let track = Rect::new(inner.x, l.panel.y + m(108), inner.w, m(14));
        paint::fill(hdc, track, text::WINDOW_BG);
        paint::frame(hdc, track, text::FAINT_LINE, m(1).max(1));
        let fill_w = ((track.w - m(4)) as f32 * self.progress.clamp(0.0, 1.0)).round() as i32;
        if fill_w > 0 {
            paint::fill(
                hdc,
                Rect::new(
                    track.x + m(2),
                    track.y + m(2),
                    fill_w,
                    (track.h - m(4)).max(1),
                ),
                text::GREEN,
            );
            if fill_w > m(2) {
                paint::fill(
                    hdc,
                    Rect::new(
                        track.x + m(2) + fill_w - m(2),
                        track.y + m(2),
                        m(2).max(1),
                        (track.h - m(4)).max(1),
                    ),
                    text::COPPER,
                );
            }
        }
        paint::text(
            hdc,
            self.copy.installing_note,
            Rect::new(inner.x, l.panel.y + m(150), inner.w, m(36)),
            text::MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );
    }

    fn draw_done(
        &self,
        hdc: HDC,
        l: &Layout,
        body: windows::Win32::Graphics::Gdi::HFONT,
        title: windows::Win32::Graphics::Gdi::HFONT,
    ) {
        let m = |value: i32| self.px(value);
        let inner = l.inner;
        paint::single_line_text(
            hdc,
            self.copy.done_title,
            Rect::new(inner.x, l.panel.y + m(20), inner.w, m(28)),
            text::TEXT,
            title,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::fill(
            hdc,
            Rect::new(inner.x, l.panel.y + m(56), m(32), m(2)),
            text::GREEN,
        );
        let body_text = self.copy.done(env!("CARGO_PKG_VERSION"), &self.dir);
        paint::text(
            hdc,
            &body_text,
            Rect::new(inner.x, l.panel.y + m(76), inner.w, m(120)),
            text::MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );
        self.draw_button(
            hdc,
            l.primary,
            self.copy.launch_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
        );
        self.draw_button(
            hdc,
            l.secondary,
            self.copy.close_button,
            false,
            Focus::Secondary,
            Hit::Secondary,
            body,
        );
    }

    fn draw_failed(
        &self,
        hdc: HDC,
        l: &Layout,
        body: windows::Win32::Graphics::Gdi::HFONT,
        title: windows::Win32::Graphics::Gdi::HFONT,
    ) {
        let m = |value: i32| self.px(value);
        let inner = l.inner;
        paint::single_line_text(
            hdc,
            self.copy.failed_title,
            Rect::new(inner.x, l.panel.y + m(20), inner.w, m(28)),
            text::RED,
            title,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::fill(
            hdc,
            Rect::new(inner.x, l.panel.y + m(56), m(32), m(2)),
            text::RED,
        );
        paint::text(
            hdc,
            &self.copy.failed(self.error),
            Rect::new(inner.x, l.panel.y + m(76), inner.w, m(100)),
            text::MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );
        self.draw_button(
            hdc,
            l.primary,
            self.copy.close_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
        );
    }

    fn draw_blocked(
        &self,
        hdc: HDC,
        l: &Layout,
        body: windows::Win32::Graphics::Gdi::HFONT,
        title: windows::Win32::Graphics::Gdi::HFONT,
        kind: Blocked,
    ) {
        let m = |value: i32| self.px(value);
        let inner = l.inner;
        let (heading, text) = match kind {
            Blocked::OldInno => (self.copy.blocked_title, self.copy.blocked_body),
            Blocked::MissingCore => (self.copy.missing_title, self.copy.missing_body),
        };
        paint::single_line_text(
            hdc,
            heading,
            Rect::new(inner.x, l.panel.y + m(20), inner.w, m(28)),
            text::COPPER,
            title,
            DT_LEFT.0 | DT_TOP.0,
        );
        paint::fill(
            hdc,
            Rect::new(inner.x, l.panel.y + m(56), m(32), m(2)),
            text::COPPER,
        );
        paint::text(
            hdc,
            text,
            Rect::new(inner.x, l.panel.y + m(76), inner.w, m(120)),
            text::MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );
        self.draw_button(
            hdc,
            l.primary,
            self.copy.close_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
        );
    }

    pub(super) fn paint(&self) {
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: BeginPaint/EndPaint bracket all GDI drawing on this window.
        unsafe {
            let screen = BeginPaint(self.hwnd, &mut ps);
            if screen.0.is_null() {
                return;
            }
            let mem = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, self.width.max(1), self.height.max(1));
            let old = SelectObject(mem, HGDIOBJ(bitmap.0));
            self.draw(mem);
            let _ = BitBlt(
                screen,
                0,
                0,
                self.width,
                self.height,
                Some(mem),
                0,
                0,
                SRCCOPY,
            );
            let _ = SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(mem);
            let _ = EndPaint(self.hwnd, &ps);
        }
    }
}
