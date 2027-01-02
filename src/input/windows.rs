use std::{sync::{mpsc, Arc, Mutex, OnceLock, RwLock}, thread};

use windows::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{VK_ESCAPE},
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW,
            SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
            HHOOK, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WH_MOUSE_LL,
            WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP,
            WM_MBUTTONDOWN, WM_MBUTTONUP,
        },
    },
};

use crate::{config::{normalize_key, MouseButton, Settings}, overlay, platform::windows::{monitors, snap_window_to_zone, window, zone_target}, zones::interaction::DragSession};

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

static SETTINGS: RwLock<Option<Arc<Settings>>> = RwLock::new(None);
static DRAG: OnceLock<Mutex<Option<ActiveDrag>>> = OnceLock::new();
/// Keys currently held, in the order they were pressed (normalized, no duplicates).
static PRESSED: Mutex<Vec<u16>> = Mutex::new(Vec::new());
/// While recording a new gesture, the keys pressed so far; `None` when not recording.
static RECORDING: Mutex<Option<Vec<u16>>> = Mutex::new(None);

/// Starts capturing the next key combination; gestures are suspended meanwhile.
pub fn start_recording() {
    if let Ok(mut recording) = RECORDING.lock() {
        *recording = Some(Vec::new());
    }
}

/// Stops capturing and returns the recorded combination in press order.
pub fn stop_recording() -> Vec<u16> {
    RECORDING.lock().ok().and_then(|mut recording| recording.take()).unwrap_or_default()
}

/// Keys recorded so far in the current recording session.
pub fn recorded_keys() -> Vec<u16> {
    RECORDING.lock().ok().and_then(|recording| recording.clone()).unwrap_or_default()
}

pub fn is_recording() -> bool {
    RECORDING.lock().map(|recording| recording.is_some()).unwrap_or(false)
}

/// Keys currently held down, in the order they were pressed.
pub fn pressed_keys() -> Vec<u16> {
    PRESSED.lock().map(|pressed| pressed.clone()).unwrap_or_default()
}

fn current_settings() -> Option<Arc<Settings>> {
    SETTINGS.read().ok()?.clone()
}

/// Replaces the settings used by the hook, so saved changes apply without a restart.
pub fn update_settings(settings: Settings) {
    if let Ok(mut guard) = SETTINGS.write() {
        *guard = Some(Arc::new(settings));
    }
}

