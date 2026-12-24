//! What the macOS menu bar panel says and where it goes. Apart from the drawing
//! in `tray_macos`, so that it is tested on every system.

use hushy_engine::{Device, HotkeyAction, State, Status, TrayIcon};

/// Space kept between the panel and the edges of the screen.
const MARGIN: f64 = 8.0;
/// Space between the menu bar and the panel.
const GAP: f64 = 6.0;
/// What the engine reports for silence, in dB.
pub const SILENCE: f32 = -120.0;
/// How fast the level drops, in dB a second; it rises at once.
const FALL: f32 = 30.0;

/// The line under the noise switch.
#[derive(Debug, PartialEq)]
pub struct Detail {
    pub text: String,
    /// Whether the user must do something about it.
    pub attention: bool,
}

/// What needs attention, or else how to switch noise cancelling without the panel.
pub fn detail(state: &State) -> Detail {
    let trouble = match state.tray {
        TrayIcon::Error => Some(trouble(state).to_owned()),
        _ => state.warning.clone(),
    };
    if let Some(text) = trouble {
        return Detail {
            text,
            attention: true,
        };
    }
    let next = if state.noise { "off" } else { "on" };
    let text = match hotkey(state, HotkeyAction::Noise) {
        Some(keys) => format!("Press {keys} to turn {next}"),
        None => format!("Click to turn {next}"),
    };
    Detail {
        text,
        attention: false,
    }
}

/// Why apps hear nothing from Hushy: the headlines of `describe` in ui/status.ts.
fn trouble(state: &State) -> &'static str {
    let missing = |device: &Option<Device>, present: &[Device]| {
        device
            .as_ref()
            .is_some_and(|device| !present.iter().any(|d| d.id == device.id))
    };
    match state.status {
        Status::Failed if missing(&state.input, &state.inputs) => "Microphone disconnected",
        Status::Failed if missing(&state.output, &state.outputs) => "Output disconnected",
        Status::Failed => "Audio could not start",
        _ if state.cable.is_none() => "Virtual cable not found",
        _ if state.input.is_some() => "Choose an output",
        _ if state.output.is_some() => "Choose a microphone",
        _ => "Choose your devices",
    }
}

/// The keys of a hotkey as macOS menus show them, or `None` while they do nothing.
fn hotkey(state: &State, action: HotkeyAction) -> Option<String> {
    let hotkey = state.hotkeys.iter().find(|h| h.action == action)?;
    let symbol = |part| match part {
        "Ctrl" => "⌃",
        "Alt" => "⌥",
        "Shift" => "⇧",
        "Super" => "⌘",
        "Left" => "←",
        "Right" => "→",
        "Up" => "↑",
        "Down" => "↓",
        key => key,
    };
    hotkey
        .available
        .then(|| hotkey.keys.split('+').map(symbol).collect())
}

/// The level to show after `seconds`: up at once, and down slowly. `reading` is
/// `None` while no audio runs.
pub fn fall(shown: f32, reading: Option<f32>, seconds: f32) -> f32 {
    reading.map_or(SILENCE, |db| db.max(shown - FALL * seconds))
}

/// How much of the level bar is full, 0 to 1. The same scale as the window's
/// meters: -24 dB sits halfway, so speech gets the most room.
pub fn fullness(db: f32) -> f64 {
    let db = f64::from(db);
    let at = if db >= -24.0 {
        0.5 + (db + 24.0) / 48.0
    } else {
        (db + 60.0) / 72.0
    };
    at.clamp(0.0, 1.0)
}

/// The level in words, for VoiceOver.
pub fn level_words(running: bool, db: f32) -> String {
    if !running {
        "No input".to_owned()
    } else if db <= SILENCE {
        "Silent".to_owned()
    } else {
        format!("{} dB", db.round() as i32)
    }
}

