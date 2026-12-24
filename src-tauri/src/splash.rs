//! Whether the splash plays when the window opens: only the first time since the
//! computer started, also after Quit. A start in the tray opens no window, so it
//! leaves the splash for the first real open.
//!
//! What remembers it must go away by itself with the session:
//! - Windows: a volatile registry key of the user, which is gone after signing out
//!   or shutting down. The uptime does not do, as Fast Startup keeps it running.
//! - macOS and Linux: the ID the system gives each start, saved in the app's data
//!   folder. The time of the start does not do, as it moves with the clock.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};

/// Run in the page before its HTML, so ui/splash.ts knows at once.
const PLAY: &str = "window.__HUSHY_SPLASH__ = true;";
const SKIP: &str = "window.__HUSHY_SPLASH__ = false;";

/// Whether this Hushy has opened its window before. If the session's marker does
/// not work, the splash still plays only once until Quit.
static OPENED: AtomicBool = AtomicBool::new(false);

/// The script for a window about to open.
pub fn script(app: &AppHandle) -> &'static str {
    let played = || data_dir(app).is_some_and(|dir| is_marked(&dir));
    if plays(&OPENED, played) { PLAY } else { SKIP }
}

/// The window has opened, which uses up the splash. A window that could not
/// open leaves it for the next try.
pub fn opened(app: &AppHandle) {
    if !OPENED.swap(true, Ordering::Relaxed)
        && let Some(Err(error)) = data_dir(app).map(|dir| mark(&dir))
    {
        eprintln!("could not remember that the splash played: {error}");
    }
}

fn data_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok()
}

/// Whether the splash plays. `played` says whether the session is marked, and
/// says no if it cannot tell.
fn plays(opened: &AtomicBool, played: impl FnOnce() -> bool) -> bool {
    !opened.load(Ordering::Relaxed) && !played()
}

/// Directly under `Software`: the keys above a volatile key are made volatile
/// too, and then nothing else could be saved in them.
#[cfg(windows)]
const KEY: &str = r"Software\io.github.hubertsangil.hushy.session";

#[cfg(windows)]
fn is_marked(_dir: &Path) -> bool {
    key_exists(KEY)
}

#[cfg(windows)]
fn mark(_dir: &Path) -> Result<(), Box<dyn Error>> {
    make_key(KEY)
}

#[cfg(windows)]
fn key_exists(path: &str) -> bool {
    windows_registry::CURRENT_USER.open(path).is_ok()
}

#[cfg(windows)]
fn make_key(path: &str) -> Result<(), Box<dyn Error>> {
    let mut options = windows_registry::CURRENT_USER.options();
    options.read().write().create().volatile().open(path)?;
    Ok(())
}

/// Holds the ID of the session the splash last played in.
#[cfg(not(windows))]
const FILE: &str = "splash-session";

#[cfg(not(windows))]
fn is_marked(dir: &Path) -> bool {
    session_id().is_some_and(|id| file_has(&dir.join(FILE), &id))
}

#[cfg(not(windows))]
fn mark(dir: &Path) -> Result<(), Box<dyn Error>> {
    let id = session_id().ok_or("the system gave no session ID")?;
    std::fs::create_dir_all(dir)?;
    Ok(std::fs::write(dir.join(FILE), id)?)
}

#[cfg(any(not(windows), test))]
fn file_has(file: &Path, session: &str) -> bool {
    std::fs::read_to_string(file).is_ok_and(|saved| saved == session)
}

/// A new ID each time the computer starts.
#[cfg(target_os = "macos")]
fn session_id() -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.bootsessionuuid"])
        .output()
        .ok()?;
    some_id(&String::from_utf8(output.stdout).ok()?)
}

/// A new ID each time the computer starts.
#[cfg(not(any(windows, target_os = "macos")))]
fn session_id() -> Option<String> {
    some_id(&std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?)
}

/// An empty answer is not an ID: it would be the same after each start.
#[cfg(not(windows))]
fn some_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marker's file, in a folder that is gone at the end.
    struct Marker(PathBuf);

    impl Marker {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("hushy-splash-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir.join("splash-session"))
        }

        /// Opens the window in a session, and says whether the splash played.
        fn open(&self, hushy: &AtomicBool, session: &str) -> bool {
            let played = plays(hushy, || file_has(&self.0, session));
            hushy.store(true, Ordering::Relaxed);
            let _ = std::fs::write(&self.0, session);
            played
        }
    }

    impl Drop for Marker {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    /// A Hushy that has just started, also in the tray: no window yet.
    fn started() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn the_first_open_plays_and_the_next_does_not() {
        let marker = Marker::new("first");
        let hushy = started();
        assert!(marker.open(&hushy, "a"));
        assert!(!marker.open(&hushy, "a"));
    }

    #[test]
    fn it_does_not_play_again_after_quit() {
        let marker = Marker::new("quit");
        assert!(marker.open(&started(), "a"));
        assert!(!marker.open(&started(), "a"));
    }

    #[test]
    fn it_plays_once_again_in_a_new_session() {
        let marker = Marker::new("new");
        assert!(marker.open(&started(), "a"));
        assert!(marker.open(&started(), "b"));
        assert!(!marker.open(&started(), "b"));
    }

    #[test]
    fn asking_does_not_use_it_up_so_a_start_in_the_tray_does_not_either() {
        let marker = Marker::new("tray");
        let hushy = started();
        assert!(plays(&hushy, || file_has(&marker.0, "a")));
        assert!(!marker.0.exists());
        assert!(marker.open(&hushy, "a"));
    }

    #[test]
    fn without_a_working_marker_it_plays_once_until_quit() {
        // A folder in the file's place can be neither read nor written.
        let marker = Marker::new("broken");
        std::fs::create_dir(&marker.0).unwrap();
        let hushy = started();
        assert!(marker.open(&hushy, "a"));
        assert!(!marker.open(&hushy, "a"));
        assert!(marker.open(&started(), "a"));
    }

    #[cfg(not(windows))]
    #[test]
    fn marking_saves_the_session_id_of_the_system() {
        let marker = Marker::new("system");
        let dir = marker.0.parent().unwrap();
        assert!(!is_marked(dir));
        mark(dir).unwrap();
        assert!(is_marked(dir));
    }

    #[cfg(windows)]
    #[test]
    fn the_registry_key_marks_the_session_and_ends_with_it() {
        let user = windows_registry::CURRENT_USER;
        let path = format!(r"Software\hushy-splash-test-{}", std::process::id());
        let before = key_exists(&path);
        let made = make_key(&path);
        let after = key_exists(&path);
        // Windows refuses a lasting key in a volatile one, so this tells them apart.
        let lasting = user.create(format!(r"{path}\lasting"));
        let _ = user.remove_tree(&path);
        made.unwrap();
        assert!(!before);
        assert!(after);
        const ERROR_CHILD_MUST_BE_VOLATILE: u32 = 1021;
        let error = lasting.expect_err("the key is not volatile");
        assert_eq!(error.code().0 as u32 & 0xffff, ERROR_CHILD_MUST_BE_VOLATILE);
    }
}
