//! Desktop input mapping model.
//!
//! **Status:** this crate stores and validates user input preferences
//! (touch behaviour, pointer speed, keyboard layout). The Android input
//! bridge that feeds real touch, keyboard and mouse events into a desktop
//! session is Milestone 5 work and is not implemented yet. Saving a mapping
//! does not change any running session today.

use runtime_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// How the touchscreen behaves in a desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchMode {
    /// Touch points act as a relative pointer, like a laptop trackpad.
    Trackpad,
    /// Touch points map directly to screen coordinates.
    Direct,
    /// Finger drags move windows and scroll; taps click.
    Desktop,
}

/// Input preferences saved as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputMapping {
    pub touch_mode: TouchMode,
    pub natural_scroll: bool,
    /// Pointer speed from -1.0 (slow) to 1.0 (fast); 0.0 is unchanged.
    pub pointer_speed: f64,
    /// XKB layout name, for example `us` or `de`.
    pub keyboard_layout: String,
    pub swap_caps_and_ctrl: bool,
}

impl Default for InputMapping {
    fn default() -> Self {
        Self {
            touch_mode: TouchMode::Trackpad,
            natural_scroll: true,
            pointer_speed: 0.0,
            keyboard_layout: "us".to_string(),
            swap_caps_and_ctrl: false,
        }
    }
}

impl InputMapping {
    pub fn validate(&self) -> Result<()> {
        if !(-1.0..=1.0).contains(&self.pointer_speed) || self.pointer_speed.is_nan() {
            return Err(Error::InvalidInput(
                "pointer_speed must be between -1.0 and 1.0".into(),
            ));
        }
        let layout_ok = !self.keyboard_layout.is_empty()
            && self.keyboard_layout.len() <= 32
            && self
                .keyboard_layout
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !layout_ok {
            return Err(Error::InvalidInput(
                "keyboard_layout must be 1-32 letters, digits, '-' or '_'".into(),
            ));
        }
        Ok(())
    }

    /// Load a mapping, or return the defaults when the file does not exist.
    pub fn load_or_default(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mapping: InputMapping = serde_json::from_slice(&bytes)?;
                mapping.validate()?;
                Ok(mapping)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Validate and save a mapping.
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let m = InputMapping::default();
        assert!(m.validate().is_ok());
        assert_eq!(m.touch_mode, TouchMode::Trackpad);
    }

    #[test]
    fn rejects_bad_values() {
        let mut m = InputMapping::default();
        m.pointer_speed = 2.0;
        assert!(m.validate().is_err());
        m.pointer_speed = 0.5;
        m.keyboard_layout = "us; rm -rf /".into();
        assert!(m.validate().is_err());
        m.keyboard_layout = String::new();
        assert!(m.validate().is_err());
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/input.json");
        assert_eq!(InputMapping::load_or_default(&path).unwrap(), InputMapping::default());
        let mapping = InputMapping {
            touch_mode: TouchMode::Desktop,
            natural_scroll: false,
            pointer_speed: -0.2,
            keyboard_layout: "de".into(),
            swap_caps_and_ctrl: true,
        };
        mapping.save(&path).unwrap();
        assert_eq!(InputMapping::load_or_default(&path).unwrap(), mapping);
    }
}
