use gpui::prelude::*;
use rangular::aot::GpuiHost;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/layout_shell_view.rs"));

pub struct LayoutShellHost {
    pub title: String,
}

impl LayoutShellHost {
    pub fn new() -> Self {
        Self {
            title: String::from("Layout shell"),
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            self.title = String::from("Layout shell");
        } else {
            self.title = format!("Layout shell ({seed})");
        }
    }
}

impl Default for LayoutShellHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for LayoutShellHost {
    fn get(&self, name: &str) -> Option<Value> {
        (name == "title").then(|| Value::Str(self.title.clone()))
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}

pub fn layout_shell_panel(
    host: &GpuiHost<LayoutShellHost>,
    body: impl Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static,
) -> impl IntoElement {
    layout_shell_view(host, body)
}
