//! Native, click-through zone preview shown while a Zentra drag is active.

#[cfg(windows)]
mod win32 {
    use std::sync::{Mutex, OnceLock};

    use windows::{
    core::w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM, COLORREF},
            Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, FrameRect, InvalidateRect, UpdateWindow, PAINTSTRUCT, HGDIOBJ},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW,
                RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
                CS_HREDRAW, CS_VREDRAW, LWA_ALPHA,
                LWA_COLORKEY, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW,
                WNDCLASSW, WM_PAINT, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    };

    use crate::geometry::Rect;

    const TRANSPARENT_KEY: COLORREF = COLORREF(0x00FF00FF);
    #[derive(Default)]
    struct State {
        hwnd: HWND,
        work_area: Rect,
        zones: Vec<Rect>,
        selected: Option<usize>,
        opacity: u8,
    }

    unsafe impl Send for State {}
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();

    fn state() -> &'static Mutex<State> { STATE.get_or_init(|| Mutex::new(State::default())) }

    pub fn initialize() {
        unsafe {
            let Ok(instance) = GetModuleHandleW(None) else { return; };
            let class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("ZentraZoneOverlay"),
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("ZentraZoneOverlay"), w!("Zentra zones"), WS_POPUP,
                0, 0, 1, 1, None, None, instance, None,
            );
            if let Ok(hwnd) = hwnd {
                if let Ok(mut current) = state().lock() { current.hwnd = hwnd; }
                let _ = SetLayeredWindowAttributes(hwnd, TRANSPARENT_KEY, 225, LWA_COLORKEY | LWA_ALPHA);
            }
        }
    }

    /// `above` is the dragged window; the overlay is placed directly beneath it.
    pub fn show(work_area: Rect, zones: &[Rect], selected: Option<usize>, opacity: u8, above: isize) {
        let (hwnd, alpha) = {
            let Ok(mut current) = state().lock() else { return; };
            current.work_area = work_area;
            current.zones.clear();
            current.zones.extend_from_slice(zones);
            current.selected = selected;
            current.opacity = opacity;
            (current.hwnd, ((opacity.min(100) as u16 * 255) / 100) as u8)
        };
        if hwnd.0.is_null() { return; }
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, TRANSPARENT_KEY, alpha.max(80), LWA_COLORKEY | LWA_ALPHA);
            let _ = SetWindowPos(hwnd, HWND(above as *mut _), work_area.left, work_area.top,
                work_area.width(), work_area.height(), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = InvalidateRect(hwnd, None, true);
            // Paint synchronously so the preview is visible as soon as the
            // initiating mouse event returns to the hook message loop.
            let _ = UpdateWindow(hwnd);
        }
    }

    /// Update the overlay only when its visible state changes. Invalidating a
    /// layered window for every raw mouse event causes needless repainting and
    /// visible flicker during a fast window drag.
    pub fn update(work_area: Rect, zones: &[Rect], selected: Option<usize>, opacity: u8, above: isize) {
        let (hwnd, moved, visual_changed, opacity_changed, alpha) = {
            let Ok(mut current) = state().lock() else { return; };
            let moved = current.work_area != work_area;
            let visual_changed = moved || current.zones.as_slice() != zones || current.selected != selected;
            let opacity_changed = current.opacity != opacity;
            current.work_area = work_area;
            current.zones.clear();
            current.zones.extend_from_slice(zones);
            current.selected = selected;
            current.opacity = opacity;
            (current.hwnd, moved, visual_changed, opacity_changed,
                ((opacity.min(100) as u16 * 255) / 100) as u8)
        };
        if hwnd.0.is_null() { return; }
        unsafe {
            if opacity_changed {
                let _ = SetLayeredWindowAttributes(hwnd, TRANSPARENT_KEY, alpha.max(80), LWA_COLORKEY | LWA_ALPHA);
            }
            if moved {
                let _ = SetWindowPos(hwnd, HWND(above as *mut _), work_area.left, work_area.top,
                    work_area.width(), work_area.height(), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            if visual_changed {
                let _ = InvalidateRect(hwnd, None, true);
                let _ = UpdateWindow(hwnd);
            }
        }
    }

    pub fn hide() {
        let hwnd = state().lock().map(|current| current.hwnd).unwrap_or_default();
        if !hwnd.0.is_null() { unsafe { let _ = ShowWindow(hwnd, SW_HIDE); } }
    }

    unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if message == WM_PAINT {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let (work, zones, selected) = state().lock().map(|s| (s.work_area, s.zones.clone(), s.selected)).unwrap_or_default();
            let background = CreateSolidBrush(TRANSPARENT_KEY);
            let canvas = RECT { left: 0, top: 0, right: work.width(), bottom: work.height() };
            let _ = FillRect(dc, &canvas, background);
            let _ = DeleteObject(HGDIOBJ(background.0));

            for (index, zone) in zones.iter().enumerate() {
                let rect = RECT {
                    left: zone.left - work.left + 5,
                    top: zone.top - work.top + 5,
                    right: zone.right - work.left - 5,
                    bottom: zone.bottom - work.top - 5,
                };
                let (fill, edge) = if Some(index) == selected {
                    (COLORREF(0x00B66A2A), COLORREF(0x00FFD18A))
                } else {
                    (COLORREF(0x00603A22), COLORREF(0x00D6A45C))
                };
                let brush = CreateSolidBrush(fill);
                let border = CreateSolidBrush(edge);
                let _ = FillRect(dc, &rect, brush);
                let _ = FrameRect(dc, &rect, border);
                let _ = DeleteObject(HGDIOBJ(brush.0));
                let _ = DeleteObject(HGDIOBJ(border.0));
            }
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

#[cfg(windows)]
pub use win32::{hide, initialize, show, update};

#[cfg(not(windows))]
pub fn initialize() {}
#[cfg(not(windows))]
pub fn hide() {}
#[cfg(not(windows))]
pub fn show(_: crate::geometry::Rect, _: &[crate::geometry::Rect], _: Option<usize>, _: u8, _: isize) {}
#[cfg(not(windows))]
pub fn update(_: crate::geometry::Rect, _: &[crate::geometry::Rect], _: Option<usize>, _: u8, _: isize) {}
