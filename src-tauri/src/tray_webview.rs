//! The popup the tray icon opens on Windows and Linux: a small frameless window
//! with a page of its own, `ui/tray.html`. macOS has a native panel instead.

use std::sync::Mutex;
use std::time::Instant;

use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::lock::LockExt;
use crate::tray::REOPEN_AFTER;

/// The popup's window label, which `capabilities/default.json` also names.
pub const POPUP: &str = "tray";
/// The popup's size, as designed.
const POPUP_SIZE: (f64, f64) = (264.0, 368.0);
/// Space kept between the popup and the edge of the screen or the taskbar.
const MARGIN: f64 = 8.0;
/// When the popup last closed by losing the focus. Held only to read or write
/// it, never while calling into a window or the tray.
#[derive(Default)]
struct PopupClosedAt(Mutex<Option<Instant>>);

/// Builds the popup before the first click. Failing here only means the first
/// click builds it.
pub fn create(app: &AppHandle) {
    app.manage(PopupClosedAt::default());
    if let Err(error) = build_popup(app) {
        eprintln!("could not build the tray popup: {error}");
    }
}

/// A left click opens the window; a right click opens the popup, which holds
/// everything a menu would, up and to the right of the cursor.
pub fn icon_event(app: &AppHandle, event: TrayIconEvent) {
    let TrayIconEvent::Click {
        position,
        button,
        button_state: MouseButtonState::Up,
        ..
    } = event
    else {
        return;
    };
    // Building a window in an event handler can deadlock on Windows.
    let app = app.clone();
    match button {
        MouseButton::Left => crate::open_window_soon(&app),
        MouseButton::Right => {
            std::thread::spawn(move || toggle_popup(&app, position));
        }
        _ => {}
    }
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

/// Both windows share one WebView2, so they must be given the same arguments as in
/// tauri.conf.json: with others, the second window fails to open. The first two turn
/// off browser features Hushy does not use; the last lets the pages play the sound of
/// a global hotkey, which no click ever came before.
#[cfg(windows)]
const BROWSER_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required";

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

    #[cfg(windows)]
    #[test]
    fn both_windows_have_the_same_browser_arguments() {
        let config = include_str!("../tauri.conf.json");
        let argument = format!("\"additionalBrowserArgs\": \"{BROWSER_ARGS}\"");
        assert!(config.contains(&argument));
    }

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
}
