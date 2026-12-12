use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/counter_view.rs"));

#[derive(Clone, Debug, Default)]
pub struct CounterHost {
    pub visible: bool,
    pub label: String,
}

impl CounterHost {
    #[must_use]
    pub fn new() -> Self {
        Self {
            visible: true,
            label: "GPUI + rangular".into(),
        }
    }
}

impl Host for CounterHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "visible" => Some(Value::Bool(self.visible)),
            "label" => Some(Value::Str(self.label.clone())),
            _ => None,
        }
    }

    fn call(&mut self, name: &str, _args: &[Value]) -> Result<Value, HostError> {
        match name {
            "onClick" => {
                self.visible = !self.visible;
                Ok(Value::Unit)
            }
            _ => Err(HostError::UnknownMember(name.into())),
        }
    }
}

