use serde::{Deserialize, Serialize};

/// Pixel rectangle using signed coordinates, so monitors left/above the
/// primary display are represented correctly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn is_valid(self) -> bool {
        self.width() > 0 && self.height() > 0
    }

    pub fn inset(self, amount: i32) -> Rect {
        Rect {
            left: self.left + amount,
            top: self.top + amount,
            right: self.right - amount,
            bottom: self.bottom - amount,
        }
    }
}

// Tolerates f32 rounding when zone edges are summed, e.g. 0.1 + 0.9.
const EDGE_EPSILON: f32 = 1e-6;

/// Normalized rectangle relative to a monitor work area.
/// Values are in the inclusive range [0, 1].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormalizedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl NormalizedRect {
    pub fn validate(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.x >= 0.0
            && self.y >= 0.0
            && self.width > 0.0
            && self.height > 0.0
            && self.x + self.width <= 1.0 + EDGE_EPSILON
            && self.y + self.height <= 1.0 + EDGE_EPSILON
    }

    pub fn to_pixels(self, area: Rect) -> Option<Rect> {
        if !self.validate() || !area.is_valid() {
            return None;
        }

        let w = area.width() as f32;
        let h = area.height() as f32;

        let left = area.left + (self.x * w).round() as i32;
        let top = area.top + (self.y * h).round() as i32;
        let right = area.left + ((self.x + self.width) * w).round() as i32;
        let bottom = area.top + ((self.y + self.height) * h).round() as i32;

        let rect = Rect { left, top, right, bottom };
        rect.is_valid().then_some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_normalized_zone_to_pixels() {
        let zone = NormalizedRect { x: 0.5, y: 0.0, width: 0.5, height: 1.0 };
        let monitor = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(
            zone.to_pixels(monitor),
            Some(Rect { left: 960, top: 0, right: 1920, bottom: 1080 })
        );
    }

    #[test]
    fn supports_negative_monitor_coordinates() {
        let zone = NormalizedRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };
        let monitor = Rect { left: -1920, top: 0, right: 0, bottom: 1080 };
        assert_eq!(zone.to_pixels(monitor), Some(monitor));
    }

    #[test]
    fn rejects_out_of_bounds_zone() {
        let zone = NormalizedRect { x: 0.8, y: 0.0, width: 0.5, height: 1.0 };
        assert!(!zone.validate());
    }
}