pub fn start(settings: Settings) {
    update_settings(settings);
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
    if code >= 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let key = normalize_key(info.vkCode as u16);
        match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if let Ok(mut pressed) = PRESSED.lock() {
                    if !pressed.contains(&key) {
                        pressed.push(key);
                    }
                }
                if let Ok(mut recording) = RECORDING.lock() {
                    if let Some(keys) = recording.as_mut() {
                        if !keys.contains(&key) {
                            keys.push(key);
                        }
                    }
                }
                if info.vkCode == VK_ESCAPE.0 as u32 {
                    cancel_drag();
                }
            }
            WM_KEYUP | WM_SYSKEYUP => {
                if let Ok(mut pressed) = PRESSED.lock() {
                    pressed.retain(|&held| held != key);
                }
            }
            _ => {}
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }
    let Some(settings) = current_settings() else {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    };
    let event = wparam.0 as u32;
    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    let x = info.pt.x;
    let y = info.pt.y;
    let button = settings.gesture.mouse_button;

    // While the settings window records a new gesture, mouse clicks must not start drags.
    if is_recording() {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    if is_button_down(event, button) && settings.gesture.keys_match(&pressed_keys()) {
        // A press while a previous drag is still tracked means its button-up was
        // lost, so end that stale drag before starting a new one.
        end_stale_drag();
        if begin_drag(x, y).is_some() {
            return LRESULT(1);
        }
    }

    // Movement itself is handled by Windows' native caption drag, so moves and
    // the button-up are observed here but never consumed.
    if event == WM_MOUSEMOVE {
        update_drag_pointer(x, y, &settings);
    }

    if is_button_up(event, button) {
        finish_drag(x, y, &settings);
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

fn is_button_down(event: u32, button: MouseButton) -> bool {
    event == match button { MouseButton::Left => WM_LBUTTONDOWN, MouseButton::Right => WM_RBUTTONDOWN, MouseButton::Middle => WM_MBUTTONDOWN }
}
fn is_button_up(event: u32, button: MouseButton) -> bool {
    event == match button { MouseButton::Left => WM_LBUTTONUP, MouseButton::Right => WM_RBUTTONUP, MouseButton::Middle => WM_MBUTTONUP }
}

fn begin_drag(x: i32, y: i32) -> Option<()> {
    let hwnd = window::window_at(x, y)?;
    if !window::is_manageable(hwnd) || window::blocked_by_elevation(hwnd) {
        return None;
    }
    let monitor = monitors::enumerate().into_iter().find(|monitor| {
        x >= monitor.bounds.left && x < monitor.bounds.right && y >= monitor.bounds.top && y < monitor.bounds.bottom
    })?;
    let session = DragSession::new(hwnd, monitor.work_area)?;
    let rect = window::window_rect(hwnd)?;
    let (jobs, queue) = mpsc::channel::<Job>();
    thread::Builder::new().name("zentra-window-mover".into()).spawn(move || {
        for job in queue {
            job();
        }
    }).ok()?;
    let was_topmost = window::is_topmost(hwnd);
    // Raise the dragged window above the zone overlay for the whole gesture.
    let _ = jobs.send(raise_job(hwnd));
    *DRAG.get_or_init(|| Mutex::new(None)).lock().ok()? = Some(ActiveDrag {
        hwnd,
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
    window::bring_to_front(hwnd);

    Some(())
}

/// Clears a drag left over from an earlier gesture and restores its z-order.
fn end_stale_drag() {
    let Ok(mut guard) = DRAG.get_or_init(|| Mutex::new(None)).lock() else { return; };
    let Some(drag) = guard.take() else { return; };
    drop(guard);

    overlay::hide();
    let _ = drag.jobs.send(restore_z_order(drag.hwnd, drag.was_topmost));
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
    if !window::is_active(hwnd) {
        // The window was closed, minimized or maximized during the drag.
        drop(guard);
        end_stale_drag();
        return;
    }
    let _ = drag.jobs.send(Box::new(move || {
        if window::is_active(hwnd) {
            window::move_to(hwnd, target_x, target_y);
        }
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
        let spacing = settings.active_spacing();
        let pixels = zones.iter().filter_map(|zone| zone_target(*zone, drag.monitor.work_area, spacing.gap, spacing.margin)).collect::<Vec<_>>();
        if just_started {
            overlay::show(drag.monitor.work_area, &pixels, selected, settings.overlay_opacity, drag.hwnd);
        } else if previous != selected || !inside_current {
            overlay::update(drag.monitor.work_area, &pixels, selected, settings.overlay_opacity, drag.hwnd);
        }
    }
}

fn raise_job(hwnd: isize) -> Job {
    Box::new(move || window::set_topmost(hwnd, true))
}

fn restore_z_order(hwnd: isize, was_topmost: bool) -> Job {
    Box::new(move || {
        if !was_topmost {
            window::set_topmost(hwnd, false);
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
    let _ = drag.jobs.send(Box::new(move || {
        if window::is_active(hwnd) {
            window::move_to(hwnd, x, y);
        }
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
    let spacing = settings.active_spacing();
    let (gap, margin) = (spacing.gap, spacing.margin);
    // Queued after the last move, so the snap always lands on the final position.
    let _ = drag.jobs.send(Box::new(move || {
        if window::is_active(hwnd) {
            let _ = snap_window_to_zone(hwnd, zone, monitor, gap, margin);
        }
    }));
}
