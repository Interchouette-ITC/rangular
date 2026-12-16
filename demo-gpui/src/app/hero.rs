//! Hero title, seed bar, and panel nav pills (shell from shared `main.css`).

use std::path::PathBuf;

use gpui::{Context, IntoElement, MouseMoveEvent, Window, div, img, prelude::*, px};

use crate::assets::LOGO_PATH;
use crate::components::seed_bar::seed_bar_view;
use crate::nav::PANEL_NAV;
use crate::shell_styles;

use super::DemoRoot;

impl DemoRoot {
    pub(super) fn hero(&self, _window: &mut Window, cx: &Context<Self>) -> impl IntoElement {
        let nav: Vec<_> = PANEL_NAV
            .iter()
            .map(|(id, label)| {
                let pid = *id;
                let active = pid == self.active_panel;
                let link = shell_styles::demo_nav_link()
                    .id(format!("nav-{pid}"))
                    .cursor_pointer()
                    .child(*label);
                let link = if active {
                    shell_styles::demo_nav_link_selected(link)
                } else {
                    link
                };
                link.on_click(cx.listener(move |this, _, _window, _cx| {
                    this.set_panel(pid, false);
                }))
                .into_any_element()
            })
            .collect();

        shell_styles::demo_hero().child(
            shell_styles::demo_hero_copy()
                .child(
                    shell_styles::demo_title()
                        .child("rangular demo")
                        .child(shell_styles::demo_title_logo(img(PathBuf::from(LOGO_PATH)))),
                )
                .child(shell_styles::demo_subtitle().child(
                    "Live AOT panels beside a floating code showcase - scroll a fixture, watch the source follow.",
                ))
                .child(shell_styles::demo_hero_seed_bar().child(seed_bar_view(&self.seed_bar)))
                .child(shell_styles::demo_nav().children(nav)),
        )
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
        // Rail reserve stays on the uncapped scroller. Each content child gets
        // `demo_main`'s max-width so open-rail padding cannot squeeze the 672px box.
        // Hero + panels remain direct scroll children for `bounds_for_item(ix + 1)`.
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
                .child(
                    shell_styles::demo_main()
                        .w_full()
                        .pb(px(0.))
                        .child(self.hero(window, cx)),
                )
                .children(self.panel_cards(cx).into_iter().map(|card| {
                    shell_styles::demo_main()
                        .w_full()
                        .pt(px(0.))
                        .pb(px(0.))
                        .child(card)
                        .into_any_element()
                })),
        )
    }
}
