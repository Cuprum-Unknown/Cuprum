//! Installer window state, layout and controls.

use std::path::PathBuf;
use std::process::Child;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, HBRUSH, HGDIOBJ, InvalidateRect};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, EC_LEFTMARGIN, EC_RIGHTMARGIN, GetWindowTextW, HICON, KillTimer, SW_HIDE,
    SW_SHOW, SendMessageW, SetTimer, SetWindowTextW, ShowWindow, WM_SETFONT,
};
use windows::core::PCWSTR;

use crate::paint::{self, Fonts, Rect};
use crate::platform;
use crate::text::Strings;

mod view;
mod window;
pub use window::run;

const TIMER_ID: usize = 1;
const EDIT_ID: i32 = 101;
const LICENSE_ID: i32 = 102;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_READONLY: u32 = 0x0800;
const WS_VSCROLL: u32 = 0x0020_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Options,
    License,
    Installing,
    Done,
    Failed,
    Blocked(Blocked),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Blocked {
    OldInno,
    MissingCore,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Directory,
    Browse,
    Desktop,
    Agree,
    License,
    Primary,
    Secondary,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Close,
    Directory,
    Browse,
    Desktop,
    Agree,
    License,
    Primary,
    Secondary,
    None,
}

struct BrowseRequest {
    hwnd: HWND,
    current: String,
    title: &'static str,
}

struct Layout {
    w: i32,
    h: i32,
    title: Rect,
    close: Rect,
    tabs: Rect,
    panel: Rect,
    inner: Rect,
    edit: Rect,
    browse: Rect,
    desktop: Rect,
    agree: Rect,
    license: Rect,
    license_box: Rect,
    primary: Rect,
    secondary: Rect,
}

struct State {
    hwnd: HWND,
    edit_hwnd: HWND,
    license_hwnd: HWND,
    edit_brush: HBRUSH,
    icon_big: Option<HICON>,
    icon_small: Option<HICON>,
    dpi: i32,
    width: i32,
    height: i32,
    copy: &'static Strings,
    page: Page,
    dir: String,
    desktop: bool,
    agree: bool,
    focus: Focus,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    hint: Option<String>,
    error: Option<i32>,
    progress: f32,
    target: f32,
    stage: usize,
    child: Option<Child>,
    core_path: Option<PathBuf>,
    core: &'static [u8],
    fonts: Fonts,
}

impl State {
    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn px(&self, value: i32) -> i32 {
        (value as f32 * self.scale()).round() as i32
    }

    fn layout(&self) -> Layout {
        let m = |value: i32| self.px(value);
        let w = self.width;
        let h = self.height;
        let panel = Rect::new(m(24), m(84), w - m(48), h - m(84) - m(76));
        let inner = Rect::new(
            panel.x + m(24),
            panel.y + m(24),
            panel.w - m(48),
            panel.h - m(48),
        );
        let edit = Rect::new(inner.x, panel.y + m(114), inner.w - m(92) - m(8), m(32));
        let browse = Rect::new(edit.right() + m(8), edit.y, m(92), m(32));
        let primary = Rect::new(w - m(24) - m(112), h - m(24) - m(34), m(112), m(34));
        let secondary = Rect::new(primary.x - m(8) - m(96), primary.y, m(96), m(34));
        let license_button = Rect::new(m(24), primary.y, m(118), m(34));
        let license_box = Rect::new(inner.x, panel.y + m(56), inner.w, panel.h - m(56) - m(24));
        Layout {
            w,
            h,
            title: Rect::new(0, 0, w, m(34)),
            close: Rect::new(w - m(38), 0, m(38), m(34)),
            tabs: Rect::new(0, m(34), w, m(34)),
            panel,
            inner,
            edit,
            browse,
            desktop: Rect::new(inner.x, panel.y + m(164), inner.w, m(24)),
            agree: Rect::new(inner.x, panel.y + m(258), inner.w, m(24)),
            license: license_button,
            license_box,
            primary,
            secondary,
        }
    }

    fn place_edit(&self) {
        let l = self.layout();
        let inset = self.px(2);
        self.place_child(self.edit_hwnd, l.edit, self.page == Page::Options, inset);
        self.place_child(
            self.license_hwnd,
            l.license_box,
            self.page == Page::License,
            inset,
        );
    }

