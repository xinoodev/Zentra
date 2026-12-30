//! Pure operations used by the custom layout editor.
//!
//! Every operation returns a new list of zones and never mutates the input,
//! so the UI can keep a snapshot and discard edits that fail validation.

use crate::geometry::NormalizedRect;

/// Smallest width or height a zone may have after an edit.
pub const MIN_ZONE_SIZE: f32 = 0.05;

const TOLERANCE: f32 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    /// Splits into left and right halves.
    LeftRight,
    /// Splits into top and bottom halves.
    TopBottom,
}

/// Splits the zone at `index` in two at `ratio` (0..1 of its size).
/// Returns an error if the zone is missing or the result would be too small.
pub fn split(zones: &[NormalizedRect], index: usize, axis: SplitAxis, ratio: f32) -> Result<Vec<NormalizedRect>, String> {
    let zone = *zones.get(index).ok_or("zone does not exist")?;
    let mut out = zones.to_vec();
    let (first, second) = match axis {
        SplitAxis::LeftRight => {
            let w1 = zone.width * ratio;
            let w2 = zone.width - w1;
            if w1 < MIN_ZONE_SIZE || w2 < MIN_ZONE_SIZE {
                return Err("zone is too small to split".into());
            }
            (
                NormalizedRect { width: w1, ..zone },
                NormalizedRect { x: zone.x + w1, width: w2, ..zone },
            )
        }
        SplitAxis::TopBottom => {
            let h1 = zone.height * ratio;
            let h2 = zone.height - h1;
            if h1 < MIN_ZONE_SIZE || h2 < MIN_ZONE_SIZE {
                return Err("zone is too small to split".into());
            }
            (
                NormalizedRect { height: h1, ..zone },
                NormalizedRect { y: zone.y + h1, height: h2, ..zone },
            )
        }
    };
    out[index] = first;
    out.insert(index + 1, second);
    Ok(out)
}

/// Removes the zone at `index` by extending an adjacent zone so the union stays a rectangle.
pub fn remove(zones: &[NormalizedRect], index: usize) -> Result<Vec<NormalizedRect>, String> {
    if zones.len() <= 1 {
        return Err("a layout needs at least one zone".into());
    }
    let zone = *zones.get(index).ok_or("zone does not exist")?;
    let target = zones
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .find_map(|(i, other)| merged(*other, zone).map(|merged| (i, merged)))
        .ok_or("this zone cannot be removed without leaving a gap")?;
    let mut out = zones.to_vec();
    out[target.0] = target.1;
    out.remove(index);
    Ok(out)
}

/// Returns the union of two zones when it is a rectangle.
fn merged(a: NormalizedRect, b: NormalizedRect) -> Option<NormalizedRect> {
    let same_row = (a.y - b.y).abs() < TOLERANCE && (a.height - b.height).abs() < TOLERANCE;
    let same_col = (a.x - b.x).abs() < TOLERANCE && (a.width - b.width).abs() < TOLERANCE;
    if same_row && ((a.x + a.width - b.x).abs() < TOLERANCE || (b.x + b.width - a.x).abs() < TOLERANCE) {
        return Some(NormalizedRect {
            x: a.x.min(b.x),
            y: a.y,
            width: a.width + b.width,
            height: a.height,
        });
    }
    if same_col && ((a.y + a.height - b.y).abs() < TOLERANCE || (b.y + b.height - a.y).abs() < TOLERANCE) {
        return Some(NormalizedRect {
            x: a.x,
            y: a.y.min(b.y),
            width: a.width,
            height: a.height + b.height,
        });
    }
    None
}

/// A shared edge between zones. `position` is the x (vertical divider) or y (horizontal divider).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Divider {
    pub axis: SplitAxis,
    pub position: f32,
    pub start: f32,
    pub end: f32,
}

/// Lists the internal edges of the layout, one per pair of adjacent zones.
pub fn dividers(zones: &[NormalizedRect]) -> Vec<Divider> {
    let mut out = Vec::new();
    for a in zones {
        for b in zones {
            let right_edge = a.x + a.width;
            if (right_edge - b.x).abs() < TOLERANCE {
                let start = a.y.max(b.y);
                let end = (a.y + a.height).min(b.y + b.height);
                if end - start > TOLERANCE {
                    push_unique(&mut out, Divider { axis: SplitAxis::LeftRight, position: b.x, start, end });
                }
            }
            let bottom_edge = a.y + a.height;
            if (bottom_edge - b.y).abs() < TOLERANCE {
                let start = a.x.max(b.x);
                let end = (a.x + a.width).min(b.x + b.width);
                if end - start > TOLERANCE {
                    push_unique(&mut out, Divider { axis: SplitAxis::TopBottom, position: b.y, start, end });
                }
            }
        }
    }
    out
}