/// A rectangle as AppKit has them: in points, `y` up from the bottom left.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where the panel's top left corner goes: under the left edge of the menu bar
/// icon, as menus open, then moved into `screen`, the part of the screen that
/// the menu bar and the Dock leave free.
pub fn place(icon: Area, screen: Area, width: f64) -> (f64, f64) {
    let left = screen.x + MARGIN;
    let right = (screen.x + screen.width - width - MARGIN).max(left);
    // Over a full screen app the menu bar slides in on top of the free part.
    let top = icon.y.min(screen.y + screen.height) - GAP;
    (icon.x.clamp(left, right), top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushy_engine::Hotkey;

    fn device(id: &str) -> Device {
        Device {
            id: id.into(),
            name: id.into(),
        }
    }

    /// Everything works: a microphone, and the cable as the output.
    fn working() -> State {
        State {
            inputs: vec![device("mic")],
            outputs: vec![device("cable")],
            input: Some(device("mic")),
            output: Some(device("cable")),
            cable: Some(device("cable")),
            status: Status::Running,
            tray: TrayIcon::On,
            noise: true,
            hotkeys: vec![Hotkey {
                action: HotkeyAction::Noise,
                keys: "Ctrl+Alt+N".into(),
                available: true,
            }],
            ..State::default()
        }
    }

    fn attention(state: &State) -> String {
        let detail = detail(state);
        assert!(detail.attention, "{detail:?}");
        detail.text
    }

    #[test]
    fn the_detail_names_the_hotkey_while_all_is_well() {
        let mut state = working();
        assert_eq!(
            detail(&state),
            Detail {
                text: "Press ⌃⌥N to turn off".into(),
                attention: false
            }
        );
        state.noise = false;
        assert_eq!(detail(&state).text, "Press ⌃⌥N to turn on");
    }

    #[test]
    fn a_hotkey_another_app_holds_is_not_named() {
        let mut state = working();
        state.hotkeys[0].available = false;
        assert_eq!(detail(&state).text, "Click to turn off");
        state.hotkeys.clear();
        assert_eq!(detail(&state).text, "Click to turn off");
    }

    #[test]
    fn a_hotkey_reads_as_in_macos_menus() {
        let mut state = working();
        state.hotkeys[0].keys = "Ctrl+Alt+Shift+Super+Left".into();
        assert_eq!(detail(&state).text, "Press ⌃⌥⇧⌘← to turn off");
    }

    #[test]
    fn a_warning_takes_the_place_of_the_hotkey() {
        let mut state = working();
        state.warning = Some("The microphone is slow".into());
        assert_eq!(attention(&state), "The microphone is slow");
    }

    #[test]
    fn a_failure_says_which_device_has_gone() {
        let mut state = working();
        state.tray = TrayIcon::Error;
        state.status = Status::Failed;
        state.warning = Some("a reason".into());
        assert_eq!(attention(&state), "Audio could not start");
        state.outputs.clear();
        assert_eq!(attention(&state), "Output disconnected");
        state.inputs.clear();
        assert_eq!(attention(&state), "Microphone disconnected");
    }

    #[test]
    fn a_first_start_says_what_to_choose() {
        let mut state = working();
        state.tray = TrayIcon::Error;
        state.status = Status::Idle;
        state.output = None;
        assert_eq!(attention(&state), "Choose an output");
        state.input = None;
        assert_eq!(attention(&state), "Choose your devices");
        state.output = Some(device("cable"));
        assert_eq!(attention(&state), "Choose a microphone");
        state.cable = None;
        assert_eq!(attention(&state), "Virtual cable not found");
    }

    #[test]
    fn the_level_rises_at_once_and_falls_slowly() {
        assert_eq!(fall(-60.0, Some(-10.0), 0.1), -10.0);
        assert_eq!(fall(-10.0, Some(-60.0), 0.1), -13.0);
        assert_eq!(fall(-10.0, None, 0.1), SILENCE);
    }

    #[test]
    fn the_level_bar_has_the_scale_of_the_window() {
        assert_eq!(fullness(SILENCE), 0.0);
        assert_eq!(fullness(-60.0), 0.0);
        assert_eq!(fullness(-24.0), 0.5);
        assert_eq!(fullness(0.0), 1.0);
        assert_eq!(fullness(6.0), 1.0);
    }

    #[test]
    fn the_level_is_said_in_words() {
        assert_eq!(level_words(false, -20.0), "No input");
        assert_eq!(level_words(true, SILENCE), "Silent");
        assert_eq!(level_words(true, -20.4), "-20 dB");
        assert_eq!(level_words(true, -0.2), "0 dB");
    }

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    /// 1512 × 982 points, with a 33 point menu bar and a Dock.
    const SCREEN: Area = Area {
        x: 0.0,
        y: 70.0,
        width: 1512.0,
        height: 879.0,
    };

    #[test]
    fn the_panel_opens_under_the_left_edge_of_the_icon() {
        let icon = area(900.0, 949.0, 30.0, 33.0);
        assert_eq!(place(icon, SCREEN, 300.0), (900.0, 943.0));
    }

    #[test]
    fn the_panel_stays_on_screen_near_the_right_edge() {
        let icon = area(1480.0, 949.0, 30.0, 33.0);
        assert_eq!(place(icon, SCREEN, 300.0).0, 1512.0 - 300.0 - 8.0);
    }

    #[test]
    fn the_panel_opens_on_the_screen_of_the_icon() {
        // A second screen to the left of the first, and lower.
        let screen = area(-1920.0, -200.0, 1920.0, 1055.0);
        let icon = area(-1930.0, 855.0, 30.0, 25.0);
        assert_eq!(place(icon, screen, 300.0), (-1912.0, 849.0));
    }

    #[test]
    fn the_panel_clears_a_menu_bar_over_a_full_screen_app() {
        let screen = area(0.0, 0.0, 1512.0, 982.0);
        let icon = area(900.0, 949.0, 30.0, 33.0);
        assert_eq!(place(icon, screen, 300.0).1, 943.0);
    }
}
