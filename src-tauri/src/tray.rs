//! The tray (Windows) or menu bar (macOS) icon and the popup it opens. Both are
//! clients of the engine: the icon shows what `State::tray` says, and the popup
//! sends commands like the window does.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use hushy_engine::{State, TrayIcon as Shown};

use crate::lock::LockExt;
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

/// The popup's window label, which `capabilities/default.json` also names.
pub const POPUP: &str = "tray";
const ID: &str = "hushy";
/// The popup's size, as designed.
const POPUP_SIZE: (f64, f64) = (264.0, 368.0);
/// Space kept between the popup and the edge of the screen or the taskbar.
const MARGIN: f64 = 8.0;
/// A click on the icon that took the focus from the popup has closed it already;
/// it must not open it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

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

/// When the popup last closed by losing the focus. Held only to read or write
/// it, never while calling into a window or the tray.
#[derive(Default)]
struct PopupClosedAt(Mutex<Option<Instant>>);

/// Draws the icon. Owned by the one thread that draws, so no lock is held while
/// the tray calls wait for the main thread.
pub struct Painter {
    drawn: Drawn,
}

/// Puts the icon in the tray, showing `state`.
pub fn create(app: &AppHandle, state: &State) -> tauri::Result<Painter> {
    app.manage(PopupClosedAt::default());
    // Ready before the first click. Failing here only means the first click builds it.
    if let Err(error) = build_popup(app) {
        eprintln!("could not build the tray popup: {error}");
    }
    let drawn = drawing(app, state);
    TrayIconBuilder::with_id(ID)
        // A template on macOS, which recolors it for the menu bar.
        .icon_templated(image(&drawn)?)
        .tooltip(&drawn.tooltip)
        .on_tray_icon_event(|icon, event| {
            // A left click opens the window; a right click opens the popup, which
            // holds everything a menu would, up and to the right of the cursor.
            if let TrayIconEvent::Click {
                position,
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                // Building a window in an event handler can deadlock on Windows.
                let app = icon.app_handle().clone();
                match button {
                    MouseButton::Left => crate::open_window_soon(&app),
                    MouseButton::Right => {
                        std::thread::spawn(move || toggle_popup(&app, position));
                    }
                    _ => {}
                }
            }
        })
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

/// A right click on the icon: shows the popup at the cursor, or hides it if it
/// is open. The popup is built once, hidden, so that it opens at once; a window
/// built on each click took long enough that a second click found it half open
/// and closed it again.
fn toggle_popup(app: &AppHandle, cursor: PhysicalPosition<f64>) {
    let popup = match app.get_webview_window(POPUP) {
        Some(popup) => popup,
        None => match build_popup(app) {
            Ok(popup) => popup,
            Err(error) => return eprintln!("could not build the tray popup: {error}"),
        },
    };
    if popup.is_visible().unwrap_or(false) {
        let _ = popup.hide();
        return;
    }
    // A click on the icon that took the focus from the popup has hidden it
    // already; it must not open again.
    let closed_at = *app.state::<PopupClosedAt>().0.lock_ok();
    if closed_at.is_some_and(|at| at.elapsed() < REOPEN_AFTER) {
        return;
    }
    // A failed move is not worth a popup that never shows.
    if let Some(position) = popup_position(app, cursor) {
        let _ = popup.set_position(position);
    }
    let _ = popup.show();
    let _ = popup.set_focus();
}

/// Both windows share one WebView2, so they must be given the same arguments (this
/// is also in tauri.conf.json). The first two are Tauri's own defaults; the last lets
/// the pages play the sound of a global hotkey, which no click ever came before.
#[cfg(windows)]
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required";

/// Builds the popup, hidden, with its page loading. Hidden, not closed, when it
/// loses the focus, so that the next click shows it at once.
fn build_popup(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, POPUP, WebviewUrl::App("tray.html".into()))
        .title("Hushy")
        .inner_size(POPUP_SIZE.0, POPUP_SIZE.1)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false);
    #[cfg(windows)]
    let builder = builder.additional_browser_args(BROWSER_ARGS);
    let popup = builder.build()?;
    let (handle, window) = (app.clone(), popup.clone());
    popup.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            *handle.state::<PopupClosedAt>().0.lock_ok() = Some(Instant::now());
            let _ = window.hide();
        }
    });
    Ok(popup)
}

