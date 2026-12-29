use crate::geometry::{NormalizedRect, Rect};

/// Identifies the zone currently under the pointer during a window drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneHit {
    pub index: usize,
    pub bounds: Rect,
}

/// Stateless hit-testing helpers shared by the Win32 event layer and tests.
pub struct ZoneInteraction;

impl ZoneInteraction {
    /// Returns the first zone containing the pointer, using half-open bounds.
    /// Half-open edges prevent a pointer on a shared boundary matching two zones.
    pub fn hit_test(zones: &[NormalizedRect], work_area: Rect, x: i32, y: i32) -> Option<ZoneHit> {
        zones.iter().copied().enumerate().find_map(|(index, zone)| {
            let bounds = zone.to_pixels(work_area)?;
            (x >= bounds.left && x < bounds.right && y >= bounds.top && y < bounds.bottom)
                .then_some(ZoneHit { index, bounds })
        })
    }
}

/// State for one active gesture-driven window drag.
/// The platform layer owns the HWND; this type stays platform-independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragSession {
    pub window_id: isize,
    pub monitor_work_area: Rect,
    pub selected_zone: Option<ZoneHit>,
}

impl DragSession {
    pub fn new(window_id: isize, monitor_work_area: Rect) -> Option<Self> {
        monitor_work_area.is_valid().then_some(Self {
            window_id,
            monitor_work_area,
            selected_zone: None,
        })
    }

    pub fn update_pointer(&mut self, zones: &[NormalizedRect], x: i32, y: i32) {
        self.selected_zone = ZoneInteraction::hit_test(zones, self.monitor_work_area, x, y);
    }

    /// Consumes the session and returns the final snap target, if any.
    pub fn finish(self) -> Option<ZoneHit> {
        self.selected_zone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zones::engine::ZoneEngine;

    fn work_area() -> Rect {
        Rect { left: 0, top: 0, right: 1920, bottom: 1080 }
    }

    #[test]
    fn pointer_selects_the_expected_column() {
        let zones = ZoneEngine::two_columns();
        assert_eq!(ZoneInteraction::hit_test(&zones, work_area(), 120, 400).unwrap().index, 0);
        assert_eq!(ZoneInteraction::hit_test(&zones, work_area(), 1500, 400).unwrap().index, 1);
    }

    #[test]
    fn shared_boundary_belongs_to_the_zone_on_the_right() {
        let zones = ZoneEngine::two_columns();
        assert_eq!(ZoneInteraction::hit_test(&zones, work_area(), 960, 400).unwrap().index, 1);
    }

    #[test]
    fn pointer_outside_work_area_has_no_selection() {
        let zones = ZoneEngine::two_columns();
        assert!(ZoneInteraction::hit_test(&zones, work_area(), 1920, 400).is_none());
    }

    #[test]
    fn drag_session_tracks_and_returns_final_zone() {
        let zones = ZoneEngine::two_columns();
        let mut session = DragSession::new(42, work_area()).unwrap();
        session.update_pointer(&zones, 1200, 600);
        assert_eq!(session.finish().unwrap().index, 1);
    }

    #[test]
    fn drag_session_does_not_snap_when_released_outside_zones() {
        let zones = ZoneEngine::two_columns();
        let mut session = DragSession::new(42, work_area()).unwrap();
        session.update_pointer(&zones, 2100, 600);
        assert!(session.finish().is_none());
    }
}
