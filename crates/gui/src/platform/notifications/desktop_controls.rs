pub struct DesktopOptions {
    /// Whether Velo starts at sign-in; `None` where this platform has no
    /// switch for it yet, and the row is not drawn.
    pub startup: Option<bool>,
    pub sound: bool,
    /// Chime volume, 0–100.
    pub volume: u32,
    /// Whether the platform has a notification self-check to offer.
    pub can_test: bool,
}

pub fn desktop_options() -> Option<DesktopOptions> {
    imp::desktop_options()
}

pub fn set_start_at_sign_in(enabled: bool) -> Result<(), String> {
    imp::set_start_at_sign_in(enabled)
}

pub fn set_message_sound(enabled: bool) -> Result<(), String> {
    imp::set_message_sound(enabled)
}

pub fn set_chime_volume(volume: u32) -> Result<(), String> {
    imp::set_chime_volume(volume)
}

/// Play the chime now, at the saved volume — Settings' preview. `group`
/// picks the group sound.
pub fn preview_chime(group: bool) -> bool {
    imp::preview_chime(group)
}

pub fn test_message_alert() -> Result<(), String> {
    imp::test_message_alert()
}

pub fn play_message_chime(group: bool) {
    imp::play_message_chime(group);
}

#[cfg(windows)]
mod imp {
    use super::DesktopOptions;
    use velo_platform::windows_desktop::{self, Chime};

    fn chime(group: bool) -> Chime {
        if group { Chime::Group } else { Chime::Message }
    }

    pub(super) fn desktop_options() -> Option<DesktopOptions> {
        Some(DesktopOptions {
            startup: Some(windows_desktop::start_at_sign_in()),
            sound: windows_desktop::sound_enabled(),
            volume: windows_desktop::chime_volume(),
            can_test: true,
        })
    }

    pub(super) fn set_start_at_sign_in(enabled: bool) -> Result<(), String> {
        let daemon = std::env::current_exe()
            .map_err(|error| error.to_string())?
            .with_file_name("velod.exe");
        windows_desktop::set_start_at_sign_in(enabled, &daemon)
    }

    pub(super) fn set_message_sound(enabled: bool) -> Result<(), String> {
        windows_desktop::set_sound_enabled(enabled)
    }

    pub(super) fn set_chime_volume(volume: u32) -> Result<(), String> {
        windows_desktop::set_chime_volume(volume)
    }

    pub(super) fn preview_chime(group: bool) -> bool {
        windows_desktop::play(chime(group), windows_desktop::chime_volume())
    }

    pub(super) fn test_message_alert() -> Result<(), String> {
        windows_desktop::test_message_alert()
    }

    pub(super) fn play_message_chime(group: bool) {
        if let Ok(notifier) = windows_desktop::notifier() {
            windows_desktop::chime_kind_for(&notifier, chime(group));
        }
    }
}

/// Linux and macOS: the same two chimes as Windows, played through Velo's
/// own audio output. GPUI posts the banner but attaches no sound to it, so
/// without this a Linux or Mac notification was always silent.
#[cfg(all(not(windows), not(target_family = "wasm")))]
mod imp {
    use super::DesktopOptions;
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;
    use std::sync::Mutex;

    const MESSAGE: &[u8] = include_bytes!("../../../../../packaging/windows/soft-chime.wav");
    const GROUP: &[u8] = include_bytes!("../../../../../packaging/windows/group-chime.wav");
    /// A burst of messages is one chime, as on Windows.
    const BURST_MS: i64 = 1_500;

    #[derive(Clone, Copy, Serialize, Deserialize)]
    #[serde(default)]
    struct Sound {
        enabled: bool,
        volume: u32,
    }

    impl Default for Sound {
        fn default() -> Self {
            // The same defaults as Windows: on, and 80 because the chime is
            // already mastered quiet.
            Self {
                enabled: true,
                volume: 80,
            }
        }
    }

    fn sound_file() -> Option<PathBuf> {
        velo_ipc::data_dir().map(|dir| dir.join("notification-sound.json"))
    }