fn popup_position(app: &AppHandle, cursor: PhysicalPosition<f64>) -> Option<PhysicalPosition<i32>> {
    let primary = app.primary_monitor().ok().flatten()?;
    let monitor = app
        .monitor_from_point(cursor.x, cursor.y)
        .ok()
        .flatten()
        .unwrap_or(primary);
    let area = monitor.work_area();
    let area = (
        f64::from(area.position.x),
        f64::from(area.position.y),
        f64::from(area.size.width),
        f64::from(area.size.height),
    );
    let (x, y) = place((cursor.x, cursor.y), area, monitor.scale_factor());
    Some(PhysicalPosition::new(x.round() as i32, y.round() as i32))
}

/// Where the popup's top left corner goes: its bottom left corner at the cursor,
/// so it opens up and to the right, then moved into the part of the screen the
/// taskbar or menu bar leaves free. A cursor on a bottom taskbar puts it just
/// above it; near the right edge it opens to the left of the cursor instead.
/// `area` is x, y, width and height; all in physical pixels.
pub fn place(cursor: (f64, f64), area: (f64, f64, f64, f64), scale: f64) -> (f64, f64) {
    let (width, height) = (POPUP_SIZE.0 * scale, POPUP_SIZE.1 * scale);
    let margin = MARGIN * scale;
    let fit = |at: f64, start: f64, room: f64, size: f64| {
        let lowest = start + margin;
        let highest = (start + room - size - margin).max(lowest);
        at.clamp(lowest, highest)
    };
    (
        fit(cursor.0, area.0, area.2, width),
        fit(cursor.1 - height, area.1, area.3, height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_opens_up_and_right_of_the_cursor_above_a_bottom_taskbar() {
        // 1920 × 1080 at 100%, a 48 px taskbar; the cursor is on an icon in it.
        let (x, y) = place((1500.0, 1056.0), (0.0, 0.0, 1920.0, 1032.0), 1.0);
        assert_eq!((x, y), (1500.0, 1032.0 - 368.0 - 8.0));
    }

    #[test]
    fn the_popup_opens_left_of_the_cursor_near_the_right_edge() {
        let (x, _) = place((1900.0, 1056.0), (0.0, 0.0, 1920.0, 1032.0), 1.0);
        assert_eq!(x, 1920.0 - 264.0 - 8.0);
    }

    #[test]
    fn the_popup_sits_right_above_the_cursor_in_open_space() {
        let (x, y) = place((600.0, 700.0), (0.0, 0.0, 1920.0, 1032.0), 1.0);
        assert_eq!((x, y), (600.0, 700.0 - 368.0));
    }

    #[test]
    fn the_popup_sits_below_the_menu_bar() {
        // A 2× screen 3024 wide, with a 74 px menu bar, and the cursor in it.
        let (x, y) = place((2600.0, 37.0), (0.0, 74.0, 3024.0, 1890.0), 2.0);
        assert_eq!((x, y), (3024.0 - 528.0 - 16.0, 74.0 + 16.0));
    }

    #[test]
    fn the_popup_sits_beside_a_left_taskbar() {
        let (x, y) = place((24.0, 900.0), (48.0, 0.0, 1872.0, 1080.0), 1.0);
        assert_eq!((x, y), (56.0, 900.0 - 368.0));
    }

    #[test]
    fn the_popup_scales_with_the_screen() {
        let (x, y) = place((3000.0, 2112.0), (0.0, 0.0, 3840.0, 2064.0), 1.5);
        assert_eq!((x, y), (3000.0, 2064.0 - 552.0 - 12.0));
    }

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
