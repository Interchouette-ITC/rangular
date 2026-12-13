use std::rc::Rc;

use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

use super::io_parent::IoShared;

include!(concat!(env!("OUT_DIR"), "/rangular/io_child_view.rs"));

pub struct IoChildHost {
    shared: Rc<std::cell::RefCell<IoShared>>,
}

impl IoChildHost {
    pub const fn new(shared: Rc<std::cell::RefCell<IoShared>>) -> Self {
        Self { shared }
    }
}

impl Host for IoChildHost {
    fn get(&self, name: &str) -> Option<Value> {
        let shared = self.shared.borrow();
        match name {
            "label" => Some(Value::Str(shared.label.clone())),
            "muted" => Some(Value::Bool(shared.muted)),
            _ => None,
        }
    }

    fn call(&mut self, name: &str, _: &[Value]) -> Result<Value, HostError> {
        if name == "muteToggle" {
            let mut shared = self.shared.borrow_mut();
            shared.muted = !shared.muted;
            shared.pending_mute_pulse = true;
        }
        Ok(Value::Unit)
    }
}
