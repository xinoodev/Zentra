pub mod monitors;
pub mod window;

use crate::error::{ZentraError, ZentraResult};
use crate::geometry::NormalizedRect;

/// Resolve a normalized zone against the monitor work area and apply it to a
/// native top-level window.
pub fn snap_window_to_zone(
    hwnd: isize,
    zone: NormalizedRect,
    monitor: monitors::Monitor,
    gap: u32,
) -> ZentraResult<()> {
    let area = zone
        .to_pixels(monitor.work_area)
        .ok_or_else(|| ZentraError::InvalidLayout("zone could not be resolved".into()))?;
    // Each zone gives up half the gap per side, so neighbours end up `gap` apart.
    let target = area.inset(gap as i32 / 2);

    window::fit_to(hwnd, target, monitor.work_area)
}
