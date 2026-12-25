//! Where the picture of a video goes: a window inside the window of GPUI, below everything that GPUI paints
//! (architecture, section 5.4).

use std::io;

use gpui::Window;
use leview_core::picture::Size;
use leview_win::surface::Surface;

use crate::ui::frame::native_handle;
use crate::viewer::image::real_pixels;

pub struct VideoSurface {
    surface: Surface,
    size: Size,
}

impl VideoSurface {
    /// Covers the whole window. Nothing in the tests, whose windows are not of Windows.
    pub fn new(window: &Window) -> io::Result<Option<Self>> {
        let Some(parent) = native_handle(window) else {
            return Ok(None);
        };
        let size = real_pixels(window.viewport_size(), window);
        let surface = Surface::new(parent, size)?;
        Ok(Some(Self { surface, size }))
    }

    /// The number with which the worker draws in it.
    pub fn id(&self) -> i64 {
        self.surface.id()
    }

    /// Takes the size that the window has now. The worker follows by itself.
    pub fn follow(&mut self, window: &Window) -> io::Result<()> {
        let size = real_pixels(window.viewport_size(), window);
        if self.size != size {
            self.size = size;
            self.surface.resize(size)?;
        }
        Ok(())
    }
}
