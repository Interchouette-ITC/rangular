//! GPUI helpers for generated views and native control projection.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, AnyView, App, Context, IntoElement, Render, Window, div};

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
#[must_use]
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

struct TitleTooltip(String);

impl Render for TitleTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().px_2().py_1().child(self.0.clone())
    }
}

/// Tooltip builder for generated `[title]` bindings (and hand-written GPUI views).
///
/// Requires the `gpui` feature on `rangular`.
#[must_use]
pub fn title_tooltip(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + Clone + 'static {
    move |_window, cx| cx.new(|_| TitleTooltip(text.clone())).into()
}

#[cfg(test)]
mod tests {
    use super::once_slot;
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
}
