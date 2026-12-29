use std::{sync::{mpsc, Mutex, OnceLock}, thread};

use windows::Win32::{
    Foundation::{HWND, HINSTANCE, LPARAM, LRESULT, POINT, RECT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_ESCAPE},
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetAncestor, GetMessageW,
            SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
            WindowFromPoint, GA_ROOT, HHOOK, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WH_MOUSE_LL,
            WM_KEYDOWN, WM_SYSKEYDOWN,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
            WM_MBUTTONDOWN, WM_MBUTTONUP, SetForegroundWindow, SetWindowPos,
            GetWindowRect, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TOPMOST, HWND_TOPMOST, HWND_NOTOPMOST,
        },
    },
};

use crate::{config::{Modifier, MouseButton, Settings}, overlay, platform::windows::{monitors, snap_window_to_zone}, zones::interaction::DragSession};

type Job = Box<dyn FnOnce() + Send>;

struct ActiveDrag {
    hwnd: isize,
    start_x: i32,
    start_y: i32,
    window_x: i32,
    window_y: i32,
    was_topmost: bool,
    has_moved: bool,
    session: DragSession,
    monitor: monitors::Monitor,
    // Window moves and the final snap run in order on a worker thread, so the
    // hook never blocks on cross-thread window calls.
    jobs: mpsc::Sender<Job>,
}

const DRAG_START_THRESHOLD: i32 = 3;

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static DRAG: OnceLock<Mutex<Option<ActiveDrag>>> = OnceLock::new();

pub fn start(settings: Settings) {
    let _ = SETTINGS.set(settings);
    thread::Builder::new().name("zentra-input-hook".into()).spawn(hook_thread)
        .expect("failed to start Zentra input thread");
}

