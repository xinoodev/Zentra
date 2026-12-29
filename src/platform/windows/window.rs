use std::ffi::c_void;

use crate::error::{ZentraError, ZentraResult};
use crate::geometry::Rect;
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow, SetWindowPos, WindowFromPoint,
    GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

/// Shell surfaces that must never be picked up or resized by a gesture.
const UNMANAGED_CLASSES: [&str; 4] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW"];

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub bounds: Rect,
    pub minimized: bool,
}

/// Return visible, titled top-level application windows suitable for snapping.
pub fn enumerate_top_level() -> Vec<WindowInfo> {
    let mut windows = Vec::<WindowInfo>::new();
    let context = LPARAM((&mut windows as *mut Vec<WindowInfo>) as isize);

    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        let output = &mut *(data.0 as *mut Vec<WindowInfo>);

        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.0.is_null()) {
            return BOOL(1);
        }
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return BOOL(1);
        }

        let mut title_buffer = vec![0u16; title_len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut title_buffer);
        if copied <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buffer[..copied as usize]);

        let mut rect = RECT::default();
        if !GetWindowRect(hwnd, &mut rect).is_ok() {
            return BOOL(1);
        }

        output.push(WindowInfo {
            hwnd: hwnd.0 as isize,
            title,
            bounds: Rect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            },
            minimized: IsIconic(hwnd).as_bool(),
        });
        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(Some(callback), context);
    }
    windows
}

/// Move and resize a top-level window without activating it or changing Z-order.
pub fn set_bounds(hwnd: isize, bounds: Rect) -> crate::error::ZentraResult<()> {
    if !bounds.is_valid() {
        return Err(crate::error::ZentraError::InvalidLayout(
            "window bounds must have positive width and height".into(),
        ));
    }

    unsafe {
        SetWindowPos(
            HWND(hwnd as *mut _),
            None,
            bounds.left,
            bounds.top,
            bounds.width(),
            bounds.height(),
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(|error| crate::error::ZentraError::Windows(error.to_string()))
}

/// Place a window in `target` and keep it inside `work_area`. Fixed-size windows keep their size and are centred in the target.
pub fn fit_to(hwnd: isize, target: Rect, work_area: Rect) -> ZentraResult<()> {
    let insets = invisible_insets(hwnd);
    if is_resizable(hwnd) {
        // `target` is the visible frame; GetWindowRect-based coordinates include an invisible border.
        let outer = Rect {
            left: target.left - insets.left,
            top: target.top - insets.top,
            right: target.right + insets.right,
            bottom: target.bottom + insets.bottom,
        };
        set_bounds(hwnd, outer)?;
    } else {
        let size = window_rect(hwnd).ok_or_else(not_found)?;
        let left = target.left + (target.width() - size.width()) / 2;
        let top = target.top + (target.height() - size.height()) / 2;
        set_bounds(hwnd, Rect { left, top, right: left + size.width(), bottom: top + size.height() })?;
    }

    // Windows enforces the window's own minimum size, so the final rectangle may be larger than requested.
    // The limits are the work area grown by the invisible border, so the visible frame stays inside it.
    if let Some(actual) = window_rect(hwnd) {
        let left = actual.left
            .min(work_area.right + insets.right - actual.width())
            .max(work_area.left - insets.left);
        let top = actual.top
            .min(work_area.bottom + insets.bottom - actual.height())
            .max(work_area.top - insets.top);
        if (left, top) != (actual.left, actual.top) {
            move_to(hwnd, left, top);
        }
    }
    Ok(())
}

fn not_found() -> ZentraError {
    ZentraError::Windows("window is no longer available".into())
}

/// Space between the window's `GetWindowRect` bounds and its visible frame (DWM shadow and resize border on Windows 10/11).
fn invisible_insets(hwnd: isize) -> Rect {
    let zero = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    let Some(outer) = window_rect(hwnd) else { return zero; };
    let mut visible = RECT::default();
    let queried = unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut visible as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if queried.is_err() {
        return zero;
    }
    Rect {
        left: visible.left - outer.left,
        top: visible.top - outer.top,
        right: outer.right - visible.right,
        bottom: outer.bottom - visible.bottom,
    }
}

/// Top-level window under a screen point, resolved from any child control.
pub fn window_at(x: i32, y: i32) -> Option<isize> {
    unsafe {
        let child = WindowFromPoint(POINT { x, y });
        if child.0.is_null() {
            return None;
        }
        let root = GetAncestor(child, GA_ROOT);
        (!root.0.is_null()).then_some(root.0 as isize)
    }
}

pub fn window_rect(hwnd: isize) -> Option<Rect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut rect).ok()? };
    Some(Rect { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom })
}

/// Live state check: the window still exists, is visible and is in a normal (not minimized or maximized) state.
pub fn is_active(hwnd: isize) -> bool {
    let hwnd = HWND(hwnd as *mut _);
    unsafe { IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !IsZoomed(hwnd).as_bool() }
}

/// Whether a gesture may pick up this top-level window.
pub fn is_manageable(hwnd: isize) -> bool {
    if !is_active(hwnd) {
        return false;
    }
    let hwnd = HWND(hwnd as *mut _);
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) }.max(0) as usize;
    let class = String::from_utf16_lossy(&buffer[..length]);
    if UNMANAGED_CLASSES.contains(&class.as_str()) {
        return false;
    }
    (unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW.0) == 0
}

pub fn is_resizable(hwnd: isize) -> bool {
    (unsafe { GetWindowLongPtrW(HWND(hwnd as *mut _), GWL_STYLE) } as u32 & WS_THICKFRAME.0) != 0
}

pub fn is_topmost(hwnd: isize) -> bool {
    (unsafe { GetWindowLongPtrW(HWND(hwnd as *mut _), GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0) != 0
}

/// Windows blocks cross-integrity moves, so an elevated window cannot be moved from a standard process.
pub fn blocked_by_elevation(hwnd: isize) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid)) };
    if pid == 0 {
        return true;
    }
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return true;
    };
    let target_elevated = token_is_elevated(process);
    unsafe { let _ = CloseHandle(process); }
    target_elevated && !token_is_elevated(unsafe { GetCurrentProcess() })
}

fn token_is_elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let queried = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    }
    .is_ok();
    unsafe { let _ = CloseHandle(token); }
    queried && elevation.TokenIsElevated != 0
}

pub fn move_to(hwnd: isize, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(HWND(hwnd as *mut _), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

pub fn set_topmost(hwnd: isize, topmost: bool) {
    let order = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        let _ = SetWindowPos(HWND(hwnd as *mut _), order, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn bring_to_front(hwnd: isize) {
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut _));
    }
}
