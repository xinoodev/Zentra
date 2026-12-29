pub mod monitors;
pub mod window;

use crate::error::{ZentraError, ZentraResult};
use crate::geometry::{NormalizedRect, Rect};

/// Visible frame a window occupies in `zone`: the zone with half of `gap` removed from each side.
pub fn zone_target(zone: NormalizedRect, work_area: Rect, gap: u32) -> Option<Rect> {
    zone.to_pixels(work_area).map(|area| area.inset(gap as i32 / 2))
}

/// Resolve a normalized zone against the monitor work area and apply it to a
/// native top-level window.
pub fn snap_window_to_zone(
    hwnd: isize,
    zone: NormalizedRect,
    monitor: monitors::Monitor,
    gap: u32,
) -> ZentraResult<()> {
    // Each zone gives up half the gap per side, so neighbours end up `gap` apart.
    let target = zone_target(zone, monitor.work_area, gap)
        .ok_or_else(|| ZentraError::InvalidLayout("zone could not be resolved".into()))?;

    window::fit_to(hwnd, target, monitor.work_area)
}
