use gpui::prelude::*;
use rangular::aot::GpuiHost;
use rangular::host::{Host, HostError, Value};

use crate::components::io_child::{IoChildHost, io_child_view};
use crate::demo_seed::seed_to_tick;

include!(concat!(env!("OUT_DIR"), "/rangular/io_parent_view.rs"));

pub struct IoShared {
    pub label: String,
    pub muted: bool,
    pub pending_mute_pulse: bool,
}

pub struct IoParentHost {
    pub heading: String,
}

impl IoParentHost {
    pub fn new() -> Self {
        Self {
            heading: String::from("Parent panel"),
        }
    }

    pub fn apply_seed(&mut self, shared: &mut IoShared, seed: &str) {
        if seed.is_empty() {
            self.heading = String::from("Parent panel");
            shared.label = String::from("Sounds");
            shared.muted = false;
            return;
        }
        let n = seed_to_tick(seed);
        self.heading = format!("Parent (seed {n})");
        shared.label = format!("Channel {n}");
        shared.muted = n.is_multiple_of(2);
    }
}

impl Default for IoParentHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for IoParentHost {
    fn get(&self, name: &str) -> Option<Value> {
        (name == "heading").then(|| Value::Str(self.heading.clone()))
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}

pub fn io_parent_panel(
    parent: &GpuiHost<IoParentHost>,
    child: &GpuiHost<IoChildHost>,
) -> impl IntoElement {
    // `.io-parent-wrap`: flex column, gap 0.75rem (from io_parent.scss).
    gpui::div()
        .flex()
        .flex_col()
        .gap(gpui::px(12.))
        .child(io_parent_view(parent))
        .child(io_child_view(child))
}