    fn load() -> Sound {
        sound_file()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(change: impl FnOnce(&mut Sound)) -> Result<(), String> {
        let mut sound = load();
        change(&mut sound);
        let path = sound_file().ok_or("Velo's data folder could not be found.")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(&sound).map_err(|e| e.to_string())?;
        std::fs::write(&path, bytes).map_err(|e| format!("Couldn't save the sound setting: {e}"))
    }

    fn play(group: bool, volume: u32) -> bool {
        let Some((samples, rate)) = velo_audio::wav_mono_i16(if group { GROUP } else { MESSAGE })
        else {
            return false;
        };
        // The device chosen for the ringtone, so a headset user hears both
        // in the same place; the system default otherwise.
        let output = velo_audio::devices::call_preferences().ringtone_output;
        velo_audio::play_clip(output, samples, rate, volume);
        true
    }

    /// Whether a chime may sound now, and if so, claim the slot.
    fn claim_slot() -> bool {
        static LAST: Mutex<Option<i64>> = Mutex::new(None);
        let now = wacore::time::now_millis();
        let Ok(mut last) = LAST.lock() else {
            return true;
        };
        if last.is_some_and(|at| (0..BURST_MS).contains(&(now - at))) {
            return false;
        }
        *last = Some(now);
        true
    }

    /// What the desktop says about sounds right now. GNOME's Do Not Disturb
    /// and its per-app "Sound" switch are read through `gsettings`; another
    /// desktop, or a machine without it, does not stop the chime.
    #[cfg(target_os = "linux")]
    fn desktop_allows_sound() -> bool {
        fn get(args: &[&str]) -> Option<String> {
            let out = std::process::Command::new("gsettings")
                .args(args)
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        }
        if get(&["get", "org.gnome.desktop.notifications", "show-banners"]).as_deref()
            == Some("false")
        {
            return false;
        }
        let app = "org.gnome.desktop.notifications.application:/org/gnome/desktop/notifications/application/io-github-ruchinaudichya-velo/";
        get(&["get", app, "enable-sound-alerts"]).as_deref() != Some("false")
    }

    #[cfg(not(target_os = "linux"))]
    fn desktop_allows_sound() -> bool {
        true
    }

    #[cfg(target_os = "linux")]
    fn autostart_file() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(
            config
                .join("autostart")
                .join("io.github.RuchinAudichya.Velo.daemon.desktop"),
        )
    }

    pub(super) fn desktop_options() -> Option<DesktopOptions> {
        let sound = load();
        #[cfg(target_os = "linux")]
        let startup = Some(autostart_file().is_some_and(|path| path.exists()));
        #[cfg(not(target_os = "linux"))]
        let startup = None;
        Some(DesktopOptions {
            startup,
            sound: sound.enabled,
            volume: sound.volume,
            can_test: false,
        })
    }

    /// Start the background service at sign-in, through the desktop's
    /// standard autostart folder, so messages and calls arrive with the
    /// window closed.
    #[cfg(target_os = "linux")]
    pub(super) fn set_start_at_sign_in(enabled: bool) -> Result<(), String> {
        let path = autostart_file().ok_or("Your home folder could not be found.")?;
        if !enabled {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(error.to_string())
                }
                _ => Ok(()),
            };
        }
        let daemon = std::env::current_exe()
            .map_err(|error| error.to_string())?
            .with_file_name("velod");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Velo (background)\nComment=Keeps Velo connected so messages and calls arrive\nExec=\"{}\"\nIcon=io.github.RuchinAudichya.Velo\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
            daemon.display()
        );
        std::fs::write(&path, entry)
            .map_err(|error| format!("Couldn't turn on start at sign-in: {error}"))
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn set_start_at_sign_in(_: bool) -> Result<(), String> {
        Err("Starting at sign-in isn't available on this platform yet.".into())
    }

    pub(super) fn set_message_sound(enabled: bool) -> Result<(), String> {
        save(|sound| sound.enabled = enabled)
    }

    pub(super) fn set_chime_volume(volume: u32) -> Result<(), String> {
        save(|sound| sound.volume = volume.min(100))
    }

    pub(super) fn preview_chime(group: bool) -> bool {
        play(group, load().volume)
    }

    pub(super) fn test_message_alert() -> Result<(), String> {
        Err("The notification check is available on Windows.".into())
    }

    pub(super) fn play_message_chime(group: bool) {
        let sound = load();
        if sound.enabled && desktop_allows_sound() && claim_slot() {
            play(group, sound.volume);
        }
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::DesktopOptions;
    pub(super) fn desktop_options() -> Option<DesktopOptions> {
        None
    }
    pub(super) fn set_start_at_sign_in(_: bool) -> Result<(), String> {
        Err("Startup controls are not available in a browser.".into())
    }
    pub(super) fn set_message_sound(_: bool) -> Result<(), String> {
        Err("Message sounds are not available in a browser.".into())
    }
    pub(super) fn set_chime_volume(_: u32) -> Result<(), String> {
        Err("Message sounds are not available in a browser.".into())
    }
    pub(super) fn preview_chime(_: bool) -> bool {
        false
    }
    pub(super) fn test_message_alert() -> Result<(), String> {
        Err("The notification check is available on Windows.".into())
    }
    pub(super) fn play_message_chime(_: bool) {}
}
