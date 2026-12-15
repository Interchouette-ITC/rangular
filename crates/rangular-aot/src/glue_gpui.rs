//! GPUI host handle for AOT-generated native views.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use rangular_expr::{Expr, Host, PipeRegistry, Value, eval_with_pipes};
use rangular_host::{EventPayload, LoopScope, for_implicit_value};

/// Parsed CSS length for GPUI style bindings (`[style.width]`, …).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StyleLength {
    /// Absolute pixels.
    Px(f32),
    /// Fraction for `gpui::relative` (`50%` → `0.5`).
    Relative(f32),
}

/// Parse a host style length string.
///
/// Accepts bare numbers and `px` / `%` / `em` / `rem` (em/rem use a 16px root).
/// Returns `None` for empty input or unsupported units (e.g. `35vw`), so callers
/// can avoid treating unknown units as an intentional zero.
#[must_use]
pub fn parse_style_length(raw: &str) -> Option<StyleLength> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_suffix('%') {
        let n: f32 = rest.trim().parse().ok()?;
        return Some(StyleLength::Relative(n / 100.));
    }
    if let Some(rest) = s.strip_suffix("rem") {
        let n: f32 = rest.trim().parse().ok()?;
        return Some(StyleLength::Px(n * 16.));
    }
    if let Some(rest) = s.strip_suffix("em") {
        let n: f32 = rest.trim().parse().ok()?;
        return Some(StyleLength::Px(n * 16.));
    }
    if let Some(rest) = s.strip_suffix("px") {
        let n: f32 = rest.trim().parse().ok()?;
        return Some(StyleLength::Px(n));
    }
    // Bare number: allow `f32` forms (`+12`, `1e2`) but reject unit suffixes (`35vw`).
    if let Ok(n) = s.parse::<f32>() {
        return Some(StyleLength::Px(n));
    }
    None
}

/// Parse a numeric `em` / `rem` count (optional unit suffix) to pixels (16px root).
#[must_use]
pub fn parse_style_em_px(raw: &str) -> f32 {
    let s = raw.trim();
    let s = s
        .strip_suffix("rem")
        .or_else(|| s.strip_suffix("em"))
        .unwrap_or(s)
        .trim();
    s.parse::<f32>().unwrap_or(0.) * 16.
}

/// Parse `#rgb` / `#rrggbb` into a `gpui::rgb` payload (`0x00RRGGBB`). Falls back to gray.
#[must_use]
pub fn hex_to_gpui_rgb(raw: &str) -> u32 {
    let hex = raw.trim().trim_start_matches('#');
    let rgb = match hex.len() {
        3 => {
            let mut out = 0u32;
            for c in hex.chars() {
                let Some(n) = c.to_digit(16) else {
                    return 0x0044_4444;
                };
                out = (out << 8) | (n * 17);
            }
            out
        }
        6 => u32::from_str_radix(hex, 16).unwrap_or(0x0044_4444),
        _ => 0x0044_4444,
    };
    rgb & 0x00ff_ffff
}

/// Host handle for AOT-generated GPUI views.
///
/// Unlike [`crate::HostCell`], this type does not wrap Leptos `Send` helpers.
/// Clone is cheap (`Rc`); event handlers capture clones and call
/// [`Self::bound_entity_id`] so the owning GPUI entity can `notify`.
pub struct GpuiHost<H: Host> {
    host: Rc<RefCell<H>>,
    pipes: Arc<PipeRegistry>,
    event: Rc<RefCell<Value>>,
    /// GPUI entity to `cx.notify` after mutations (set from the view constructor).
    entity_id: Rc<Cell<Option<u64>>>,
    /// Control id that owns a pending replace-all (click / Ctrl+A).
    text_replace_owner: Rc<RefCell<Option<String>>>,
    /// Last `src` seen per img key for simulated `(load)` / `(error)`.
    img_lifecycle_src: Rc<RefCell<HashMap<String, String>>>,
}

impl<H: Host> Clone for GpuiHost<H> {
    fn clone(&self) -> Self {
        Self {
            host: Rc::clone(&self.host),
            pipes: Arc::clone(&self.pipes),
            event: Rc::clone(&self.event),
            entity_id: Rc::clone(&self.entity_id),
            text_replace_owner: Rc::clone(&self.text_replace_owner),
            img_lifecycle_src: Rc::clone(&self.img_lifecycle_src),
        }
    }
}

