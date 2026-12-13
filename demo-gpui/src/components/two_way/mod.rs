use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/two_way_view.rs"));

pub struct TwoWayHost {
    pub seed: String,
    pub on: bool,
}

impl TwoWayHost {
    pub fn new() -> Self {
        Self {
            seed: String::from("abc"),
            on: false,
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            return;
        }
        seed.clone_into(&mut self.seed);
    }
}

impl Default for TwoWayHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for TwoWayHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "seed" => Some(Value::Str(self.seed.clone())),
            "on" => Some(Value::Bool(self.on)),
            _ => None,
        }
    }

    fn set(&mut self, name: &str, value: Value) -> Result<(), HostError> {
        match name {
            "seed" => {
                if let Some(s) = value.as_str() {
                    s.clone_into(&mut self.seed);
                }
            }
            "on" => {
                if let Some(b) = value.as_bool() {
                    self.on = b;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn call(&mut self, name: &str, _: &[Value]) -> Result<Value, HostError> {
        if name == "pushFromHost" {
            self.seed = String::from("host-push");
            self.on = true;
        }
        Ok(Value::Unit)
    }
}
