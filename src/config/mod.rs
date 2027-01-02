use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};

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

impl Modifier {
    /// Key set of a schema 2 modifier name.
    fn keys(self) -> ModifierKeys {
        let (ctrl, alt, shift, win) = match self {
            Modifier::Shift => (false, false, true, false),
            Modifier::Ctrl => (true, false, false, false),
            Modifier::Alt => (false, true, false, false),
            Modifier::CtrlShift => (true, false, true, false),
            Modifier::AltShift => (false, true, true, false),
            Modifier::CtrlAlt => (true, true, false, false),
            Modifier::Win => (false, false, false, true),
        };
        ModifierKeys { ctrl, alt, shift, win }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

/// Virtual-key codes used by the gesture. Left/right variants are normalized to these.
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_LWIN: u16 = 0x5B;

/// Maps left/right modifier codes to the generic code, so either side of a key matches.
pub fn normalize_key(vk: u16) -> u16 {
    match vk {
        0xA0 | 0xA1 => VK_SHIFT,
        0xA2 | 0xA3 => VK_CONTROL,
        0xA4 | 0xA5 => VK_MENU,
        0x5C => VK_LWIN,
        other => other,
    }
}

/// Readable name for a virtual-key code, used in the settings window.
pub fn key_label(vk: u16) -> String {
    match vk {
        VK_SHIFT => "Shift".into(),
        VK_CONTROL => "Ctrl".into(),
        VK_MENU => "Alt".into(),
        VK_LWIN => "Win".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x14 => "CapsLock".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        other => format!("Key {other:#04X}"),
    }
}

/// Modifier keys stored by schema 3 as flags. Read only to migrate them into the ordered key list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModifierKeys {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub win: bool,
}

impl ModifierKeys {
    /// Virtual keys in a fixed order: Ctrl, Alt, Shift, Win.
    pub fn virtual_keys(self) -> Vec<u16> {
        [(self.ctrl, VK_CONTROL), (self.alt, VK_MENU), (self.shift, VK_SHIFT), (self.win, VK_LWIN)]
            .into_iter()
            .filter(|(selected, _)| *selected)
            .map(|(_, key)| key)
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GestureSettings {
    /// Keys in the order they must be pressed, followed by the mouse button.
    #[serde(default = "default_gesture_keys")]
    pub combo: Vec<u16>,
    #[serde(default)]
    pub mouse_button: MouseButton,
    /// Schema 3 stored modifier flags here. Read only to migrate them into `combo`, never written back.
    #[serde(default, skip_serializing)]
    pub keys: Option<ModifierKeys>,
    /// Schema 2 stored one modifier name here. Read only to migrate it, never written back.
    #[serde(default, skip_serializing)]
    pub modifier: Option<Modifier>,
}

impl Default for GestureSettings {
    fn default() -> Self {
        Self { combo: default_gesture_keys(), mouse_button: MouseButton::default(), keys: None, modifier: None }
    }
}

fn default_gesture_keys() -> Vec<u16> { vec![VK_SHIFT] }

impl GestureSettings {
    /// True when the pressed keys, in press order, contain exactly this combo in this order.
    /// Keys that are not part of the combo may be held too.
    pub fn keys_match(&self, pressed: &[u16]) -> bool {
        if self.combo.is_empty() {
            return false;
        }
        let held: Vec<u16> = pressed.iter().copied().filter(|key| self.combo.contains(key)).collect();
        held == self.combo
    }

    /// Human-readable gesture such as "Ctrl + Shift + Left click".
    pub fn label(&self) -> String {
        let button = match self.mouse_button {
            MouseButton::Left => "Left click",
            MouseButton::Right => "Right click",
            MouseButton::Middle => "Middle click",
        };
        let keys: Vec<String> = self.combo.iter().map(|&key| key_label(key)).collect();
        if keys.is_empty() {
            button.to_string()
        } else {
            format!("{} + {button}", keys.join(" + "))
        }
    }
}

/// Space in pixels used when snapping windows into a layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spacing {
    /// Space between neighbouring snapped windows.
    #[serde(default)]
    pub gap: u32,
    /// Space between the outermost windows and the work-area edges.
    #[serde(default)]
    pub margin: u32,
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
    /// Gap and margin per layout id. Layouts without an entry use no spacing.
    #[serde(default)]
    pub layout_spacing: BTreeMap<String, Spacing>,
    /// Schema 1 stored spacing globally. Read only to migrate it into `layout_spacing`, never written back.
    #[serde(default, skip_serializing)]
    pub zone_gap: u32,
    #[serde(default, skip_serializing)]
    pub zone_margin: u32,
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

/// Version of the settings file format. Bump it when the format changes and add a migration in `Settings::migrate`.
pub const SCHEMA_VERSION: u32 = 4;

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            start_with_windows: false,
            show_zone_overlay: true,
            overlay_opacity: default_opacity(),
            layout_spacing: BTreeMap::new(),
            zone_gap: 0,
            zone_margin: 0,
            active_layout: "columns-2".into(),
            gesture: GestureSettings::default(),
            layouts: Vec::new(),
        }
    }
}

