use gpui::prelude::*;
use rangular::host::{EventPayload, Host, HostError, Value};

use crate::assets::LOGO_PATH;

include!(concat!(env!("OUT_DIR"), "/rangular/event_payload_view.rs"));

// Filesystem paths: GPUI `img` does not serve Trunk `/…` URLs.
const LOGO_SRC: &str = LOGO_PATH;
const BROKEN_SRC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../docs/assets/missing-rangular.png"
);

pub struct EventPayloadHost {
    pub draft: String,
    pub icon_src: String,
    pub img_broken: bool,
    pub payload_label: String,
}

impl Default for EventPayloadHost {
    fn default() -> Self {
        Self {
            draft: String::new(),
            icon_src: String::from(LOGO_SRC),
            img_broken: false,
            payload_label: String::from("-"),
        }
    }
}

impl EventPayloadHost {
    fn show_payload(&mut self, payload: &EventPayload) {
        self.payload_label = payload.demo_label();
        if let EventPayload::Input { value } = payload {
            self.draft.clone_from(value);
        }
    }
}

impl Host for EventPayloadHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "draft" => Some(Value::Str(self.draft.clone())),
            "iconSrc" => Some(Value::Str(self.icon_src.clone())),
            "imgActionLabel" => Some(Value::Str(if self.img_broken {
                "fix".into()
            } else {
                "break".into()
            })),
            "payloadLabel" => Some(Value::Str(self.payload_label.clone())),
            _ => None,
        }
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Result<Value, HostError> {
        match name {
            "onInput" | "onClick" | "onError" | "onLoad" => {
                if let Some(payload) = args.first().and_then(Value::as_event) {
                    if matches!(payload, EventPayload::Error) {
                        self.img_broken = true;
                    }
                    if matches!(payload, EventPayload::Load) {
                        self.img_broken = false;
                    }
                    self.show_payload(payload);
                }
            }
            "onToggleImg" => {
                if self.img_broken {
                    self.icon_src = String::from(LOGO_SRC);
                } else {
                    self.icon_src = String::from(BROKEN_SRC);
                }
            }
            _ => {}
        }
        Ok(Value::Unit)
    }
}
