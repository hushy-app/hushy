//! The tray (Windows) or menu bar (macOS) icon and the popup it opens. Both are
//! clients of the engine: the icon shows what `State::tray` says, and the popup
//! sends commands like the window does.

use std::time::Duration;

use hushy_engine::{State, TrayIcon as Shown};

use tauri::AppHandle;
use tauri::image::Image;
use tauri::tray::TrayIconBuilder;

#[cfg(target_os = "macos")]
use crate::tray_macos as popup;
#[cfg(not(target_os = "macos"))]
use crate::tray_webview as popup;

pub const ID: &str = "hushy";
/// A click on the icon that took the focus from the popup has closed it already;
/// it must not open it again.
pub const REOPEN_AFTER: Duration = Duration::from_millis(300);

/// The sizes the brand kit draws the tray icon in, in pixels.
const SIZES: [u32; 5] = [16, 20, 24, 32, 44];

macro_rules! drawings {
    ($color:literal, $state:literal) => {
        [
            include_bytes!(concat!(
                "../../brand/kit/tray/tray-",
                $color,
                $state,
                "-16.png"
            )),
            include_bytes!(concat!(
                "../../brand/kit/tray/tray-",
                $color,
                $state,
                "-20.png"
            )),
            include_bytes!(concat!(
                "../../brand/kit/tray/tray-",
                $color,
                $state,
                "-24.png"
            )),
            include_bytes!(concat!(
                "../../brand/kit/tray/tray-",
                $color,
                $state,
                "-32.png"
            )),
            include_bytes!(concat!(
                "../../brand/kit/tray/tray-",
                $color,
                $state,
                "-44.png"
            )),
        ]
    };
}

/// For light taskbars, and the macOS menu bar as template images.
static BLACK: [[&[u8]; 5]; 4] = [
    drawings!("black", ""),
    drawings!("black", "-muted"),
    drawings!("black", "-bypass"),
    drawings!("black", "-error"),
];
/// For dark taskbars.
static WHITE: [[&[u8]; 5]; 4] = [
    drawings!("white", ""),
    drawings!("white", "-muted"),
    drawings!("white", "-bypass"),
    drawings!("white", "-error"),
];

/// What the icon shows now, so that nothing is redrawn needlessly.
#[derive(Clone, PartialEq)]
struct Drawn {
    shown: Shown,
    black: bool,
    size: usize,
    tooltip: String,
}

/// Draws the icon. Owned by the one thread that draws, so no lock is held while
/// the tray calls wait for the main thread.
pub struct Painter {
    drawn: Drawn,
}

/// Puts the icon in the tray, showing `state`.
pub fn create(app: &AppHandle, state: &State) -> tauri::Result<Painter> {
    popup::create(app);
    let drawn = drawing(app, state);
    TrayIconBuilder::with_id(ID)
        // A template on macOS, which recolors it for the menu bar.
        .icon_templated(image(&drawn)?)
        .tooltip(&drawn.tooltip)
        .on_tray_icon_event(|icon, event| popup::icon_event(icon.app_handle(), event))
        .build(app)?;
    Ok(Painter { drawn })
}

impl Painter {
    /// Shows `state` in the icon, and follows the taskbar's light or dark theme.
    /// Waits for the main thread, so it must not be called from it.
    pub fn show(&mut self, app: &AppHandle, state: &State) {
        let drawn = drawing(app, state);
        if self.drawn == drawn {
            return;
        }
        let Some(icon) = app.tray_by_id(ID) else {
            return;
        };
        // Failing leaves the last icon, which the next change tries again.
        if let Ok(image) = image(&drawn)
            && icon.set_icon_templated(Some(image)).is_ok()
        {
            let _ = icon.set_tooltip(Some(&drawn.tooltip));
            self.drawn = drawn;
        }
    }
}

fn drawing(app: &AppHandle, state: &State) -> Drawn {
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map_or(1.0, |monitor| monitor.scale_factor());
    Drawn {
        shown: state.tray,
        black: cfg!(target_os = "macos") || light_taskbar(),
        size: drawing_size(icon_pixels(scale)),
        tooltip: tooltip(state),
    }
}

fn image(drawn: &Drawn) -> tauri::Result<Image<'static>> {
    let set = if drawn.black { &BLACK } else { &WHITE };
    let index = match drawn.shown {
        Shown::On => 0,
        Shown::Muted => 1,
        Shown::Bypass => 2,
        Shown::Error => 3,
    };
    Image::from_bytes(set[index][drawn.size])
}

/// How many pixels across the system draws the icon.
fn icon_pixels(scale: f64) -> f64 {
    // The menu bar is 22 points high, and most Macs draw 2 pixels to a point.
    if cfg!(target_os = "macos") {
        44.0
    } else {
        16.0 * scale
    }
}

/// The smallest drawing at least as big as the icon, so that the system only
/// ever makes it smaller.
fn drawing_size(pixels: f64) -> usize {
    SIZES
        .iter()
        .position(|&size| f64::from(size) >= pixels.round())
        .unwrap_or(SIZES.len() - 1)
}

/// Says in words what the icon shows by shape.
pub fn tooltip(state: &State) -> String {
    let said = match state.tray {
        Shown::On if state.noise => "Noise cancelling on",
        Shown::On => "Noise cancelling off",
        Shown::Muted => "Microphone muted",
        Shown::Bypass => "Bypass on",
        Shown::Error => "! Needs attention. Click to see why",
    };
    format!("Hushy: {said}")
}

#[cfg(windows)]
fn light_taskbar() -> bool {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_u32("SystemUsesLightTheme"))
        .is_ok_and(|light| light == 1)
}

#[cfg(not(windows))]
fn light_taskbar() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_drawing_is_never_enlarged() {
        assert_eq!(SIZES[drawing_size(16.0)], 16);
        assert_eq!(SIZES[drawing_size(20.0)], 20);
        // 125%, 150% and 200% display scaling.
        assert_eq!(SIZES[drawing_size(16.0 * 1.25)], 20);
        assert_eq!(SIZES[drawing_size(16.0 * 1.5)], 24);
        assert_eq!(SIZES[drawing_size(16.0 * 2.0)], 32);
        assert_eq!(SIZES[drawing_size(16.0 * 3.0)], 44);
    }

    #[test]
    fn every_state_and_size_has_a_drawing_in_both_colors() {
        for set in [&BLACK, &WHITE] {
            for (state, drawings) in set.iter().enumerate() {
                for (size, png) in drawings.iter().enumerate() {
                    let image = Image::from_bytes(png).unwrap();
                    assert_eq!(image.width(), SIZES[size], "state {state}");
                    assert_eq!(image.height(), SIZES[size], "state {state}");
                }
            }
        }
    }

    #[test]
    fn the_states_are_different_drawings() {
        for size in 0..SIZES.len() {
            let mut seen: Vec<&[u8]> = WHITE.iter().map(|set| set[size]).collect();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), 4);
        }
    }

    #[test]
    fn the_tooltip_says_the_state_in_words() {
        let state = |tray, noise| State {
            tray,
            noise,
            ..State::default()
        };
        assert_eq!(
            tooltip(&state(Shown::On, true)),
            "Hushy: Noise cancelling on"
        );
        assert_eq!(
            tooltip(&state(Shown::On, false)),
            "Hushy: Noise cancelling off"
        );
        assert_eq!(
            tooltip(&state(Shown::Muted, true)),
            "Hushy: Microphone muted"
        );
        assert_eq!(tooltip(&state(Shown::Bypass, true)), "Hushy: Bypass on");
        assert!(tooltip(&state(Shown::Error, true)).starts_with("Hushy: !"));
    }
}
