use gpui::prelude::*;
use rangular::host::{Host, HostError, Regex, Value, first_error, min_length, pattern, required};

use crate::demo_seed::seed_to_tick;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/field_validators_view.rs"
));

pub struct FieldValidatorsHost {
    pub name: String,
    pub name_dirty: bool,
    pub code: String,
    pub code_dirty: bool,
    code_re: Regex,
}

impl FieldValidatorsHost {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            name_dirty: false,
            code: String::new(),
            code_dirty: false,
            code_re: Regex::new(r"^\d{4}$").expect("four-digit code regex"),
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        self.name_dirty = false;
        self.code_dirty = false;
        if seed.is_empty() {
            self.name.clear();
            self.code.clear();
            return;
        }
        let n = seed_to_tick(seed);
        if n.is_multiple_of(3) {
            self.name.clear();
            self.code.clear();
        } else {
            self.name = format!("User {seed}");
            self.code = format!("{:04}", n % 10_000);
        }
    }

    fn name_error(&self) -> Option<&'static str> {
        first_error(&[required(&self.name), min_length(&self.name, 3)])
    }

    fn code_error(&self) -> Option<&'static str> {
        first_error(&[required(&self.code), pattern(&self.code, &self.code_re)])
    }
}

impl Default for FieldValidatorsHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for FieldValidatorsHost {
    fn get(&self, key: &str) -> Option<Value> {
        match key {
            "name" => Some(Value::Str(self.name.clone())),
            "nameDirty" => Some(Value::Bool(self.name_dirty)),
            "nameInvalid" => Some(Value::Bool(self.name_error().is_some())),
            "nameError" => Some(Value::Str(self.name_error().unwrap_or("").to_owned())),
            "code" => Some(Value::Str(self.code.clone())),
            "codeDirty" => Some(Value::Bool(self.code_dirty)),
            "codeInvalid" => Some(Value::Bool(self.code_error().is_some())),
            "codeError" => Some(Value::Str(self.code_error().unwrap_or("").to_owned())),
            _ => None,
        }
    }

    fn set(&mut self, key: &str, value: Value) -> Result<(), HostError> {
        match key {
            "name" => {
                self.name_dirty = true;
                if let Some(s) = value.as_str() {
                    s.clone_into(&mut self.name);
                }
            }
            "code" => {
                self.code_dirty = true;
                if let Some(s) = value.as_str() {
                    s.clone_into(&mut self.code);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}