impl<H: Host> GpuiHost<H> {
    /// Wraps `host` with built-in pipes.
    #[must_use]
    pub fn new(host: H) -> Self {
        Self::with_pipes(host, PipeRegistry::builtins_arc())
    }

    /// Wraps `host` with a custom pipe registry.
    #[must_use]
    pub fn with_pipes(host: H, pipes: Arc<PipeRegistry>) -> Self {
        Self {
            host: Rc::new(RefCell::new(host)),
            pipes,
            event: Rc::new(RefCell::new(Value::Unit)),
            entity_id: Rc::new(Cell::new(None)),
            text_replace_owner: Rc::new(RefCell::new(None)),
            img_lifecycle_src: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    /// Bind the owning GPUI entity so event handlers can request a redraw.
    pub fn bind_entity_id(&self, entity_id: u64) {
        self.entity_id.set(Some(entity_id));
    }

    /// Entity id previously set with [`Self::bind_entity_id`], if any.
    #[must_use]
    pub fn bound_entity_id(&self) -> Option<u64> {
        self.entity_id.get()
    }

    /// Mark one live control so its next key edit replaces the whole value.
    pub fn mark_text_replace(&self, control_id: &str) {
        *self.text_replace_owner.borrow_mut() = Some(control_id.to_owned());
    }

    /// Consume replace-all when `control_id` still owns the pending mark.
    #[must_use]
    pub fn take_text_replace(&self, control_id: &str) -> bool {
        let mut owner = self.text_replace_owner.borrow_mut();
        match owner.as_deref() {
            Some(id) if id == control_id => {
                *owner = None;
                true
            }
            _ => false,
        }
    }

    /// Drop a pending replace-all when `control_id` still owns it (focus lost).
    pub fn clear_text_replace(&self, control_id: &str) {
        let mut owner = self.text_replace_owner.borrow_mut();
        if owner.as_deref() == Some(control_id) {
            *owner = None;
        }
    }

    /// Simulate DOM `(load)` / `(error)` when an `<img [src]>` changes.
    ///
    /// GPUI has no media load callbacks; resolve filesystem / http(s) `src` and
    /// fire the matching handler once per `(key, src)` pair. Classification uses
    /// the trimmed source so it matches the path/URL the renderer should open.
    pub fn emit_img_lifecycle_scoped(
        &self,
        key: &str,
        src: &str,
        load: Option<(&str, &Expr)>,
        error: Option<(&str, &Expr)>,
        loop_scope: LoopScope<'_>,
    ) {
        let src = src.trim();
        {
            let mut last = self.img_lifecycle_src.borrow_mut();
            if last.get(key).map(String::as_str) == Some(src) {
                return;
            }
            last.insert(key.to_owned(), src.to_owned());
        }
        // http(s) cannot be verified without a decode callback; do not fake load/error.
        if src.starts_with("http://") || src.starts_with("https://") {
            return;
        }
        if img_src_resolves(src) {
            if let Some((name, expr)) = load {
                self.emit_native_event_call_scoped(name, expr, "load", String::new(), loop_scope);
            }
        } else if let Some((name, expr)) = error {
            self.emit_native_event_call_scoped(name, expr, "error", String::new(), loop_scope);
        }
    }

    /// Evaluates `expr` and returns whether the value is truthy.
    #[must_use]
    pub fn eval_truthy(&self, expr: &Expr) -> bool {
        self.eval_scoped(expr, LoopScope::NONE).is_truthy()
    }

    /// Like [`Self::eval_truthy`] inside an `@for` item scope.
    #[must_use]
    pub fn eval_truthy_scoped(&self, expr: &Expr, loop_scope: LoopScope<'_>) -> bool {
        self.eval_scoped(expr, loop_scope).is_truthy()
    }

    /// Evaluates `expr` as a boolean (non-bool values use truthiness).
    #[must_use]
    pub fn eval_bool(&self, expr: &Expr) -> bool {
        match self.eval_value(expr) {
            Value::Bool(b) => b,
            v => v.is_truthy(),
        }
    }

    /// Like [`Self::eval_bool`] inside an `@for` item scope.
    #[must_use]
    pub fn eval_bool_scoped(&self, expr: &Expr, loop_scope: LoopScope<'_>) -> bool {
        match self.eval_scoped(expr, loop_scope) {
            Value::Bool(b) => b,
            v => v.is_truthy(),
        }
    }

    /// Evaluates `expr` against the host (and `$event` when set).
    #[must_use]
    pub fn eval_value(&self, expr: &Expr) -> Value {
        if let Expr::Ident(name) = expr
            && name == "$event"
        {
            return self.event.borrow().clone();
        }
        eval_with_pipes(expr, &mut *self.host.borrow_mut(), &self.pipes).unwrap_or(Value::Unit)
    }

    /// Evaluates `expr` with `@for` implicits (`$index`, item name, …).
    ///
    /// Compound expressions (`item + '!'`, `!$first`, ternaries, pipes) keep the
    /// same [`LoopScope`] for every nested identifier.
    #[must_use]
    pub fn eval_scoped(&self, expr: &Expr, loop_scope: LoopScope<'_>) -> Value {
        let mut host = self.host.borrow_mut();
        let mut scoped = ScopedHost {
            host: &mut *host,
            loop_scope,
            event: &self.event,
        };
        eval_with_pipes(expr, &mut scoped, &self.pipes).unwrap_or(Value::Unit)
    }

    /// Evaluates `expr` to a list of strings for `@for`.
    #[must_use]
    pub fn eval_list(&self, expr: &Expr) -> Vec<String> {
        self.eval_list_scoped(expr, LoopScope::NONE)
    }

    /// Like [`Self::eval_list`] inside an enclosing `@for` scope (nested loops).
    #[must_use]
    pub fn eval_list_scoped(&self, expr: &Expr, loop_scope: LoopScope<'_>) -> Vec<String> {
        match self.eval_scoped(expr, loop_scope) {
            Value::List(items) => items
                .into_iter()
                .filter_map(|item| match item {
                    Value::Str(s) => Some(s),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Stringifies the value of `expr` for text / property binding.
    #[must_use]
    pub fn prop_str(&self, expr: &Expr) -> String {
        value_display(&self.eval_value(expr))
    }

    /// Like [`Self::prop_str`] inside an `@for` item scope.
    #[must_use]
    pub fn prop_str_scoped(&self, expr: &Expr, loop_scope: LoopScope<'_>) -> String {
        value_display(&self.eval_scoped(expr, loop_scope))
    }

    /// Invokes `Host::call` with the given name and args.
    pub fn emit_call(&self, name: &str, args: &[Value]) {
        let _ = self.host.borrow_mut().call(name, args);
    }

    /// Invokes a handler expression, evaluating call args in `loop_scope`.
    pub fn emit_call_scoped(&self, name: &str, expr: &Expr, loop_scope: LoopScope<'_>) {
        let args = call_args_scoped(self, expr, loop_scope);
        self.emit_call(name, &args);
    }

    /// Invokes a handler expression at root scope.
    pub fn emit_event_call(&self, name: &str, expr: &Expr) {
        self.emit_call_scoped(name, expr, LoopScope::NONE);
    }

    /// Sets `$event` from a native payload (or banana writeback), then invokes the handler.
    pub fn emit_native_event_call(
        &self,
        name: &str,
        expr: &Expr,
        event_name: &str,
        event_value: String,
    ) {
        self.emit_native_event_call_scoped(name, expr, event_name, event_value, LoopScope::NONE);
    }

    /// Like [`Self::emit_native_event_call`] with an `@for` row scope for handler args.
    pub fn emit_native_event_call_scoped(
        &self,
        name: &str,
        expr: &Expr,
        event_name: &str,
        event_value: String,
        loop_scope: LoopScope<'_>,
    ) {
        if let Some(path) = rangular_parser::banana_set_target(expr) {
            let value = match event_name {
                "input" => Value::Str(event_value),
                "change" => Value::Bool(event_value == "true"),
                _ => Value::from(EventPayload::from_dom(event_name, event_value)),
            };
            let mut host = self.host.borrow_mut();
            let mut scoped = ScopedHost {
                host: &mut *host,
                loop_scope,
                event: &self.event,
            };
            let _ = scoped.set(path, value);
            return;
        }
        let payload = EventPayload::from_dom(event_name, event_value);
        let event = Value::from(payload);
        *self.event.borrow_mut() = event.clone();
        {
            let mut host = self.host.borrow_mut();
            let mut scoped = ScopedHost {
                host: &mut *host,
                loop_scope,
                event: &self.event,
            };
            let _ = scoped.set("$event", event);
        }
        self.emit_call_scoped(name, expr, loop_scope);
    }

    /// Mutably borrows the inner host (controllers that need to notify GPUI).
    pub fn with_host_mut<R>(&self, f: impl FnOnce(&mut H) -> R) -> R {
        f(&mut *self.host.borrow_mut())
    }
}

/// Host adapter that resolves `@for` implicits before delegating to the app host.
struct ScopedHost<'a, H: Host> {
    host: &'a mut H,
    loop_scope: LoopScope<'a>,
    event: &'a RefCell<Value>,
}

impl<H: Host> Host for ScopedHost<'_, H> {
    fn get(&self, name: &str) -> Option<Value> {
        if name == "$event" {
            return Some(self.event.borrow().clone());
        }
        if let Some(item_name) = self.loop_scope.item_name
            && name == item_name
            && let Some(val) = self.loop_scope.item_val
        {
            return Some(Value::Str(val.to_owned()));
        }
        if let (Some(index), Some(count)) = (self.loop_scope.index, self.loop_scope.count)
            && let Some(value) = for_implicit_value(name, index, count)
        {
            return Some(value);
        }
        self.host.get(name)
    }

    fn set(&mut self, name: &str, value: Value) -> Result<(), rangular_host::HostError> {
        self.host.set(name, value)
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Result<Value, rangular_host::HostError> {
        self.host.call(name, args)
    }
}

fn call_args_scoped<H: Host>(
    host: &GpuiHost<H>,
    expr: &Expr,
    loop_scope: LoopScope<'_>,
) -> Vec<Value> {
    match expr {
        Expr::Call { args, .. } => args
            .iter()
            .map(|arg| host.eval_scoped(arg, loop_scope))
            .collect(),
        _ => Vec::new(),
    }
}

fn img_src_resolves(src: &str) -> bool {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return true;
    }
    Path::new(trimmed).is_file()
}

fn value_display(value: &Value) -> String {
    match value {
        Value::Str(s) => s.clone(),
        Value::Num(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::List(items) => items
            .iter()
            .map(value_display)
            .collect::<Vec<_>>()
            .join(","),
        Value::Event(payload) => match payload {
            EventPayload::Click { x, y } => format!("event:click:{x},{y}"),
            EventPayload::Input { value } => format!("event:input:{value}"),
            EventPayload::Error => "event:error".into(),
            EventPayload::Load => "event:load".into(),
            EventPayload::Custom(inner) => format!("event:custom:{}", value_display(inner)),
        },
        Value::Unit => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rangular_expr::{Expr, Literal};
    use rangular_host::{Host, HostError};
    use rangular_parser::banana_write_expr;

    #[test]
    fn parse_style_length_covers_units_and_rejects_vw() {
        assert_eq!(parse_style_length("50%"), Some(StyleLength::Relative(0.5)));
        assert_eq!(parse_style_length("20px"), Some(StyleLength::Px(20.)));
        assert_eq!(parse_style_length("1.5em"), Some(StyleLength::Px(24.)));
        assert_eq!(parse_style_length("2rem"), Some(StyleLength::Px(32.)));
        assert_eq!(parse_style_length("12"), Some(StyleLength::Px(12.)));
        assert_eq!(parse_style_length("0"), Some(StyleLength::Px(0.)));
        assert_eq!(parse_style_length("+12"), Some(StyleLength::Px(12.)));
        assert_eq!(parse_style_length("1e2"), Some(StyleLength::Px(100.)));
        assert_eq!(parse_style_length("35vw"), None);
        assert_eq!(parse_style_length(""), None);
        assert_eq!(parse_style_length("  "), None);
        assert_eq!(parse_style_em_px("1.5"), 24.);
        assert_eq!(parse_style_em_px("2rem"), 32.);
        assert_eq!(parse_style_em_px("1em"), 16.);
    }

    #[derive(Default)]
    struct Probe {
        visible: bool,
        label: String,
        seed: String,
    }

    impl Host for Probe {
        fn get(&self, name: &str) -> Option<Value> {
            match name {
                "visible" => Some(Value::Bool(self.visible)),
                "label" => Some(Value::Str(self.label.clone())),
                "seed" => Some(Value::Str(self.seed.clone())),
                _ => None,
            }
        }

        fn set(&mut self, name: &str, value: Value) -> Result<(), HostError> {
            match name {
                "seed" => {
                    self.seed = match value {
                        Value::Str(s) => s,
                        Value::Bool(b) => b.to_string(),
                        _ => String::new(),
                    };
                    Ok(())
                }
                "$event" => Ok(()),
                _ => Err(HostError::UnknownMember(name.into())),
            }
        }

        fn call(&mut self, name: &str, _args: &[Value]) -> Result<Value, HostError> {
            match name {
                "onClick" | "onLoad" | "onError" => {
                    self.visible = !self.visible;
                    Ok(Value::Unit)
                }
                _ => Err(HostError::UnknownMember(name.into())),
            }
        }
    }

    #[test]
    fn hex_rgb_replace_and_img_lifecycle() {
        assert_eq!(hex_to_gpui_rgb("#abc"), 0x00aa_bbcc);
        assert_eq!(hex_to_gpui_rgb("112233"), 0x0011_2233);
        assert_eq!(hex_to_gpui_rgb("#ggg"), 0x0044_4444);
        assert_eq!(hex_to_gpui_rgb("#zzzzzz"), 0x0044_4444);
        assert_eq!(hex_to_gpui_rgb("not-hex"), 0x0044_4444);
        assert_eq!(hex_to_gpui_rgb("#12"), 0x0044_4444);
        assert!(!img_src_resolves(""));
        assert!(img_src_resolves("https://example.test/x.png"));
        assert!(img_src_resolves("http://example.test/x.png"));
        assert!(!img_src_resolves("/no/such/file.png"));

        let host = GpuiHost::new(Probe::default());
        host.mark_text_replace("field-a");
        assert!(!host.take_text_replace("field-b"));
        assert!(host.take_text_replace("field-a"));
        assert!(!host.take_text_replace("field-a"));
        host.mark_text_replace("field-a");
        host.mark_text_replace("field-b");
        assert!(!host.take_text_replace("field-a"));
        assert!(host.take_text_replace("field-b"));
        host.mark_text_replace("field-a");
        host.clear_text_replace("field-b");
        assert!(host.take_text_replace("field-a"));
        host.mark_text_replace("field-a");
        host.clear_text_replace("field-a");
        assert!(!host.take_text_replace("field-a"));

        let load = Expr::Call {
            callee: Box::new(Expr::Ident("onLoad".into())),
            args: Vec::new(),
        };
        let error = Expr::Call {
            callee: Box::new(Expr::Ident("onError".into())),
            args: Vec::new(),
        };
        // http(s): recorded, but no fake load/error.
        host.emit_img_lifecycle_scoped(
            "k",
            "https://example.test/ok.png",
            Some(("onLoad", &load)),
            Some(("onError", &error)),
            LoopScope::NONE,
        );
        assert!(!host.eval_bool(&Expr::Ident("visible".into())));
        host.emit_img_lifecycle_scoped(
            "k",
            "https://example.test/ok.png",
            Some(("onLoad", &load)),
            None,
            LoopScope::NONE,
        );
        host.emit_img_lifecycle_scoped(
            "k2",
            "/missing.png",
            None,
            Some(("onError", &error)),
            LoopScope::NONE,
        );
        assert!(host.eval_bool(&Expr::Ident("visible".into())));
        host.emit_img_lifecycle_scoped(
            "k3",
            "https://example.test/x.png",
            None,
            None,
            LoopScope::NONE,
        );
        host.emit_img_lifecycle_scoped("k4", "/missing.png", None, None, LoopScope::NONE);
        let tmp = std::env::temp_dir().join("rangular-img-lifecycle-ok.png");
        std::fs::write(&tmp, b"x").expect("temp img");
        let path = tmp.to_str().expect("utf8 path");
        // Resolves with no load handler: records src, does not emit.
        host.emit_img_lifecycle_scoped(
            "k5-none",
            path,
            None,
            Some(("onError", &error)),
            LoopScope::NONE,
        );
        let before = host.eval_bool(&Expr::Ident("visible".into()));
        host.emit_img_lifecycle_scoped("k5", path, Some(("onLoad", &load)), None, LoopScope::NONE);
        assert_ne!(host.eval_bool(&Expr::Ident("visible".into())), before);
        // Whitespace around a real path must classify the same as the trimmed path.
        let padded = format!("  {path}  ");
        let before_pad = host.eval_bool(&Expr::Ident("visible".into()));
        host.emit_img_lifecycle_scoped(
            "k5-pad",
            &padded,
            Some(("onLoad", &load)),
            None,
            LoopScope::NONE,
        );
        assert_ne!(host.eval_bool(&Expr::Ident("visible".into())), before_pad);
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(
            call_args_scoped(&host, &Expr::Ident("not-a-call".into()), LoopScope::NONE).len(),
            0
        );
    }

    #[test]
    fn eval_and_click_toggle_visible() {
        let host = GpuiHost::new(Probe {
            visible: true,
            label: "hi".into(),
            seed: String::new(),
        });
        host.bind_entity_id(42);
        assert_eq!(host.bound_entity_id(), Some(42));
        assert!(host.eval_truthy(&Expr::Ident("visible".into())));
        assert_eq!(host.prop_str(&Expr::Ident("label".into())), "hi");
        host.emit_event_call(
            "onClick",
            &Expr::Call {
                callee: Box::new(Expr::Ident("onClick".into())),
                args: Vec::new(),
            },
        );
        assert!(!host.eval_bool(&Expr::Ident("visible".into())));
    }

    #[test]
    fn scoped_compound_expressions_resolve_loop_idents() {
        let host = GpuiHost::new(Probe::default());
        let scope = LoopScope {
            item_name: Some("item"),
            item_val: Some("ab"),
            index: Some(0),
            count: Some(2),
        };
        let expr = Expr::Binary {
            op: rangular_expr::BinOp::Add,
            left: Box::new(Expr::Ident("item".into())),
            right: Box::new(Expr::Lit(Literal::Str("!".into()))),
        };
        assert_eq!(host.prop_str_scoped(&expr, scope), "ab!");
        assert!(!host.eval_truthy_scoped(
            &Expr::Unary {
                op: rangular_expr::UnOp::Not,
                expr: Box::new(Expr::Ident("$first".into())),
            },
            scope
        ));
    }

    #[test]
    fn eval_list_scoped_uses_loop_idents() {
        #[derive(Default)]
        struct NestedLists;
        impl Host for NestedLists {
            fn get(&self, name: &str) -> Option<Value> {
                match name {
                    "other" => Some(Value::List(vec![Value::Str("z".into())])),
                    _ => None,
                }
            }
            fn call(&mut self, name: &str, _args: &[Value]) -> Result<Value, HostError> {
                Err(HostError::UnknownMember(name.into()))
            }
        }
        let host = GpuiHost::new(NestedLists);
        let scope = LoopScope {
            item_name: Some("item"),
            item_val: Some("ab"),
            index: Some(0),
            count: Some(1),
        };
        // `$first` is truthy → ternary / binary paths still resolve via scoped eval.
        let via_first = Expr::Ident("other".into());
        assert_eq!(
            host.eval_list_scoped(&via_first, scope),
            vec!["z".to_owned()]
        );
        assert_eq!(host.eval_list(&via_first), vec!["z".to_owned()]);
        // Unknown host members: get → None, call → UnknownMember.
        assert_eq!(
            host.eval_list_scoped(&Expr::Ident("missing".into()), scope),
            Vec::<String>::new()
        );
        host.emit_call("nope", &[]);
    }

    #[test]
    fn scoped_host_event_and_set() {
        let host = GpuiHost::new(Probe::default());
        host.emit_native_event_call(
            "onClick",
            &Expr::Call {
                callee: Box::new(Expr::Ident("onClick".into())),
                args: Vec::new(),
            },
            "click",
            String::new(),
        );
        assert_eq!(
            host.eval_scoped(&Expr::Ident("$event".into()), LoopScope::NONE),
            host.eval_value(&Expr::Ident("$event".into()))
        );
        assert!(
            host.prop_str(&Expr::Ident("$event".into()))
                .starts_with("event:click:")
        );
        assert!(
            host.with_host_mut(|h| h.set("seed", Value::Str("via-set".into())))
                .is_ok()
        );
        // Drive ScopedHost::set through a banana write in scoped emit.
        let write = banana_write_expr(&Expr::Ident("seed".into()));
        host.emit_native_event_call_scoped(
            "$bananaSet",
            &write,
            "input",
            "scoped".into(),
            LoopScope::NONE,
        );
        assert_eq!(host.prop_str(&Expr::Ident("seed".into())), "scoped");
    }

    #[test]
    fn banana_input_writes_seed() {
        let host = GpuiHost::new(Probe::default());
        let write = banana_write_expr(&Expr::Ident("seed".into()));
        host.emit_native_event_call("$bananaSet", &write, "input", "xyz".into());
        assert_eq!(host.prop_str(&Expr::Ident("seed".into())), "xyz");
    }

    #[test]
    fn clone_shares_host_and_eval_helpers() {
        let host = GpuiHost::new(Probe {
            visible: true,
            label: "hi".into(),
            seed: String::new(),
        });
        let cloned = host.clone();
        assert!(host.eval_truthy(&Expr::Ident("visible".into())));
        assert!(cloned.eval_truthy_scoped(&Expr::Ident("visible".into()), LoopScope::NONE));
        assert!(cloned.eval_bool(&Expr::Lit(Literal::Num(1.0))));
        assert!(cloned.eval_bool_scoped(&Expr::Lit(Literal::Num(2.0)), LoopScope::NONE));
        assert_eq!(
            cloned.eval_list(&Expr::Ident("label".into())),
            Vec::<String>::new()
        );
        assert_eq!(
            cloned.eval_value(&Expr::Ident("unknown".into())),
            Value::Unit
        );

        let upper = Expr::Pipe {
            expr: Box::new(Expr::Ident("label".into())),
            name: "uppercase".into(),
            args: Vec::new(),
        };
        assert_eq!(cloned.prop_str_scoped(&upper, LoopScope::NONE), "HI");
        let numbered = Expr::Pipe {
            expr: Box::new(Expr::Lit(Literal::Num(3.25))),
            name: "number".into(),
            args: vec![Expr::Lit(Literal::Num(2.0))],
        };
        assert_eq!(cloned.prop_str_scoped(&numbered, LoopScope::NONE), "3.25");
        assert_eq!(
            cloned.eval_scoped(
                &Expr::Pipe {
                    expr: Box::new(Expr::Ident("label".into())),
                    name: "nope".into(),
                    args: Vec::new(),
                },
                LoopScope::NONE
            ),
            Value::Unit
        );

        let call = Expr::Call {
            callee: Box::new(Expr::Ident("onClick".into())),
            args: vec![Expr::Ident("label".into())],
        };
        assert_eq!(cloned.eval_scoped(&call, LoopScope::NONE), Value::Unit);
        assert!(!cloned.eval_bool(&Expr::Ident("visible".into())));
        assert_eq!(
            cloned.eval_scoped(
                &Expr::Call {
                    callee: Box::new(Expr::Ident("missing".into())),
                    args: Vec::new(),
                },
                LoopScope::NONE
            ),
            Value::Unit
        );

        cloned.with_host_mut(|h| h.label = "bye".into());
        assert_eq!(host.prop_str(&Expr::Ident("label".into())), "bye");
        assert!(
            cloned
                .with_host_mut(|h| h.set("nope", Value::Unit))
                .is_err()
        );
        assert!(cloned.with_host_mut(|h| h.call("missing", &[])).is_err());
        let _ = cloned.with_host_mut(|h| h.set("seed", Value::Num(9.0)));
        assert_eq!(cloned.prop_str(&Expr::Ident("seed".into())), "");
    }

    #[test]
    fn value_display_covers_variants() {
        assert_eq!(value_display(&Value::Num(3.5)), "3.5");
        assert_eq!(value_display(&Value::Bool(true)), "true");
        assert_eq!(
            value_display(&Value::List(vec![Value::Str("a".into()), Value::Num(1.0)])),
            "a,1"
        );
        assert_eq!(
            value_display(&Value::Event(EventPayload::Click { x: 1, y: 2 })),
            "event:click:1,2"
        );
        assert_eq!(
            value_display(&Value::Event(EventPayload::Input { value: "z".into() })),
            "event:input:z"
        );
        assert_eq!(
            value_display(&Value::Event(EventPayload::Error)),
            "event:error"
        );
        assert_eq!(
            value_display(&Value::Event(EventPayload::Load)),
            "event:load"
        );
        assert_eq!(
            value_display(&Value::Event(EventPayload::Custom(Box::new(Value::Str(
                "c".into()
            ))))),
            "event:custom:c"
        );
        assert_eq!(value_display(&Value::Unit), "");
    }

    #[test]
    fn native_events_and_call_args() {
        let host = GpuiHost::new(Probe {
            visible: true,
            label: "hi".into(),
            seed: String::new(),
        });
        let write = banana_write_expr(&Expr::Ident("seed".into()));
        host.emit_native_event_call("$bananaSet", &write, "change", "true".into());
        assert_eq!(host.prop_str(&Expr::Ident("seed".into())), "true");
        host.emit_native_event_call("$bananaSet", &write, "focus", "x".into());
        assert_eq!(host.prop_str(&Expr::Ident("seed".into())), "");

        host.emit_native_event_call(
            "onClick",
            &Expr::Call {
                callee: Box::new(Expr::Ident("onClick".into())),
                args: Vec::new(),
            },
            "click",
            String::new(),
        );
        assert_eq!(
            host.prop_str(&Expr::Ident("$event".into())),
            "event:click:0,0"
        );

        host.emit_event_call("onClick", &Expr::Ident("onClick".into()));
        assert_eq!(
            call_args_scoped(&host, &Expr::Ident("x".into()), LoopScope::NONE),
            Vec::<Value>::new()
        );
        let with_args = Expr::Call {
            callee: Box::new(Expr::Ident("onClick".into())),
            args: vec![Expr::Ident("label".into()), Expr::Lit(Literal::Num(1.0))],
        };
        assert_eq!(
            call_args_scoped(&host, &with_args, LoopScope::NONE).len(),
            2
        );
        host.emit_call_scoped("onClick", &with_args, LoopScope::NONE);
    }

    #[test]
    fn eval_list_and_scoped_item() {
        #[derive(Default)]
        struct ListProbe {
            items: Vec<String>,
        }
        impl Host for ListProbe {
            fn get(&self, name: &str) -> Option<Value> {
                match name {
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
        let host = GpuiHost::new(ListProbe {
            items: vec!["a".into(), "b".into()],
        });
        assert_eq!(
            host.eval_list(&Expr::Ident("items".into())),
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert_eq!(host.eval_value(&Expr::Ident("missing".into())), Value::Unit);
        assert!(host.with_host_mut(|h| h.call("nope", &[])).is_err());
        let scoped = host.prop_str_scoped(
            &Expr::Ident("item".into()),
            LoopScope {
                item_name: Some("item"),
                item_val: Some("a"),
                index: Some(0),
                count: Some(2),
            },
        );
        assert_eq!(scoped, "a");
        assert!(host.eval_bool_scoped(
            &Expr::Ident("$first".into()),
            LoopScope {
                item_name: Some("item"),
                item_val: Some("a"),
                index: Some(0),
                count: Some(2),
            },
        ));
    }

    #[test]
    fn eval_list_filters_non_strings() {
        #[derive(Default)]
        struct MixedList;
        impl Host for MixedList {
            fn get(&self, name: &str) -> Option<Value> {
                match name {
                    "items" => Some(Value::List(vec![Value::Num(1.0), Value::Str("s".into())])),
                    _ => None,
                }
            }
            fn call(&mut self, name: &str, _args: &[Value]) -> Result<Value, HostError> {
                Err(HostError::UnknownMember(name.into()))
            }
        }
        let mixed = GpuiHost::new(MixedList);
        assert_eq!(
            mixed.eval_list(&Expr::Ident("items".into())),
            vec!["s".to_owned()]
        );
        assert_eq!(
            mixed.eval_value(&Expr::Ident("missing".into())),
            Value::Unit
        );
        assert!(mixed.with_host_mut(|h| h.call("nope", &[])).is_err());
    }
}
