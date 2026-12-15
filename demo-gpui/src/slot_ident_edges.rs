//! Consumer compile gate for projection slot identifier edges.
//!
//! Generated `*Slots` structs and view entries are included so `make demo-gpui-check`
//! (strict Clippy) type-checks digit stems, keywords, reserved `children`, and
//! normalized collisions. Not shown in the demo UI.

use gpui::prelude::*;
use rangular::aot::GpuiHost;

use crate::components::named_slots::EmptyHost;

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

fn stub_slot() -> impl Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static {
    |_item, _index, _track| gpui::div().into_any_element()
}

/// Forces rustc + Clippy to type-check every slot-ident edge API.
#[must_use]
pub fn typecheck_slot_ident_edges(host: &GpuiHost<EmptyHost>) -> gpui::AnyElement {
    let s = stub_slot();
    let _ = slot_edge_header_view(host, s.clone());
    let _ = slot_edge_header_view_slots(host, SlotEdgeHeaderSlots { header: s.clone() });

    let _ = slot_edge_numeric_view(host, s.clone());
    let _ = slot_edge_numeric_view_slots(host, SlotEdgeNumericSlots { s_123: s.clone() });

    let _ = slot_edge_keyword_view(host, s.clone());
    let _ = slot_edge_keyword_view_slots(host, SlotEdgeKeywordSlots { type_: s.clone() });

    let _ = slot_edge_children_view(host, s.clone(), s.clone());
    let _ = slot_edge_children_view_slots(
        host,
        SlotEdgeChildrenSlots {
            children_: s.clone(),
            children: s.clone(),
        },
    );

    let _ = slot_edge_collision_view(host, s.clone(), s.clone());
    slot_edge_collision_view_slots(
        host,
        SlotEdgeCollisionSlots {
            foo_bar: s.clone(),
            foo_bar_2: s,
        },
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::typecheck_slot_ident_edges;
    use crate::components::named_slots::EmptyHost;
    use rangular::aot::GpuiHost;

    #[test]
    fn slot_ident_edge_views_typecheck() {
        let host = GpuiHost::new(EmptyHost);
        let _ = typecheck_slot_ident_edges(&host);
    }
}
