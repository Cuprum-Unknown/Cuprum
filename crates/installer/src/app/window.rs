//! Installer window creation, message loop and window procedure.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, HBRUSH, HDC, SetBkColor, SetTextColor, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EC_LEFTMARGIN,
    EC_RIGHTMARGIN, EN_SETFOCUS, ES_AUTOHSCROLL, ES_LEFT, GWLP_USERDATA, GetMessageW, GetParent,
    GetWindowLongPtrW, HICON, HMENU, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT,
    HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, ICON_BIG, ICON_SMALL, IDC_ARROW, LoadCursorW,
    MINMAXINFO, MSG, PostQuitMessage, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WM_CAPTURECHANGED,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_SETFONT, WM_SETICON, WM_SIZE, WM_TIMER,
    WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};
use windows::core::PCWSTR;

use crate::paint::{self, Fonts};
use crate::platform;
use crate::text;
use crate::theme;

use super::{
    Blocked, BrowseRequest, EDIT_ID, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, Focus, Hit,
    LICENSE_ID, Page, State, TIMER_ID, WS_VSCROLL,
};

enum PostAction {
    None,
    Capture,
    FocusEdit(HWND),
    ReleaseOnly,
    ReleaseAndClick(Hit),
    Browse(BrowseRequest),
}

fn run_browse(request: BrowseRequest) {
    let picked = platform::pick_folder(request.hwnd, &request.current, request.title);
    // SAFETY: re-read GWLP_USERDATA after the modal loop in case the window was destroyed.
    unsafe {
        let ptr = GetWindowLongPtrW(request.hwnd, GWLP_USERDATA) as *mut State;
        if !ptr.is_null() {
            (*ptr).finish_browse(picked);
        }
    }
}

