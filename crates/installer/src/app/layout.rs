//! Responsive layout geometry and pointer hit-testing for the installer window.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, ShowWindow};

use super::{Hit, Page, State};
use crate::paint::Rect;

pub(super) struct Layout {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) title: Rect,
    pub(super) minimize: Rect,
    pub(super) close: Rect,
    pub(super) status: Rect,
    pub(super) sidebar: Rect,
    pub(super) sidebar_steps: [Rect; 3],
    pub(super) sidebar_license: Rect,
    pub(super) sidebar_dock: Rect,
    pub(super) workspace: Rect,
    pub(super) content: Rect,
    pub(super) hero: Rect,
    pub(super) config_card: Rect,
    pub(super) edit: Rect,
    pub(super) browse: Rect,
    pub(super) desktop: Rect,
    pub(super) agree_card: Rect,
    pub(super) agree: Rect,
    pub(super) license: Rect,
    pub(super) license_header: Rect,
    pub(super) license_box: Rect,
    pub(super) primary: Rect,
    pub(super) secondary: Rect,
}

impl State {
    pub(super) fn layout(&self) -> Layout {
        let m = |value: i32| self.px(value);
        let w = self.width;
        let h = self.height;

        let title_h = m(40);
        let status_h = m(22);
        let sidebar_w = m(156);
        let btn_w = m(34);
        let btn_h = m(26);
        let btn_y = (title_h - btn_h) / 2;
        let close = Rect::new(w - m(10) - btn_w, btn_y, btn_w, btn_h);
        let minimize = Rect::new(close.x - m(6) - btn_w, btn_y, btn_w, btn_h);

        let body_h = (h - title_h - status_h).max(1);
        let sidebar = Rect::new(0, title_h, sidebar_w, body_h);
        let status = Rect::new(0, h - status_h, w, status_h);
        let workspace = Rect::new(sidebar_w, title_h, (w - sidebar_w).max(1), body_h);

        let step_y0 = sidebar.y + m(32);
        let step_h = m(30);
        let step_gap = m(2);
        let sidebar_steps = [
            Rect::new(0, step_y0, sidebar_w - self.stroke(), step_h),
            Rect::new(
                0,
                step_y0 + step_h + step_gap,
                sidebar_w - self.stroke(),
                step_h,
            ),
            Rect::new(
                0,
                step_y0 + (step_h + step_gap) * 2,
                sidebar_w - self.stroke(),
                step_h,
            ),
        ];
        let dock_h = m(48);
        let sidebar_dock = Rect::new(
            0,
            sidebar.bottom() - dock_h,
            sidebar_w - self.stroke(),
            dock_h,
        );
        let sidebar_license = Rect::new(
            0,
            sidebar_dock.y - m(8) - step_h,
            sidebar_w - self.stroke(),
            step_h,
        );

        let content = Rect::new(
            workspace.x + m(16),
            workspace.y + m(14),
            (workspace.w - m(32)).max(1),
            (workspace.h - m(28)).max(1),
        );

        let action_h = m(32);
        let primary = Rect::new(
            content.right() - m(138),
            content.bottom() - action_h,
            m(138),
            action_h,
        );
        let secondary = Rect::new(primary.x - m(8) - m(94), primary.y, m(94), action_h);
        let license = Rect::new(content.x, primary.y, m(104), action_h);

        let hero = Rect::new(content.x, content.y, content.w, m(70));
        let config_card = Rect::new(content.x, hero.bottom() + m(10), content.w, m(168));
        let card_pad = m(14);
        let card_inner_w = (config_card.w - card_pad * 2).max(1);
        let browse_w = m(92);
        let edit = Rect::new(
            config_card.x + card_pad,
            config_card.y + m(32),
            (card_inner_w - browse_w - m(8)).max(1),
            m(32),
        );
        let browse = Rect::new(edit.right() + m(8), edit.y, browse_w, m(32));
        let desktop = Rect::new(
            config_card.x + card_pad,
            edit.bottom() + m(10),
            card_inner_w,
            m(24),
        );

        let agree_card = Rect::new(content.x, config_card.bottom() + m(10), content.w, m(42));
        let agree = Rect::new(
            agree_card.x + card_pad,
            agree_card.y + (agree_card.h - m(26)) / 2,
            (agree_card.w - card_pad * 2).max(1),
            m(26),
        );

        let license_header = Rect::new(content.x, content.y, content.w, m(32));
        let license_box = Rect::new(
            content.x,
            license_header.bottom(),
            content.w,
            (primary.y - m(12) - license_header.bottom()).max(m(60)),
        );

        Layout {
            w,
            h,
            title: Rect::new(0, 0, w, title_h),
            minimize,
            close,
            status,
            sidebar,
            sidebar_steps,
            sidebar_license,
            sidebar_dock,
            workspace,
            content,
            hero,
            config_card,
            edit,
            browse,
            desktop,
            agree_card,
            agree,
            license,
            license_header,
            license_box,
            primary,
            secondary,
        }
    }

