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

/// Maximum number of layouts accepted from a single import file.
pub const MAX_IMPORTED_LAYOUTS: usize = 100;

#[derive(Debug, Serialize, Deserialize)]
struct LayoutFile {
    #[serde(default)]
    layouts: Vec<Layout>,
}

/// Serializes layouts into a TOML document that `import_layouts` can read back.
pub fn export_layouts(layouts: &[Layout]) -> Result<String, String> {
    let file = LayoutFile { layouts: layouts.to_vec() };
    toml::to_string_pretty(&file).map_err(|error| error.to_string())
}

/// Parses and validates a TOML layout document. Nothing is returned unless every layout is valid.
pub fn import_layouts(input: &str) -> Result<Vec<Layout>, String> {
    let file: LayoutFile = toml::from_str(input).map_err(|error| format!("invalid layout file: {error}"))?;
    if file.layouts.is_empty() {
        return Err("the file does not contain any layouts".into());
    }
    if file.layouts.len() > MAX_IMPORTED_LAYOUTS {
        return Err(format!("a layout file can contain at most {MAX_IMPORTED_LAYOUTS} layouts"));
    }
    file.layouts
        .into_iter()
        .enumerate()
        .map(|(index, mut layout)| {
            layout.name = layout.name.trim().to_string();
            if layout.name.is_empty() {
                return Err(format!("layout {} has no name", index + 1));
            }
            layout.validate().map_err(|error| format!("layout '{}': {error}", layout.name))?;
            Ok(layout)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_layouts_round_trip_through_import() {
        let layouts = Layout::predefined();
        let text = export_layouts(&layouts).unwrap();
        let imported = import_layouts(&text).unwrap();
        assert_eq!(imported.len(), layouts.len());
        assert_eq!(imported[0].id, layouts[0].id);
    }

    #[test]
    fn import_rejects_empty_and_overlapping_files() {
        assert!(import_layouts("layouts = []").is_err());
        let overlapping = r#"
            [[layouts]]
            id = "bad"
            name = "Bad"
            [[layouts.zones]]
            x = 0.0
            y = 0.0
            width = 0.6
            height = 1.0
            [[layouts.zones]]
            x = 0.5
            y = 0.0
            width = 0.5
            height = 1.0
        "#;
        assert!(import_layouts(overlapping).is_err());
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
