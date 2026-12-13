use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use rangular::host::{EventPayload, Host, HostError, Value};

use crate::demo_seed::seed_to_tick;

include!(concat!(env!("OUT_DIR"), "/rangular/color_field_view.rs"));

const DEFAULT_COLOR: &str = "#ce422b";
const SWATCHES: [&str; 12] = [
    "#ce422b", "#d81b60", "#8e24aa", "#5e35b1", "#3949ab", "#1e88e5", "#039be5", "#00acc1",
    "#00897b", "#43a047", "#fbc02d", "#fb8c00",
];

pub struct ColorFieldHost {
    label: String,
    accent: Rc<RefCell<String>>,
    hex_draft: String,
    input_id: String,
    palette_open: bool,
    /// Open kit `ColorPicker` (replaces OS `<input type=color>` dialog).
    pub picker_open: bool,
    has_override: bool,
    swatches: Vec<String>,
}

impl ColorFieldHost {
    pub fn new(accent: Rc<RefCell<String>>) -> Self {
        let initial = accent.borrow().clone();
        let has_override = initial != DEFAULT_COLOR;
        Self {
            label: "Accent color".into(),
            accent,
            hex_draft: initial,
            input_id: "demo-accent".into(),
            palette_open: false,
            picker_open: false,
            has_override,
            swatches: SWATCHES.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    pub const fn swatch_hexes() -> &'static [&'static str; 12] {
        &SWATCHES
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            return;
        }
        let n = seed_to_tick(seed) as usize;
        let idx = n % SWATCHES.len();
        self.apply_color(SWATCHES[idx]);
    }

    pub fn apply_color_pub(&mut self, raw: &str) {
        self.apply_color(raw);
    }

    #[must_use]
    pub const fn palette_is_open(&self) -> bool {
        self.palette_open
    }

    pub const fn dismiss_overlays(&mut self) {
        self.palette_open = false;
        self.picker_open = false;
    }

    fn apply_color(&mut self, raw: &str) {
        let normalized = normalize_hex(raw);
        self.has_override = normalized != DEFAULT_COLOR;
        self.accent.borrow_mut().clone_from(&normalized);
        self.hex_draft = normalized;
    }
}

impl Host for ColorFieldHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "label" => Some(Value::Str(self.label.clone())),
            "value" => Some(Value::Str(self.accent.borrow().clone())),
            "hexDraft" => Some(Value::Str(self.hex_draft.clone())),
            "inputId" => Some(Value::Str(self.input_id.clone())),
            "paletteOpen" => Some(Value::Bool(self.palette_open)),
            "hasOverride" => Some(Value::Bool(self.has_override)),
            "swatches" => Some(Value::List(
                self.swatches.iter().cloned().map(Value::Str).collect(),
            )),
            _ => None,
        }
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Result<Value, HostError> {
        match name {
            "isSwatchSelected" => {
                let hit = args
                    .first()
                    .and_then(Value::as_str)
                    .is_some_and(|swatch| swatch == *self.accent.borrow());
                Ok(Value::Bool(hit))
            }
            "togglePalette" => {
                self.palette_open = !self.palette_open;
                // One overlay at a time: swatch strip vs kit ColorPicker.
                if self.palette_open {
                    self.picker_open = false;
                }
                Ok(Value::Unit)
            }
            "openColorPicker" => {
                self.picker_open = true;
                self.palette_open = false;
                Ok(Value::Unit)
            }
            "onReset" => {
                self.apply_color(DEFAULT_COLOR);
                Ok(Value::Unit)
            }
            "onSwatch" => {
                if let Some(swatch) = args.first().and_then(Value::as_str) {
                    self.apply_color(swatch);
                }
                Ok(Value::Unit)
            }
            "onColorInput" | "onHexInput" => {
                if let Some(EventPayload::Input { value }) = args.first().and_then(|v| v.as_event())
                {
                    self.apply_color(value);
                }
                Ok(Value::Unit)
            }
            _ => Ok(Value::Unit),
        }
    }
}

fn normalize_hex(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_COLOR.to_owned();
    }
    let with_hash = if trimmed.starts_with('#') {
        trimmed.to_owned()
    } else {
        format!("#{trimmed}")
    };
    if with_hash.len() == 7 {
        with_hash
    } else {
        DEFAULT_COLOR.to_owned()
    }
}
