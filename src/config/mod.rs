use serde::{Deserialize, Serialize};

use crate::zones::layout::Layout;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub schema_version: u32,
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default = "default_true")]
    pub show_zone_overlay: bool,
    #[serde(default)]
    pub layouts: Vec<Layout>,
}

fn default_true() -> bool { true }

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            start_with_windows: false,
            show_zone_overlay: default_true(),
            layouts: Vec::new(),
        }
    }
}

impl Settings {
    pub fn from_toml(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}