    pub(super) fn place_edit(&self) {
        let l = self.layout();
        let edit_h = self.px(16).max(12);
        let edit_pad_x = self.px(8);
        let edit_rect = Rect::new(
            l.edit.x + edit_pad_x,
            l.edit.y + (l.edit.h - edit_h) / 2,
            (l.edit.w - edit_pad_x * 2).max(1),
            edit_h,
        );
        self.place_child(self.edit_hwnd, edit_rect, self.page == Page::Options);

        let pad_x = self.px(8);
        let pad_y = self.px(6);
        let right_inset = self.stroke();
        let license_rect = Rect::new(
            l.license_box.x + pad_x,
            l.license_box.y + pad_y,
            (l.license_box.w - pad_x - right_inset).max(1),
            (l.license_box.h - pad_y * 2).max(1),
        );
        self.place_child(self.license_hwnd, license_rect, self.page == Page::License);
    }

    fn place_child(&self, hwnd: HWND, rect: Rect, visible: bool) {
        // SAFETY: hwnd is a valid child window; moving and toggling visibility is safe.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::MoveWindow(
                hwnd,
                rect.x,
                rect.y,
                rect.w.max(1),
                rect.h.max(1),
                true,
            );
            let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    pub(super) fn hit(&self, x: i32, y: i32) -> Hit {
        let l = self.layout();
        if l.minimize.contains(x, y) {
            return Hit::Minimize;
        }
        if l.close.contains(x, y) {
            return if self.page == Page::Installing {
                Hit::None
            } else {
                Hit::Close
            };
        }
        match self.page {
            Page::Options => {
                if l.sidebar_license.contains(x, y) {
                    Hit::SidebarLicense
                } else if l.browse.contains(x, y) {
                    Hit::Browse
                } else if l.edit.contains(x, y) {
                    Hit::Directory
                } else if l.desktop.contains(x, y) {
                    Hit::Desktop
                } else if l.agree.contains(x, y) || l.agree_card.contains(x, y) {
                    Hit::Agree
                } else if l.license.contains(x, y) {
                    Hit::License
                } else if l.primary.contains(x, y) {
                    Hit::Primary
                } else if l.secondary.contains(x, y) {
                    Hit::Secondary
                } else {
                    Hit::None
                }
            }
            Page::License => {
                if l.sidebar_steps[0].contains(x, y) {
                    Hit::SidebarOptions
                } else if l.sidebar_license.contains(x, y) {
                    Hit::SidebarLicense
                } else if l.primary.contains(x, y) {
                    Hit::Primary
                } else {
                    Hit::None
                }
            }
            Page::Done => {
                if l.primary.contains(x, y) {
                    Hit::Primary
                } else if l.secondary.contains(x, y) {
                    Hit::Secondary
                } else {
                    Hit::None
                }
            }
            Page::Failed | Page::Blocked(_) => {
                if l.primary.contains(x, y) {
                    Hit::Primary
                } else {
                    Hit::None
                }
            }
            Page::Installing => Hit::None,
        }
    }
}
