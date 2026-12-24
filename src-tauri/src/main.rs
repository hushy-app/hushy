//! The window and the tray: clients of the engine's control interface, with no
//! audio logic of their own. Hushy keeps running in the tray with no window open.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod lock;
mod splash;
mod tray;
#[cfg(target_os = "macos")]
mod tray_macos;
#[cfg(any(target_os = "macos", test))]
mod tray_panel;
#[cfg(not(target_os = "macos"))]
mod tray_webview;

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use hushy_engine::{Command, Devices, Engine, InputLevel, Meters, State, SystemDevices};
use tauri::{
    AppHandle, Emitter, EventTarget, Manager, RunEvent, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

use crate::lock::LockExt;

/// The main window's label, as in tauri.conf.json.
const MAIN: &str = "main";
/// Given when the computer starts Hushy: it starts in the tray, without the window.
const BACKGROUND: &str = "--background";

#[tauri::command]
fn state(engine: tauri::State<Mutex<Engine>>) -> State {
    engine.lock_ok().state()
}

/// Whether a window may send this command itself. Commands that carry a file
/// path are not: the page must not choose which file Hushy reads or writes.
/// Those paths only come from the file dialog, in `export_preset` and
/// `import_preset`.
fn from_window(command: &Command) -> bool {
    !matches!(
        command,
        Command::ExportPreset { .. } | Command::ImportPreset(_)
    )
}

#[tauri::command]
fn send(
    app: AppHandle,
    window: tauri::Window,
    engine: tauri::State<Mutex<Engine>>,
    command: Command,
) -> State {
    let mut engine = engine.lock_ok();
    if !from_window(&command) {
        return engine.state();
    }
    engine.send(command);
    let state = engine.state();
    changed(&app, &state, Some(window.label()), true);
    state
}

/// A state to show in the tray icon and, if `emit`, in the windows other than
/// `from`, which has it as its answer.
struct Change {
    state: State,
    from: Option<String>,
    emit: bool,
}

/// Queues a change for `show_changes`. Called with the engine locked, so
/// changes queue in the order the engine made them; sending never waits.
fn changed(app: &AppHandle, state: &State, from: Option<&str>, emit: bool) {
    let change = Change {
        state: state.clone(),
        from: from.map(str::to_owned),
        emit,
    };
    // Failing only means Hushy is ending.
    let _ = app.state::<Sender<Change>>().send(change);
}

/// Shows the changes on a thread of its own, holding no lock: the tray and the
/// windows wait for the main thread, which takes the engine's lock for commands.
/// Changes that queued up meanwhile are shown at once, as the newest.
fn show_changes(app: AppHandle, mut painter: tray::Painter, changes: Receiver<Change>) {
    while let Ok(first) = changes.recv() {
        let mut latest = first.state;
        // The window that has every emitted change as its answer, if one does.
        let mut skip: Option<Option<String>> = first.emit.then_some(first.from);
        for change in changes.try_iter() {
            latest = change.state;
            if change.emit {
                skip = match skip {
                    Some(from) if from != change.from => Some(None),
                    None => Some(change.from),
                    same => same,
                };
            }
        }
        painter.show(&app, &latest);
        let Some(skip) = skip else {
            continue;
        };
        for label in app.webview_windows().into_keys() {
            if Some(&label) != skip.as_ref() {
                // Failing only means the window has just closed.
                let _ = app.emit_to(EventTarget::WebviewWindow { label }, "state", &latest);
            }
        }
        #[cfg(target_os = "macos")]
        tray_macos::refresh(&app);
    }
}

/// Opens the window, or brings it to the front.
fn open_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let config = app.config().app.windows.iter().find(|w| w.label == MAIN);
    let built = config.map(|config| {
        let window = WebviewWindowBuilder::from_config(app, config)?
            .initialization_script(splash::script(app))
            .build();
        window.inspect(|_| splash::opened(app))
    });
    if let Some(Err(error)) = built {
        eprintln!("could not open the window: {error}");
    }
}

/// From an event handler, where building a window can deadlock on Windows.
fn open_window_soon(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || open_window(&app));
}

/// From the tray popup. Async, as building a window in a sync command can
/// deadlock on Windows.
#[cfg(not(target_os = "macos"))]
#[tauri::command]
async fn open_hushy(app: AppHandle) {
    if let Some(popup) = app.get_webview_window(tray_webview::POPUP) {
        let _ = popup.hide();
    }
    open_window(&app);
}

