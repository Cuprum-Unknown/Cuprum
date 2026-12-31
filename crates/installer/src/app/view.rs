//! Window chrome, shared widgets, and double-buffered painting for the installer UI.

use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_RIGHT, DT_VCENTER, DeleteDC, DeleteObject, EndPaint, HDC, HFONT, HGDIOBJ,
    PAINTSTRUCT, SRCCOPY, SelectObject,
};

use super::layout::Layout;
use super::{Blocked, Focus, Hit, Page, State};
use crate::icons;
use crate::paint::{self, Rect};
use crate::platform;
use crate::theme;

impl State {
    fn draw(&self, hdc: HDC) {
        let l = self.layout();
        let stroke = self.stroke();

        // Pure black ground + static 36px terminal workspace grid.
        paint::fill(hdc, Rect::new(0, 0, l.w, l.h), theme::BG);
        paint::workspace_grid(hdc, l.workspace, self.scale());

        self.draw_title_bar(hdc, &l);
        self.draw_sidebar(hdc, &l);
        self.draw_status_bar(hdc, &l);

        match self.page {
            Page::Options => self.draw_options(hdc, &l),
            Page::License => self.draw_license(hdc, &l),
            Page::Installing => self.draw_installing(hdc, &l),
            Page::Done => self.draw_done(hdc, &l),
            Page::Failed => self.draw_failed(hdc, &l),
            Page::Blocked(kind) => self.draw_blocked(hdc, &l, kind),
        }

        // Crisp 1px outer frame so the frameless pure-black window separates from dark desktops.
        paint::frame(hdc, Rect::new(0, 0, l.w, l.h), theme::BORDER_DIM, stroke);
    }

    fn draw_title_bar(&self, hdc: HDC, l: &Layout) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();

        paint::fill(hdc, l.title, theme::SURFACE);
        if let Some(icon) = self.icon_small {
            platform::draw_icon(hdc, icon, m(12), (l.title.h - m(18)) / 2, m(18));
        } else {
            self.draw_mark(hdc, m(12), (l.title.h - m(16)) / 2, m(16));
        }

        let name_x = m(36);
        let name_w = paint::text_width(hdc, "Cuprum", self.fonts.display);
        paint::single_line_text(
            hdc,
            "Cuprum",
            Rect::new(name_x, 0, name_w + m(6), l.title.h),
            theme::TEXT,
            self.fonts.display,
            DT_LEFT.0 | DT_VCENTER.0,
        );

        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let version_x = name_x + name_w + m(8);
        let version_w = paint::text_width(hdc, &version, self.fonts.mono_sm);
        paint::single_line_text(
            hdc,
            &version,
            Rect::new(version_x, m(1), version_w + m(4), l.title.h),
            theme::TEXT_MUTED,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );

        // Signature terminal-green accent dash beside the version string.
        paint::fill(
            hdc,
            Rect::new(
                version_x + version_w + m(10),
                l.title.h / 2 - m(1).max(1),
                m(16),
                m(2).max(2),
            ),
            theme::ACCENT,
        );

        // Framed pixel window controls.
        self.draw_window_button(
            hdc,
            l.minimize,
            icons::MINIMIZE,
            Hit::Minimize,
            false,
            false,
        );
        self.draw_window_button(
            hdc,
            l.close,
            icons::CLOSE,
            Hit::Close,
            true,
            self.page == Page::Installing,
        );

