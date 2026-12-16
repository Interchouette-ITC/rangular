//! GPUI helpers for generated views and native control projection.

use std::cell::Cell;
use std::rc::Rc;

use gpui::component::IconName;
use gpui::{AnyElement, AnyView, App, IntoElement, Window};
use rangular_aot::GpuiHost;
use rangular_expr::{Expr, Host, Value};
use rangular_host::LoopScope;

struct ActionHook(Rc<dyn Fn(&str, &[Value], &mut Window, &mut App)>);

/// Re-export of gpui-kit's `component` API for AOT-generated views.
///
/// Apps often depend on crates.io `gpui` 0.3 **and** `gpui-kit` under different
/// names. Generated kit controls must not use `gpui::component::…` (that path
/// is wrong when `gpui` is the 0.3 crate). Use these paths instead.
pub mod kit {
    pub use gpui::component::{Disableable, Icon, IconName, Sizable, Size};

    pub mod button {
        pub use gpui::component::button::*;
    }

    pub mod switch {
        pub use gpui::component::switch::*;
    }

    pub mod tooltip {
        pub use gpui::component::tooltip::*;
    }
}

/// Wrap a one-shot `IntoElement` as a reusable projection factory.
///
/// Generated slots expect `Fn(&str, usize, &str) -> AnyElement + Clone`. Native
/// GPUI Kit controls are often consumed once per render; pass
/// `once_slot(control)` and ignore the `(item, index, track)` arguments, or
/// close over them before calling this helper.
///
/// # Panics
///
/// Panics if the returned factory is invoked more than once.
pub fn once_slot<E>(element: E) -> impl Fn(&str, usize, &str) -> AnyElement + Clone + 'static
where
    E: IntoElement + 'static,
{
    let cell = Rc::new(Cell::new(Some(element.into_any_element())));
    move |_item: &str, _index: usize, _track: &str| {
        cell.take()
            .expect("rangular::gpui::once_slot projected more than once")
    }
}

/// Tooltip builder for generated `[title]` bindings (and hand-written GPUI views).
///
/// Builds a gpui-kit [`Tooltip`](gpui::component::tooltip::Tooltip). Requires the
/// `gpui` feature on `rangular`. Call `gpui::init(cx)` once at app startup before
/// any window can hover a title tooltip (Kit reads the theme global).
pub fn title_tooltip(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + Clone + 'static {
    move |window, cx| kit::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

/// Resolve the bounded GPUI Kit icon names supported by generated `<button>` tags.
///
/// Unknown names return `None` so generated views can skip the icon instead of
/// panicking. Static unknown icons are rejected at AOT with **RANG411**.
#[must_use]
pub fn icon_name(name: &str) -> Option<IconName> {
    Some(match name {
        "Check" => IconName::Check,
        "ChevronDown" => IconName::ChevronDown,
        "ChevronLeft" => IconName::ChevronLeft,
        "ChevronRight" => IconName::ChevronRight,
        "ChevronUp" => IconName::ChevronUp,
        "ChevronsUpDown" => IconName::ChevronsUpDown,
        "CircleAlert" => IconName::CircleAlert,
        "CircleX" => IconName::CircleX,
        "Close" => IconName::Close,
        "Copy" => IconName::Copy,
        "Delete" => IconName::Delete,
        "ExternalLink" => IconName::ExternalLink,
        "Github" => IconName::Github,
        "Heart" => IconName::Heart,
        "Loader" => IconName::Loader,
        "Moon" => IconName::Moon,
        "Plus" => IconName::Plus,
        "RefreshCw" => IconName::RefreshCw,
        "Search" => IconName::Search,
        "SortAscending" => IconName::SortAscending,
        "SortDescending" => IconName::SortDescending,
        "Sun" => IconName::Sun,
        "User" => IconName::User,
        _ => return None,
    })
}

/// Parse the four sizes accepted by generated GPUI Kit controls.
///
/// Unknown sizes return `None` so generated views keep the kit default. Static
/// unknown sizes are rejected at AOT with **RANG411**.
#[must_use]
pub fn control_size(size: &str) -> Option<kit::Size> {
    Some(match size {
        "xs" => kit::Size::XSmall,
        "sm" => kit::Size::Small,
        "md" => kit::Size::Medium,
        "lg" => kit::Size::Large,
        _ => return None,
    })
}

/// Register a hook for template `(click)` / `(change)` / … handlers.
///
/// When set, this **replaces** [`Host::call`] for generated handlers: the hook
/// receives the handler name, evaluated args, and the live GPUI `Window` /
/// `App`, and must dispatch or forward every ordinary handler. Banana
/// writebacks still use [`Host::set`] and skip the hook. Image `(load)` /
/// `(error)` still use [`Host::call`].
pub fn on_action<H, F>(host: &GpuiHost<H>, hook: F)
where
    H: Host + 'static,
    F: Fn(&str, &[Value], &mut Window, &mut App) + 'static,
{
    host.set_action_hook(Some(Rc::new(ActionHook(Rc::new(hook)))));
}

/// Generated-event entry: `$event` / banana setup, then [`on_action`] or [`Host::call`].
pub fn emit_native_event_call_scoped_in<H: Host>(
    host: &GpuiHost<H>,
    name: &str,
    expr: &Expr,
    event_name: &str,
    event_value: String,
    loop_scope: LoopScope<'_>,
    window: &mut Window,
    cx: &mut App,
) {
    if host.apply_native_event_side_effects(expr, event_name, event_value, loop_scope) {
        return;
    }
    let args = host.call_args_scoped(expr, loop_scope);
    if let Some(any) = host.action_hook()
        && let Some(hook) = any.downcast_ref::<ActionHook>()
    {
        (hook.0)(name, &args, window, cx);
        return;
    }
    host.emit_call(name, &args);
}

#[cfg(test)]
mod tests {
    use super::{control_size, icon_name, once_slot};
    use gpui::component::IconName;
    use gpui::div;
    use gpui::prelude::*;

    #[test]
    fn once_slot_projects_once() {
        let factory = once_slot(div().child("x"));
        let _ = factory("", 0, "");
    }

    #[test]
    #[should_panic(expected = "once_slot projected more than once")]
    fn once_slot_panics_on_second_project() {
        let factory = once_slot(div().child("x"));
        let _ = factory("", 0, "");
        let _ = factory("", 1, "again");
    }

    #[test]
    fn icon_name_and_control_size_are_optional() {
        assert!(matches!(icon_name("Search"), Some(IconName::Search)));
        assert!(icon_name("NotAnIcon").is_none());
        assert!(control_size("sm").is_some());
        assert!(control_size("huge").is_none());
    }
}
