//! Hero title, seed bar, and panel nav pills.

use std::path::PathBuf;

use gpui::{div, img, prelude::*, px, rgb, Context, IntoElement, MouseMoveEvent, Window};

use crate::assets::{DEMO_MAX_W, LOGO_PATH};
use crate::components::seed_bar::seed_bar_view;
use crate::nav::PANEL_NAV;
use crate::theme;

use super::DemoRoot;

impl DemoRoot {
    pub(super) fn hero(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nav: Vec<_> = PANEL_NAV
            .iter()
            .map(|(id, label)| {
                let pid = *id;
                let active = pid == self.active_panel;
                div()
                    .id(format!("nav-{pid}"))
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .border_color(if active {
                        rgb(theme::ACCENT)
                    } else {
                        rgb(theme::BORDER)
                    })
                    .bg(if active {
                        rgb(theme::SURFACE_HOVER)
                    } else {
                        rgb(theme::SURFACE_ELEVATED)
                    })
                    .text_color(if active {
                        rgb(theme::TEXT_WHITE)
                    } else {
                        rgb(theme::TEXT_MUTED)
                    })
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(label.to_ascii_uppercase())
                    .on_click(cx.listener(move |this, _, _window, _cx| {
                        this.set_panel(pid, false);
                    }))
                    .into_any_element()
            })
            .collect();

        div()
            .w_full()
            .max_w(px(DEMO_MAX_W))
            .px_4()
            .pt_6()
            .flex()
            .flex_col()
            .mb_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb_1()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_WHITE))
                            .child("rangular demo"),
                    )
                    .child(
                        img(PathBuf::from(LOGO_PATH))
                            .w(px(28.))
                            .h(px(28.))
                            .rounded(px(6.))
                            .flex_shrink_0(),
                    ),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .mb_3()
                    .child(
                        "Live AOT panels beside a floating code showcase - scroll a fixture, watch the source follow.",
                    ),
            )
            .child(seed_bar_view(&self.seed_bar))
            .child(div().flex().flex_wrap().gap_1().mt_3().children(nav))
    }

    pub(super) fn demo_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use crate::assets::{RAIL_PANEL_W, RAIL_STRIP_W};

        let pad_right = if self.rail_expanded {
            RAIL_PANEL_W + RAIL_STRIP_W + 32.
        } else {
            RAIL_STRIP_W + 32.
        };
        div().flex().flex_col().flex_1().min_h_0().w_full().child(
            div()
                .id("demo-panels-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&self.panels_scroll)
                .flex()
                .flex_col()
                .items_center()
                .pr(px(pad_right))
                .pb_10()
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, _cx| {
                    this.sync_hover_at(event.position);
                }))
                .child(self.hero(window, cx))
                .children(self.panel_cards(cx)),
        )
    }
}