        paint::fill(
            hdc,
            Rect::new(0, l.title.bottom() - stroke, l.w, stroke),
            theme::BORDER,
        );
    }

    fn draw_window_button(
        &self,
        hdc: HDC,
        rect: Rect,
        mask: [u8; 8],
        hit: Hit,
        danger: bool,
        disabled: bool,
    ) {
        let stroke = self.stroke();
        let hover = !disabled && self.hover == Some(hit);
        let pressed = !disabled && self.pressed == Some(hit);
        let shift = if pressed { stroke } else { 0 };
        let draw_rect = rect.offset(shift, shift);

        let (bg, border, fg) = if disabled {
            (theme::SURFACE, theme::DIVIDER, theme::TEXT_DIM)
        } else if danger {
            if pressed || hover {
                (theme::DANGER, theme::DANGER, theme::ON_DANGER)
            } else {
                (theme::SURFACE, theme::BORDER_DIM, theme::TEXT)
            }
        } else if pressed {
            (theme::SURFACE_RAISED, theme::ACCENT, theme::INVERSE_FG)
        } else if hover {
            (theme::INVERSE_BG, theme::ACCENT, theme::TEXT)
        } else {
            (theme::SURFACE, theme::BORDER_DIM, theme::TEXT)
        };

        paint::fill(hdc, draw_rect, bg);
        paint::frame(hdc, draw_rect, border, stroke);

        let cell = self.scale().round().max(1.0) as i32;
        let glyph_size = 8 * cell;
        let gx = draw_rect.x + (draw_rect.w - glyph_size) / 2;
        let gy = draw_rect.y + (draw_rect.h - glyph_size) / 2;
        paint::pixel_mask_8(hdc, gx, gy, cell, mask, fg);
    }

    fn draw_sidebar(&self, hdc: HDC, l: &Layout) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let body = self.ui_body_font();
        let icon_cell = self.scale().round().max(1.0) as i32;
        let icon_px = 16 * icon_cell;

        paint::fill(hdc, l.sidebar, theme::SURFACE);
        paint::fill(
            hdc,
            Rect::new(l.sidebar.right() - stroke, l.sidebar.y, stroke, l.sidebar.h),
            theme::BORDER,
        );

        paint::single_line_text(
            hdc,
            "SETUP",
            Rect::new(m(12), l.sidebar.y + m(12), l.sidebar.w - m(24), m(14)),
            theme::TEXT_MUTED,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );

        let active = self.tab_index();
        let active_accent = match self.page {
            Page::Done => theme::SUCCESS,
            Page::Failed => theme::DANGER,
            Page::Blocked(_) => theme::WARN,
            _ => theme::ACCENT,
        };
        let step_icons = [
            icons::STEP_OPTIONS_16,
            icons::STEP_INSTALL_16,
            icons::STEP_DONE_16,
        ];

        for (index, label) in self.copy.steps.iter().enumerate() {
            let row = l.sidebar_steps[index];
            let is_active = index == active && self.page != Page::License;
            let is_completed = index < active;
            let can_click = index == 0 && self.page == Page::License;
            let is_hover = can_click && self.hover == Some(Hit::SidebarOptions);
            let is_pressed = can_click && self.pressed == Some(Hit::SidebarOptions);
            let shift = if is_pressed { stroke } else { 0 };

            let (row_bg, bar_color, icon_color, text_color) = if is_active {
                (
                    theme::INVERSE_BG,
                    Some(active_accent),
                    active_accent,
                    theme::INVERSE_FG,
                )
            } else if is_hover {
                (
                    theme::SURFACE_RAISED,
                    Some(theme::BORDER_DIM),
                    theme::TEXT,
                    theme::TEXT,
                )
            } else if is_completed {
                (theme::SURFACE, None, theme::SUCCESS, theme::TEXT_MUTED)
            } else {
                (theme::SURFACE, None, theme::TEXT_DIM, theme::TEXT_DIM)
            };

            if row_bg != theme::SURFACE {
                paint::fill(hdc, row, row_bg);
            }
            if let Some(bar) = bar_color {
                paint::fill(hdc, Rect::new(row.x, row.y, m(4).max(3), row.h), bar);
            }

            let icon = if is_active && matches!(self.page, Page::Failed | Page::Blocked(_)) {
                icons::WARN_16
            } else if is_completed {
                icons::CHECK_16
            } else {
                step_icons[index]
            };
            let ix = row.x + m(12) + shift;
            let iy = row.y + (row.h - icon_px) / 2 + shift;
            paint::pixel_mask_16(hdc, ix, iy, icon_cell, icon, icon_color);
            paint::single_line_text(
                hdc,
                label,
                Rect::new(
                    ix + icon_px + m(8),
                    row.y + shift,
                    row.w - m(24) - icon_px,
                    row.h,
                ),
                text_color,
                body,
                DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
            );
        }

        // Utility section: AGPL license entry.
        paint::single_line_text(
            hdc,
            "LEGAL",
            Rect::new(
                m(12),
                l.sidebar_license.y - m(18),
                l.sidebar.w - m(24),
                m(14),
            ),
            theme::TEXT_MUTED,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        let lic_row = l.sidebar_license;
        let lic_active = self.page == Page::License;
        let lic_interactive = matches!(self.page, Page::Options | Page::License);
        let lic_hover = lic_interactive && self.hover == Some(Hit::SidebarLicense);
        let lic_pressed = lic_interactive && self.pressed == Some(Hit::SidebarLicense);
        let lic_shift = if lic_pressed { stroke } else { 0 };

        let (lic_bg, lic_bar, lic_icon_color, lic_text_color) = if lic_active {
            (
                theme::INVERSE_BG,
                Some(theme::ACCENT),
                theme::ACCENT,
                theme::INVERSE_FG,
            )
        } else if lic_hover {
            (
                theme::SURFACE_RAISED,
                Some(theme::BORDER_DIM),
                theme::TEXT,
                theme::TEXT,
            )
        } else if lic_interactive {
            (theme::SURFACE, None, theme::TEXT_MUTED, theme::TEXT)
        } else {
            (theme::SURFACE, None, theme::TEXT_DIM, theme::TEXT_DIM)
        };
        if lic_bg != theme::SURFACE {
            paint::fill(hdc, lic_row, lic_bg);
        }
        if let Some(bar) = lic_bar {
            paint::fill(
                hdc,
                Rect::new(lic_row.x, lic_row.y, m(4).max(3), lic_row.h),
                bar,
            );
        }
        let lix = lic_row.x + m(12) + lic_shift;
        let liy = lic_row.y + (lic_row.h - icon_px) / 2 + lic_shift;
        paint::pixel_mask_16(hdc, lix, liy, icon_cell, icons::LICENSE_16, lic_icon_color);
        paint::single_line_text(
            hdc,
            self.copy.license_button,
            Rect::new(
                lix + icon_px + m(8),
                lic_row.y + lic_shift,
                lic_row.w - m(24) - icon_px,
                lic_row.h,
            ),
            lic_text_color,
            self.fonts.mono,
            DT_LEFT.0 | DT_VCENTER.0,
        );

        // Bottom sidebar dock metadata.
        paint::fill(
            hdc,
            Rect::new(l.sidebar_dock.x, l.sidebar_dock.y, l.sidebar_dock.w, stroke),
            theme::BORDER,
        );
        paint::single_line_text(
            hdc,
            "PER-USER",
            Rect::new(
                m(12),
                l.sidebar_dock.y + m(9),
                l.sidebar_dock.w - m(20),
                m(14),
            ),
            theme::TEXT_MUTED,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        paint::single_line_text(
            hdc,
            "WIN10 1809+",
            Rect::new(
                m(12),
                l.sidebar_dock.y + m(25),
                l.sidebar_dock.w - m(20),
                m(14),
            ),
            theme::TEXT_DIM,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );
    }

    fn draw_status_bar(&self, hdc: HDC, l: &Layout) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let font = self.fonts.mono_sm;

        paint::fill(hdc, l.status, theme::SURFACE);
        paint::fill(
            hdc,
            Rect::new(l.status.x, l.status.y, l.status.w, stroke),
            theme::BORDER_DIM,
        );

        let (core_label, core_color) = match self.page {
            Page::Options | Page::License => ("CORE: READY", theme::SUCCESS),
            Page::Installing => ("CORE: RUNNING", theme::INFO),
            Page::Done => ("CORE: DONE", theme::SUCCESS),
            Page::Failed => ("CORE: ERR", theme::DANGER),
            Page::Blocked(Blocked::OldInno) => ("CORE: BLOCKED", theme::WARN),
            Page::Blocked(Blocked::MissingCore) => ("CORE: MISSING", theme::DANGER),
        };
        let (agpl_label, agpl_color) = if self.agree {
            ("AGPL: OK", theme::SUCCESS)
        } else {
            ("AGPL: PENDING", theme::TEXT_MUTED)
        };

        let mut x = m(10);
        let gap = m(14);
        let segments = [
            ("TARGET: USER", theme::TEXT),
            (core_label, core_color),
            (agpl_label, agpl_color),
        ];
        for (label, color) in segments {
            let w = paint::text_width(hdc, label, font);
            paint::single_line_text(
                hdc,
                label,
                Rect::new(x, l.status.y + stroke, w + m(4), l.status.h - stroke),
                color,
                font,
                DT_LEFT.0 | DT_VCENTER.0,
            );
            x += w + gap;
        }

        if self.page == Page::Installing {
            let meter_w = m(84);
            let meter_h = m(6).max(4);
            let meter_rect = Rect::new(
                l.status.right() - m(10) - meter_w,
                l.status.y + (l.status.h - meter_h) / 2,
                meter_w,
                meter_h,
            );
            paint::discrete_meter(
                hdc,
                meter_rect,
                12,
                self.progress,
                theme::ACCENT,
                theme::DIVIDER,
                m(2),
            );
        } else {
            let step_tag = format!("STEP {}/3", self.tab_index() + 1);
            let tag_w = paint::text_width(hdc, &step_tag, font);
            paint::single_line_text(
                hdc,
                &step_tag,
                Rect::new(
                    l.status.right() - m(10) - tag_w - m(4),
                    l.status.y + stroke,
                    tag_w + m(4),
                    l.status.h - stroke,
                ),
                theme::TEXT_MUTED,
                font,
                DT_RIGHT.0 | DT_VCENTER.0,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_hero(
        &self,
        hdc: HDC,
        hero: Rect,
        accent: u32,
        heading: &str,
        subtitle: &str,
        badge: Option<(&str, u32)>,
        show_progress_readout: bool,
    ) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let stripe_h = m(3).max(2);

        paint::fill(hdc, hero, theme::BG);
        paint::frame(hdc, hero, theme::BORDER, stroke);
        paint::fill(hdc, Rect::new(hero.x, hero.y, hero.w, stripe_h), accent);

        let inner = Rect::new(
            hero.x + stroke,
            hero.y + stripe_h,
            (hero.w - stroke * 2).max(1),
            (hero.h - stripe_h - stroke).max(1),
        );
        paint::hero_matrix(hdc, inner, self.scale());

        // Right telemetry badge or live percentage readout.
        let mut right_reserved = m(12);
        if show_progress_readout {
            let percent = format!("{}%", (self.progress * 100.0).round() as i32);
            let pct_w = paint::text_width(hdc, &percent, self.fonts.display_big);
            let box_w = (pct_w + m(24)).max(m(96));
            let box_h = m(46);
            let right_box = Rect::new(
                inner.right() - m(12) - box_w,
                inner.y + (inner.h - box_h) / 2,
                box_w,
                box_h,
            );
            paint::fill(hdc, right_box, theme::SURFACE);
            paint::frame(hdc, right_box, theme::BORDER_DIM, stroke);
            paint::single_line_text(
                hdc,
                &percent,
                Rect::new(right_box.x, right_box.y + m(2), right_box.w, m(28)),
                theme::ACCENT,
                self.fonts.display_big,
                DT_CENTER.0 | DT_VCENTER.0,
            );
            let block = m(4).max(3);
            let gap = m(3).max(2);
            let spin_w = block * 4 + gap * 3;
            paint::pixel_spinner(
                hdc,
                right_box.x + (right_box.w - spin_w) / 2,
                right_box.bottom() - m(10),
                block,
                gap,
                self.tick / 3,
            );
            right_reserved = box_w + m(24);
        } else if let Some((tag, color)) = badge {
            let tag_w = paint::text_width(hdc, tag, self.fonts.mono_sm);
            let box_w = (tag_w + m(18)).max(m(62));
            let box_h = m(24);
            let badge_rect = Rect::new(
                inner.right() - m(12) - box_w,
                inner.y + (inner.h - box_h) / 2,
                box_w,
                box_h,
            );
            paint::fill(hdc, badge_rect, theme::SURFACE);
            paint::frame(hdc, badge_rect, color, stroke);
            paint::single_line_text(
                hdc,
                tag,
                badge_rect,
                color,
                self.fonts.mono_sm,
                DT_CENTER.0 | DT_VCENTER.0,
            );
            right_reserved = box_w + m(22);
        }

        // Foreground solid identity card protecting legibility over the pixel matrix.
        let id_max_w = (inner.w - m(12) - right_reserved).max(m(180));
        let id_h = m(50);
        let id_rect = Rect::new(
            inner.x + m(12),
            inner.y + (inner.h - id_h) / 2,
            id_max_w,
            id_h,
        );
        paint::fill(hdc, id_rect, theme::SURFACE);
        paint::frame(hdc, id_rect, theme::BORDER_DIM, stroke);

        let icon_box_size = m(34);
        let icon_box = Rect::new(
            id_rect.x + m(8),
            id_rect.y + (id_rect.h - icon_box_size) / 2,
            icon_box_size,
            icon_box_size,
        );
        paint::fill(hdc, icon_box, theme::BG);
        paint::frame(hdc, icon_box, theme::BORDER_DIM, stroke);
        if let Some(icon) = self.icon_big {
            let size = m(24);
            platform::draw_icon(
                hdc,
                icon,
                icon_box.x + (icon_box.w - size) / 2,
                icon_box.y + (icon_box.h - size) / 2,
                size,
            );
        } else {
            let size = m(24);
            self.draw_mark(
                hdc,
                icon_box.x + (icon_box.w - size) / 2,
                icon_box.y + (icon_box.h - size) / 2,
                size,
            );
        }

        let text_x = icon_box.right() + m(10);
        let text_w = (id_rect.right() - m(10) - text_x).max(1);
        paint::single_line_text(
            hdc,
            heading,
            Rect::new(text_x, id_rect.y + m(5), text_w, m(22)),
            theme::TEXT,
            self.ui_title_font(),
            DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
        );
        paint::single_line_text(
            hdc,
            subtitle,
            Rect::new(text_x, id_rect.y + m(28), text_w, m(16)),
            theme::TEXT_MUTED,
            self.ui_body_font(),
            DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
        );
    }

    fn draw_mark(&self, hdc: HDC, x: i32, y: i32, size: i32) {
        let cell = (size / 12).max(1);
        for (row, line) in icons::MARK.iter().enumerate() {
            for (col, glyph) in line.chars().enumerate() {
                let color = match glyph {
                    'G' => theme::ACCENT,
                    'C' => theme::WARN,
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
    pub(super) fn draw_button(
        &self,
        hdc: HDC,
        rect: Rect,
        label: &str,
        primary: bool,
        focus: Focus,
        hit: Hit,
        font: HFONT,
        icon: Option<[u16; 16]>,
    ) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let disabled = primary && self.page == Page::Options && !self.agree;
        let hover = !disabled && self.hover == Some(hit);
        let pressed = !disabled && self.pressed == Some(hit);
        let shift = if pressed { stroke } else { 0 };
        let draw_rect = rect.offset(shift, shift);

        let (bg, border, fg) = if disabled {
            (theme::SURFACE, theme::DIVIDER, theme::TEXT_DIM)
        } else if primary {
            if pressed {
                (theme::ACCENT_PRESS, theme::ACCENT_PRESS, theme::ON_ACCENT)
            } else if hover {
                (theme::ACCENT, theme::BORDER, theme::ON_ACCENT)
            } else {
                (theme::ACCENT_SURFACE, theme::ACCENT, theme::ON_ACCENT)
            }
        } else if pressed {
            (theme::SURFACE_RAISED, theme::ACCENT, theme::INVERSE_FG)
        } else if hover {
            (theme::INVERSE_BG, theme::ACCENT, theme::ACCENT)
        } else {
            (theme::SURFACE, theme::BORDER, theme::TEXT)
        };

        paint::fill(hdc, draw_rect, bg);
        paint::frame(hdc, draw_rect, border, stroke);

        if !disabled && self.focus == focus {
            let ring_color = if primary {
                theme::BORDER
            } else {
                theme::ACCENT
            };
            paint::frame(hdc, draw_rect.inset(-m(3), -m(3)), ring_color, m(2).max(2));
        }

        if let Some(mask) = icon {
            let cell = self.scale().round().max(1.0) as i32;
            let icon_px = 16 * cell;
            let gap = m(4);
            let label_w = paint::text_width(hdc, label, font);
            let total_w = icon_px + gap + label_w;
            let start_x = draw_rect.x + (draw_rect.w - total_w) / 2;
            paint::pixel_mask_16(
                hdc,
                start_x,
                draw_rect.y + (draw_rect.h - icon_px) / 2,
                cell,
                mask,
                fg,
            );
            paint::single_line_text(
                hdc,
                label,
                Rect::new(
                    start_x + icon_px + gap,
                    draw_rect.y,
                    label_w + m(4),
                    draw_rect.h,
                ),
                fg,
                font,
                DT_LEFT.0 | DT_VCENTER.0,
            );
        } else {
            paint::single_line_text(hdc, label, draw_rect, fg, font, DT_CENTER.0 | DT_VCENTER.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_checkbox(
        &self,
        hdc: HDC,
        row: Rect,
        checked: bool,
        label: &str,
        focus: Focus,
        hit: Hit,
        font: HFONT,
    ) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        if self.hover == Some(hit) {
            paint::fill(hdc, row, theme::SURFACE_RAISED);
        }
        let box_size = m(14).max(12);
        let check_box = Rect::new(
            row.x + m(2),
            row.y + (row.h - box_size) / 2,
            box_size,
            box_size,
        );
        paint::fill(hdc, check_box, theme::BG);
        paint::frame(
            hdc,
            check_box,
            if checked {
                theme::ACCENT
            } else {
                theme::BORDER_DIM
            },
            stroke,
        );
        if checked {
            let inset = m(3).max(2);
            paint::fill(hdc, check_box.inset(inset, inset), theme::ACCENT);
        }
        if self.focus == focus {
            paint::frame(
                hdc,
                check_box.inset(-m(3), -m(3)),
                theme::ACCENT,
                m(2).max(2),
            );
        }
        paint::single_line_text(
            hdc,
            label,
            Rect::new(
                check_box.right() + m(10),
                row.y,
                (row.right() - check_box.right() - m(12)).max(1),
                row.h,
            ),
            theme::TEXT,
            font,
            DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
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
