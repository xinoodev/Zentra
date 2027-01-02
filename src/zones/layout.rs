use serde::{Deserialize, Serialize};

use crate::config::Spacing;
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

/// A single exported layout plus its gap and margin. `deny_unknown_fields` plus the required
/// `layout` table keep whole settings files (which also contain `layouts`) from being accepted.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFile {
    layout: Layout,
    /// Optional so files exported before spacing was stored still import (with no spacing).
    #[serde(default)]
    spacing: Spacing,
}

/// Serializes one layout and its spacing into a TOML document that `import_layout` can read back.
pub fn export_layout(layout: &Layout, spacing: Spacing) -> Result<String, String> {
    let file = LayoutFile { layout: layout.clone(), spacing };
    toml::to_string_pretty(&file).map_err(|error| error.to_string())
}

/// Parses and validates a single-layout TOML document, returning the layout and its spacing.
pub fn import_layout(input: &str) -> Result<(Layout, Spacing), String> {
    let file: LayoutFile = toml::from_str(input).map_err(|error| format!("not a Zentra layout file: {error}"))?;
    let mut layout = file.layout;
    layout.name = layout.name.trim().to_string();
    if layout.name.is_empty() {
        return Err("the layout has no name".into());
    }
    layout.validate().map_err(|error| format!("layout '{}': {error}", layout.name))?;
    if file.spacing.gap > 200 || file.spacing.margin > 200 {
        return Err(format!("layout '{}': spacing must be between 0 and 200", layout.name));
    }
    Ok((layout, file.spacing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_layout_round_trips_through_import() {
        let layout = &Layout::predefined()[0];
        let spacing = Spacing { gap: 12, margin: 8 };
        let (imported, imported_spacing) = import_layout(&export_layout(layout, spacing).unwrap()).unwrap();
        assert_eq!(imported.name, layout.name);
        assert_eq!(imported.zones.len(), layout.zones.len());
        assert_eq!(imported_spacing, spacing);
    }

    #[test]
    fn import_rejects_overlapping_zones_and_settings_files() {
        let overlapping = r#"
            [layout]
            id = "bad"
            name = "Bad"
            [[layout.zones]]
            x = 0.0
            y = 0.0
            width = 0.6
            height = 1.0
            [[layout.zones]]
            x = 0.5
            y = 0.0
            width = 0.5
            height = 1.0
        "#;
        assert!(import_layout(overlapping).is_err());
        assert!(import_layout("schema_version = 1\nlayouts = []").is_err());
    }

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