pub fn run(core: &'static [u8], icon: &[u8], fonts: &[&[u8]], license: &str) -> Result<(), String> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if platform::has_silent_arg(&args) {
        return match platform::run_silent(core, &args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(error) => Err(format!("Cuprum installer: {error}")),
        };
    }

    platform::init_process();
    for font in fonts {
        platform::load_font(font);
    }

    let lang = text::detect_language();
    let copy = text::strings(lang);
    // SAFETY: Win32 handles and buffers are valid for this call.
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }.unwrap_or_default().into();
    let class_name = paint::wide("CuprumInstallerWindow");
    // SAFETY: Win32 handles and buffers are valid for this call.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: Default::default(),
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: HICON::default(),
        hCursor: cursor,
        hbrBackground: HBRUSH::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        hIconSm: HICON::default(),
    };
    // SAFETY: the class name and window are live for the lifetime of the message loop.
    unsafe {
        if RegisterClassExW(&wc) == 0 {
            platform::uninit_process();
            return Err("Cuprum installer: cannot register the window class.".to_owned());
        }
    }

    let dpi = platform::system_dpi();
    let scale = dpi as f32 / 96.0;
    let width = (740.0 * scale).round() as i32;
    let height = (500.0 * scale).round() as i32;
    // SAFETY: Win32 handles and buffers are valid for this call.
    let screen_w = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
        )
    };
    // SAFETY: Win32 handles and buffers are valid for this call.
    let screen_h = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
        )
    };
    let title = paint::wide("Cuprum");
    // SAFETY: all arguments are valid for CreateWindowExW; the window lives until destroyed.
    let hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
            (screen_w - width) / 2,
            (screen_h - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(_) => {
            platform::uninit_process();
            return Err("Cuprum installer: cannot create the window.".to_owned());
        }
    };

    let page = if core.is_empty() {
        Page::Blocked(Blocked::MissingCore)
    } else if platform::old_inno_installed() {
        Page::Blocked(Blocked::OldInno)
    } else {
        Page::Options
    };
    let dir = platform::existing_install_dir().unwrap_or_else(platform::default_install_dir);

    let edit_class = paint::wide("EDIT");
    let initial = paint::wide(&dir);
    // SAFETY: the edit class and initial text are live for this call.
    let edit_hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(edit_class.as_ptr()),
            PCWSTR(initial.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                WS_CHILD.0 | WS_VISIBLE.0 | ES_LEFT as u32 | ES_AUTOHSCROLL as u32,
            ),
            0,
            0,
            10,
            10,
            Some(hwnd),
            Some(HMENU(EDIT_ID as *mut c_void)),
            Some(instance),
            None,
        )
    } {
        Ok(edit_hwnd) => edit_hwnd,
        Err(_) => {
            // SAFETY: Win32 handles and buffers are valid for this call.
            let _ = unsafe { DestroyWindow(hwnd) };
            platform::uninit_process();
            return Err("Cuprum installer: cannot create the path field.".to_owned());
        }
    };

    let license_class = paint::wide("EDIT");
    let license_text = paint::wide(&license.replace('\n', "\r\n"));
    // SAFETY: the edit class and license text are live for this call.
    let license_hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(license_class.as_ptr()),
            PCWSTR(license_text.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                WS_CHILD.0 | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY,
            ),
            0,
            0,
            10,
            10,
            Some(hwnd),
            Some(HMENU(LICENSE_ID as *mut c_void)),
            Some(instance),
            None,
        )
    } {
        Ok(license_hwnd) => license_hwnd,
        Err(_) => {
            // SAFETY: Win32 handles and buffers are valid for this call.
            let _ = unsafe { DestroyWindow(hwnd) };
            platform::uninit_process();
            return Err("Cuprum installer: cannot create the license view.".to_owned());
        }
    };

    // SAFETY: brush is created and owned by the state; it is freed in Drop.
    let edit_brush = unsafe { CreateSolidBrush(COLORREF(theme::BG)) };
    let state = Box::new(State {
        hwnd,
        edit_hwnd,
        license_hwnd,
        edit_brush,
        icon_big: None,
        icon_small: None,
        dpi,
        width,
        height,
        lang,
        copy,
        page,
        dir,
        desktop: false,
        agree: false,
        focus: Focus::Primary,
        hover: None,
        pressed: None,
        hint: None,
        error: None,
        progress: 0.0,
        target: 0.0,
        stage: 0,
        tick: 0,
        child: None,
        core_path: None,
        core,
        fonts: Fonts::new(scale),
    });
    let state_ptr = Box::into_raw(state);
    // SAFETY: state_ptr is valid until WM_NCDESTROY frees it; the window stores it.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    }
    // SAFETY: the pointer is valid and uniquely owned by the window.
    let state = unsafe { &mut *state_ptr };
    state.icon_big = platform::create_icon(icon, 48);
    state.icon_small = platform::create_icon(icon, 16);
    if let Some(icon) = state.icon_big {
        // SAFETY: SendMessageW with ICON_BIG accepts an HICON in lParam.
        unsafe {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
    if let Some(icon) = state.icon_small {
        // SAFETY: SendMessageW with ICON_SMALL accepts an HICON in lParam.
        unsafe {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
    // SAFETY: both window handles and font handles are valid.
    unsafe {
        SendMessageW(
            edit_hwnd,
            WM_SETFONT,
            Some(WPARAM(state.fonts.body.0 as usize)),
            Some(LPARAM(0)),
        );
        SendMessageW(
            license_hwnd,
            WM_SETFONT,
            Some(WPARAM(state.fonts.mono.0 as usize)),
            Some(LPARAM(0)),
        );
        SendMessageW(
            edit_hwnd,
            windows::Win32::UI::Controls::EM_SETMARGINS,
            Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)),
            Some(LPARAM(0)),
        );
    }
    state.place_edit();

    // SAFETY: showing and updating a valid window handle.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
    }
    state.set_focus(Focus::Primary, true);

    let mut msg = MSG::default();
    loop {
        // SAFETY: GetMessageW writes into the stack MSG; zero means quit and -1 means error.
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if result.0 <= 0 {
            break;
        }
        if msg.message == WM_KEYDOWN && self_handle_edit_key(&msg) {
            continue;
        }
        // SAFETY: standard message pump for the registered window.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    platform::uninit_process();
    Ok(())
}

fn self_handle_edit_key(msg: &MSG) -> bool {
    // SAFETY: the message belongs to a live window; the state pointer is checked for null
    // and the &mut State borrow ends before any modal dialog runs.
    let (handled, browse) = unsafe {
        let Ok(parent) = GetParent(msg.hwnd) else {
            return false;
        };
        let ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut State;
        if ptr.is_null() {
            return false;
        }
        let state = &mut *ptr;
        if msg.hwnd != state.edit_hwnd && msg.hwnd != state.license_hwnd {
            return false;
        }
        let key = msg.wParam.0 as u32;
        if msg.hwnd == state.license_hwnd {
            if key == VK_ESCAPE.0 as u32 {
                state.escape();
                (true, None)
            } else if key == VK_TAB.0 as u32 {
                let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
                state.cycle_focus(shift);
                (true, None)
            } else {
                (false, None)
            }
        } else if key == VK_TAB.0 as u32 {
            let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
            state.cycle_focus(shift);
            (true, None)
        } else if key == VK_RETURN.0 as u32 {
            (true, state.activate_focused())
        } else if key == VK_ESCAPE.0 as u32 {
            state.escape();
            (true, None)
        } else {
            (false, None)
        }
    };
    if let Some(request) = browse {
        run_browse(request);
    }
    handled
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the process has a valid window; userdata is either null or a live Box<State>.
    // Any action that can re-enter wndproc (capture release, focus change, or modal folder
    // picker) runs only after the &mut State borrow has ended.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let mut action = PostAction::None;
        let result = {
            let state = &mut *ptr;
            match msg {
                WM_ERASEBKGND => LRESULT(1),
                WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                    let hdc = HDC(wparam.0 as *mut c_void);
                    let _ = SetTextColor(hdc, COLORREF(theme::TEXT));
                    let _ = SetBkColor(hdc, COLORREF(theme::BG));
                    LRESULT(state.edit_brush.0 as isize)
                }
                WM_PAINT => {
                    state.paint();
                    LRESULT(0)
                }
                WM_SIZE => {
                    state.width = (lparam.0 & 0xffff) as u16 as i16 as i32;
                    state.height = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
                    state.place_edit();
                    state.invalidate();
                    LRESULT(0)
                }
                WM_DPICHANGED => {
                    let dpi = ((wparam.0 >> 16) & 0xffff) as i32;
                    state.set_dpi(dpi);
                    let suggested = &*(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    LRESULT(0)
                }
                WM_NCCALCSIZE => {
                    if wparam.0 != 0 {
                        LRESULT(0)
                    } else {
                        DefWindowProcW(hwnd, msg, wparam, lparam)
                    }
                }
                WM_GETMINMAXINFO => {
                    let info = &mut *(lparam.0 as *mut MINMAXINFO);
                    let m = |value: i32| (value as f32 * state.dpi as f32 / 96.0).round() as i32;
                    info.ptMinTrackSize.x = m(660);
                    info.ptMinTrackSize.y = m(450);
                    LRESULT(0)
                }
                WM_NCHITTEST => {
                    let result = DefWindowProcW(hwnd, msg, wparam, lparam);
                    if result.0 as u32 != HTCLIENT {
                        return result;
                    }
                    let mut point = POINT {
                        x: (lparam.0 & 0xffff) as u16 as i16 as i32,
                        y: ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
                    };
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point);
                    let edge = state.px(6);
                    let left = point.x < edge;
                    let right = point.x >= state.width - edge;
                    let top = point.y < edge;
                    let bottom = point.y >= state.height - edge;
                    let border = match (left, right, top, bottom) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => 0,
                    };
                    if border != 0 {
                        return LRESULT(border as isize);
                    }
                    let layout = state.layout();
                    if layout.title.contains(point.x, point.y)
                        && !layout.minimize.contains(point.x, point.y)
                        && !layout.close.contains(point.x, point.y)
                    {
                        return LRESULT(HTCAPTION as isize);
                    }
                    result
                }
                WM_MOUSEMOVE => {
                    let x = (lparam.0 & 0xffff) as u16 as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
                    let hit = state.hit(x, y);
                    let hover = if hit == Hit::None { None } else { Some(hit) };
                    if state.hover != hover {
                        state.hover = hover;
                        state.invalidate();
                    }
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut track);
                    LRESULT(0)
                }
                WM_MOUSELEAVE => {
                    if state.hover.take().is_some() {
                        state.invalidate();
                    }
                    LRESULT(0)
                }
                WM_CAPTURECHANGED => {
                    if state.pressed.take().is_some() {
                        state.invalidate();
                    }
                    LRESULT(0)
                }
                WM_LBUTTONDOWN => {
                    let x = (lparam.0 & 0xffff) as u16 as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
                    let hit = state.hit(x, y);
                    if hit == Hit::Minimize {
                        state.pressed = Some(Hit::Minimize);
                        state.invalidate();
                        action = PostAction::Capture;
                    } else if state.page != Page::Installing {
                        match hit {
                            Hit::Directory => {
                                state.pressed = None;
                                state.focus = Focus::Directory;
                                state.invalidate();
                                action = PostAction::FocusEdit(state.edit_hwnd);
                            }
                            Hit::None => {
                                state.pressed = None;
                                state.set_focus(Focus::Primary, true);
                            }
                            hit => {
                                state.pressed = Some(hit);
                                state.invalidate();
                                action = PostAction::Capture;
                            }
                        }
                    }
                    LRESULT(0)
                }
                WM_LBUTTONUP => {
                    if let Some(pressed) = state.pressed.take() {
                        state.invalidate();
                        let x = (lparam.0 & 0xffff) as u16 as i16 as i32;
                        let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
                        let matches = state.hit(x, y) == pressed;
                        if matches && (pressed == Hit::Minimize || state.page != Page::Installing) {
                            action = PostAction::ReleaseAndClick(pressed);
                        } else {
                            action = PostAction::ReleaseOnly;
                        }
                    }
                    LRESULT(0)
                }
                WM_KEYDOWN => {
                    let key = wparam.0 as u32;
                    let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
                    if let Some(request) = state.on_key(key, shift) {
                        action = PostAction::Browse(request);
                    }
                    LRESULT(0)
                }
                WM_COMMAND => {
                    let notification = ((wparam.0 >> 16) & 0xffff) as u32;
                    if notification == EN_SETFOCUS
                        && HWND(lparam.0 as *mut c_void) == state.edit_hwnd
                    {
                        state.focus = Focus::Directory;
                        state.invalidate();
                    }
                    LRESULT(0)
                }
                WM_TIMER => {
                    if wparam.0 == TIMER_ID {
                        state.on_timer();
                    }
                    LRESULT(0)
                }
                WM_SETICON => DefWindowProcW(hwnd, msg, wparam, lparam),
                WM_CLOSE => {
                    if state.page != Page::Installing {
                        let _ = DestroyWindow(hwnd);
                    }
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        };
        match action {
            PostAction::None => {}
            PostAction::Capture => {
                let _ = SetCapture(hwnd);
            }
            PostAction::FocusEdit(edit_hwnd) => {
                let _ = SetFocus(Some(edit_hwnd));
            }
            PostAction::ReleaseOnly => {
                let _ = ReleaseCapture();
            }
            PostAction::ReleaseAndClick(hit) => {
                let _ = ReleaseCapture();
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
                if !ptr.is_null() {
                    let browse = (*ptr).activate_hit(hit);
                    if let Some(request) = browse {
                        run_browse(request);
                    }
                }
            }
            PostAction::Browse(request) => {
                run_browse(request);
            }
        }
        result
    }
}
