use serde::{Deserialize, Serialize};

use crate::geometry::NormalizedRect;
use crate::error::{ZentraError, ZentraResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layout {
    pub id: String,
    pub name: String,
    #[serde(default = "default_monitor")]
    pub monitor: String,
    pub zones: Vec<NormalizedRect>,
}

fn default_monitor() -> String {
    "primary".to_string()
}

impl Layout {
    /// Layouts shipped with Zentra. A user layout with the same `id` replaces the matching one.
    pub fn predefined() -> Vec<Layout> {
        use crate::zones::engine::ZoneEngine;
        let layout = |id: &str, name: &str, zones| Layout {
            id: id.into(),
            name: name.into(),
            monitor: default_monitor(),
            zones,
        };
        vec![
            layout("columns-2", "Two columns", ZoneEngine::columns(&[1.0, 1.0])),
            layout("columns-3", "Three columns", ZoneEngine::columns(&[1.0, 1.0, 1.0])),
            layout("columns-wide-narrow", "Wide and narrow", ZoneEngine::columns(&[7.0, 3.0])),
            layout("rows-2", "Two rows", ZoneEngine::rows(&[1.0, 1.0])),
            layout("rows-large-small", "Large and small rows", ZoneEngine::rows(&[2.0, 1.0])),
            layout("grid-2x2", "Grid 2x2", ZoneEngine::grid(&[1.0, 1.0], &[1.0, 1.0])),
            layout("focus-and-stack", "Focus and stack", ZoneEngine::focus_and_stack()),
            layout("main-and-sidebars", "Main with sidebars", ZoneEngine::columns(&[1.0, 2.0, 1.0])),
        ]
    }

    pub fn validate(&self) -> ZentraResult<()> {
        if self.id.trim().is_empty() {
            return Err(ZentraError::InvalidLayout("layout id cannot be empty".into()));
        }
        if self.zones.is_empty() {
            return Err(ZentraError::InvalidLayout("layout must contain at least one zone".into()));
        }
        for (index, zone) in self.zones.iter().enumerate() {
            if !zone.validate() {
                return Err(ZentraError::InvalidLayout(format!(
                    "zone {index} has invalid normalized coordinates"
                )));
            }
        }
        crate::zones::editor::validate_tiling(&self.zones).map_err(ZentraError::InvalidLayout)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predefined_layouts_are_valid_and_have_unique_ids() {
        let layouts = Layout::predefined();
        assert!(layouts.iter().all(|layout| layout.validate().is_ok()));
        let mut ids: Vec<_> = layouts.iter().map(|layout| layout.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), layouts.len());
    }
}
