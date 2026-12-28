use std::{sync::{Mutex, OnceLock}, thread};

use windows::Win32::{
    Foundation::{HWND, HINSTANCE, LPARAM, LRESULT, POINT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT},
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetAncestor, GetMessageW,
            GetWindowRect, SetWindowsHookExW, SetWindowPos,
            TranslateMessage, UnhookWindowsHookEx, WindowFromPoint, GA_ROOT,
            HHOOK, MSLLHOOKSTRUCT, MSG, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, SWP_NOSIZE,
            WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
            SWP_NOACTIVATE, SWP_NOZORDER,
        },
    },
};

use crate::{config::{Modifier, MouseButton, Settings}, platform::windows::{monitors, snap_window_to_zone}, zones::interaction::DragSession};

#[derive(Clone, Copy)]
struct ActiveDrag {
    hwnd: isize,
    offset_x: i32,
    offset_y: i32,
    session: DragSession,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static DRAG: OnceLock<Mutex<Option<ActiveDrag>>> = OnceLock::new();

pub fn start(settings: Settings) {
    let _ = SETTINGS.set(settings);
    thread::Builder::new().name("zentra-input-hook".into()).spawn(hook_thread)
        .expect("failed to start Zentra input thread");
}

fn hook_thread() {
    unsafe {
        let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), HINSTANCE::default(), 0) {
            Ok(hook) => hook,
            Err(_) => return,
        };
        let mut message = MSG::default();
        while GetMessageW(&mut message, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }
    let Some(settings) = SETTINGS.get() else {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    };
    let event = wparam.0 as u32;
    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    let x = info.pt.x;
    let y = info.pt.y;
    let button = settings.gesture.mouse_button;

    if is_button_down(event, button) && modifier_down(settings.gesture.modifier) {
        if begin_drag(x, y).is_some() {
            return LRESULT(1);
        }
    }

    if event == WM_MOUSEMOVE {
        if move_drag(x, y) {
            return LRESULT(1);
        }
    }

    if is_button_up(event, button) {
        if finish_drag(x, y, settings) {
            return LRESULT(1);
        }
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

fn is_button_down(event: u32, button: MouseButton) -> bool {
    event == match button { MouseButton::Left => WM_LBUTTONDOWN, MouseButton::Right => WM_RBUTTONDOWN, MouseButton::Middle => WM_MBUTTONDOWN }
}
fn is_button_up(event: u32, button: MouseButton) -> bool {
    event == match button { MouseButton::Left => WM_LBUTTONUP, MouseButton::Right => WM_RBUTTONUP, MouseButton::Middle => WM_MBUTTONUP }
}

fn key_down(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

fn modifier_down(modifier: Modifier) -> bool {
    let shift = key_down(VK_SHIFT) || key_down(VK_LSHIFT) || key_down(VK_RSHIFT);
    let ctrl = key_down(VK_CONTROL);
    let alt = key_down(VK_MENU) || key_down(VK_LMENU) || key_down(VK_RMENU);
    let win = key_down(VK_LWIN) || key_down(VK_RWIN);
    match modifier {
        Modifier::Shift => shift,
        Modifier::Ctrl => ctrl,
        Modifier::Alt => alt,
        Modifier::CtrlShift => ctrl && shift,
        Modifier::AltShift => alt && shift,
        Modifier::CtrlAlt => ctrl && alt,
        Modifier::Win => win,
    }
}

fn begin_drag(x: i32, y: i32) -> Option<()> {
    let point = POINT { x, y };
    unsafe {
        let child = WindowFromPoint(point);
        if child.0.is_null() { return None; }
        let hwnd = GetAncestor(child, GA_ROOT);
        if hwnd.0.is_null() { return None; }
        let mut rect = windows::Win32::Foundation::RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let monitor = monitors::enumerate().into_iter().find(|monitor| {
            x >= monitor.bounds.left && x < monitor.bounds.right && y >= monitor.bounds.top && y < monitor.bounds.bottom
        })?;
        let settings = SETTINGS.get()?;
        let mut session = DragSession::new(hwnd.0 as isize, monitor.work_area)?;
        session.update_pointer(&settings.active_zones(), x, y);
        *DRAG.get_or_init(|| Mutex::new(None)).lock().ok()? = Some(ActiveDrag {
            hwnd: hwnd.0 as isize,
            offset_x: x - rect.left,
            offset_y: y - rect.top,
            session,
        });
        Some(())
    }
}

fn move_drag(x: i32, y: i32) -> bool {
    let Ok(mut guard) = DRAG.get_or_init(|| Mutex::new(None)).lock() else { return false; };
    let Some(drag) = guard.as_mut() else { return false; };
    if let Some(monitor) = monitors::enumerate().into_iter().find(|monitor| {
        x >= monitor.bounds.left && x < monitor.bounds.right && y >= monitor.bounds.top && y < monitor.bounds.bottom
    }) {
        drag.session.monitor_work_area = monitor.work_area;
    }
    drag.session.update_pointer(&SETTINGS.get().map(Settings::active_zones).unwrap_or_default(), x, y);
    unsafe {
        let _ = SetWindowPos(HWND(drag.hwnd as *mut _), None, x - drag.offset_x, y - drag.offset_y, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE);
    }
    true
}

fn finish_drag(x: i32, y: i32, settings: &Settings) -> bool {
    let Ok(mut guard) = DRAG.get_or_init(|| Mutex::new(None)).lock() else { return false; };
    let Some(mut drag) = guard.take() else { return false; };
    drag.session.update_pointer(&settings.active_zones(), x, y);
    let Some(hit) = drag.session.finish() else { return true; };
    let Some(monitor) = monitors::enumerate().into_iter().find(|monitor| {
        x >= monitor.bounds.left && x < monitor.bounds.right && y >= monitor.bounds.top && y < monitor.bounds.bottom
    }) else { return true; };
    let zones = settings.active_zones();
    if let Some(zone) = zones.get(hit.index).copied() {
        let _ = snap_window_to_zone(drag.hwnd, zone, monitor);
    }
    true
}
