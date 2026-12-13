use gpui::prelude::*;
use rangular::host::{Host, HostError, Value};

include!(concat!(env!("OUT_DIR"), "/rangular/asset_icon_view.rs"));

const CRAB: &str = "\u{1F980}\u{FE0E}";

pub struct AssetIconHost {
    pub src: String,
    pub letter: String,
    pub letter_fallback: bool,
    pub size: String,
    fallback_letter: &'static str,
}

impl Default for AssetIconHost {
    fn default() -> Self {
        Self {
            src: String::new(),
            letter: String::from(CRAB),
            letter_fallback: true,
            size: String::from("md"),
            fallback_letter: CRAB,
        }
    }
}

impl Host for AssetIconHost {
    fn get(&self, name: &str) -> Option<Value> {
        match name {
            "src" => Some(Value::Str(self.src.clone())),
            "letter" => Some(Value::Str(self.letter.clone())),
            "letterFallback" => Some(Value::Bool(self.letter_fallback)),
            "size" => Some(Value::Str(self.size.clone())),
            _ => None,
        }
    }

    fn call(&mut self, name: &str, _: &[Value]) -> Result<Value, HostError> {
        if name == "onError" {
            self.src.clear();
            self.letter = String::from(self.fallback_letter);
            self.letter_fallback = true;
        }
        Ok(Value::Unit)
    }
}