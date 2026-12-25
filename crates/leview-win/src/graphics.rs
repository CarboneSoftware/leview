//! The graphics card.

use std::io;
use std::sync::mpsc::{self, Sender};
use std::thread;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
};

/// Keeps the driver of the graphics card in memory while it exists.
pub struct Driver {
    _in_use: Sender<()>,
}

impl Driver {
    /// Starts to load it and does not wait. The first use in a process takes most of a second on some
    /// computers, and the ones after it nothing.
    pub fn load() -> io::Result<Self> {
        let (in_use, end) = mpsc::channel::<()>();
        thread::Builder::new()
            .name("graphics driver".to_owned())
            .spawn(move || {
                let mut device = None;
                // SAFETY: the only address given is that of `device`, which outlives the call.
                let _ = unsafe {
                    D3D11CreateDevice(
                        None,
                        D3D_DRIVER_TYPE_HARDWARE,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        None,
                    )
                };
                // It ends when the other side is dropped. Without a card, whoever needs it will say so.
                let _ = end.recv();
                drop(device);
            })?;
        Ok(Self { _in_use: in_use })
    }
}