impl Settings {
    pub fn from_toml(input: &str) -> Result<Self, toml::de::Error> { toml::from_str(input) }
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> { toml::to_string_pretty(self) }

    /// Loads the settings file. A damaged file is copied to `config.toml.bak` and replaced by defaults
    /// so the app can still start; valid layouts inside a partly damaged file are kept.
    /// Returns the settings plus a message for every recovery so the UI can show them.
    pub fn load() -> ZentraResult<(Self, Vec<String>)> {
        let path = Self::path()?;
        if !path.exists() {
            let settings = Self::default();
            settings.save()?;
            return Ok((settings, Vec::new()));
        }
        let content = fs::read_to_string(&path)
            .map_err(|error| ZentraError::Config(format!("could not read {}: {error}", path.display())))?;
        match Self::parse_recovering(&content) {
            Ok((settings, warnings)) => Ok((settings, warnings)),
            Err(error) => {
                // Keep a copy of the unreadable file so the user's layouts are not lost.
                let _ = fs::copy(&path, path.with_extension("toml.bak"));
                let notice = format!("{error}; the previous file was saved as config.toml.bak and defaults were loaded");
                Ok((Self::default(), vec![notice]))
            }
        }
    }

    /// Parses settings, dropping individual layouts that are invalid or duplicated and resetting an
    /// unknown `active_layout` to the default. Returns the settings plus a message for each recovery.
    pub fn parse_recovering(input: &str) -> Result<(Self, Vec<String>), String> {
        let mut table: toml::Table = input.parse().map_err(|error| format!("invalid settings file: {error}"))?;
        let layouts = table.remove("layouts");
        let mut settings: Self = toml::Value::Table(table).try_into()
            .map_err(|error| format!("invalid settings file: {error}"))?;
        let from_schema_1 = settings.schema_version == 1;
        Self::migrate(&mut settings)?;
        settings.validate_fields().map_err(|error| error.to_string())?;

        let mut warnings = Vec::new();
        if let Some(toml::Value::Array(items)) = layouts {
            for item in items {
                let layout = item.try_into::<Layout>().map_err(|error| error.to_string())
                    .and_then(|layout| layout.validate().map(|()| layout).map_err(|error| error.to_string()));
                match layout {
                    Ok(layout) if settings.layouts.iter().any(|kept| kept.id == layout.id) => {
                        warnings.push(format!("dropped duplicated layout '{}'", layout.id));
                    }
                    Ok(layout) => settings.layouts.push(layout),
                    Err(error) => warnings.push(format!("dropped invalid layout: {error}")),
                }
            }
        }
        if from_schema_1 {
            settings.adopt_global_spacing();
        }
        if !settings.available_layouts().iter().any(|layout| layout.id == settings.active_layout) {
            warnings.push(format!("active layout '{}' not found, using the default", settings.active_layout));
            settings.active_layout = default_active_layout();
        }
        settings.validate().map_err(|error| error.to_string())?;
        Ok((settings, warnings))
    }

