use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/seed_bar_view.rs"));

pub struct SeedBarHost {
    pub seed: String,
    applied: Rc<RefCell<String>>,
    random_seq: u32,
}

impl SeedBarHost {
    pub fn new(applied: Rc<RefCell<String>>) -> Self {
        Self {
            seed: String::from("demo-seed"),
            applied,
            random_seq: 0,
        }
    }

    fn generate_disabled(&self) -> bool {
        let draft = self.seed.trim();
        draft.is_empty() || draft == *self.applied.borrow()
    }
}

impl Host for SeedBarHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "seed" => Some(Value::Str(self.seed.clone())),
            "generateDisabled" => Some(Value::Bool(self.generate_disabled())),
            "randomDisabled" => Some(Value::Bool(false)),
            _ => None,
        }
    }

    fn set(&mut self, name: &str, value: Value) -> Result<(), HostError> {
        if name == "seed"
            && let Some(s) = value.as_str()
        {
            s.clone_into(&mut self.seed);
        }
        Ok(())
    }

    fn call(&mut self, name: &str, _args: &[Value]) -> Result<Value, HostError> {
        match name {
            "onGenerate" => {
                let current = self.seed.trim().to_owned();
                if !current.is_empty() {
                    *self.applied.borrow_mut() = current;
                }
            }
            "onRandom" => {
                self.random_seq = self.random_seq.wrapping_add(1);
                if self.random_seq == 0 {
                    self.random_seq = 1;
                }
                let next = random_seed_hex(self.random_seq);
                self.seed.clone_from(&next);
                *self.applied.borrow_mut() = next;
            }
            _ => {}
        }
        Ok(Value::Unit)
    }
}

fn random_seed_hex(seq: u32) -> String {
    let mut out = String::with_capacity(16);
    let mut state = seq.wrapping_add(0xA5A5_1234);
    for _ in 0..8 {
        state = state.wrapping_mul(0x9E37_79B9).wrapping_add(0x517C_C911);
        let b = (state >> 24) as u8;
        let _ = write!(out, "{b:02x}");
    }
    out
}
