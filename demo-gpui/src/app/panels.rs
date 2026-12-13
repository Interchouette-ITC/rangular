//! Panel cards: hover syncs the code rail; bodies are AOT views from leptos HTML/SCSS.

use std::path::PathBuf;

use gpui::component::color_picker::ColorPicker;
use gpui::{div, img, prelude::*, px, rgb, AnyElement, Context, Hsla, IntoElement, Rgba};

use crate::assets::{DEMO_MAX_W, LOGO_PATH};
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
use crate::theme;

use super::DemoRoot;

impl DemoRoot {
    /// AOT color-field from leptos HTML/SCSS. Kit ColorPicker only when
    /// `<input type=color>` opens (no always-on ColorSelect chrome).
    fn color_field_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let picker_open = self.color_field.with_host_mut(|h| h.picker_open);
        if picker_open != self.color_picker.read(cx).is_open() {
            self.color_picker.update(cx, |state, cx| {
                state.set_open(picker_open, cx);
            });
        }

        let featured: Vec<Hsla> = ColorFieldHost::swatch_hexes()
            .iter()
            .map(|hex| hex_str_to_hsla(hex))
            .collect();

        div()
            .relative()
            .w_full()
            .child(color_field_view(&self.color_field))
            .when(picker_open, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(28.))
                        .left(px(4.))
                        .child(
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
        div()
            .w_full()
            .max_w(px(DEMO_MAX_W))
            .px_4()
            .flex()
            .flex_col()
            .mb_4()
            .child(
                div()
                    .id(id)
                    .flex()
                    .flex_col()
                    .w_full()
                    .p_4()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .bg(rgb(theme::SURFACE))
                    // Hover → rail sync is handled globally in `DemoRoot::sync_hover_at`
                    // (child hitboxes steal GPUI `on_hover`; leptos uses pointerenter).
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mb_3()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .child(title.to_ascii_uppercase()),
                            )
                            .when(with_mark, |row| {
                                row.child(
                                    img(PathBuf::from(LOGO_PATH))
                                        .w(px(20.))
                                        .h(px(20.))
                                        .rounded(px(4.))
                                        .flex_shrink_0(),
                                )
                            }),
                    )
                    .child(body),
            )
            .into_any_element()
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

fn layout_shell_projected_body() -> AnyElement {
    // Match leptos `<p>`: inherit `.layout-shell__stage` muted color from SCSS.
    gpui::div()
        .child("Projected panel body via rg-content")
        .into_any_element()
}

fn hex_str_to_hsla(hex: &str) -> Hsla {
    let rgb = rangular::aot::hex_to_gpui_rgb(hex);
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.,
        g: ((rgb >> 8) & 0xff) as f32 / 255.,
        b: (rgb & 0xff) as f32 / 255.,
        a: 1.,
    }
    .into()
}