    /// Schema 1 had one global gap and margin. Schema 2 stores them per layout, so the old values are
    /// copied to every available layout that has no spacing yet. Runs after the layouts are loaded.
    fn adopt_global_spacing(&mut self) {
        let legacy = Spacing { gap: self.zone_gap, margin: self.zone_margin };
        if legacy == Spacing::default() {
            return;
        }
        for layout in self.available_layouts() {
            self.layout_spacing.entry(layout.id).or_insert(legacy);
        }
    }

    /// Upgrades settings written by older versions. Files from newer versions are rejected so they are not overwritten.
    /// Schema 1 is upgraded to 2 here; its spacing is adopted later in `parse_recovering`.
    fn migrate(settings: &mut Self) -> Result<(), String> {
        match settings.schema_version {
            0 => Err("settings schema_version 0 is not supported".into()),
            1..=3 => {
                // Schema 2 stored one modifier name; schema 3 stored modifier flags. Schema 4 stores an ordered key list.
                if let Some(modifier) = settings.gesture.modifier.take() {
                    settings.gesture.keys = Some(modifier.keys());
                }
                if let Some(keys) = settings.gesture.keys.take() {
                    settings.gesture.combo = keys.virtual_keys();
                }
                Ok(())
            }
            SCHEMA_VERSION => Ok(()),
            version if version > SCHEMA_VERSION => {
                Err(format!("settings were written by a newer version (schema {version})"))
            }
            version => Err(format!("unknown settings schema {version}")),
        }?;
        settings.schema_version = SCHEMA_VERSION;
        Ok(())
    }

