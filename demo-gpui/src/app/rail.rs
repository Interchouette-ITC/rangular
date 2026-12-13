//! Floating CODE rail (toggle strip + expandable source panel).

use gpui::{BoxShadow, Context, IntoElement, SharedString, div, hsla, prelude::*, px, rgb};

use crate::assets::{RAIL_PANEL_W, RAIL_STRIP_W};
use crate::showcase::{ShowcaseFile, file_extension, file_stem, source_for};
use crate::theme;

use super::DemoRoot;

impl DemoRoot {
    pub(super) fn showcase_toggle(&self, cx: &Context<Self>) -> impl IntoElement {
        let expanded = self.rail_expanded;
        div()
            .id("showcase-toggle")
            .absolute()
            .top_4()
            .right_4()
            .bottom_4()
            .flex()
            .flex_col()
            .items_center()
            .justify_start()
            .gap_2()
            .w(px(RAIL_STRIP_W))
            .py_3()
            .rounded(px(14.))
            .border_1()
            .border_color(theme::showcase_border())
            .bg(theme::showcase_glass())
            // Leptos `.showcase__toggle`: `box-shadow: 0 12px 40px rgba(0, 0, 0, 0.35)`.
            .shadow(vec![
                BoxShadow::new(px(0.), px(12.), hsla(0., 0., 0., 0.35)).blur_radius(px(40.)),
            ])
            .occlude()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _window, _cx| {
                this.rail_expanded = !this.rail_expanded;
            }))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(if expanded { "›" } else { "‹" }),
            )
            .child(
                div()
                    .text_size(px(9.))
                    .text_color(rgb(theme::LIVE_DOT))
                    .child("●"),
            )
            // Straight C→E (GPUI has no CSS writing-mode / rotate for vertical-rl).
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(0.))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("C")
                    .child("O")
                    .child("D")
                    .child("E"),
            )
    }

    fn rail_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let file_tab_list: Vec<&ShowcaseFile> = source_for(self.active_panel, self.file_index)
            .map_or_default(|(files, _)| files.iter().collect());
        let tabs = file_tab_list.iter().enumerate().map(|(idx, file)| {
            let active = idx == self.file_index;
            let stem = file_stem(file.name);
            let ext = file_extension(file.name);
            div()
                .id(format!("rail-tab-{idx}"))
                .px_2()
                .py_1()
                .rounded_full()
                .border_1()
                .border_color(if active {
                    theme::accent_tab_border()
                } else {
                    gpui::hsla(0., 0., 0., 0.)
                })
                .bg(if active {
                    theme::accent_tab_bg()
                } else {
                    gpui::hsla(0., 0., 0., 0.)
                })
                .text_size(px(12.))
                .font_family(SharedString::from("monospace"))
                .text_color(if active {
                    rgb(theme::TEXT_WHITE)
                } else {
                    rgb(theme::TEXT_MUTED)
                })
                .cursor_pointer()
                .child(
                    div().flex().child(stem).child(
                        div()
                            .text_color(if active {
                                rgb(theme::TEXT_WHITE)
                            } else {
                                rgb(theme::ACCENT_SOFT)
                            })
                            .child(format!(".{ext}")),
                    ),
                )
                .on_click(cx.listener(move |this, _, _window, _cx| {
                    this.file_index = idx;
                }))
        });
        div().flex().flex_wrap().gap_1().children(tabs)
    }

    pub(super) fn showcase_panel(&self, cx: &Context<Self>, code_text: String) -> impl IntoElement {
        let panel_name = self.active_panel;
        let lang_label = self.rail_lang().label();
        let status = self.status.clone();

        div()
            .id("showcase-panel")
            .absolute()
            .top_4()
            .bottom_4()
            .right(px(RAIL_STRIP_W + 24.))
            .flex()
            .flex_col()
            .w(px(RAIL_PANEL_W))
            .overflow_hidden()
            .rounded(px(16.))
            .border_1()
            .border_color(theme::showcase_border())
            .bg(theme::showcase_glass())
            // Leptos: `box-shadow: 0 18px 50px rgba(0, 0, 0, 0.45)`.
            .shadow(vec![
                BoxShadow::new(px(0.), px(18.), hsla(0., 0., 0., 0.45)).blur_radius(px(50.)),
            ])
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_3()
                    .pt_3()
                    .pb_2()
                    .border_b_1()
                    .border_color(theme::showcase_border())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_WHITE))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(panel_name),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(theme::accent_badge_border())
                                    .bg(theme::accent_badge_bg())
                                    .text_size(px(11.))
                                    .font_family(SharedString::from("monospace"))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::ACCENT_SOFT))
                                    .child(lang_label),
                            ),
                    )
                    .child(self.rail_tabs(cx)),
            )
            .child(
                div()
                    .flex_1()
                    .id("rail-code-scroll")
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(10.))
                    .pt(px(14.))
                    .pb(px(8.))
                    .font_family(SharedString::from("monospace"))
                    // Leptos `--showcase-code-size: 0.8125rem` + line-height 1.55.
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(rgb(theme::TEXT))
                    .child(code_text),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(14.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(theme::showcase_border())
                    .child(
                        div()
                            .w(px(7.))
                            .h(px(7.))
                            .rounded_full()
                            .bg(rgb(theme::LIVE_DOT)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(status),
                    ),
            )
    }
}
