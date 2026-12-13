use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

use crate::demo_seed::seed_to_tick;

include!(concat!(env!("OUT_DIR"), "/rangular/pipes_view.rs"));

const LABELS: [&str; 4] = ["Hello", "rangular", "Ferris", "pipes"];

pub struct PipesHost {
    pub label: String,
    pub amount: f64,
}

impl PipesHost {
    pub fn new() -> Self {
        Self {
            label: String::from(LABELS[0]),
            amount: 42.5,
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            return;
        }
        let n = seed_to_tick(seed);
        LABELS[(n as usize) % LABELS.len()].clone_into(&mut self.label);
        self.amount = 10.0 + f64::from(n % 90);
    }
}

impl Default for PipesHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for PipesHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "label" => Some(Value::Str(self.label.clone())),
            "amount" => Some(Value::Num(self.amount)),
            _ => None,
        }
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}
