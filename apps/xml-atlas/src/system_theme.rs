//! The desktop's light or dark preference, on Linux (`docs/spec/window.md`, WIN-2), and the
//! system's accent colour for Native (WIN-16): from the same portal on Linux, from the
//! registry on Windows, from AppKit on macOS.
//!
//! winit does not report the system theme on Linux, so egui would always fall back to dark.
//! The freedesktop settings portal knows it: `org.freedesktop.appearance` / `color-scheme`,
//! answered by GNOME, KDE and others. A background thread reads it once and then listens for
//! changes; without a session bus or a portal it reports nothing and the app falls back to
//! egui's default. On other systems winit reports the theme itself, and this module does
//! nothing.

use std::sync::mpsc::Receiver;

use egui::{Color32, Theme};

/// What the desktop said; only the portal on Linux says it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Desktop {
    /// Light or dark (WIN-2).
    Theme(Theme),
    /// The accent colour, or none (WIN-16).
    Accent(Option<Color32>),
}

/// Starts watching the desktop's preference. The receiver gets the theme and the accent at
/// once (if the portal answers) and again whenever they change; `repaint` wakes the window
/// for it.
pub fn watch(repaint: egui::Context) -> Option<Receiver<Desktop>> {
    imp::watch(repaint)
}

/// The accent colour Windows or macOS has (WIN-16); read when asked. `None` elsewhere, and
/// where the system has none. Windows: `AccentColor` in `HKCU\Software\Microsoft\Windows\DWM`.
/// macOS: `NSColor.controlAccentColor` in sRGB.
pub fn system_accent() -> Option<Color32> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSColor, NSColorSpace};
        let colour =
            NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        appkit_accent(
            colour.redComponent(),
            colour.greenComponent(),
            colour.blueComponent(),
        )
    }
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\DWM")
            .ok()?;
        key.get_value::<u32, _>("AccentColor").ok().map(from_abgr)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// A colour Windows stores as `0xAABBGGRR`; the alpha is ignored.
#[cfg_attr(not(windows), allow(dead_code))]
fn from_abgr(value: u32) -> Color32 {
    let [r, g, b, _] = value.to_le_bytes();
    Color32::from_rgb(r, g, b)
}

/// An accent colour as red, green and blue from 0 to 1 (the portal's `accent-color`, AppKit's
/// components); outside that, none.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
fn accent_of(r: f64, g: f64, b: f64) -> Option<Color32> {
    let channel = |v: f64| (0.0..=1.0).contains(&v).then(|| (v * 255.0).round() as u8);
    Some(Color32::from_rgb(channel(r)?, channel(g)?, channel(b)?))
}

/// AppKit's sRGB components. A hair outside 0 to 1 is rounding, not "no accent"; a value
/// that is not a number is none.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn appkit_accent(r: f64, g: f64, b: f64) -> Option<Color32> {
    let part = |v: f64| v.clamp(0.0, 1.0);
    accent_of(part(r), part(g), part(b))
}