/// From the tray popup: stops the audio, gives apps their default microphone
/// back (on `RunEvent::Exit`) and ends Hushy.
#[cfg(not(target_os = "macos"))]
#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Whether the computer starts Hushy when the user signs in.
#[tauri::command]
fn start_with_computer(app: AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

/// For the current user only, so it needs no administrator rights.
#[tauri::command]
fn set_start_with_computer(app: AppHandle, on: bool) -> Result<bool, String> {
    let autostart = app.autolaunch();
    let changed = if on {
        autostart.enable()
    } else {
        autostart.disable()
    };
    changed.map_err(|error| error.to_string())?;
    autostart.is_enabled().map_err(|error| error.to_string())
}

/// Asks where to save a preset, then has the engine write it there.
/// Async, so the dialog waits on a thread of its own and not the window's.
#[tauri::command]
async fn export_preset(
    app: AppHandle,
    window: tauri::Window,
    engine: tauri::State<'_, Mutex<Engine>>,
    id: String,
) -> Result<Option<State>, String> {
    let presets = engine.lock_ok().state().presets;
    let name = presets.iter().find(|p| p.id == id).map(|p| p.name.clone());
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Export preset")
        .set_file_name(format!("{}.json", name.unwrap_or_default()))
        .add_filter("Hushy preset", &["json"])
        .blocking_save_file();
    send_path(&app, &window, &engine, picked, |path| {
        Command::ExportPreset { id, path }
    })
}

/// Asks for a preset file, then has the engine add it.
#[tauri::command]
async fn import_preset(
    app: AppHandle,
    window: tauri::Window,
    engine: tauri::State<'_, Mutex<Engine>>,
) -> Result<Option<State>, String> {
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Import preset")
        .add_filter("Hushy preset", &["json"])
        .blocking_pick_file();
    send_path(&app, &window, &engine, picked, Command::ImportPreset)
}

/// Sends the command for a picked file. Nothing picked changes nothing, and
/// gives `None`, so the window can tell a cancel from a success.
fn send_path(
    app: &AppHandle,
    window: &tauri::Window,
    engine: &Mutex<Engine>,
    picked: Option<tauri_plugin_dialog::FilePath>,
    command: impl FnOnce(std::path::PathBuf) -> Command,
) -> Result<Option<State>, String> {
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|error| error.to_string())?;
    let mut engine = engine.lock_ok();
    engine.send(command(path));
    let state = engine.state();
    changed(app, &state, Some(window.label()), true);
    Ok(Some(state))
}

/// Asked for 30 times a second by the window and the tray popup while they show.
#[tauri::command]
fn meters(engine: tauri::State<Mutex<Engine>>) -> Meters {
    engine.lock_ok().meters()
}

/// Asked for 30 times a second by Setup while it shows the microphones.
#[tauri::command]
fn input_levels(engine: tauri::State<Mutex<Engine>>) -> Vec<InputLevel> {
    engine.lock_ok().input_levels()
}

/// Opens the virtual cable's download page in the browser: VB-CABLE's on
/// Windows and BlackHole's on macOS. Hushy installs neither itself on macOS,
/// and goes online only through a page the user chose to open.
#[tauri::command]
fn open_cable_download() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let (program, url) = ("explorer", "https://vb-audio.com/Cable/");
    #[cfg(target_os = "macos")]
    let (program, url) = ("open", "https://existential.audio/blackhole/");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let (program, url) = ("xdg-open", "https://vb-audio.com/Cable/");
    std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

/// The project page, which the app's About links to.
const PROJECT_PAGE: &str = "https://github.com/hushy-app/hushy";

/// Opens the project page in the browser.
#[tauri::command]
fn open_project_page() -> Result<(), String> {
    open_with_system(PROJECT_PAGE)
}

