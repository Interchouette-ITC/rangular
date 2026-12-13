//! Re-register a window mouse-move listener every paint (GPUI clears them each frame).

use gpui::{
    App, Bounds, DispatchPhase, Element, ElementId, Entity, GlobalElementId, InspectorElementId,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, Style, Window,
};

use super::DemoRoot;

pub struct HoverProbe {
    entity: Entity<DemoRoot>,
}

impl HoverProbe {
    #[must_use]
    pub const fn new(entity: Entity<DemoRoot>) -> Self {
        Self { entity }
    }
}

impl Element for HoverProbe {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (window.request_layout(Style::default(), [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let entity = self.entity.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            entity.update(cx, |this, cx| {
                let before = this.active_panel;
                this.sync_hover_at(event.position);
                if this.active_panel != before {
                    cx.notify();
                }
            });
        });
        let entity = self.entity.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            entity.update(cx, |this, cx| {
                if this.dismiss_color_palette_if_outside(event.position) {
                    cx.notify();
                }
            });
        });
    }
}
