use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

use crate::demo_seed::seed_to_tick;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/template_outlet_view.rs"
));

const LABELS: [&str; 4] = ["Card", "Panel", "Tile", "Stamp"];

pub struct TemplateOutletHost {
    pub label: String,
}

impl TemplateOutletHost {
    pub fn new() -> Self {
        Self {
            label: String::from(LABELS[0]),
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            return;
        }
        let n = seed_to_tick(seed);
        LABELS[(n as usize) % LABELS.len()].clone_into(&mut self.label);
    }
}

impl Default for TemplateOutletHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for TemplateOutletHost {
    fn get(&self, name: &str) -> Option<Value> {
        (name == "label").then(|| Value::Str(self.label.clone()))
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}
