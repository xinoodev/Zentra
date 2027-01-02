pub mod monitors;
pub mod window;

use crate::error::{ZentraError, ZentraResult};
use crate::geometry::{NormalizedRect, Rect};

/// Zones touching the work-area border within this tolerance count as on the border.
const BORDER_EPSILON: f32 = 1e-4;

/// Visible frame a window occupies in `zone`. Outer edges keep `margin` from the work area,
/// and each interior edge gives up half of `gap`, so neighbours end up `gap` apart.
pub fn zone_target(zone: NormalizedRect, work_area: Rect, gap: u32, margin: u32) -> Option<Rect> {
    let pixels = zone.to_pixels(work_area.inset(margin as i32))?;
    let half = gap as i32 / 2;
    let left = zone.x > BORDER_EPSILON;
    let top = zone.y > BORDER_EPSILON;
    let right = zone.x + zone.width < 1.0 - BORDER_EPSILON;
    let bottom = zone.y + zone.height < 1.0 - BORDER_EPSILON;
    let target = Rect {
        left: pixels.left + if left { half } else { 0 },
        top: pixels.top + if top { half } else { 0 },
        right: pixels.right - if right { half } else { 0 },
        bottom: pixels.bottom - if bottom { half } else { 0 },
    };
    target.is_valid().then_some(target)
}

/// Resolve a normalized zone against the monitor work area and apply it to a
/// native top-level window.
pub fn snap_window_to_zone(
    hwnd: isize,
    zone: NormalizedRect,
    monitor: monitors::Monitor,
    gap: u32,
    margin: u32,
) -> ZentraResult<()> {
    let target = zone_target(zone, monitor.work_area, gap, margin)
        .ok_or_else(|| ZentraError::InvalidLayout("zone could not be resolved".into()))?;

    window::fit_to(hwnd, target, monitor.work_area)
}
