//! Demo root entity: hosts, seed sync, active panel, scroll.

#![allow(clippy::derive_partial_eq_without_eq)]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, KeyBinding, Pixels, Point,
    Render, ScrollHandle, Window, WindowBounds, WindowOptions, actions, div, point, prelude::*, px,
    rgb, size,
};
use rangular::aot::GpuiHost;
use rangular::host::Host;

actions!(rangular_demo, [ToggleMute]);

use crate::assets::{WINDOW_RESTORE_H, WINDOW_RESTORE_W};
use crate::components::asset_icon::AssetIconHost;
use crate::components::chrome_header::ChromeHeaderHost;
use crate::components::color_field::ColorFieldHost;
use crate::components::event_payload::EventPayloadHost;
use crate::components::field_required::FieldRequiredHost;
use crate::components::field_validators::FieldValidatorsHost;
use crate::components::io_child::IoChildHost;
use crate::components::io_parent::{IoParentHost, IoShared};
use crate::components::item_list::ItemListHost;
use crate::components::layout_shell::LayoutShellHost;
use crate::components::named_slots::{EmptyHost, NamedSlotsState};
use crate::components::pipes::PipesHost;
use crate::components::seed_bar::SeedBarHost;
use crate::components::template_outlet::TemplateOutletHost;
use crate::components::two_way::TwoWayHost;
use crate::decor::demo_decor;
use crate::demo_pipes;
use crate::nav;
use crate::showcase::{ShowcaseLang, default_file_index, source_for};
use crate::theme;

pub struct DemoRoot {
    pub(super) applied: Rc<RefCell<String>>,
    last_propagated_seed: String,
    pub(super) seed_bar: GpuiHost<SeedBarHost>,
    pub(super) chrome_header: GpuiHost<ChromeHeaderHost>,
    pub(super) color_field: GpuiHost<ColorFieldHost>,
    pub(super) color_picker: Entity<ColorPickerState>,
    /// Host asked to open the kit picker; stays true until the kit reports open once.
    pub(super) color_picker_armed: bool,
    /// Kit was open during this session (so a later close is an outside dismiss).
    pub(super) color_picker_was_open: bool,
    pub(super) asset_icon: GpuiHost<AssetIconHost>,
    pub(super) layout_shell: GpuiHost<LayoutShellHost>,
    pub(super) named_slots_host: GpuiHost<EmptyHost>,
    pub(super) named_slots: NamedSlotsState,
    pub(super) io_parent: GpuiHost<IoParentHost>,
    pub(super) io_child: GpuiHost<IoChildHost>,
    pub(super) io_shared: Rc<RefCell<IoShared>>,
    pub(super) pipes: GpuiHost<PipesHost>,
    pub(super) two_way: GpuiHost<TwoWayHost>,
    pub(super) field_required: GpuiHost<FieldRequiredHost>,
    pub(super) field_validators: GpuiHost<FieldValidatorsHost>,
    pub(super) event_payload: GpuiHost<EventPayloadHost>,
    pub(super) template_outlet: GpuiHost<TemplateOutletHost>,
    pub(super) item_list: GpuiHost<ItemListHost>,
    pub(super) active_panel: &'static str,
    pub(super) rail_expanded: bool,
    pub(super) file_index: usize,
    pub(super) status: String,
    pub(super) panels_scroll: ScrollHandle,
    focus_handle: FocusHandle,
}

impl DemoRoot {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let applied = Rc::new(RefCell::new(String::new()));
        let accent = Rc::new(RefCell::new(String::from("#ce422b")));
        let io_shared = Rc::new(RefCell::new(IoShared {
            label: String::from("Sounds"),
            muted: false,
            pending_mute_pulse: false,
        }));

