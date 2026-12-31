//! Page-specific views for the installer workspace.

use windows::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_TOP, DT_VCENTER, DT_WORDBREAK, HDC,
};

use super::layout::Layout;
use super::{Blocked, Focus, Hit, State};
use crate::icons;
use crate::paint::{self, Rect};
use crate::theme;

impl State {
    pub(super) fn draw_options(&self, hdc: HDC, l: &Layout) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let body = self.ui_body_font();

        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        self.draw_hero(
            hdc,
            l.hero,
            theme::ACCENT,
            self.copy.install_title,
            self.copy.install_sub,
            Some((&version, theme::BORDER_DIM)),
            false,
        );

        // Configuration card.
        paint::fill(hdc, l.config_card, theme::SURFACE);
        paint::frame(hdc, l.config_card, theme::BORDER_DIM, stroke);
        let pad = m(14);
        let inner_x = l.config_card.x + pad;
        let inner_w = (l.config_card.w - pad * 2).max(1);

        paint::single_line_text(
            hdc,
            self.copy.install_dir,
            Rect::new(inner_x, l.config_card.y + m(11), inner_w, m(16)),
            theme::TEXT_MUTED,
            body,
            DT_LEFT.0 | DT_VCENTER.0,
        );

        // Pure-black text input frame matching `widgets::text_input`.
        paint::fill(hdc, l.edit, theme::BG);
        let edit_focus = self.focus == Focus::Directory;
        paint::frame(
            hdc,
            l.edit,
            if edit_focus {
                theme::ACCENT
            } else {
                theme::BORDER_DIM
            },
            if edit_focus { m(2).max(2) } else { stroke },
        );

        self.draw_button(
            hdc,
            l.browse,
            self.copy.browse,
            false,
            Focus::Browse,
            Hit::Browse,
            body,
            None,
        );

        self.draw_checkbox(
            hdc,
            l.desktop,
            self.desktop,
            self.copy.desktop,
            Focus::Desktop,
            Hit::Desktop,
            body,
        );

        if let Some(hint) = &self.hint {
            paint::single_line_text(
                hdc,
                hint,
                Rect::new(inner_x, l.desktop.bottom() + m(4), inner_w, m(16)),
                theme::DANGER,
                body,
                DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
            );
        }

        paint::text(
            hdc,
            self.copy.note,
            Rect::new(inner_x, l.desktop.bottom() + m(22), inner_w, m(44)),
            theme::TEXT_MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );

        // License agreement card.
        paint::fill(hdc, l.agree_card, theme::SURFACE);
        paint::frame(
            hdc,
            l.agree_card,
            if self.agree {
                theme::ACCENT
            } else {
                theme::BORDER_DIM
            },
            stroke,
        );
        if self.agree {
            paint::fill(
                hdc,
                Rect::new(l.agree_card.x, l.agree_card.y, m(3).max(2), l.agree_card.h),
                theme::ACCENT,
            );
        }
        self.draw_checkbox(
            hdc,
            l.agree,
            self.agree,
            self.copy.agree_label,
            Focus::Agree,
            Hit::Agree,
            body,
        );