/// Opens the file of third-party licenses, which the installer puts next to
/// the app, in whatever opens text files.
#[tauri::command]
fn open_licenses(app: AppHandle) -> Result<(), String> {
    let path = app
        .path()
        .resolve(
            "THIRD_PARTY_LICENSES.txt",
            tauri::path::BaseDirectory::Resource,
        )
        .map_err(|error| error.to_string())?;
    // Windows paths from Tauri can carry the `\\?\` prefix, which Explorer does not take.
    let path = path.to_string_lossy();
    open_with_system(path.strip_prefix(r"\\?\").unwrap_or(&path))
}

/// Has the system open a web address or a file in the program the user chose for it.
fn open_with_system(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(target)
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Opens the system's microphone privacy page, where the user allows Hushy.
#[tauri::command]
fn open_microphone_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let (program, url) = (
        "open",
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
    );
    #[cfg(target_os = "windows")]
    let (program, url) = ("explorer", "ms-settings:privacy-microphone");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    return Err("Not available on this system".into());
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Lets the engine look after its devices once a second, and tells the tray
/// and the windows what that changed. The tray icon also follows the taskbar's
/// theme, which can change at any time.
fn watch(app: AppHandle) {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let engine = app.state::<Mutex<Engine>>();
        let mut engine = engine.lock_ok();
        let before = engine.state();
        engine.send(Command::Watch);
        let after = engine.state();
        // Unchanged, it still lets the icon follow the theme.
        changed(&app, &after, None, before != after);
    }
}

/// Matches `identifier` in tauri.conf.json, which names the settings folder.
const IDENTIFIER: &str = "io.github.hubertsangil.hushy";

/// Answers the installer's and uninstaller's questions without opening a window.
fn installer_task(task: &str) -> Option<i32> {
    match task {
        "--has-cable" => {
            let found = SystemDevices
                .outputs()
                .iter()
                .any(|d| d.name.starts_with("CABLE Input"));
            Some(if found { 0 } else { 1 })
        }
        "--restore-microphone" => {
            let settings = std::env::var_os("APPDATA")?;
            hushy_engine::restore_default_mic(
                SystemDevices,
                std::path::Path::new(&settings).join(IDENTIFIER),
            );
            Some(0)
        }
        _ => None,
    }
}

fn main() {
    if let Some(code) = std::env::args().nth(1).and_then(|a| installer_task(&a)) {
        std::process::exit(code);
    }
    let started = Instant::now();
    let background = std::env::args().any(|arg| arg == BACKGROUND);
    let registered = hotkeys::Registered::default();
    let for_engine = registered.clone();
    tauri::Builder::default()
        // First, so that a second Hushy hands over before it starts any audio:
        // two would fight over the microphone and the cable.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            open_window_soon(app)
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(hotkeys::plugin(registered))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                // The installer's hooks.nsh removes the entry by this name.
                .app_name("Hushy")
                .arg(BACKGROUND)
                .build(),
        )
        .setup(move |app| {
            let mut engine = Engine::new(SystemDevices, app.path().app_data_dir()?);
            let state = engine.state();
            eprintln!(
                "engine ready: {:?} after {} ms",
                state.status,
                started.elapsed().as_millis()
            );
            // On the main thread, as the hotkey plugin needs.
            engine.use_hotkeys(hotkeys::SystemHotkeys::new(app.handle(), for_engine));
            let state = engine.state();
            app.manage(Mutex::new(engine));
            let painter = tray::create(app.handle(), &state)?;
            let (sender, changes) = std::sync::mpsc::channel();
            app.manage(sender);
            let handle = app.handle().clone();
            std::thread::spawn(move || show_changes(handle, painter, changes));
            if !background {
                open_window(app.handle());
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || watch(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            state,
            send,
            meters,
            input_levels,
            export_preset,
            import_preset,
            open_cable_download,
            open_project_page,
            open_licenses,
            open_microphone_settings,
            #[cfg(not(target_os = "macos"))]
            open_hushy,
            #[cfg(not(target_os = "macos"))]
            quit,
            start_with_computer,
            set_start_with_computer
        ])
        .build(tauri::generate_context!())
        .expect("could not start Hushy")
        .run(|app, event| match event {
            // The last window closed: the audio keeps running, and Hushy stays
            // in the tray. Only Quit, which gives a code, ends it.
            RunEvent::ExitRequested {
                code: None, api, ..
            } => api.prevent_exit(),
            RunEvent::Exit => app.state::<Mutex<Engine>>().lock_ok().quit(),
            // A window closed while recording new keys: the hotkeys act again.
            // Closed in Setup, it lets go of the microphones it listened to.
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::Destroyed,
                ..
            } if label == MAIN => {
                let engine = app.state::<Mutex<Engine>>();
                let mut engine = engine.lock_ok();
                if engine.state().recording_hotkey.is_some() {
                    engine.send(Command::RecordHotkey(None));
                }
                engine.send(Command::ListenToInputs(false));
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => open_window_soon(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_cannot_pick_the_file_a_preset_goes_to_or_comes_from() {
        let path = std::path::PathBuf::from("anywhere.json");
        assert!(!from_window(&Command::ImportPreset(path.clone())));
        assert!(!from_window(&Command::ExportPreset {
            id: "1".into(),
            path
        }));
    }

    #[test]
    fn a_window_can_send_the_other_commands() {
        assert!(from_window(&Command::SetNoise(true)));
        assert!(from_window(&Command::SelectPreset("1".into())));
        assert!(from_window(&Command::Watch));
    }
}
