//! Panel cards: hover syncs the code rail; bodies are AOT views from leptos HTML/SCSS.

use std::path::PathBuf;

use gpui::component::color_picker::ColorPicker;
use gpui::{AnyElement, Context, Hsla, IntoElement, div, img, prelude::*, px};

use super::DemoRoot;
use crate::assets::LOGO_PATH;
use crate::components::asset_icon::asset_icon_view;
use crate::components::chrome_header::chrome_header_view;
use crate::components::color_field::{ColorFieldHost, color_field_view};
use crate::components::event_payload::event_payload_view;
use crate::components::field_required::field_required_view;
use crate::components::field_validators::field_validators_view;
use crate::components::io_parent::io_parent_panel;
use crate::components::item_list::item_list_view;
use crate::components::layout_shell::layout_shell_panel;
use crate::components::named_slots::named_slots_panel;
use crate::components::pipes::pipes_view;
use crate::components::template_outlet::template_outlet_view;
use crate::components::two_way::two_way_view;
use crate::shell_styles;
use crate::theme;

impl DemoRoot {
    /// AOT color-field from leptos HTML/SCSS. Kit `ColorPicker` only when
    /// `<input type=color>` opens (no always-on `ColorSelect` chrome).
    fn color_field_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let want = self.color_field.with_host_mut(|h| h.picker_open);
        let kit_open = self.color_picker.read(cx).is_open();
        // Do not force host→kit every frame: that reopens after outside-click dismiss.
        if want && !kit_open {
            if !self.color_picker_armed {
                self.color_picker.update(cx, |state, cx| {
                    state.set_open(true, cx);
                });
                self.color_picker_armed = true;
            } else if self.color_picker_was_open {
                self.color_field.with_host_mut(|h| h.picker_open = false);
                self.color_picker_armed = false;
                self.color_picker_was_open = false;
            }
        } else if want && kit_open {
            self.color_picker_was_open = true;
            self.color_picker_armed = true;
        } else {
            self.color_picker_armed = false;
            self.color_picker_was_open = false;
            if kit_open {
                self.color_picker.update(cx, |state, cx| {
                    state.set_open(false, cx);
                });
            }
        }

        let picker_open = self.color_field.with_host_mut(|h| h.picker_open);
        let featured: Vec<Hsla> = ColorFieldHost::swatch_hexes()
            .iter()
            .map(|hex| theme::hex_to_hsla(hex))
            .collect();

        div()
            .relative()
            .w_full()
            .child(color_field_view(&self.color_field))
            .when(picker_open, |el| {
                el.child(
                    div().absolute().top(px(28.)).left(px(4.)).child(
                        ColorPicker::new(&self.color_picker)
                            .featured_colors(featured)
                            .accessibility_label("Accent color picker"),
                    ),
                )
            })
    }

    fn panel_section(
        _cx: &Context<Self>,
        id: &'static str,
        title: &'static str,
        body: AnyElement,
        with_mark: bool,
    ) -> AnyElement {
        // Hover → rail sync is handled globally in `DemoRoot::sync_hover_at`
        // (child hitboxes steal GPUI `on_hover`; leptos uses pointerenter).
        let panel = shell_styles::demo_panel().id(id).w_full();
        let panel = if with_mark {
            panel.child(
                shell_styles::demo_panel_head()
                    .child(shell_styles::demo_panel_title().child(title))
                    .child(shell_styles::demo_panel_mark(img(PathBuf::from(LOGO_PATH)))),
            )
        } else {
            panel.child(shell_styles::demo_panel_title().child(title))
        };
        panel.child(body).into_any_element()
    }

    /// One scroll child per panel (nav uses `panel_index + 1` after the hero).
    pub(super) fn panel_cards(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            Self::panel_section(
                cx,
                "chrome-header",
                "chrome-header",
                chrome_header_view(&self.chrome_header).into_any_element(),
                false,
            ),
            {
                let color_body = self.color_field_body(cx).into_any_element();
                Self::panel_section(cx, "color-field", "color-field", color_body, false)
            },
            Self::panel_section(
                cx,
                "asset-icon",
                "asset-icon",
                asset_icon_view(&self.asset_icon).into_any_element(),
                true,
            ),
            Self::panel_section(
                cx,
                "layout-shell",
                "layout-shell",
                layout_shell_panel(&self.layout_shell, layout_shell_projected_body)
                    .into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "named-slots",
                "named-slots",
                named_slots_panel(&self.named_slots_host, &self.named_slots).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "io-parent",
                "io-parent",
                io_parent_panel(&self.io_parent, &self.io_child).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "pipes",
                "pipes",
                pipes_view(&self.pipes).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "two-way",
                "two-way",
                two_way_view(&self.two_way).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "field-required",
                "field-required",
                field_required_view(&self.field_required).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "field-validators",
                "field-validators",
                field_validators_view(&self.field_validators).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "event-payload",
                "event-payload",
                event_payload_view(&self.event_payload).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "template-outlet",
                "template-outlet",
                template_outlet_view(&self.template_outlet).into_any_element(),
                false,
            ),
            Self::panel_section(
                cx,
                "item-list",
                "item-list",
                item_list_view(&self.item_list).into_any_element(),
                false,
            ),
        ]
    }
}

fn layout_shell_projected_body(_item: &str, _index: usize, _track: &str) -> AnyElement {
    // Match leptos `<p>` inside `.layout-shell__stage` (stage SCSS owns type/color).
    gpui::div()
        .child("Projected panel body via rg-content")
        .into_any_element()
}
