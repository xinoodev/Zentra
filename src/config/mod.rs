use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

use crate::{error::{ZentraError, ZentraResult}, zones::layout::Layout};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    #[default]
    Shift,
    Ctrl,
    Alt,
    CtrlShift,
    AltShift,
    CtrlAlt,
    Win,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GestureSettings {
    #[serde(default)]
    pub modifier: Modifier,
    #[serde(default)]
    pub mouse_button: MouseButton,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub schema_version: u32,
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default = "default_true")]
    pub show_zone_overlay: bool,
    #[serde(default = "default_opacity")]
    pub overlay_opacity: u8,
    /// Space in pixels between snapped windows and the work-area edges.
    #[serde(default)]
    pub zone_gap: u32,
    #[serde(default = "default_active_layout")]
    pub active_layout: String,
    #[serde(default)]
    pub gesture: GestureSettings,
    #[serde(default)]
    pub layouts: Vec<Layout>,
}

fn default_true() -> bool { true }
fn default_opacity() -> u8 { 82 }
fn default_active_layout() -> String { "columns-2".into() }

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            start_with_windows: false,
            show_zone_overlay: true,
            overlay_opacity: default_opacity(),
            zone_gap: 0,
            active_layout: "columns-2".into(),
            gesture: GestureSettings::default(),
            layouts: Vec::new(),
        }
    }
}

impl Settings {
    pub fn from_toml(input: &str) -> Result<Self, toml::de::Error> { toml::from_str(input) }
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> { toml::to_string_pretty(self) }

    pub fn load() -> ZentraResult<Self> {
        let path = Self::path()?;
        if !path.exists() {
            let settings = Self::default();
            settings.save()?;
            return Ok(settings);
        }
        let content = fs::read_to_string(&path)
            .map_err(|error| ZentraError::Config(format!("could not read {}: {error}", path.display())))?;
        match Self::from_toml(&content)
            .map_err(|error| ZentraError::Config(format!("invalid settings file: {error}")))
            .and_then(|settings| settings.validate().map(|()| settings))
        {
            Ok(settings) => Ok(settings),
            Err(error) => {
                // Keep a copy of the unreadable file so the user's layouts are not lost.
                let _ = fs::copy(&path, path.with_extension("toml.bak"));
                Err(error)
            }
        }
    }

    pub fn save(&self) -> ZentraResult<()> {
        self.validate()?;
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ZentraError::Config(format!("could not create config directory: {error}")))?;
        }
        let content = self.to_toml().map_err(|error| ZentraError::Config(error.to_string()))?;
        fs::write(&path, content)
            .map_err(|error| ZentraError::Config(format!("could not write {}: {error}", path.display())))
    }

    pub fn path() -> ZentraResult<PathBuf> {
        let base = dirs::config_dir().ok_or_else(|| ZentraError::Config("user config directory is unavailable".into()))?;
        Ok(base.join("Zentra").join("config.toml"))
    }

    pub fn validate(&self) -> ZentraResult<()> {
        if self.overlay_opacity > 100 {
            return Err(ZentraError::Config("overlay_opacity must be between 0 and 100".into()));
        }
        if self.zone_gap > 200 {
            return Err(ZentraError::Config("zone_gap must be between 0 and 200".into()));
        }
        for layout in &self.layouts { layout.validate()?; }
        if !self.active_layout.is_empty() && !self.available_layouts().iter().any(|layout| layout.id == self.active_layout) {
            return Err(ZentraError::Config("active_layout does not match an available layout".into()));
        }
        Ok(())
    }

    /// Predefined layouts followed by user layouts; a user layout with the same `id` replaces the predefined one.
    pub fn available_layouts(&self) -> Vec<Layout> {
        let mut layouts = Layout::predefined();
        for custom in &self.layouts {
            match layouts.iter_mut().find(|layout| layout.id == custom.id) {
                Some(existing) => *existing = custom.clone(),
                None => layouts.push(custom.clone()),
            }
        }
        layouts
    }

    pub fn active_zones(&self) -> Vec<crate::geometry::NormalizedRect> {
        let layouts = self.available_layouts();
        layouts.iter().find(|layout| layout.id == self.active_layout)
            .or_else(|| layouts.first()).map(|layout| layout.zones.clone())
            .unwrap_or_else(crate::zones::engine::ZoneEngine::two_columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_shift_left_click_and_two_columns() {
        let settings = Settings::default();
        assert_eq!(settings.gesture.modifier, Modifier::Shift);
        assert_eq!(settings.gesture.mouse_button, MouseButton::Left);
        assert_eq!(settings.active_zones().len(), 2);
    }

    #[test]
    fn selects_predefined_layout_by_id() {
        let settings = Settings { active_layout: "grid-2x2".into(), ..Settings::default() };
        assert!(settings.validate().is_ok());
        assert_eq!(settings.active_zones().len(), 4);
    }

    #[test]
    fn user_layout_replaces_predefined_layout_with_same_id() {
        let custom = Layout {
            id: "columns-2".into(),
            name: "Custom".into(),
            monitor: "primary".into(),
            zones: crate::zones::engine::ZoneEngine::rows(&[1.0, 1.0, 1.0]),
        };
        let settings = Settings { layouts: vec![custom], ..Settings::default() };
        assert_eq!(settings.available_layouts().len(), Layout::predefined().len());
        assert_eq!(settings.active_zones().len(), 3);
    }

    #[test]
    fn settings_round_trip() {
        let settings = Settings::default();
        let decoded = Settings::from_toml(&settings.to_toml().unwrap()).unwrap();
        assert_eq!(decoded.gesture.modifier, Modifier::Shift);
        assert_eq!(decoded.overlay_opacity, 82);
    }
}
