use gpui::prelude::*;
use rangular::host::{Host, HostError, Value, required};

use crate::demo_seed::seed_to_tick;

include!(concat!(env!("OUT_DIR"), "/rangular/field_required_view.rs"));

pub struct FieldRequiredHost {
    pub name: String,
    pub name_dirty: bool,
}

impl FieldRequiredHost {
    pub const fn new() -> Self {
        Self {
            name: String::new(),
            name_dirty: false,
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        self.name_dirty = false;
        if seed.is_empty() {
            self.name.clear();
            return;
        }
        let n = seed_to_tick(seed);
        if n.is_multiple_of(3) {
            self.name.clear();
        } else {
            self.name = format!("User {seed}");
        }
    }
}

impl Default for FieldRequiredHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for FieldRequiredHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "name" => Some(Value::Str(self.name.clone())),
            "nameDirty" => Some(Value::Bool(self.name_dirty)),
            "nameInvalid" => Some(Value::Bool(required(&self.name).is_some())),
            "nameError" => Some(Value::Str(
                required(&self.name).unwrap_or("").to_owned(),
            )),
            _ => None,
        }
    }

    fn set(&mut self, name: &str, value: Value) -> Result<(), HostError> {
        if name == "name" {
            self.name_dirty = true;
            if let Some(s) = value.as_str() {
                s.clone_into(&mut self.name);
            }
        }
        Ok(())
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}