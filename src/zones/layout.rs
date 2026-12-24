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
        Ok(())
    }
}
