use crate::geometry::Rect;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};

// MONITORINFOF_PRIMARY is defined by Win32 as 0x00000001.
const MONITORINFOF_PRIMARY: u32 = 1;

#[derive(Debug, Clone, Copy)]
pub struct Monitor {
    pub bounds: Rect,
    pub work_area: Rect,
    pub is_primary: bool,
}

/// Enumerate connected displays and their usable work areas.
/// Coordinates are signed to support monitors placed left or above primary.
pub fn enumerate() -> Vec<Monitor> {
    let mut monitors = Vec::<Monitor>::new();
    let context = LPARAM((&mut monitors as *mut Vec<Monitor>) as isize);

    unsafe extern "system" fn callback(
        monitor: HMONITOR,
        _dc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let output = &mut *(data.0 as *mut Vec<Monitor>);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let bounds = info.rcMonitor;
            let work = info.rcWork;
            output.push(Monitor {
                bounds: Rect {
                    left: bounds.left,
                    top: bounds.top,
                    right: bounds.right,
                    bottom: bounds.bottom,
                },
                work_area: Rect {
                    left: work.left,
                    top: work.top,
                    right: work.right,
                    bottom: work.bottom,
                },
                is_primary: (info.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(callback), context);
    }
    monitors
}