        let seed_bar = GpuiHost::new(SeedBarHost::new(Rc::clone(&applied)));
        let chrome_header = GpuiHost::new(ChromeHeaderHost::new());
        let color_field = GpuiHost::new(ColorFieldHost::new(Rc::clone(&accent)));
        let initial_hex = accent.borrow().clone();
        let color_picker = cx.new(|cx| {
            let mut state = ColorPickerState::new(window, cx);
            state.set_value(theme::hex_to_hsla(&initial_hex), window, cx);
            state
        });
        cx.subscribe(
            &color_picker,
            |this, picker, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    let hex = theme::hsla_to_hex(*color);
                    this.color_field.with_host_mut(|h| {
                        h.apply_color_pub(&hex);
                        h.picker_open = false;
                    });
                    this.color_picker_armed = false;
                    this.color_picker_was_open = false;
                    cx.notify();
                }
                let _ = picker;
            },
        )
        .detach();
        let asset_icon = GpuiHost::new(AssetIconHost::new(Rc::clone(&accent)));
        let layout_shell = GpuiHost::new(LayoutShellHost::new());
        let named_slots_host = GpuiHost::new(EmptyHost);
        let io_parent = GpuiHost::new(IoParentHost::new());
        let io_child = GpuiHost::new(IoChildHost::new(Rc::clone(&io_shared)));
        let pipes = GpuiHost::with_pipes(PipesHost::new(), demo_pipes::demo_pipes());
        let two_way = GpuiHost::new(TwoWayHost::new());
        let field_required = GpuiHost::new(FieldRequiredHost::new());
        let field_validators = GpuiHost::new(FieldValidatorsHost::new());
        let event_payload = GpuiHost::new(EventPayloadHost::default());
        let template_outlet = GpuiHost::new(TemplateOutletHost::new());
        let item_list = GpuiHost::new(ItemListHost::default());

        let entity = cx.entity_id().as_u64();
        seed_bar.bind_entity_id(entity);
        chrome_header.bind_entity_id(entity);
        color_field.bind_entity_id(entity);
        asset_icon.bind_entity_id(entity);
        layout_shell.bind_entity_id(entity);
        named_slots_host.bind_entity_id(entity);
        io_parent.bind_entity_id(entity);
        io_child.bind_entity_id(entity);
        pipes.bind_entity_id(entity);
        two_way.bind_entity_id(entity);
        field_required.bind_entity_id(entity);
        field_validators.bind_entity_id(entity);
        event_payload.bind_entity_id(entity);
        template_outlet.bind_entity_id(entity);
        item_list.bind_entity_id(entity);

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Self {
            applied,
            last_propagated_seed: String::new(),
            focus_handle,
            seed_bar,
            chrome_header,
            color_field,
            color_picker,
            color_picker_armed: false,
            color_picker_was_open: false,
            asset_icon,
            layout_shell,
            named_slots_host,
            named_slots: NamedSlotsState::new(),
            io_parent,
            io_child,
            io_shared,
            pipes,
            two_way,
            field_required,
            field_validators,
            event_payload,
            template_outlet,
            item_list,
            active_panel: "chrome-header",
            // Match leptos default-open rail so hover sync is visible immediately.
            rail_expanded: true,
            file_index: 0,
            status: String::from("hover a panel"),
            panels_scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn set_panel(&mut self, panel_id: &'static str, from_hover: bool) {
        let changed = self.active_panel != panel_id;
        if !changed && from_hover {
            return;
        }
        if changed {
            self.active_panel = panel_id;
            self.file_index = default_file_index(panel_id);
        }
        self.status = if from_hover {
            "hover".into()
        } else {
            "nav".into()
        };
        if !from_hover && let Some(ix) = nav::panel_index(panel_id) {
            // Hash-anchor parity (leptos/tauri): pin the panel to the top of the
            // scroll viewport. `scroll_to_item` only ensures visibility and can
            // leave the target at the bottom.
            // Scroll child 0 is the hero; panels start at index 1.
            self.panels_scroll.scroll_to_top_of_item(ix + 1);
        }
    }

    fn sync_seed_effects(&mut self) {
        let seed = self.applied.borrow().clone();
        if seed == self.last_propagated_seed {
            return;
        }
        self.last_propagated_seed.clone_from(&seed);
        self.chrome_header.with_host_mut(|h| h.apply_seed(&seed));
        self.color_field.with_host_mut(|h| h.apply_seed(&seed));
        self.layout_shell.with_host_mut(|h| h.apply_seed(&seed));
        self.named_slots.apply_seed(&seed);
        {
            let mut shared = self.io_shared.borrow_mut();
            self.io_parent
                .with_host_mut(|h| h.apply_seed(&mut shared, &seed));
        }
        self.pipes.with_host_mut(|h| h.apply_seed(&seed));
        self.two_way.with_host_mut(|h| h.apply_seed(&seed));
        self.field_required.with_host_mut(|h| h.apply_seed(&seed));
        self.field_validators.with_host_mut(|h| h.apply_seed(&seed));
        self.template_outlet.with_host_mut(|h| h.apply_seed(&seed));
        self.item_list.with_host_mut(|h| h.apply_seed(&seed));
    }

    fn sync_io_pulse(&mut self) {
        if !self.io_shared.borrow().pending_mute_pulse {
            return;
        }
        self.io_shared.borrow_mut().pending_mute_pulse = false;
        if self.active_panel == "io-parent" {
            self.file_index = 3;
            self.status = String::from("event emitted · muteToggle");
        }
    }

    pub(super) fn rail_source(&self) -> Option<&'static str> {
        source_for(self.active_panel, self.file_index).map(|(_, f)| f.source)
    }

    pub(super) fn rail_lang(&self) -> ShowcaseLang {
        source_for(self.active_panel, self.file_index).map_or(ShowcaseLang::Html, |(_, f)| f.lang)
    }

    /// Leptos uses `pointerenter` on `.demo__panel[id]`. GPUI `on_hover` loses to child
    /// hitboxes (inputs/buttons), so hit-test scroll child bounds on every mouse move.
    pub(super) fn sync_hover_at(&mut self, pos: Point<Pixels>) {
        let viewport = self.panels_scroll.bounds();
        if viewport.size.width <= px(0.) || viewport.size.height <= px(0.) {
            return;
        }
        let offset = self.panels_scroll.offset();
        for (i, (id, _)) in nav::PANEL_NAV.iter().enumerate() {
            let Some(child) = self.panels_scroll.bounds_for_item(i + 1) else {
                continue;
            };
            // child_bounds are content-space; paint applies scroll offset.
            let painted = Bounds {
                origin: point(child.origin.x + offset.x, child.origin.y + offset.y),
                size: child.size,
            };
            if painted.contains(&pos) {
                self.set_panel(id, true);
                return;
            }
        }
    }

    /// Leptos color-field: document click outside the panel closes the swatch palette.
    pub(super) fn dismiss_color_palette_if_outside(&mut self, pos: Point<Pixels>) -> bool {
        let palette_open = self.color_field.with_host_mut(|h| h.palette_is_open());
        if !palette_open {
            return false;
        }
        let Some(ix) = nav::panel_index("color-field") else {
            return false;
        };
        let Some(child) = self.panels_scroll.bounds_for_item(ix + 1) else {
            return false;
        };
        let offset = self.panels_scroll.offset();
        let painted = Bounds {
            origin: point(child.origin.x + offset.x, child.origin.y + offset.y),
            size: child.size,
        };
        if painted.contains(&pos) {
            return false;
        }
        self.color_field
            .with_host_mut(crate::components::color_field::ColorFieldHost::dismiss_overlays);
        self.color_picker_armed = false;
        self.color_picker_was_open = false;
        true
    }
}

