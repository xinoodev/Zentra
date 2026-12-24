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
) -> ZentraResult<()> {
    let target = zone
        .to_pixels(monitor.work_area)
        .ok_or_else(|| ZentraError::InvalidLayout("zone could not be resolved".into()))?;

    window::set_bounds(hwnd, target)
}
