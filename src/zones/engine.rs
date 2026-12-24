use crate::geometry::{NormalizedRect, Rect};

/// Pure layout engine. Kept independent of Win32 so it can be tested without
/// creating windows or depending on the active desktop.
pub struct ZoneEngine;

impl ZoneEngine {
    pub fn resolve(zones: &[NormalizedRect], work_area: Rect) -> Vec<Option<Rect>> {
        zones.iter().copied().map(|zone| zone.to_pixels(work_area)).collect()
    }
}
