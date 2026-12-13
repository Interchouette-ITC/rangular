use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

use crate::demo_seed::{mix, seed_to_tick};

include!(concat!(env!("OUT_DIR"), "/rangular/chrome_header_view.rs"));

pub struct ChromeHeaderHost {
    pub muted: bool,
    pub enabled_count: u32,
    pub total_count: u32,
}

impl ChromeHeaderHost {
    pub const fn new() -> Self {
        Self {
            muted: false,
            enabled_count: 2,
            total_count: 5,
        }
    }

    pub fn apply_seed(&mut self, seed: &str) {
        if seed.is_empty() {
            return;
        }
        let n = seed_to_tick(seed);
        let total = 3 + (mix(n, 1) % 8);
        let enabled = 1 + (mix(n, 2) % total.max(1));
        self.total_count = total;
        self.enabled_count = enabled;
    }

    fn count_label(&self) -> String {
        format!("{}/{}", self.enabled_count, self.total_count)
    }

    const fn paused_count(&self) -> u32 {
        self.total_count.saturating_sub(self.enabled_count)
    }
}

impl Default for ChromeHeaderHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for ChromeHeaderHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "muted" => Some(Value::Bool(self.muted)),
            "countLabel" => Some(Value::Str(self.count_label())),
            "enabledCount" => Some(Value::Num(f64::from(self.enabled_count))),
            "totalCount" => Some(Value::Num(f64::from(self.total_count))),
            "pausedCount" => Some(Value::Num(f64::from(self.paused_count()))),
            _ => None,
        }
    }

    fn call(&mut self, name: &str, _: &[Value]) -> Result<Value, HostError> {
        if name == "toggleMute" {
            self.muted = !self.muted;
        }
        Ok(Value::Unit)
    }
}