fn hook_thread() {
    overlay::initialize();
    unsafe {
        let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), HINSTANCE::default(), 0) {
            Ok(hook) => hook,
            Err(_) => return,
        };
        let keyboard_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), HINSTANCE::default(), 0).ok();
        let mut message = MSG::default();
        while GetMessageW(&mut message, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if let Some(keyboard_hook) = keyboard_hook {
            let _ = UnhookWindowsHookEx(keyboard_hook);
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if info.vkCode == VK_ESCAPE.0 as u32 {
            cancel_drag();
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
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

    if is_button_down(event, button) && modifier_down(settings.gesture.modifier)
        && begin_drag(x, y).is_some()
    {
        return LRESULT(1);
    }

    // Movement itself is handled by Windows' native caption drag, so moves and
    // the button-up are observed here but never consumed.
    if event == WM_MOUSEMOVE {
        update_drag_pointer(x, y, settings);
    }

    if is_button_up(event, button) {
        finish_drag(x, y, settings);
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
        let monitor = monitors::enumerate().into_iter().find(|monitor| {
            x >= monitor.bounds.left && x < monitor.bounds.right && y >= monitor.bounds.top && y < monitor.bounds.bottom
        })?;
        let session = DragSession::new(hwnd.0 as isize, monitor.work_area)?;
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let (jobs, queue) = mpsc::channel::<Job>();
        thread::Builder::new().name("zentra-window-mover".into()).spawn(move || {
            for job in queue {
                job();
            }
        }).ok()?;
        let raw = hwnd.0 as isize;
        let was_topmost = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize) != 0;
        // Raise the dragged window above the zone overlay for the whole gesture.
        let _ = jobs.send(raise_job(raw));
        *DRAG.get_or_init(|| Mutex::new(None)).lock().ok()? = Some(ActiveDrag {
            hwnd: raw,
            start_x: x,
            start_y: y,
            window_x: rect.left,
            window_y: rect.top,
            was_topmost,
            has_moved: false,
            session,
            monitor,
            jobs,
        });
        let _ = SetForegroundWindow(hwnd);

        Some(())
    }
}

fn update_drag_pointer(x: i32, y: i32, settings: &Settings) {
    let Ok(mut guard) = DRAG.get_or_init(|| Mutex::new(None)).lock() else { return; };
    let Some(drag) = guard.as_mut() else { return; };

    // A click without an actual drag must not snap the window. Start moving
    // only after the pointer passes a small threshold, like FancyZones.
    let just_started = !drag.has_moved;
    if just_started {
        let delta_x = (x - drag.start_x).abs();
        let delta_y = (y - drag.start_y).abs();
        if delta_x < DRAG_START_THRESHOLD && delta_y < DRAG_START_THRESHOLD {
            return;
        }
        drag.has_moved = true;
    }

    let target_x = drag.window_x + x - drag.start_x;
    let target_y = drag.window_y + y - drag.start_y;
    let hwnd = drag.hwnd;
    let _ = drag.jobs.send(Box::new(move || unsafe {
        let _ = SetWindowPos(
            HWND(hwnd as *mut _),
            None,
            target_x,
            target_y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }));

    // Re-enumerate displays only after the pointer leaves the current one.
    let inside_current = x >= drag.monitor.bounds.left && x < drag.monitor.bounds.right
        && y >= drag.monitor.bounds.top && y < drag.monitor.bounds.bottom;
    if !inside_current {
        if let Some(monitor) = monitors::enumerate().into_iter().find(|monitor| {
            x >= monitor.bounds.left && x < monitor.bounds.right
                && y >= monitor.bounds.top && y < monitor.bounds.bottom
        }) {
            drag.monitor = monitor;
            drag.session.monitor_work_area = monitor.work_area;
        }
    }

    let zones = settings.active_zones();
    let previous = drag.session.selected_zone.map(|hit| hit.index);
    drag.session.update_pointer(&zones, x, y);
    let selected = drag.session.selected_zone.map(|hit| hit.index);
    if settings.show_zone_overlay {
        let pixels = zones.iter().filter_map(|zone| zone.to_pixels(drag.monitor.work_area)).collect::<Vec<_>>();
        if just_started {
            overlay::show(drag.monitor.work_area, &pixels, selected, settings.overlay_opacity, drag.hwnd);
        } else if previous != selected || !inside_current {
            overlay::update(drag.monitor.work_area, &pixels, selected, settings.overlay_opacity, drag.hwnd);
        }
    }
}

fn raise_job(hwnd: isize) -> Job {
    Box::new(move || unsafe {
        let _ = SetWindowPos(HWND(hwnd as *mut _), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    })
}

fn restore_z_order(hwnd: isize, was_topmost: bool) -> Job {
    Box::new(move || unsafe {
        if !was_topmost {
            let _ = SetWindowPos(HWND(hwnd as *mut _), HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    })
}

/// Escape during a drag returns the window to where the gesture started.
fn cancel_drag() {
    let Ok(mut guard) = DRAG.get_or_init(|| Mutex::new(None)).lock() else { return; };
    let Some(drag) = guard.take() else { return; };
    drop(guard);

    overlay::hide();
    let (hwnd, x, y) = (drag.hwnd, drag.window_x, drag.window_y);
    let _ = drag.jobs.send(Box::new(move || unsafe {
        let _ = SetWindowPos(HWND(hwnd as *mut _), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }));
    let _ = drag.jobs.send(restore_z_order(hwnd, drag.was_topmost));
}

fn finish_drag(x: i32, y: i32, settings: &Settings) {
    let Ok(mut guard) = DRAG.get_or_init(|| Mutex::new(None)).lock() else { return; };
    let Some(mut drag) = guard.take() else { return; };
    drop(guard);

    overlay::hide();
    let _ = drag.jobs.send(restore_z_order(drag.hwnd, drag.was_topmost));
    if !drag.has_moved {
        return;
    }

    let zones = settings.active_zones();
    drag.session.update_pointer(&zones, x, y);

    // Releasing outside every zone leaves the window at its free-form position.
    let Some(hit) = drag.session.finish() else { return; };
    let Some(zone) = zones.get(hit.index).copied() else { return; };
    let (hwnd, monitor) = (drag.hwnd, drag.monitor);
    // Queued after the last move, so the snap always lands on the final position.
    let _ = drag.jobs.send(Box::new(move || {
        let _ = snap_window_to_zone(hwnd, zone, monitor);
    }));
}
