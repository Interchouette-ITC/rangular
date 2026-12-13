//! Panel nav ids shared by the hero pills and the scroll column.

pub const PANEL_NAV: [(&str, &str); 13] = [
    ("chrome-header", "chrome-header"),
    ("color-field", "color-field"),
    ("asset-icon", "asset-icon"),
    ("layout-shell", "layout-shell"),
    ("named-slots", "named-slots"),
    ("io-parent", "io-parent"),
    ("pipes", "pipes"),
    ("two-way", "two-way"),
    ("field-required", "field-required"),
    ("field-validators", "field-validators"),
    ("event-payload", "event-payload"),
    ("template-outlet", "template-outlet"),
    ("item-list", "item-list"),
];

#[must_use]
pub fn panel_index(panel_id: &str) -> Option<usize> {
    PANEL_NAV.iter().position(|(id, _)| *id == panel_id)
}
