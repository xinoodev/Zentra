use crate::geometry::{NormalizedRect, Rect};

/// Pure layout engine. Kept independent of Win32 so it can be tested without
/// creating windows or depending on the active desktop.
pub struct ZoneEngine;

impl ZoneEngine {
    pub fn resolve(zones: &[NormalizedRect], work_area: Rect) -> Vec<Option<Rect>> {
        zones.iter().copied().map(|zone| zone.to_pixels(work_area)).collect()
    }

    /// Two equal columns, commonly used as the default desktop layout.
    pub fn two_columns() -> Vec<NormalizedRect> {
        vec![
            NormalizedRect { x: 0.0, y: 0.0, width: 0.5, height: 1.0 },
            NormalizedRect { x: 0.5, y: 0.0, width: 0.5, height: 1.0 },
        ]
    }

    /// One half on the left and two stacked quarters on the right.
    pub fn focus_and_stack() -> Vec<NormalizedRect> {
        vec![
            NormalizedRect { x: 0.0, y: 0.0, width: 0.5, height: 1.0 },
            NormalizedRect { x: 0.5, y: 0.0, width: 0.5, height: 0.5 },
            NormalizedRect { x: 0.5, y: 0.5, width: 0.5, height: 0.5 },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_and_stack_produces_three_zones() {
        let zones = ZoneEngine::focus_and_stack();
        assert_eq!(zones.len(), 3);
        assert!(zones.iter().all(|zone| zone.validate()));
    }

    #[test]
    fn two_columns_cover_the_full_width() {
        let zones = ZoneEngine::two_columns();
        assert_eq!(zones.len(), 2);
        assert_eq!(zones[0].x + zones[0].width, zones[1].x);
        assert_eq!(zones[1].x + zones[1].width, 1.0);
    }
}
