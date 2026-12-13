use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

use crate::demo_seed::seed_to_tick;

include!(concat!(env!("OUT_DIR"), "/rangular/item_list_view.rs"));

const DEMO_ITEMS: [&str; 3] = [
    "Host exposes Vec<String>",
    "@for + $index / track item",
    "List rotates on Random",
];

pub struct ItemListHost {
    pub title: String,
    pub items: Vec<String>,
}

impl Default for ItemListHost {
    fn default() -> Self {
        Self {
            title: String::from("item-list (@for)"),
            items: DEMO_ITEMS.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

impl ItemListHost {
    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            return;
        }
        let n = seed_to_tick(seed);
        let offset = (n as usize) % DEMO_ITEMS.len();
        let rotated: Vec<String> = DEMO_ITEMS
            .iter()
            .cycle()
            .skip(offset)
            .take(DEMO_ITEMS.len())
            .copied()
            .map(str::to_string)
            .collect();
        self.items = rotated;
        self.title = format!("item-list (@for, {seed})");
    }
}

impl Host for ItemListHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "title" => Some(Value::Str(self.title.clone())),
            "items" => Some(Value::List(
                self.items.iter().cloned().map(Value::Str).collect(),
            )),
            _ => None,
        }
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}
