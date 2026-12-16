//! GPUI host handle for AOT-generated native views.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use std::any::Any;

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

fn finite_style_f32(n: f32) -> Option<f32> {
    n.is_finite().then_some(n)
}

fn parse_relative_length(rest: &str) -> Option<StyleLength> {
    let n = finite_style_f32(rest.trim().parse().ok()?)?;
    Some(StyleLength::Relative(n / 100.))
}

fn parse_px_scaled(rest: &str, scale: f32) -> Option<StyleLength> {
    let n = finite_style_f32(rest.trim().parse().ok()?)?;
    let px = finite_style_f32(n * scale)?;
    Some(StyleLength::Px(px))
}

/// Parse a host style length string.
///
/// Accepts bare numbers and `px` / `%` / `vw` / `vh` / `em` / `rem` (em/rem use a
/// 16px root; `%` / `vw` / `vh` become [`StyleLength::Relative`]). Returns `None`
/// for empty input, non-finite numbers, or unsupported units.
#[must_use]
pub fn parse_style_length(raw: &str) -> Option<StyleLength> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s
        .strip_suffix('%')
        .or_else(|| s.strip_suffix("vw"))
        .or_else(|| s.strip_suffix("vh"))
    {
        return parse_relative_length(rest);
    }
    if let Some(rest) = s.strip_suffix("rem") {
        return parse_px_scaled(rest, 16.);
    }
    if let Some(rest) = s.strip_suffix("em") {
        return parse_px_scaled(rest, 16.);
    }
    if let Some(rest) = s.strip_suffix("px") {
        return parse_px_scaled(rest, 1.);
    }
    // Bare number: allow `f32` forms (`+12`, `1e2`) but reject unknown unit suffixes.
    parse_px_scaled(s, 1.)
}

/// Parse a numeric `em` / `rem` count (optional unit suffix) to pixels (16px root).
///
/// Non-finite input yields `0`.
#[must_use]
pub fn parse_style_em_px(raw: &str) -> f32 {
    let trimmed = raw.trim();
    let number = trimmed
        .strip_suffix("rem")
        .or_else(|| trimmed.strip_suffix("em"))
        .unwrap_or(trimmed);
    let number = number.trim();
    finite_style_f32(number.parse().unwrap_or(0.))
        .and_then(|n| finite_style_f32(n * 16.))
        .unwrap_or(0.)
}

/// Parse a CSS color into a `gpui::rgb` payload (`0x00RRGGBB`).
///
/// Accepts `#rgb` / `#rgba` / `#rrggbb` / `#rrggbbaa` (with or without `#`; alpha
/// digits are ignored), and CSS Level 3 named colors (case-insensitive).
/// Returns `None` for empty, `transparent`, or unrecognized input (no gray stand-in).
#[must_use]
pub fn parse_style_color(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Some(rgb) = parse_hex_rgb_digits(s) {
        return Some(rgb);
    }
    css_named_color(s)
}

/// Parse a CSS color into a `gpui::rgba` payload (`0xRRGGBBAA`), keeping alpha.
///
/// Accepts every form of [`parse_style_color`] plus the alpha digits of
/// `#rgba` / `#rrggbbaa`, and `rgb()` / `rgba()` / `hsl()` / `hsla()` with
/// comma or space separators and an optional `/ alpha` (number or percent).
/// Returns `None` for empty, `transparent`, or unrecognized input.
#[must_use]
pub fn parse_style_color_rgba(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Some(rgba) = parse_hex_rgba_digits(s) {
        return Some(rgba);
    }
    if let Some(rgba) = parse_color_function(s) {
        return Some(rgba);
    }
    css_named_color(s).map(|rgb| (rgb << 8) | 0xff)
}

