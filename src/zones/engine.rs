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

    /// Full-height columns whose widths are proportional to `weights`.
    pub fn columns(weights: &[f32]) -> Vec<NormalizedRect> {
        spans(weights).into_iter()
            .map(|(x, width)| NormalizedRect { x, y: 0.0, width, height: 1.0 })
            .collect()
    }

    /// Full-width rows whose heights are proportional to `weights`.
    pub fn rows(weights: &[f32]) -> Vec<NormalizedRect> {
        spans(weights).into_iter()
            .map(|(y, height)| NormalizedRect { x: 0.0, y, width: 1.0, height })
            .collect()
    }

    /// Rows of columns, both proportional to their weights, read left to right then top to bottom.
    pub fn grid(column_weights: &[f32], row_weights: &[f32]) -> Vec<NormalizedRect> {
        let columns = spans(column_weights);
        spans(row_weights).into_iter()
            .flat_map(|(y, height)| columns.iter().map(move |&(x, width)| NormalizedRect { x, y, width, height }))
            .collect()
    }
}

/// Splits [0, 1] into consecutive `(start, length)` spans proportional to `weights`.
/// Edges are computed from one running total so neighbouring spans share exact boundaries.
fn spans(weights: &[f32]) -> Vec<(f32, f32)> {
    let total: f32 = weights.iter().sum();
    let mut edges = vec![0.0];
    let mut accumulated = 0.0;
    for weight in weights {
        accumulated += weight;
        edges.push(accumulated / total);
    }
    edges.windows(2).map(|pair| (pair[0], pair[1] - pair[0])).collect()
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

    #[test]
    fn grid_spans_every_cell_without_gaps() {
        let zones = ZoneEngine::grid(&[1.0, 2.0], &[1.0, 1.0, 1.0]);
        assert_eq!(zones.len(), 6);
        assert!(zones.iter().all(|zone| zone.validate()));
        // Row-major order: the second zone starts where the first one ends.
        assert_eq!(zones[0].x + zones[0].width, zones[1].x);
        assert_eq!(zones[0].y + zones[0].height, zones[2].y);
        assert_eq!(zones.last().map(|zone| zone.x + zone.width), Some(1.0));
        assert_eq!(zones.last().map(|zone| zone.y + zone.height), Some(1.0));
    }
}
