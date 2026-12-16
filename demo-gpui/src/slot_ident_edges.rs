//! Consumer compile gate for projection slots, style bindings and Kit controls.
//!
//! Generated views are included so `make demo-gpui-check` (strict Clippy)
//! type-checks digit stems, keywords, reserved `children`, collisions, three
//! numeric fields, digit-adjacent selects, many-slot Slots API,
//! bare `[style.width]`, `[title]`, `[placeholder]`, generated Kit controls,
//! and interaction pseudo styles.

use gpui::prelude::*;
use rangular::aot::GpuiHost;
use rangular::host::{Host, HostError, Value};

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_header_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_numeric_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_keyword_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_children_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_collision_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_three_numeric_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_colliding_numeric_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_seven_areas_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_bare_width_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_title_view.rs"
));
include!(concat!(
    env!("OUT_DIR"),
    "/rangular/slot_edge_placeholder_view.rs"
));
include!(concat!(env!("OUT_DIR"), "/rangular/kit_controls_view.rs"));

struct EmptyHost;

impl Host for EmptyHost {
    fn get(&self, _: &str) -> Option<Value> {
        None
    }

    fn call(&mut self, _: &str, _: &[Value]) -> Result<Value, HostError> {
        Ok(Value::Unit)
    }
}

fn stub_slot() -> impl Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static {
    |_item, _index, _track| gpui::div().into_any_element()
}

/// Forces rustc + Clippy to type-check every edge-generated API surface.
#[must_use]
pub fn typecheck_slot_ident_edges() -> gpui::AnyElement {
    let host = GpuiHost::new(EmptyHost);
    let s = stub_slot();
    let _ = slot_edge_header_view(&host, s.clone());
    let _ = slot_edge_header_view_slots(&host, SlotEdgeHeaderSlots { header: s.clone() });

    let _ = slot_edge_numeric_view(&host, s.clone());
    let _ = slot_edge_numeric_view_slots(&host, SlotEdgeNumericSlots { n123: s.clone() });

    let _ = slot_edge_keyword_view(&host, s.clone());
    let _ = slot_edge_keyword_view_slots(&host, SlotEdgeKeywordSlots { type_: s.clone() });

    let _ = slot_edge_children_view(&host, s.clone(), s.clone());
    let _ = slot_edge_children_view_slots(
        &host,
        SlotEdgeChildrenSlots {
            children_: s.clone(),
            children: s.clone(),
        },
    );

    let _ = slot_edge_collision_view(&host, s.clone(), s.clone());
    let _ = slot_edge_collision_view_slots(
        &host,
        SlotEdgeCollisionSlots {
            foo_bar: s.clone(),
            foo_bar_2: s.clone(),
        },
    );

    let _ = slot_edge_three_numeric_view(&host, s.clone(), s.clone(), s.clone());
    let _ = slot_edge_three_numeric_view_slots(
        &host,
        SlotEdgeThreeNumericSlots {
            n123: s.clone(),
            n234: s.clone(),
            n345: s.clone(),
        },
    );

    let _ = slot_edge_colliding_numeric_view(&host, s.clone(), s.clone(), s.clone());
    let _ = slot_edge_colliding_numeric_view_slots(
        &host,
        SlotEdgeCollidingNumericSlots {
            n123: s.clone(),
            n123_2: s.clone(),
            n123_2_2: s.clone(),
        },
    );

    // 7 named slots: positional omitted (arity > 7); Slots entry only.
    let _ = slot_edge_seven_areas_view_slots(
        &host,
        SlotEdgeSevenAreasSlots {
            area1: s.clone(),
            area2: s.clone(),
            area3: s.clone(),
            area4: s.clone(),
            area5: s.clone(),
            area6: s.clone(),
            area7: s,
        },
    );

    let _ = slot_edge_title_view(&host);
    let _ = slot_edge_placeholder_view(&host);
    let _ = kit_controls_view(&host);
    slot_edge_bare_width_view(&host).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::typecheck_slot_ident_edges;

    #[test]
    fn slot_ident_edge_views_typecheck() {
        let _ = typecheck_slot_ident_edges();
    }
}
