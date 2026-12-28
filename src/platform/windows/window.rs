use crate::geometry::Rect;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, IsIconic, IsWindowVisible, SetWindowPos, GWL_EXSTYLE,
    GW_OWNER, SWP_NOACTIVATE, SWP_NOZORDER, WS_EX_TOOLWINDOW,
};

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
        if GetWindow(hwnd, GW_OWNER).map_or(false, |owner| !owner.0.is_null()) {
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
