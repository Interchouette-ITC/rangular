use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/item_list_view.rs"));

#[derive(Clone, Debug)]
pub struct ItemListHost {
    pub title: String,
    pub items: Vec<String>,
}

impl Default for ItemListHost {
    fn default() -> Self {
        Self {
            title: "Items".into(),
            items: vec!["alpha".into(), "beta".into(), "gamma".into()],
        }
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

    fn call(&mut self, name: &str, _args: &[Value]) -> Result<Value, HostError> {
        Err(HostError::UnknownMember(name.into()))
    }
}

