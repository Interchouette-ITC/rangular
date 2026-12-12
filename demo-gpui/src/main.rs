//! Native GPUI dogfood for rangular templates.

mod components;

use components::counter::{self, CounterHost};
use components::item_list::{self, ItemListHost};
use components::shell;
use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, IntoElement, Render, Window,
    WindowBounds, WindowOptions,
};
use rangular::aot::GpuiHost;

struct DemoRoot {
    counter: GpuiHost<CounterHost>,
    items: GpuiHost<ItemListHost>,
}

impl DemoRoot {
    fn new(cx: &mut Context<Self>) -> Self {
        let counter = GpuiHost::new(CounterHost::new());
        let items = GpuiHost::new(ItemListHost::default());
        counter.bind_entity_id(cx.entity_id().as_u64());
        items.bind_entity_id(cx.entity_id().as_u64());
        Self { counter, items }
    }
}

impl Render for DemoRoot {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        shell::shell_view(
            &self.counter,
            || {
                div()
                    .text_color(rgb(0x00f8_fafc))
                    .child("rangular GPUI demo")
                    .into_any_element()
            },
            {
                let counter = self.counter.clone();
                let items = self.items.clone();
                move || {
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(counter::counter_view(&counter))
                        .child(item_list::item_list_view(&items))
                        .into_any_element()
                }
            },
        )
    }
}

fn main() {
    let app = gpui_platform::application();
    app.run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(480.), px(420.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("rangular GPUI demo".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_window, cx| cx.new(DemoRoot::new),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