impl Focusable for DemoRoot {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DemoRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_seed_effects();
        self.sync_io_pulse();

        let code_text = self.rail_source().unwrap_or("").to_owned();
        let seed = self.applied.borrow().clone();
        let expanded = self.rail_expanded;
        let entity = cx.entity();

        div()
            .id("demo-root")
            .track_focus(&self.focus_handle)
            // Leptos: window keydown "m" toggles chrome_header mute.
            .on_action(cx.listener(|this, _: &ToggleMute, _window, cx| {
                this.chrome_header.with_host_mut(|h| {
                    let _ = h.call("toggleMute", &[]);
                });
                cx.notify();
            }))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(theme::BG))
            .text_color(rgb(theme::TEXT))
            .child(demo_decor(&seed))
            .child(self.demo_column(window, cx))
            // Separate absolute layers so the rail does not own a full-height hitbox
            // that blocks panel clicks (leptos uses pointer-events: none on the aside).
            .child(self.showcase_toggle(cx))
            .when(expanded, |root| {
                root.child(self.showcase_panel(cx, code_text))
            })
            .child(super::hover_probe::HoverProbe::new(entity))
    }
}

pub fn run() {
    gpui::application()
        .with_assets(gpui::assets::Assets)
        .run(|cx: &mut App| {
            gpui::init(cx);
            cx.bind_keys([KeyBinding::new("m", ToggleMute, None)]);
            // Restore size for un-maximize; Linux still needs EWMH maximize (see window_x11).
            let restore =
                Bounds::centered(None, size(px(WINDOW_RESTORE_W), px(WINDOW_RESTORE_H)), cx);
            gpui::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Maximized(restore)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("rangular demo".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    #[cfg(target_os = "linux")]
                    crate::window_x11::maximize_on_open(window);
                    #[cfg(not(target_os = "linux"))]
                    if !window.is_maximized() {
                        window.zoom_window();
                    }
                    cx.new(|cx| DemoRoot::new(window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
