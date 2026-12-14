use gpui::prelude::*;
use rangular::aot::GpuiHost;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/named_slots_view.rs"));

pub struct EmptyHost;

impl Host for EmptyHost {
    fn get(&self, _: &str) -> Option<Value> {
        None
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}

pub struct NamedSlotsState {
    pub header: String,
    pub body: String,
}

impl NamedSlotsState {
    pub fn new() -> Self {
        Self {
            header: String::from("Named header slot"),
            body: String::from("Default slot body"),
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            self.header = String::from("Named header slot");
            self.body = String::from("Default slot body");
        } else {
            self.header = format!("Named header ({seed})");
            self.body = format!("Default body ({seed})");
        }
    }
}

impl Default for NamedSlotsState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn named_slots_panel(host: &GpuiHost<EmptyHost>, state: &NamedSlotsState) -> impl IntoElement {
    let header_text = state.header.clone();
    let body_text = state.body.clone();
    // Match leptos projections: `<h1 class="header">` / `<p>` (styles land on
    // `.named-slots__header` / `.named-slots__body` via GPUI SCSS flatten).
    named_slots_view(
        host,
        move |_item, _index, _track| {
            gpui::div().child(header_text.clone()).into_any_element()
        },
        move |_item, _index, _track| gpui::div().child(body_text.clone()).into_any_element(),
    )
}
