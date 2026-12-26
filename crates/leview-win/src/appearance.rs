//! The accent colour of Windows, and its changes.

use std::io;

use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::core::IInspectable;

/// Tells of the accent colour while it exists.
pub struct AccentWatch {
    settings: UISettings,
    token: i64,
}

impl AccentWatch {
    /// Says which accent Windows has now, as `0xRRGGBB`, and again each time that its colours change. The later
    /// ones come from a thread of Windows. The first one takes some milliseconds, so it is not for the thread of
    /// the interface.
    pub fn start(tell: impl Fn(u32) + Send + 'static) -> io::Result<Self> {
        let settings = UISettings::new()?;
        tell(accent(&settings)?);
        let changed = TypedEventHandler::<UISettings, IInspectable>::new(move |settings, _| {
            if let Some(settings) = settings.as_ref() {
                tell(accent(settings)?);
            }
            Ok(())
        });
        let token = settings.ColorValuesChanged(&changed)?;
        Ok(Self { settings, token })
    }
}

impl Drop for AccentWatch {
    fn drop(&mut self) {
        let _ = self.settings.RemoveColorValuesChanged(self.token);
    }
}

fn accent(settings: &UISettings) -> windows::core::Result<u32> {
    let colour = settings.GetColorValue(UIColorType::Accent)?;
    Ok(u32::from_be_bytes([0, colour.R, colour.G, colour.B]))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::AccentWatch;

    #[test]
    fn windows_has_an_accent() {
        let (sender, told) = mpsc::channel();
        let watch = AccentWatch::start(move |accent| {
            let _ = sender.send(accent);
        })
        .unwrap();
        let accent = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(accent <= 0xFFFFFF);
        drop(watch);
    }
}