fn parse_hex_rgba_digits(raw: &str) -> Option<u32> {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => Some((expand_short_hex(hex, 3) << 8) | 0xff),
        4 => Some(expand_short_hex(hex, 4)),
        6 => Some((u32::from_str_radix(hex, 16).ok()? << 8) | 0xff),
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

fn parse_color_function(raw: &str) -> Option<u32> {
    let lower = raw.to_ascii_lowercase();
    let open = lower.find('(')?;
    let name = lower[..open].trim();
    let body = lower[open + 1..].strip_suffix(')')?;
    let (channels, alpha) = match body.split_once('/') {
        Some((channels, alpha)) => (channels, Some(alpha.trim())),
        None => (body, None),
    };
    let mut parts: Vec<&str> = channels
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    let alpha = match (alpha, parts.len()) {
        (Some(alpha), 3) => alpha,
        (None, 4) => parts.pop()?,
        (None, 3) => "1",
        _ => return None,
    };
    let alpha = parse_alpha_channel(alpha)?;
    let [r, g, b] = match name {
        "rgb" | "rgba" => [
            parse_rgb_channel(parts[0])?,
            parse_rgb_channel(parts[1])?,
            parse_rgb_channel(parts[2])?,
        ],
        "hsl" | "hsla" => hsl_to_rgb(
            parts[0]
                .strip_suffix("deg")
                .unwrap_or(parts[0])
                .parse()
                .ok()?,
            parse_percent_fraction(parts[1])?,
            parse_percent_fraction(parts[2])?,
        )?,
        _ => return None,
    };
    Some((r << 24) | (g << 16) | (b << 8) | alpha)
}

fn unit_byte(fraction: f32) -> Option<u32> {
    if !fraction.is_finite() {
        return None;
    }
    // Clamped to 0..=255 before the cast.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((fraction.clamp(0., 1.) * 255.).round() as u32)
}

fn parse_rgb_channel(raw: &str) -> Option<u32> {
    match raw.strip_suffix('%') {
        Some(pct) => unit_byte(pct.parse::<f32>().ok()? / 100.),
        None => unit_byte(raw.parse::<f32>().ok()? / 255.),
    }
}

fn parse_alpha_channel(raw: &str) -> Option<u32> {
    match raw.strip_suffix('%') {
        Some(pct) => unit_byte(pct.parse::<f32>().ok()? / 100.),
        None => unit_byte(raw.parse().ok()?),
    }
}

/// `50%` and bare `0.5` both mean one half (bare form matches `gpui::hsla`).
fn parse_percent_fraction(raw: &str) -> Option<f32> {
    let value = match raw.strip_suffix('%') {
        Some(pct) => pct.parse::<f32>().ok()? / 100.,
        None => raw.parse().ok()?,
    };
    value.is_finite().then_some(value.clamp(0., 1.))
}

fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> Option<[u32; 3]> {
    if !hue.is_finite() {
        return None;
    }
    let chroma = (1. - 2.0f32.mul_add(lightness, -1.).abs()) * saturation;
    let sector = hue.rem_euclid(360.) / 60.;
    let second = chroma * (1. - (sector % 2. - 1.).abs());
    let (r, g, b) = match sector {
        s if s < 1. => (chroma, second, 0.),
        s if s < 2. => (second, chroma, 0.),
        s if s < 3. => (0., chroma, second),
        s if s < 4. => (0., second, chroma),
        s if s < 5. => (second, 0., chroma),
        _ => (chroma, 0., second),
    };
    let base = lightness - chroma / 2.;
    Some([
        unit_byte(r + base)?,
        unit_byte(g + base)?,
        unit_byte(b + base)?,
    ])
}

/// Parse hex / named CSS colors; unrecognized input yields `0` (not gray).
#[must_use]
pub fn hex_to_gpui_rgb(raw: &str) -> u32 {
    parse_style_color(raw).unwrap_or(0)
}

fn hex_nibble_byte(c: char) -> u32 {
    // Caller already verified ASCII hex digits.
    c.to_digit(16).unwrap_or(0) * 17
}

fn expand_short_hex(hex: &str, rgb_chars: usize) -> u32 {
    let mut out = 0u32;
    for c in hex.chars().take(rgb_chars) {
        out = (out << 8) | hex_nibble_byte(c);
    }
    out
}

fn parse_hex_rgb_digits(raw: &str) -> Option<u32> {
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = match hex.len() {
        3 | 4 => expand_short_hex(hex, 3), // #rgb / #rgba (alpha nibble ignored)
        6 => u32::from_str_radix(hex, 16).unwrap_or(0),
        8 => u32::from_str_radix(&hex[..6], 16).unwrap_or(0),
        _ => return None,
    };
    Some(rgb & 0x00ff_ffff)
}

/// CSS Color Module Level 3 named colors (`0x00RRGGBB`), sorted for binary search.
const CSS_NAMED_COLORS: &[(&str, u32)] = &[
    ("aliceblue", 0x00f0_f8ff),
    ("antiquewhite", 0x00fa_ebd7),
    ("aqua", 0x0000_ffff),
    ("aquamarine", 0x007f_ffd4),
    ("azure", 0x00f0_ffff),
    ("beige", 0x00f5_f5dc),
    ("bisque", 0x00ff_e4c4),
    ("black", 0x0000_0000),
    ("blanchedalmond", 0x00ff_ebcd),
    ("blue", 0x0000_00ff),
    ("blueviolet", 0x008a_2be2),
    ("brown", 0x00a5_2a2a),
    ("burlywood", 0x00de_b887),
    ("cadetblue", 0x005f_9ea0),
    ("chartreuse", 0x007f_ff00),
    ("chocolate", 0x00d2_691e),
    ("coral", 0x00ff_7f50),
    ("cornflowerblue", 0x0064_95ed),
    ("cornsilk", 0x00ff_f8dc),
    ("crimson", 0x00dc_143c),
    ("cyan", 0x0000_ffff),
    ("darkblue", 0x0000_008b),
    ("darkcyan", 0x0000_8b8b),
    ("darkgoldenrod", 0x00b8_860b),
    ("darkgray", 0x00a9_a9a9),
    ("darkgreen", 0x0000_6400),
    ("darkgrey", 0x00a9_a9a9),
    ("darkkhaki", 0x00bd_b76b),
    ("darkmagenta", 0x008b_008b),
    ("darkolivegreen", 0x0055_6b2f),
    ("darkorange", 0x00ff_8c00),
    ("darkorchid", 0x0099_32cc),
    ("darkred", 0x008b_0000),
    ("darksalmon", 0x00e9_967a),
    ("darkseagreen", 0x008f_bc8f),
    ("darkslateblue", 0x0048_3d8b),
    ("darkslategray", 0x002f_4f4f),
    ("darkslategrey", 0x002f_4f4f),
    ("darkturquoise", 0x0000_ced1),
    ("darkviolet", 0x0094_00d3),
    ("deeppink", 0x00ff_1493),
    ("deepskyblue", 0x0000_bfff),
    ("dimgray", 0x0069_6969),
    ("dimgrey", 0x0069_6969),
    ("dodgerblue", 0x001e_90ff),
    ("firebrick", 0x00b2_2222),
    ("floralwhite", 0x00ff_faf0),
    ("forestgreen", 0x0022_8b22),
    ("fuchsia", 0x00ff_00ff),
    ("gainsboro", 0x00dc_dcdc),
    ("ghostwhite", 0x00f8_f8ff),
    ("gold", 0x00ff_d700),
    ("goldenrod", 0x00da_a520),
    ("gray", 0x0080_8080),
    ("green", 0x0000_8000),
    ("greenyellow", 0x00ad_ff2f),
    ("grey", 0x0080_8080),
    ("honeydew", 0x00f0_fff0),
    ("hotpink", 0x00ff_69b4),
    ("indianred", 0x00cd_5c5c),
    ("indigo", 0x004b_0082),
    ("ivory", 0x00ff_fff0),
    ("khaki", 0x00f0_e68c),
    ("lavender", 0x00e6_e6fa),
    ("lavenderblush", 0x00ff_f0f5),
    ("lawngreen", 0x007c_fc00),
    ("lemonchiffon", 0x00ff_facd),
    ("lightblue", 0x00ad_d8e6),
    ("lightcoral", 0x00f0_8080),
    ("lightcyan", 0x00e0_ffff),
    ("lightgoldenrodyellow", 0x00fa_fad2),
    ("lightgray", 0x00d3_d3d3),
    ("lightgreen", 0x0090_ee90),
    ("lightgrey", 0x00d3_d3d3),
    ("lightpink", 0x00ff_b6c1),
    ("lightsalmon", 0x00ff_a07a),
    ("lightseagreen", 0x0020_b2aa),
    ("lightskyblue", 0x0087_cefa),
    ("lightslategray", 0x0077_8899),
    ("lightslategrey", 0x0077_8899),
    ("lightsteelblue", 0x00b0_c4de),
    ("lightyellow", 0x00ff_ffe0),
    ("lime", 0x0000_ff00),
    ("limegreen", 0x0032_cd32),
    ("linen", 0x00fa_f0e6),
    ("magenta", 0x00ff_00ff),
    ("maroon", 0x0080_0000),
    ("mediumaquamarine", 0x0066_cdaa),
    ("mediumblue", 0x0000_00cd),
    ("mediumorchid", 0x00ba_55d3),
    ("mediumpurple", 0x0093_70db),
    ("mediumseagreen", 0x003c_b371),
    ("mediumslateblue", 0x007b_68ee),
    ("mediumspringgreen", 0x0000_fa9a),
    ("mediumturquoise", 0x0048_d1cc),
    ("mediumvioletred", 0x00c7_1585),
    ("midnightblue", 0x0019_1970),
    ("mintcream", 0x00f5_fffa),
    ("mistyrose", 0x00ff_e4e1),
    ("moccasin", 0x00ff_e4b5),
    ("navajowhite", 0x00ff_dead),
    ("navy", 0x0000_0080),
    ("oldlace", 0x00fd_f5e6),
    ("olive", 0x0080_8000),
    ("olivedrab", 0x006b_8e23),
    ("orange", 0x00ff_a500),
    ("orangered", 0x00ff_4500),
    ("orchid", 0x00da_70d6),
    ("palegoldenrod", 0x00ee_e8aa),
    ("palegreen", 0x0098_fb98),
    ("paleturquoise", 0x00af_eeee),
    ("palevioletred", 0x00db_7093),
    ("papayawhip", 0x00ff_efd5),
    ("peachpuff", 0x00ff_dab9),
    ("peru", 0x00cd_853f),
    ("pink", 0x00ff_c0cb),
    ("plum", 0x00dd_a0dd),
    ("powderblue", 0x00b0_e0e6),
    ("purple", 0x0080_0080),
    ("rebeccapurple", 0x0066_3399),
    ("red", 0x00ff_0000),
    ("rosybrown", 0x00bc_8f8f),
    ("royalblue", 0x0041_69e1),
    ("saddlebrown", 0x008b_4513),
    ("salmon", 0x00fa_8072),
    ("sandybrown", 0x00f4_a460),
    ("seagreen", 0x002e_8b57),
    ("seashell", 0x00ff_f5ee),
    ("sienna", 0x00a0_522d),
    ("silver", 0x00c0_c0c0),
    ("skyblue", 0x0087_ceeb),
    ("slateblue", 0x006a_5acd),
    ("slategray", 0x0070_8090),
    ("slategrey", 0x0070_8090),
    ("snow", 0x00ff_fafa),
    ("springgreen", 0x0000_ff7f),
    ("steelblue", 0x0046_82b4),
    ("tan", 0x00d2_b48c),
    ("teal", 0x0000_8080),
    ("thistle", 0x00d8_bfd8),
    ("tomato", 0x00ff_6347),
    ("turquoise", 0x0040_e0d0),
    ("violet", 0x00ee_82ee),
    ("wheat", 0x00f5_deb3),
    ("white", 0x00ff_ffff),
    ("whitesmoke", 0x00f5_f5f5),
    ("yellow", 0x00ff_ff00),
    ("yellowgreen", 0x009a_cd32),
];

fn css_named_color(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    CSS_NAMED_COLORS
        .binary_search_by_key(&lower.as_str(), |&(n, _)| n)
        .ok()
        .map(|i| CSS_NAMED_COLORS[i].1)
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
    /// Opaque slot for `rangular::gpui::on_action` (typed in the facade crate).
    action_hook: Rc<RefCell<Option<Rc<dyn Any>>>>,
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
            action_hook: Rc::clone(&self.action_hook),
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
            action_hook: Rc::new(RefCell::new(None)),
        }
    }

    /// Store an opaque action hook (used by `rangular::gpui::on_action`).
    pub fn set_action_hook(&self, hook: Option<Rc<dyn Any>>) {
        *self.action_hook.borrow_mut() = hook;
    }

    /// Read the opaque action hook (used by `rangular::gpui` dispatch).
    #[must_use]
    pub fn action_hook(&self) -> Option<Rc<dyn Any>> {
        self.action_hook.borrow().clone()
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
        let args = self.call_args_scoped(expr, loop_scope);
        self.emit_call(name, &args);
    }

    /// Evaluates handler call arguments in `loop_scope` (for `rangular::gpui` dispatch).
    #[must_use]
    pub fn call_args_scoped(&self, expr: &Expr, loop_scope: LoopScope<'_>) -> Vec<Value> {
        call_args_scoped(self, expr, loop_scope)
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
        if self.apply_native_event_side_effects(expr, event_name, event_value, loop_scope) {
            return;
        }
        self.emit_call_scoped(name, expr, loop_scope);
    }

    /// Banana writeback or `$event` setup. Returns `true` when the handler was
    /// fully handled (banana set) and must not call the app hook / `Host::call`.
    #[must_use]
    pub fn apply_native_event_side_effects(
        &self,
        expr: &Expr,
        event_name: &str,
        event_value: String,
        loop_scope: LoopScope<'_>,
    ) -> bool {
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
            return true;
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
        false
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
    fn parse_style_length_covers_units_and_rejects_non_finite() {
        assert_eq!(parse_style_length("50%"), Some(StyleLength::Relative(0.5)));
        assert_eq!(
            parse_style_length("35vw"),
            Some(StyleLength::Relative(0.35))
        );
        assert_eq!(
            parse_style_length("25vh"),
            Some(StyleLength::Relative(0.25))
        );
        assert_eq!(parse_style_length("20px"), Some(StyleLength::Px(20.)));
        assert_eq!(parse_style_length("1.5em"), Some(StyleLength::Px(24.)));
        assert_eq!(parse_style_length("2rem"), Some(StyleLength::Px(32.)));
        assert_eq!(parse_style_length("12"), Some(StyleLength::Px(12.)));
        assert_eq!(parse_style_length("0"), Some(StyleLength::Px(0.)));
        assert_eq!(parse_style_length("+12"), Some(StyleLength::Px(12.)));
        assert_eq!(parse_style_length("1e2"), Some(StyleLength::Px(100.)));
        assert_eq!(parse_style_length("35pt"), None);
        assert_eq!(parse_style_length(""), None);
        assert_eq!(parse_style_length("  "), None);
        assert_eq!(parse_style_length("NaN"), None);
        assert_eq!(parse_style_length("inf"), None);
        assert_eq!(parse_style_length("1e60px"), None);
        assert_eq!(parse_style_length("NaN%"), None);
        assert_eq!(parse_style_length("x%"), None);
        assert_eq!(parse_style_length("%"), None);
        assert_eq!(parse_style_length("infvw"), None);
        assert_eq!(parse_style_length("abcvw"), None);
        assert_eq!(parse_style_length("infvh"), None);
        assert_eq!(parse_style_length("NaNrem"), None);
        assert_eq!(parse_style_length("infem"), None);
        assert_eq!(parse_style_length("badpx"), None);
        // Finite mantissa, infinite after ×16 root scaling.
        assert_eq!(parse_style_length("3e37rem"), None);
        assert_eq!(parse_style_length("3e37em"), None);
        assert_eq!(parse_style_em_px("1.5"), 24.);
        assert_eq!(parse_style_em_px("2rem"), 32.);
        assert_eq!(parse_style_em_px("1em"), 16.);
        assert_eq!(parse_style_em_px("NaN"), 0.);
        assert_eq!(parse_style_em_px("inf"), 0.);
        assert_eq!(parse_style_em_px("3e37"), 0.);
        assert_eq!(parse_style_em_px("3e37rem"), 0.);
        assert_eq!(parse_style_em_px("rem"), 0.);
        assert_eq!(parse_style_em_px("em"), 0.);
        assert_eq!(parse_style_em_px(""), 0.);
        assert_eq!(parse_style_em_px("  1.5em  "), 24.);
        assert_eq!(parse_style_em_px("  2  "), 32.);
        assert_eq!(finite_style_f32(1.0), Some(1.0));
        assert_eq!(finite_style_f32(f32::NAN), None);
        assert_eq!(finite_style_f32(f32::INFINITY), None);
        assert_eq!(hex_nibble_byte('a'), 170);
        assert_eq!(hex_nibble_byte('g'), 0);
    }

    #[test]
    fn parse_style_color_hex_named_and_rejects_garbage() {
        assert_eq!(parse_style_color("#abc"), Some(0x00aa_bbcc));
        assert_eq!(parse_style_color("#abcd"), Some(0x00aa_bbcc));
        assert_eq!(parse_style_color("112233"), Some(0x0011_2233));
        assert_eq!(parse_style_color("#11223344"), Some(0x0011_2233));
        assert_eq!(parse_style_color("11223344"), Some(0x0011_2233));
        assert_eq!(parse_style_color("red"), Some(0x00ff_0000));
        assert_eq!(parse_style_color("RED"), Some(0x00ff_0000));
        assert_eq!(parse_style_color("gray"), Some(0x0080_8080));
        assert_eq!(parse_style_color("rebeccapurple"), Some(0x0066_3399));
        assert_eq!(parse_style_color("transparent"), None);
        assert_eq!(parse_style_color(""), None);
        assert_eq!(parse_style_color("#ggg"), None);
        assert_eq!(parse_style_color("#zzzzzz"), None);
        assert_eq!(parse_style_color("not-a-color"), None);
        assert_eq!(parse_style_color("#12"), None);
        assert_eq!(parse_style_color("#"), None);
        assert_eq!(hex_to_gpui_rgb("red"), 0x00ff_0000);
        assert_eq!(hex_to_gpui_rgb("nope"), 0);
        for &(name, rgb) in CSS_NAMED_COLORS {
            assert_eq!(parse_style_color(name), Some(rgb), "{name}");
        }
        for i in 1..CSS_NAMED_COLORS.len() {
            assert!(
                CSS_NAMED_COLORS[i - 1].0 < CSS_NAMED_COLORS[i].0,
                "named color table must stay sorted"
            );
        }
    }

    #[test]
    fn rgba_and_hsl_hue_sectors() {
        assert_eq!(parse_style_color_rgba("#12345"), None);
        assert_eq!(parse_style_color_rgba("xyz(1, 2, 3)"), None);
        assert_eq!(parse_percent_fraction("0.5"), Some(0.5));
        assert!(hsl_to_rgb(f32::NAN, 0.5, 0.5).is_none());
        assert_eq!(parse_style_color_rgba("hsl(nan 50% 50%)"), None);
        assert_eq!(unit_byte(f32::INFINITY), None);
        assert_eq!(unit_byte(f32::NAN), None);
        // Hue sectors 3 / 4 / 5 (and wrap) for hsl_to_rgb arms.
        assert_eq!(
            parse_style_color_rgba("hsl(180deg 100% 50%)"),
            Some(0x00ff_ffff)
        );
        assert_eq!(
            parse_style_color_rgba("hsla(240, 100%, 50%, 1)"),
            Some(0x0000_ffff)
        );
        assert_eq!(
            parse_style_color_rgba("hsl(300 100% 50%)"),
            Some(0xff00_ffff)
        );
        assert_eq!(
            parse_style_color_rgba("hsl(360 100% 50%)"),
            Some(0xff00_00ff)
        );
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
    fn action_hook_slot_roundtrip() {
        let host = GpuiHost::new(Probe::default());
        assert!(host.action_hook().is_none());
        host.set_action_hook(Some(std::rc::Rc::new(7_u8)));
        let hook = host.action_hook().expect("hook");
        assert_eq!(*hook.downcast_ref::<u8>().expect("u8"), 7);
        host.set_action_hook(None);
        assert!(host.action_hook().is_none());
    }

    #[test]
    fn hex_rgb_replace_and_img_lifecycle() {
        assert_eq!(hex_to_gpui_rgb("#abc"), 0x00aa_bbcc);
        assert_eq!(hex_to_gpui_rgb("112233"), 0x0011_2233);
        assert_eq!(hex_to_gpui_rgb("#ggg"), 0);
        assert_eq!(hex_to_gpui_rgb("#zzzzzz"), 0);
        assert_eq!(hex_to_gpui_rgb("not-hex"), 0);
        assert_eq!(hex_to_gpui_rgb("#12"), 0);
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
