//! Linux X11 helpers (from InterQuota): GPUI `WindowBounds::Maximized` alone is not enough.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask},
    rust_connection::RustConnection,
};

pub struct X11Window {
    connection: RustConnection,
    root: u32,
    window: u32,
}

impl X11Window {
    pub fn new(window: &Window) -> Result<Option<Self>, String> {
        let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
        let RawWindowHandle::Xcb(handle) = handle.as_raw() else {
            return Ok(None);
        };
        let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let root = connection.setup().roots[screen].root;
        Ok(Some(Self {
            connection,
            root,
            window: handle.window.get(),
        }))
    }

    fn atom(&self, name: &[u8]) -> Result<u32, String> {
        Ok(self
            .connection
            .intern_atom(false, name)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?
            .atom)
    }

    /// EWMH `_NET_WM_STATE` request: action 0 removes, 1 adds.
    fn change_state(&self, add: bool, first: &[u8], second: Option<&[u8]>) -> Result<(), String> {
        let second = second.map_or(Ok(0), |name| self.atom(name))?;
        let message = ClientMessageEvent::new(
            32,
            self.window,
            self.atom(b"_NET_WM_STATE")?,
            [u32::from(add), self.atom(first)?, second, 1, 0],
        );
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        self.connection.flush().map_err(|error| error.to_string())
    }

    pub fn maximize(&self) -> Result<(), String> {
        self.change_state(
            true,
            b"_NET_WM_STATE_MAXIMIZED_VERT",
            Some(b"_NET_WM_STATE_MAXIMIZED_HORZ"),
        )
    }
}

/// Maximize on open: X11 EWMH first, then GPUI `zoom_window` if needed.
pub fn maximize_on_open(window: &Window) {
    let mut maximized = false;
    match X11Window::new(window) {
        Ok(Some(x11)) => match x11.maximize() {
            Ok(()) => maximized = true,
            Err(error) => eprintln!("Could not maximize X11 window: {error}"),
        },
        Ok(None) => {}
        Err(error) => eprintln!("Could not access X11 window: {error}"),
    }
    if !maximized {
        window.zoom_window();
    }
}