fn push_unique(list: &mut Vec<Divider>, d: Divider) {
    let exists = list.iter().any(|e| {
        e.axis == d.axis && (e.position - d.position).abs() < TOLERANCE && (e.start - d.start).abs() < TOLERANCE
    });
    if !exists {
        list.push(d);
    }
}

/// Moves the divider at `position` (along `axis`) to `new_position`.
/// Every zone touching the divider is resized, and the move is clamped so no zone gets smaller than `MIN_ZONE_SIZE`.
pub fn move_divider(zones: &[NormalizedRect], axis: SplitAxis, position: f32, new_position: f32) -> Vec<NormalizedRect> {
    let mut min = 0.0f32;
    let mut max = 1.0f32;
    for z in zones {
        match axis {
            SplitAxis::LeftRight => {
                if (z.x + z.width - position).abs() < TOLERANCE {
                    min = min.max(z.x + MIN_ZONE_SIZE);
                }
                if (z.x - position).abs() < TOLERANCE {
                    max = max.min(z.x + z.width - MIN_ZONE_SIZE);
                }
            }
            SplitAxis::TopBottom => {
                if (z.y + z.height - position).abs() < TOLERANCE {
                    min = min.max(z.y + MIN_ZONE_SIZE);
                }
                if (z.y - position).abs() < TOLERANCE {
                    max = max.min(z.y + z.height - MIN_ZONE_SIZE);
                }
            }
        }
    }
    let target = new_position.clamp(min, max.max(min));

    zones
        .iter()
        .map(|z| match axis {
            SplitAxis::LeftRight => {
                let right = z.x + z.width;
                if (right - position).abs() < TOLERANCE {
                    NormalizedRect { width: target - z.x, ..*z }
                } else if (z.x - position).abs() < TOLERANCE {
                    NormalizedRect { x: target, width: right - target, ..*z }
                } else {
                    *z
                }
            }
            SplitAxis::TopBottom => {
                let bottom = z.y + z.height;
                if (bottom - position).abs() < TOLERANCE {
                    NormalizedRect { height: target - z.y, ..*z }
                } else if (z.y - position).abs() < TOLERANCE {
                    NormalizedRect { y: target, height: bottom - target, ..*z }
                } else {
                    *z
                }
            }
        })
        .collect()
}

/// Checks that zones are valid, do not overlap, and cover the whole area.
pub fn validate_tiling(zones: &[NormalizedRect]) -> Result<(), String> {
    if zones.is_empty() {
        return Err("layout must contain at least one zone".into());
    }
    for (i, a) in zones.iter().enumerate() {
        if !a.validate() {
            return Err(format!("zone {} has invalid coordinates", i + 1));
        }
        for (j, b) in zones.iter().enumerate().skip(i + 1) {
            let ox = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
            let oy = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
            if ox > TOLERANCE && oy > TOLERANCE {
                return Err(format!("zones {} and {} overlap", i + 1, j + 1));
            }
        }
    }
    let area: f32 = zones.iter().map(|z| z.width * z.height).sum();
    if (area - 1.0).abs() > TOLERANCE {
        return Err("zones must cover the whole screen without gaps".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Vec<NormalizedRect> {
        vec![NormalizedRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }]
    }

    #[test]
    fn split_keeps_full_coverage() {
        let zones = split(&full(), 0, SplitAxis::LeftRight, 0.3).unwrap();
        assert!(validate_tiling(&zones).is_ok());
        assert_eq!(zones.len(), 2);
    }

    #[test]
    fn remove_merges_into_neighbour() {
        let zones = split(&full(), 0, SplitAxis::TopBottom, 0.5).unwrap();
        let zones = remove(&zones, 1).unwrap();
        assert_eq!(zones, full());
    }

    #[test]
    fn move_divider_is_clamped_to_min_size() {
        let zones = split(&full(), 0, SplitAxis::LeftRight, 0.5).unwrap();
        let moved = move_divider(&zones, SplitAxis::LeftRight, 0.5, 0.0);
        assert!(moved[0].width >= MIN_ZONE_SIZE - TOLERANCE);
        assert!(validate_tiling(&moved).is_ok());
    }

    #[test]
    fn overlapping_or_incomplete_zones_are_rejected() {
        let overlap = vec![
            NormalizedRect { x: 0.0, y: 0.0, width: 0.6, height: 1.0 },
            NormalizedRect { x: 0.4, y: 0.0, width: 0.6, height: 1.0 },
        ];
        assert!(validate_tiling(&overlap).is_err());
        let gap = vec![NormalizedRect { x: 0.0, y: 0.0, width: 0.5, height: 1.0 }];
        assert!(validate_tiling(&gap).is_err());
    }
}