        // Bottom action bar.
        self.draw_button(
            hdc,
            l.license,
            self.copy.license_button,
            false,
            Focus::License,
            Hit::License,
            self.fonts.mono,
            None,
        );
        self.draw_button(
            hdc,
            l.secondary,
            self.copy.cancel_button,
            false,
            Focus::Secondary,
            Hit::Secondary,
            body,
            None,
        );
        self.draw_button(
            hdc,
            l.primary,
            self.copy.install_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
            None,
        );
    }

    pub(super) fn draw_license(&self, hdc: HDC, l: &Layout) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let body = self.ui_body_font();

        // Panel header bar matching `widgets::panel`.
        paint::fill(hdc, l.license_header, theme::SURFACE);
        paint::frame(hdc, l.license_header, theme::BORDER, stroke);
        paint::fill(
            hdc,
            Rect::new(
                l.license_header.x + m(10),
                l.license_header.y + (l.license_header.h - m(12)) / 2,
                m(3).max(2),
                m(12),
            ),
            theme::ACCENT,
        );
        paint::single_line_text(
            hdc,
            self.copy.license_title,
            Rect::new(
                l.license_header.x + m(20),
                l.license_header.y,
                (l.license_header.w - m(30)).max(1),
                l.license_header.h,
            ),
            theme::TEXT,
            body,
            DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
        );

        // Pure-black scrollable AGPL terminal frame.
        paint::fill(hdc, l.license_box, theme::BG);
        paint::frame(hdc, l.license_box, theme::BORDER, stroke);

        self.draw_button(
            hdc,
            l.primary,
            self.copy.back_button,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
            None,
        );
    }

    pub(super) fn draw_installing(&self, hdc: HDC, l: &Layout) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let body = self.ui_body_font();
        let current_stage = self.stage.min(4);

        self.draw_hero(
            hdc,
            l.hero,
            theme::ACCENT,
            self.copy.installing_title,
            self.copy.stages[current_stage],
            None,
            true,
        );

        let card_top = l.hero.bottom() + m(10);
        let card = Rect::new(
            l.content.x,
            card_top,
            l.content.w,
            (l.content.bottom() - card_top).max(m(180)),
        );
        paint::fill(hdc, card, theme::SURFACE);
        paint::frame(hdc, card, theme::BORDER, stroke);

        let pad = m(14);
        let inner_x = card.x + pad;
        let inner_w = (card.w - pad * 2).max(1);

        // Header row: PROGRESS label + destination path.
        let prog_w = paint::text_width(hdc, "PROGRESS", self.fonts.mono_sm);
        paint::single_line_text(
            hdc,
            "PROGRESS",
            Rect::new(inner_x, card.y + m(12), prog_w + m(6), m(16)),
            theme::TEXT_MUTED,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        paint::single_line_text(
            hdc,
            &self.dir,
            Rect::new(
                inner_x + prog_w + m(12),
                card.y + m(12),
                (inner_w - prog_w - m(12)).max(1),
                m(16),
            ),
            theme::TEXT_DIM,
            self.fonts.body,
            DT_RIGHT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
        );

        // Framed 24-segment discrete solid block progress meter.
        let track = Rect::new(inner_x, card.y + m(34), inner_w, m(18));
        paint::fill(hdc, track, theme::BG);
        paint::frame(hdc, track, theme::BORDER_DIM, stroke);
        let meter_inset = m(3).max(2);
        paint::discrete_meter(
            hdc,
            track.inset(meter_inset, meter_inset),
            24,
            self.progress,
            theme::ACCENT,
            theme::DIVIDER,
            m(2),
        );

        // Divider above stage checklist.
        let list_top = track.bottom() + m(14);
        paint::fill(
            hdc,
            Rect::new(inner_x, list_top, inner_w, stroke),
            theme::DIVIDER,
        );

        // 5-stage terminal checklist.
        let tag_w = paint::text_width(hdc, "[OK]", self.fonts.mono_sm) + m(8);
        let row_h = m(22);
        for (idx, stage_label) in self.copy.stages.iter().enumerate() {
            let y = list_top + m(10) + idx as i32 * row_h;
            let (tag, tag_color, label_color) = if idx < current_stage {
                ("[OK]", theme::SUCCESS, theme::TEXT_MUTED)
            } else if idx == current_stage {
                ("[>>]", theme::ACCENT, theme::TEXT)
            } else {
                ("[..]", theme::TEXT_DIM, theme::TEXT_DIM)
            };
            paint::single_line_text(
                hdc,
                tag,
                Rect::new(inner_x, y, tag_w, row_h),
                tag_color,
                self.fonts.mono_sm,
                DT_LEFT.0 | DT_VCENTER.0,
            );
            paint::single_line_text(
                hdc,
                stage_label,
                Rect::new(inner_x + tag_w, y, (inner_w - tag_w).max(1), row_h),
                label_color,
                body,
                DT_LEFT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
            );
        }

        // Bottom note inside card.
        paint::text(
            hdc,
            self.copy.installing_note,
            Rect::new(inner_x, card.bottom() - m(36), inner_w, m(30)),
            theme::TEXT_MUTED,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_status_page(
        &self,
        hdc: HDC,
        l: &Layout,
        accent: u32,
        badge: &str,
        section_tag: &str,
        heading: &str,
        subtitle: &str,
        message: &str,
        summary: Option<[(&str, &str); 2]>,
        primary_label: &str,
        primary_icon: Option<[u16; 16]>,
        secondary_label: Option<&str>,
    ) {
        let m = |value: i32| self.px(value);
        let stroke = self.stroke();
        let body = self.ui_body_font();

        self.draw_hero(
            hdc,
            l.hero,
            accent,
            heading,
            subtitle,
            Some((badge, accent)),
            false,
        );

        let card_top = l.hero.bottom() + m(10);
        let card_h = (l.primary.y - m(12) - card_top).max(m(120));
        let card = Rect::new(l.content.x, card_top, l.content.w, card_h);
        paint::fill(hdc, card, theme::SURFACE);
        paint::frame(hdc, card, theme::BORDER_DIM, stroke);
        paint::fill(hdc, Rect::new(card.x, card.y, m(3).max(2), card.h), accent);

        let pad = m(16);
        let inner_x = card.x + pad;
        let inner_w = (card.w - pad * 2).max(1);

        paint::single_line_text(
            hdc,
            section_tag,
            Rect::new(inner_x, card.y + m(12), inner_w, m(16)),
            accent,
            self.fonts.mono_sm,
            DT_LEFT.0 | DT_VCENTER.0,
        );
        paint::fill(
            hdc,
            Rect::new(inner_x, card.y + m(32), inner_w, stroke),
            theme::DIVIDER,
        );

        let msg_h = if summary.is_some() {
            m(54)
        } else {
            card_h - m(54)
        };
        paint::text(
            hdc,
            message,
            Rect::new(inner_x, card.y + m(44), inner_w, msg_h.max(m(40))),
            theme::TEXT,
            body,
            DT_WORDBREAK.0 | DT_TOP.0,
        );

        if let Some(rows) = summary {
            let mut y = card.y + m(106);
            let row_h = m(26);
            for (k, v) in rows {
                if y + row_h > card.bottom() - m(8) {
                    break;
                }
                paint::fill(hdc, Rect::new(inner_x, y, inner_w, stroke), theme::DIVIDER);
                let key_w = m(84);
                paint::single_line_text(
                    hdc,
                    k,
                    Rect::new(inner_x, y + stroke, key_w, row_h - stroke),
                    theme::TEXT_MUTED,
                    self.fonts.mono_sm,
                    DT_LEFT.0 | DT_VCENTER.0,
                );
                paint::single_line_text(
                    hdc,
                    v,
                    Rect::new(
                        inner_x + key_w,
                        y + stroke,
                        (inner_w - key_w).max(1),
                        row_h - stroke,
                    ),
                    theme::TEXT,
                    self.fonts.body,
                    DT_RIGHT.0 | DT_VCENTER.0 | DT_END_ELLIPSIS.0,
                );
                y += row_h;
            }
        }

        if let Some(label) = secondary_label {
            self.draw_button(
                hdc,
                l.secondary,
                label,
                false,
                Focus::Secondary,
                Hit::Secondary,
                body,
                None,
            );
        }
        self.draw_button(
            hdc,
            l.primary,
            primary_label,
            true,
            Focus::Primary,
            Hit::Primary,
            body,
            primary_icon,
        );
    }

    pub(super) fn draw_done(&self, hdc: HDC, l: &Layout) {
        let version = env!("CARGO_PKG_VERSION");
        let version_tag = format!("v{version}");
        let body_text = self.copy.done(version, &self.dir);
        self.draw_status_page(
            hdc,
            l,
            theme::SUCCESS,
            "READY",
            "INSTALLATION COMPLETE",
            self.copy.done_title,
            &version_tag,
            &body_text,
            Some([("VERSION", &version_tag), ("PATH", &self.dir)]),
            self.copy.launch_button,
            Some(icons::LAUNCH_16),
            Some(self.copy.close_button),
        );
    }

    pub(super) fn draw_failed(&self, hdc: HDC, l: &Layout) {
        let message = self.copy.failed(self.error);
        let subtitle = match self.error {
            Some(code) => format!("EXIT CODE {code}"),
            None => "PROCESS ERROR".to_owned(),
        };
        self.draw_status_page(
            hdc,
            l,
            theme::DANGER,
            "FAILED",
            "INSTALLATION ERROR",
            self.copy.failed_title,
            &subtitle,
            &message,
            None,
            self.copy.close_button,
            None,
            None,
        );
    }

    pub(super) fn draw_blocked(&self, hdc: HDC, l: &Layout, kind: Blocked) {
        let (heading, subtitle, message) = match kind {
            Blocked::OldInno => (
                self.copy.blocked_title,
                "LEGACY INNO SETUP DETECTED",
                self.copy.blocked_body,
            ),
            Blocked::MissingCore => (
                self.copy.missing_title,
                "EMBEDDED PAYLOAD MISSING",
                self.copy.missing_body,
            ),
        };
        self.draw_status_page(
            hdc,
            l,
            theme::WARN,
            "BLOCKED",
            "PREFLIGHT CHECK",
            heading,
            subtitle,
            message,
            None,
            self.copy.close_button,
            None,
            None,
        );
    }
}
