//! GPUI helpers for generated views and native control projection.

use std::cell::Cell;
use std::rc::Rc;

use gpui::component::IconName;
use gpui::{AnyElement, AnyView, App, IntoElement, Window};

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
/// `gpui` feature on `rangular`.
pub fn title_tooltip(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + Clone + 'static {
    move |window, cx| gpui::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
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
pub fn control_size(size: &str) -> Option<gpui::component::Size> {
    Some(match size {
        "xs" => gpui::component::Size::XSmall,
        "sm" => gpui::component::Size::Small,
        "md" => gpui::component::Size::Medium,
        "lg" => gpui::component::Size::Large,
        _ => return None,
    })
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
