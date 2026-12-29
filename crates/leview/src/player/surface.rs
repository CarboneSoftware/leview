//! Where the picture of a video goes: a window inside the window of GPUI, below everything that GPUI paints
//! (architecture, section 5.4).

use std::io;

use gpui::{Bounds, Pixels, Point, Window, px, size};
use leview_core::picture::Size;
use leview_win::surface::Surface;

use crate::ui::frame::native_handle;
use crate::viewer::image::real_pixels;

pub struct VideoSurface {
    surface: Surface,
    /// Its left and its top, in real pixels.
    place: [i32; 2],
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
        Ok(Some(Self {
            surface,
            place: [0, 0],
            size,
        }))
    }

    /// The number with which the worker draws in it.
    pub fn id(&self) -> i64 {
        self.surface.id()
    }

    /// Takes the size that the window has now, except the width `beside` at its right. The worker follows by itself.
    pub fn follow(&mut self, beside: f32, window: &Window) -> io::Result<()> {
        let whole = window.viewport_size();
        let size = size(whole.width - px(beside), whole.height);
        self.cover(Bounds::new(Point::default(), size), window)
    }

    /// Takes a part of the window.
    pub fn cover(&mut self, part: Bounds<Pixels>, window: &Window) -> io::Result<()> {
        let scale = window.scale_factor();
        let real = |side: Pixels| (f32::from(side) * scale).round() as i32;
        let place = [part.left(), part.top()].map(real);
        let size = real_pixels(part.size, window);
        if (self.place, self.size) != (place, size) {
            (self.place, self.size) = (place, size);
            self.surface.place(place, size)?;
        }
        Ok(())
    }
}