    /// Writes to a temporary file and renames it, so a crash mid-save cannot leave a half-written config.
    pub fn save(&self) -> ZentraResult<()> {
        self.validate()?;
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ZentraError::Config(format!("could not create config directory: {error}")))?;
        }
        let mut settings = self.clone();
        settings.schema_version = SCHEMA_VERSION;
        let content = settings.to_toml().map_err(|error| ZentraError::Config(error.to_string()))?;
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, content)
            .map_err(|error| ZentraError::Config(format!("could not write {}: {error}", temp.display())))?;
        fs::rename(&temp, &path)
            .map_err(|error| ZentraError::Config(format!("could not replace {}: {error}", path.display())))
    }

    pub fn path() -> ZentraResult<PathBuf> {
        let base = dirs::config_dir().ok_or_else(|| ZentraError::Config("user config directory is unavailable".into()))?;
        Ok(base.join("Zentra").join("config.toml"))
    }

    pub fn validate(&self) -> ZentraResult<()> {
        self.validate_fields()?;
        for layout in &self.layouts { layout.validate()?; }
        if !self.active_layout.is_empty() && !self.available_layouts().iter().any(|layout| layout.id == self.active_layout) {
            return Err(ZentraError::Config("active_layout does not match an available layout".into()));
        }
        Ok(())
    }

    fn validate_fields(&self) -> ZentraResult<()> {
        if self.overlay_opacity > 100 {
            return Err(ZentraError::Config("overlay_opacity must be between 0 and 100".into()));
        }
        if self.gesture.combo.is_empty() {
            return Err(ZentraError::Config("the gesture needs at least one key".into()));
        }
        for (id, spacing) in &self.layout_spacing {
            if spacing.gap > 200 || spacing.margin > 200 {
                return Err(ZentraError::Config(format!("spacing of layout '{id}' must be between 0 and 200")));
            }
        }
        Ok(())
    }

    /// Gap and margin of a layout; layouts without saved spacing use none.
    pub fn spacing_for(&self, layout_id: &str) -> Spacing {
        self.layout_spacing.get(layout_id).copied().unwrap_or_default()
    }

    pub fn active_spacing(&self) -> Spacing {
        self.spacing_for(&self.active_layout)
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
    fn schema_1_global_spacing_moves_to_each_layout() {
        let (settings, _) = Settings::parse_recovering("schema_version = 1\nzone_gap = 8\nzone_margin = 4\n").unwrap();
        assert_eq!(settings.schema_version, SCHEMA_VERSION);
        assert_eq!(settings.spacing_for("columns-2"), Spacing { gap: 8, margin: 4 });
        assert!(!toml::to_string(&settings).unwrap().contains("zone_gap"));
    }

    #[test]
    fn schema_2_modifier_name_migrates_to_key_set() {
        let (settings, _) = Settings::parse_recovering("schema_version = 2\n[gesture]\nmodifier = \"ctrl_shift\"\n").unwrap();
        assert_eq!(settings.gesture.combo, vec![VK_CONTROL, VK_SHIFT]);
        assert!(!toml::to_string(&settings).unwrap().contains("modifier"));
    }

    #[test]
    fn gesture_matches_ordered_combo_only() {
        let gesture = GestureSettings { combo: vec![VK_CONTROL, VK_SHIFT], ..GestureSettings::default() };
        assert!(gesture.keys_match(&[VK_CONTROL, VK_SHIFT]));
        assert!(gesture.keys_match(&[VK_CONTROL, 0x41, VK_SHIFT]));
        assert!(!gesture.keys_match(&[VK_SHIFT, VK_CONTROL]));
        assert!(!gesture.keys_match(&[VK_CONTROL]));
        let empty = GestureSettings { combo: vec![], ..GestureSettings::default() };
        assert!(!empty.keys_match(&[VK_SHIFT]));
    }

    #[test]
    fn defaults_to_shift_left_click_and_two_columns() {
        let settings = Settings::default();
        assert_eq!(settings.gesture.combo, vec![VK_SHIFT]);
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
        assert_eq!(decoded.gesture.combo, vec![VK_SHIFT]);
        assert_eq!(decoded.overlay_opacity, 82);
    }

    fn custom_layout(id: &str) -> Layout {
        Layout {
            id: id.into(),
            name: id.into(),
            monitor: "primary".into(),
            zones: crate::zones::engine::ZoneEngine::rows(&[1.0, 1.0]),
        }
    }

    #[test]
    fn recovers_valid_layouts_when_one_layout_is_damaged() {
        let settings = Settings { layouts: vec![custom_layout("good")], ..Settings::default() };
        let mut table: toml::Table = settings.to_toml().unwrap().parse().unwrap();
        let mut broken = toml::Table::new();
        broken.insert("id".into(), toml::Value::String("broken".into()));
        table.get_mut("layouts").unwrap().as_array_mut().unwrap().push(toml::Value::Table(broken));

        let (recovered, warnings) = Settings::parse_recovering(&toml::to_string(&table).unwrap()).unwrap();
        assert_eq!(recovered.layouts.len(), 1);
        assert_eq!(recovered.layouts[0].id, "good");
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn resets_unknown_active_layout_to_default() {
        let settings = Settings { active_layout: "missing".into(), ..Settings::default() };
        let (recovered, warnings) = Settings::parse_recovering(&toml::to_string(&settings).unwrap()).unwrap();
        assert_eq!(recovered.active_layout, "columns-2");
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn rejects_files_from_a_newer_schema_without_overwriting_them() {
        let settings = Settings { schema_version: SCHEMA_VERSION + 1, ..Settings::default() };
        assert!(Settings::parse_recovering(&toml::to_string(&settings).unwrap()).is_err());
    }

    #[test]
    fn garbage_file_is_reported_as_an_error() {
        assert!(Settings::parse_recovering("this is [not toml").is_err());
    }
}