    fn place_child(&self, hwnd: HWND, rect: Rect, visible: bool, inset: i32) {
        // SAFETY: hwnd is a valid child window; moving/hiding is safe.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::MoveWindow(
                hwnd,
                rect.x + inset,
                rect.y + inset,
                (rect.w - inset * 2).max(1),
                (rect.h - inset * 2).max(1),
                true,
            );
            let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    fn invalidate(&self) {
        // SAFETY: hwnd is valid while state exists.
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn set_focus(&mut self, focus: Focus, move_system_focus: bool) {
        self.focus = focus;
        if move_system_focus {
            // SAFETY: both handles are valid window handles.
            unsafe {
                if focus == Focus::Directory {
                    let _ = SetFocus(Some(self.edit_hwnd));
                } else {
                    let _ = SetFocus(Some(self.hwnd));
                }
            }
        }
        self.invalidate();
    }

    fn read_dir(&self) -> String {
        let mut buffer = vec![0u16; 1024];
        // SAFETY: buffer is valid for GetWindowTextW; the length is returned in UTF-16 units.
        let len = unsafe { GetWindowTextW(self.edit_hwnd, &mut buffer) };
        let len = usize::try_from(len).unwrap_or(0).min(buffer.len());
        String::from_utf16_lossy(&buffer[..len])
    }

    fn set_dir(&self, value: &str) {
        let text = paint::wide(value);
        // SAFETY: text is a live null-terminated UTF-16 string.
        unsafe {
            let _ = SetWindowTextW(self.edit_hwnd, PCWSTR(text.as_ptr()));
        }
    }

    fn hit(&self, x: i32, y: i32) -> Hit {
        let l = self.layout();
        if l.close.contains(x, y) {
            return Hit::Close;
        }
        match self.page {
            Page::Options => {
                if l.browse.contains(x, y) {
                    Hit::Browse
                } else if l.edit.contains(x, y) {
                    Hit::Directory
                } else if l.desktop.contains(x, y) {
                    Hit::Desktop
                } else if l.agree.contains(x, y) {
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
                if l.primary.contains(x, y) {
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

    fn activate_hit(&mut self, hit: Hit) -> Option<BrowseRequest> {
        if self.page == Page::Installing {
            return None;
        }
        match hit {
            Hit::Close => self.close(),
            Hit::Browse => return Some(self.prepare_browse()),
            Hit::Desktop => {
                self.desktop = !self.desktop;
                self.focus = Focus::Desktop;
                self.invalidate();
            }
            Hit::Agree => {
                self.agree = !self.agree;
                self.hint = None;
                self.focus = Focus::Agree;
                self.invalidate();
            }
            Hit::Primary => self.activate_primary(),
            Hit::Secondary => self.activate_secondary(),
            Hit::License => self.open_license(),
            Hit::Directory => {
                self.focus = Focus::Directory;
                // SAFETY: edit_hwnd is valid.
                unsafe {
                    let _ = SetFocus(Some(self.edit_hwnd));
                }
                self.invalidate();
            }
            Hit::None => {
                self.set_focus(Focus::Primary, true);
            }
        }
        None
    }

    fn prepare_browse(&self) -> BrowseRequest {
        let current = self.read_dir();
        BrowseRequest {
            hwnd: self.hwnd,
            current: current.trim().trim_matches('"').to_owned(),
            title: self.copy.browse_title,
        }
    }

    fn finish_browse(&mut self, picked: Option<String>) {
        if let Some(dir) = picked {
            self.set_dir(&dir);
            self.hint = None;
        }
        self.focus = Focus::Browse;
        // SAFETY: returning focus to the main window after the modal dialog.
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
        self.invalidate();
    }

    fn open_license(&mut self) {
        self.page = Page::License;
        self.focus = Focus::Primary;
        self.place_edit();
        // SAFETY: returning focus to the main window for the back button.
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
        self.invalidate();
    }

    fn close_license(&mut self) {
        if self.page != Page::License {
            return;
        }
        self.page = Page::Options;
        self.focus = Focus::Primary;
        self.place_edit();
        // SAFETY: returning focus to the main window for the options buttons.
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
        self.invalidate();
    }

    fn activate_primary(&mut self) {
        match self.page {
            Page::Options => self.start_install(),
            Page::License => self.close_license(),
            Page::Done => {
                let _ = platform::launch_app(&self.dir);
                self.close();
            }
            Page::Failed | Page::Blocked(_) => self.close(),
            Page::Installing => {}
        }
    }

    fn activate_secondary(&mut self) {
        match self.page {
            Page::Options | Page::Done => self.close(),
            _ => {}
        }
    }

    fn activate_focused(&mut self) -> Option<BrowseRequest> {
        match self.focus {
            Focus::Primary => self.activate_primary(),
            Focus::Secondary => self.activate_secondary(),
            Focus::Desktop => {
                self.desktop = !self.desktop;
                self.invalidate();
            }
            Focus::Agree => {
                self.agree = !self.agree;
                self.hint = None;
                self.invalidate();
            }
            Focus::Browse => return Some(self.prepare_browse()),
            Focus::License => self.open_license(),
            Focus::Directory => self.activate_primary(),
        }
        None
    }

    fn close(&mut self) {
        if self.page == Page::Installing {
            return;
        }
        // SAFETY: hwnd is valid; DestroyWindow starts teardown and WM_DESTROY quits.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn escape(&mut self) {
        if self.page == Page::License {
            self.close_license();
        } else if self.page != Page::Installing {
            self.close();
        }
    }

    fn cycle_focus(&mut self, backwards: bool) {
        let order: &[Focus] = match self.page {
            Page::Options => &[
                Focus::Directory,
                Focus::Browse,
                Focus::Desktop,
                Focus::Agree,
                Focus::License,
                Focus::Primary,
                Focus::Secondary,
            ],
            Page::License => &[Focus::Primary],
            Page::Done => &[Focus::Primary, Focus::Secondary],
            Page::Failed | Page::Blocked(_) => &[Focus::Primary],
            Page::Installing => &[],
        };
        if order.is_empty() {
            return;
        }
        let current = order
            .iter()
            .position(|item| *item == self.focus)
            .unwrap_or(0);
        let next = if backwards {
            (current + order.len() - 1) % order.len()
        } else {
            (current + 1) % order.len()
        };
        self.set_focus(order[next], true);
    }

    fn on_key(&mut self, key: u32, shift: bool) -> Option<BrowseRequest> {
        if key == VK_TAB.0 as u32 {
            self.cycle_focus(shift);
        } else if key == VK_RETURN.0 as u32 {
            return self.activate_focused();
        } else if key == VK_ESCAPE.0 as u32 {
            self.escape();
        } else if key == VK_SPACE.0 as u32 {
            match self.focus {
                Focus::Desktop => {
                    self.desktop = !self.desktop;
                    self.invalidate();
                }
                Focus::Agree => {
                    self.agree = !self.agree;
                    self.hint = None;
                    self.invalidate();
                }
                Focus::Primary => self.activate_primary(),
                Focus::Secondary => self.activate_secondary(),
                Focus::License => self.open_license(),
                Focus::Browse => return Some(self.prepare_browse()),
                Focus::Directory => {}
            }
        }
        None
    }

    fn start_install(&mut self) {
        if !self.agree {
            self.hint = Some(self.copy.agree_required.to_owned());
            self.focus = Focus::Agree;
            self.invalidate();
            return;
        }
        let mut dir = self.read_dir().trim().trim_matches('"').replace('/', "\\");
        if dir.is_empty() {
            self.hint = Some(self.copy.dir_empty.to_owned());
            self.invalidate();
            return;
        }
        if dir.contains('"') {
            self.hint = Some(self.copy.dir_quotes.to_owned());
            self.invalidate();
            return;
        }
        while dir.len() > 3 && dir.ends_with('\\') {
            dir.pop();
        }
        if dir.len() <= 3 || !std::path::Path::new(&dir).is_absolute() {
            self.hint = Some(self.copy.dir_invalid.to_owned());
            self.invalidate();
            return;
        }
        self.hint = None;
        self.error = None;
        self.set_dir(&dir);
        self.dir = dir.clone();
        let core_path = match platform::extract_core(self.core) {
            Ok(path) => path,
            Err(_) => {
                self.page = Page::Failed;
                self.error = None;
                self.focus = Focus::Primary;
                self.place_edit();
                self.invalidate();
                return;
            }
        };
        platform::remove_file(&platform::progress_path());
        match platform::spawn_core(&core_path, &dir, self.desktop) {
            Ok(child) => {
                self.child = Some(child);
                self.core_path = Some(core_path);
                self.page = Page::Installing;
                self.progress = 0.0;
                self.target = 0.04;
                self.stage = 0;
                self.place_edit();
                // SAFETY: hwnd is valid and the timer is killed in on_finished/drop.
                unsafe {
                    let _ = SetTimer(Some(self.hwnd), TIMER_ID, 50, None);
                }
                self.invalidate();
            }
            Err(_) => {
                platform::remove_file(&core_path);
                self.page = Page::Failed;
                self.error = None;
                self.focus = Focus::Primary;
                self.place_edit();
                self.invalidate();
            }
        }
    }

    fn on_timer(&mut self) {
        if self.page != Page::Installing {
            return;
        }
        if let Some(value) = platform::read_progress() {
            let target = f32::from(value) / 100.0;
            if target > self.target {
                self.target = target.min(1.0);
            }
            self.stage = match value {
                0..=9 => 0,
                10..=43 => 1,
                44..=79 => 2,
                80..=95 => 3,
                _ => 4,
            };
        }
        if self.target >= 1.0 {
            self.progress = 1.0;
        } else {
            let delta = self.target - self.progress;
            if delta > 0.0 {
                self.progress += (delta * 0.22).max(0.004).min(delta);
            }
        }
        let status = match self.child.as_mut() {
            Some(child) => child.try_wait(),
            None => Ok(Some(std::process::ExitStatus::default())),
        };
        match status {
            Ok(Some(exit)) => {
                self.child = None;
                if exit.success() {
                    self.progress = 1.0;
                    self.error = None;
                    self.page = Page::Done;
                } else {
                    self.error = exit.code();
                    self.page = Page::Failed;
                }
                self.finish_install();
            }
            Ok(None) => {}
            Err(_) => {
                self.child = None;
                self.error = None;
                self.page = Page::Failed;
                self.finish_install();
            }
        }
        self.invalidate();
    }

    fn finish_install(&mut self) {
        // SAFETY: stopping a timer started by start_install is always safe.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
        if let Some(path) = self.core_path.take() {
            platform::remove_file(&path);
        }
        platform::remove_file(&platform::progress_path());
        self.focus = Focus::Primary;
        self.hover = None;
        self.pressed = None;
        self.place_edit();
        // SAFETY: returning keyboard focus to the main window.
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    fn set_dpi(&mut self, dpi: i32) {
        if dpi <= 0 || dpi == self.dpi {
            return;
        }
        self.dpi = dpi;
        let scale = self.scale();
        let new_fonts = Fonts::new(scale);
        // SAFETY: edit_hwnd and license_hwnd are valid; switch both controls to the new font
        // before assigning self.fonts so the previous HFONT handles are not deleted while in use.
        unsafe {
            SendMessageW(
                self.edit_hwnd,
                WM_SETFONT,
                Some(WPARAM(new_fonts.body.0 as usize)),
                Some(LPARAM(0)),
            );
            SendMessageW(
                self.license_hwnd,
                WM_SETFONT,
                Some(WPARAM(new_fonts.body.0 as usize)),
                Some(LPARAM(0)),
            );
            let margin = self.px(8);
            SendMessageW(
                self.edit_hwnd,
                windows::Win32::UI::Controls::EM_SETMARGINS,
                Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)),
                Some(LPARAM((margin | (margin << 16)) as isize)),
            );
        }
        self.fonts = new_fonts;
        self.place_edit();
        self.invalidate();
    }

    fn tab_index(&self) -> usize {
        match self.page {
            Page::Options | Page::License | Page::Blocked(_) => 0,
            Page::Installing | Page::Failed => 1,
            Page::Done => 2,
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // SAFETY: handles and resources are owned by this state and not reused.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.edit_brush.0));
            if let Some(icon) = self.icon_big {
                platform::destroy_icon(icon);
            }
            if let Some(icon) = self.icon_small {
                platform::destroy_icon(icon);
            }
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.try_wait();
        }
        if let Some(path) = self.core_path.take() {
            platform::remove_file(&path);
        }
        platform::remove_file(&platform::progress_path());
    }
}