/// The portal's `color-scheme` value: 1 prefers dark, 2 prefers light, 0 has no preference.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn theme_of(color_scheme: u32) -> Option<Theme> {
    match color_scheme {
        1 => Some(Theme::Dark),
        2 => Some(Theme::Light),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedValue, Value};

    use super::Desktop;

    const DESTINATION: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const INTERFACE: &str = "org.freedesktop.portal.Settings";
    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";
    const ACCENT: &str = "accent-color";

    pub fn watch(repaint: egui::Context) -> Option<Receiver<Desktop>> {
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("system-theme".into())
            .spawn(move || {
                if let Err(e) = run(&tx, &repaint) {
                    log::info!("system theme not available: {e}");
                }
            });
        spawned.ok().map(|_| rx)
    }

    fn run(tx: &Sender<Desktop>, repaint: &egui::Context) -> zbus::Result<()> {
        let connection = Connection::session()?;
        let proxy = Proxy::new(&connection, DESTINATION, PATH, INTERFACE)?;
        // Subscribe before reading, so a change in between is not missed.
        let changes = proxy.receive_signal("SettingChanged")?;
        if let Some(theme) = read(&proxy, KEY)
            .and_then(|v| scheme(&v))
            .and_then(super::theme_of)
        {
            send(tx, repaint, Desktop::Theme(theme));
        }
        if let Some(v) = read(&proxy, ACCENT) {
            send(tx, repaint, Desktop::Accent(accent(&v)));
        }
        for message in changes {
            let Ok((namespace, key, value)) =
                message.body().deserialize::<(String, String, OwnedValue)>()
            else {
                continue;
            };
            let said = match key.as_str() {
                _ if namespace != NAMESPACE => None,
                KEY => scheme(&value).and_then(super::theme_of).map(Desktop::Theme),
                ACCENT => Some(Desktop::Accent(accent(&value))),
                _ => None,
            };
            if let Some(said) = said
                && !send(tx, repaint, said)
            {
                break;
            }
        }
        Ok(())
    }

    /// The current value of `key`. `ReadOne` is the current portal method; older portals only
    /// have `Read`, which wraps the value in one more variant.
    fn read(proxy: &Proxy<'_>, key: &str) -> Option<OwnedValue> {
        if let Ok(v) = proxy.call::<_, _, OwnedValue>("ReadOne", &(NAMESPACE, key)) {
            return Some(v);
        }
        proxy
            .call::<_, _, OwnedValue>("Read", &(NAMESPACE, key))
            .ok()
    }

    /// Three doubles, red, green and blue, possibly inside one or two variants.
    fn accent(value: &Value<'_>) -> Option<egui::Color32> {
        match value {
            Value::Value(inner) => accent(inner),
            Value::Structure(s) => match s.fields() {
                [Value::F64(r), Value::F64(g), Value::F64(b)] => super::accent_of(*r, *g, *b),
                _ => None,
            },
            _ => None,
        }
    }

    /// A `u32`, possibly inside one or two variants.
    fn scheme(value: &Value<'_>) -> Option<u32> {
        match value {
            Value::U32(n) => Some(*n),
            Value::Value(inner) => scheme(inner),
            _ => None,
        }
    }

    /// False once the window is gone.
    fn send(tx: &Sender<Desktop>, repaint: &egui::Context, said: Desktop) -> bool {
        let ok = tx.send(said).is_ok();
        repaint.request_repaint();
        ok
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::sync::mpsc::Receiver;

    pub fn watch(_repaint: egui::Context) -> Option<Receiver<super::Desktop>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WIN-16: Windows' `0xAABBGGRR`, and the portal's doubles from 0 to 1.
    #[test]
    fn accent_values() {
        assert_eq!(from_abgr(0xffb8_5f00), Color32::from_rgb(0x00, 0x5f, 0xb8));
        assert_eq!(from_abgr(0x0000_d7ff), Color32::from_rgb(0xff, 0xd7, 0x00));
        assert_eq!(
            accent_of(0.0, 0.5, 1.0),
            Some(Color32::from_rgb(0, 128, 255))
        );
        assert_eq!(accent_of(-1.0, 0.5, 1.0), None);
        assert_eq!(accent_of(0.2, 1.5, 0.0), None);
        assert_eq!(accent_of(f64::NAN, 0.0, 0.0), None);
    }

    /// WIN-16: AppKit's components may be a hair outside 0 to 1 and still give the colour.
    #[test]
    fn appkit_components_are_rounded_into_range() {
        assert_eq!(
            appkit_accent(0.0, 0.478, 1.000_000_1),
            Some(Color32::from_rgb(0, 122, 255))
        );
        assert_eq!(
            appkit_accent(-0.000_000_1, 0.0, 0.0),
            Some(Color32::from_rgb(0, 0, 0))
        );
        assert_eq!(appkit_accent(f64::NAN, 0.0, 0.0), None);
    }

    #[test]
    fn portal_values() {
        assert_eq!(theme_of(1), Some(Theme::Dark));
        assert_eq!(theme_of(2), Some(Theme::Light));
        assert_eq!(theme_of(0), None);
        assert_eq!(theme_of(7), None);
    }
}
