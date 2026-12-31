//! What installing and removing actually do to the machine.
//!
//! Everything here is per user: files under `%LOCALAPPDATA%\Programs\Velo`,
//! shortcuts in the user's Start menu and desktop, and values under
//! `HKEY_CURRENT_USER`. Nothing asks for an administrator.

use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows_registry::CURRENT_USER;

use crate::payload;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PUBLISHER: &str = "Ruchin Audichya";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Velo";
/// Velo's taskbar and notification identity; the window sets the same one.
const APP_ID: &str = "io.github.RuchinAudichya.Velo";
const WINDOW_EXE: &str = "velo.exe";
const DAEMON_EXE: &str = "velod.exe";
const UNINSTALLER: &str = "uninstall.exe";
/// What 1.0 called the programs, before Velo used its own names. An update
/// stops and deletes them and repoints any shortcut still aimed at one; the
/// folders and registry values they used are moved by
/// `velo_platform::legacy_names`, which every Velo program also runs.
const LEGACY_EXES: [&str; 3] = ["oxidezap.exe", "oxidezapd.exe", "oxidezap-cli.exe"];
/// No console window flashing up for the helpers this runs.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// The choices on the first screen.
#[derive(Clone, Copy)]
pub struct Options {
    pub desktop_shortcut: bool,
    pub start_at_sign_in: bool,
}

/// Where the installer is, as the progress line says it.
pub enum Step {
    Stopping,
    Copying(f32),
    Shortcuts,
    Registering,
    Removing,
}

pub fn install_dir() -> PathBuf {
    local_app_data().join("Programs").join("Velo")
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Whether Velo is already installed here — the button says "Update" then.
pub fn installed_version() -> Option<String> {
    let key = CURRENT_USER.open(UNINSTALL_KEY).ok()?;
    install_dir().join(WINDOW_EXE).is_file().then_some(())?;
    key.get_string("DisplayVersion").ok()
}

/// Whether this PC already holds a Velo sign-in, kept from an earlier
/// install — the finish screen then says so instead of asking for a QR scan.
pub fn has_existing_sign_in() -> bool {
    // 1.0 kept it under its old name; the update moves it before the new
    // version starts.
    ["velo", "oxidezap"]
        .iter()
        .any(|name| local_app_data().join(name).join("whatsapp.db").is_file())
}

/// Whether this process is the copy that lives beside the program — the one
/// "Installed apps" starts to remove it.
pub fn is_installed_copy() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .is_some_and(|dir| same_path(&dir, &install_dir()))
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// Silent installs have no interactive choices. Leave the desktop and
/// sign-in preferences untouched, including on upgrades.
pub fn install(options: Option<Options>, progress: &dyn Fn(Step)) -> Result<(), String> {
    let entries = payload::entries()?;
    if entries.is_empty() {
        return Err("This copy of Velo Setup was built without Velo inside it.".into());
    }
    progress(Step::Stopping);
    stop_velo()?;
    // With nothing of 1.0 running to hold a file open: its data folder (the
    // sign-in and chats), downloads folder and registry values take Velo's
    // names now, so the new version starts signed in. What it did is not
    // shown; a folder it could not move is moved by the program on start.
    let _ = velo_platform::legacy_names::migrate();

    let dir = install_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let total: u64 = entries.iter().map(|e| e.size).sum::<u64>().max(1);
    let mut written = 0u64;
    let names: Vec<&str> = entries.iter().map(|entry| entry.name).collect();
    // Unpack the whole set first, beside the live files, then swap it in at
    // once: a window and daemon from different versions cannot talk to each
    // other, so a half-replaced install is a broken one.
    for entry in &entries {
        let mut tick = |n: u64| {
            written += n;
            progress(Step::Copying(written as f32 / total as f32));
        };
        if let Err(e) = payload::stage(entry, &dir, &mut tick) {
            payload::discard(&dir, &names);
            return Err(format!("Could not write {}: {e}", entry.name));
        }
    }
    // A new window could have started while the payload was unpacking.
    let running = velo_is_running().inspect_err(|_| payload::discard(&dir, &names))?;
    if running {
        payload::discard(&dir, &names);
        return Err("Velo is still running. Quit it from its tray icon and try again.".into());
    }
    payload::activate(&dir, &names).map_err(|e| {
        format!("Could not replace Velo's files, so the previous version was kept: {e}")
    })?;
    // The uninstaller is this program. A copy launched from the install
    // directory is already in place.
    if let Ok(me) = std::env::current_exe() {
        let target = dir.join(UNINSTALLER);
        if !same_path(&me, &target) {
            std::fs::copy(&me, &target)
                .map_err(|e| format!("Could not write the uninstaller: {e}"))?;
        }
    }

    for old in LEGACY_EXES {
        let _ = std::fs::remove_file(dir.join(old));
    }

    progress(Step::Shortcuts);
    let window = dir.join(WINDOW_EXE);
    repoint_pins(&dir, &window);
    shortcut(&start_menu_link(), &window)?;
    if let Some(options) = &options {
        remove_link_into(&profile_desktop_link(), &dir);
        if options.desktop_shortcut {
            shortcut(&desktop_link(), &window)?;
        } else {
            remove_link_into(&desktop_link(), &dir);
        }
    }

    progress(Step::Registering);
    if let Some(options) = options {
        velo_platform::windows_desktop::set_start_at_sign_in(options.start_at_sign_in, &dir)
            .map_err(|e| format!("Could not change what starts at sign-in: {e}"))?;
    }
    register_uninstaller(&dir, &entries)?;
    register_whatsapp_handler(&dir);
    // Before the first toast: Settings lists Velo by name and logo, and the
    // first notification is not a blank square.
    let _ = velo_platform::windows_desktop::register_identity();
    refresh_shell();
    Ok(())
}

/// Update a Velo whose window has just closed, with nobody watching. A window
/// that is open again by then is somebody using Velo: it is left alone, and
/// the update waits for the next time. The background service brings messages
/// while no window is open, so if it was running it runs again afterwards,
/// the new one or, where the update did not go in, the old one.
pub fn update_after_close() -> Result<(), String> {
    let mut waited = 0;
    while is_running(&[WINDOW_EXE])? {
        waited += 1;
        if waited > 20 {
            return Err("Velo's window is open.".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    // "Quit" in the tray closes the window and then the service. Let that
    // finish, so that a Velo somebody quit is not brought back.
    std::thread::sleep(Duration::from_secs(2));
    if is_running(&[WINDOW_EXE])? {
        return Err("Velo's window is open.".into());
    }
    let service = velo_ipc::IpcClient::connect().is_ok();
    let result = install(None, &|_| {});
    if service {
        std::process::Command::new(install_dir().join(DAEMON_EXE))
            .current_dir(install_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Could not start Velo's background service again: {e}"))?;
    }
    result
}

/// Data folders "remove local data" could not delete, for the finish screen
/// to name instead of saying everything is gone.
static LEFT_BEHIND: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn data_left_behind() -> Vec<String> {
    LEFT_BEHIND
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Every folder Velo keeps data in, under both of its names: the main data
/// folder, each named account profile (`velo-<account>`), and any folder the
/// rename to Velo set aside (`velo.before-upgrade`). A `velo-…` folder counts
/// only when it holds a Velo store, so another program's folder that merely
/// shares the prefix is never touched.
fn data_folders() -> Vec<PathBuf> {
    let mut bases = vec![local_app_data()];
    if let Some(roaming) = std::env::var_os("APPDATA") {
        bases.push(PathBuf::from(roaming));
    }
    let mut found = Vec::new();
    for base in bases {
        let Ok(read) = std::fs::read_dir(&base) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if is_velo_data_folder(&name, || path.join("whatsapp.db").is_file()) {
                found.push(path);
            }
        }
    }
    found
}

fn is_velo_data_folder(name: &str, holds_store: impl Fn() -> bool) -> bool {
    ["velo", "oxidezap"].iter().any(|base| {
        name == *base
            || name.starts_with(&format!("{base}.before-upgrade"))
            || (name
                .strip_prefix(&format!("{base}-"))
                .is_some_and(|rest| !rest.is_empty())
                && holds_store())
    })
}

pub fn uninstall(remove_data: bool, progress: &dyn Fn(Step)) -> Result<(), String> {
    progress(Step::Stopping);
    stop_velo()?;
    progress(Step::Removing);
    let dir = install_dir();
    // Only remove files shipped by this installer. Leave unrelated
    // documents alone and keep the uninstall registration on failure.
    for entry in payload::entries()? {
        let file = dir.join(entry.name);
        if let Err(error) = std::fs::remove_file(file)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!("Could not remove {}: {error}", entry.name));
        }
    }
    schedule_cleanup(&dir).map_err(|e| format!("Could not start uninstaller cleanup: {e}"))?;
    remove_link_into(&start_menu_link(), &dir);
    remove_link_into(&desktop_link(), &dir);
    remove_link_into(&profile_desktop_link(), &dir);
    let _ = velo_platform::windows_desktop::forget_start_at_sign_in(&dir);
    let _ = CURRENT_USER.remove_tree(UNINSTALL_KEY);
    unregister_whatsapp_handler();
    if remove_data {
        // The store, the media, the sign-in: one directory, deleted whole
        // so nothing is left orphaned behind a new device. Then Velo's own
        // preferences and its notification registration.
        // Under 1.0's name as well, for an install never started since the
        // update.
        let mut left = Vec::new();
        for folder in data_folders() {
            let _ = std::fs::remove_dir_all(&folder);
            if folder.exists() {
                left.push(folder.display().to_string());
            }
        }
        *LEFT_BEHIND.lock().unwrap_or_else(|e| e.into_inner()) = left;
        let _ = CURRENT_USER.remove_tree(r"Software\Velo");
        let _ = CURRENT_USER.remove_tree(format!(r"Software\Classes\AppUserModelId\{APP_ID}"));
    }
    refresh_shell();
    Ok(())
}

/// The running uninstaller is locked until this process exits. Pass the
/// directory as data. Only delete that one file, then an empty directory.
/// An intervening installation or unrelated file must survive the retry.
fn schedule_cleanup(dir: &Path) -> std::io::Result<std::process::Child> {
    let windows = std::env::var_os("SystemRoot")
        .ok_or_else(|| std::io::Error::other("Missing SystemRoot"))?;
    let system = PathBuf::from(windows).join("System32");
    std::process::Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(&system)
        .env("VELO_REMOVE_DIR", dir)
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(r"
            $dir = $env:VELO_REMOVE_DIR
            $file = [IO.Path]::Combine($dir, 'uninstall.exe')
            $app = [IO.Path]::Combine($dir, 'velo.exe')
            for ($n = 0; $n -lt 600; $n++) {
                if ([IO.File]::Exists($app)) { exit 0 }
                try {
                    [IO.File]::Delete($file)
                    if ([IO.Directory]::Exists($dir) -and [IO.Directory]::GetFileSystemEntries($dir).Length -eq 0) {
                        [IO.Directory]::Delete($dir, $false)
                    }
                    exit 0
                } catch {
                    Start-Sleep -Seconds 1
                }
            }
            exit 1
        ")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

/// Start the installed window, detached from this process.
pub fn launch() -> std::io::Result<()> {
    let window = install_dir().join(WINDOW_EXE);
    std::process::Command::new(&window)
        .current_dir(install_dir())
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
}

/// Ask a running Velo to stop, the way its own tray does, and close the
/// window. Only if it does not answer is it ended outright: the store is
/// SQLite in WAL mode, which survives that, but a clean stop is kinder.
fn stop_velo() -> Result<(), String> {
    use velo_wire::request::ClientRequest;
    if let Ok(mut client) = velo_ipc::IpcClient::connect() {
        let hello = ClientRequest::Hello {
            protocol: velo_wire::envelope::CURRENT_PROTOCOL_VERSION,
            client_name: "velo-setup".into(),
            local_account: None,
            account_selection: false,
            read_only: false,
            session_events: false,
        };
        if client.request(hello).is_ok() {
            let _ = client.request(ClientRequest::Shutdown);
        }
        drop(client);
        for _ in 0..48 {
            if velo_ipc::IpcClient::connect().is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    // Losing the pipe doesn't mean the window has finished exiting. Give
    // it time to release the executable before falling back to taskkill.
    if wait_for_exit()? {
        return Ok(());
    }
    // An in-app update launches Setup as a child of velo.exe. Never use
    // /T here: terminating the tree also terminates this installer.
    // Include the 1.0 images that still listen on the old pipe.
    for image in [WINDOW_EXE, DAEMON_EXE, LEGACY_EXES[0], LEGACY_EXES[1]] {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", image])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    if wait_for_exit()? {
        Ok(())
    } else {
        Err("Velo is still running. Quit it from its tray icon and try again.".into())
    }
}

fn wait_for_exit() -> Result<bool, String> {
    for _ in 0..8 {
        if !velo_is_running()? {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(!velo_is_running()?)
}

/// Whether a Velo window or daemon is still running, from any copy: the swap
/// must not start while one can hold a file or answer on the pipe.
fn velo_is_running() -> Result<bool, String> {
    is_running(&[WINDOW_EXE, DAEMON_EXE, LEGACY_EXES[0], LEGACY_EXES[1]])
}

fn is_running(names: &[&str]) -> Result<bool, String> {
    let out = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not check whether Velo closed: {e}"))?;
    if !out.status.success() {
        return Err("Windows could not check whether Velo closed. Please try again.".into());
    }
    let listing = String::from_utf8_lossy(&out.stdout).to_lowercase();
    Ok(names
        .iter()
        .any(|name| listing.contains(&format!("\"{name}\""))))
}

fn register_uninstaller(dir: &Path, entries: &[payload::Entry]) -> Result<(), String> {
    let key = CURRENT_USER
        .create(UNINSTALL_KEY)
        .map_err(|e| format!("Could not register Velo with Windows: {e}"))?;
    let uninstaller = dir.join(UNINSTALLER).display().to_string();
    let size_kb = entries.iter().map(|e| e.size).sum::<u64>() / 1024;
    let set = |name: &str, value: String| {
        key.set_string(name, value)
            .map_err(|e| format!("Could not register Velo with Windows: {e}"))
    };
    set("DisplayName", "Velo".into())?;
    set("DisplayVersion", VERSION.into())?;
    set("Publisher", PUBLISHER.into())?;
    set(
        "DisplayIcon",
        format!("{},0", dir.join(WINDOW_EXE).display()),
    )?;
    set("InstallLocation", dir.display().to_string())?;
    set("UninstallString", format!("\"{uninstaller}\" --uninstall"))?;
    set(
        "QuietUninstallString",
        format!("\"{uninstaller}\" --uninstall --quiet"),
    )?;
    set(
        "URLInfoAbout",
        "https://github.com/Ruchin-Audichya/velo".into(),
    )?;
    let _ = key.set_u32("EstimatedSize", u32::try_from(size_kb).unwrap_or(u32::MAX));
    let _ = key.set_u32("NoModify", 1);
    let _ = key.set_u32("NoRepair", 1);
    Ok(())
}

/// Velo's own ProgID for `whatsapp:` links. WhatsApp's registration
/// under `Software\Classes\whatsapp` is never written: this only adds
/// Velo as a choice beside it, in Default Apps and in the browser's
/// protocol prompt, and changes nothing about which app is default.
const WHATSAPP_PROGID: &str = "Velo.whatsapp";
const REGISTERED_APPS: &str = r"Software\RegisteredApplications";

/// Register Velo for `whatsapp:` links, under its own ProgID and its
/// own capabilities entry. Failures are silent: no link handler is a
/// working install, a refused one is not its problem to report.
fn register_whatsapp_handler(dir: &Path) {
    let exe = dir.join(WINDOW_EXE);
    let open = format!("\"{}\" \"%1\"", exe.display());
    let classes = format!(r"Software\Classes\{WHATSAPP_PROGID}");
    if let Ok(key) = CURRENT_USER.create(&classes) {
        let _ = key.set_string("", "Velo WhatsApp Link");
        let _ = key.set_string("URL Protocol", String::new());
        let _ = key.set_string("Application Name", "Velo");
        let _ = key.set_string("Application Icon", format!("{},0", exe.display()));
    }
    if let Ok(key) = CURRENT_USER.create(format!(r"{classes}\shell\open\command")) {
        let _ = key.set_string("", open);
    }
    let capabilities = r"Software\Velo\Capabilities";
    if let Ok(key) = CURRENT_USER.create(capabilities) {
        let _ = key.set_string("ApplicationName", "Velo");
        let _ = key.set_string("ApplicationDescription", "WhatsApp client");
    }
    if let Ok(key) = CURRENT_USER.create(format!(r"{capabilities}\UrlAssociations")) {
        let _ = key.set_string("whatsapp", WHATSAPP_PROGID);
    }
    if let Ok(key) = CURRENT_USER.create(REGISTERED_APPS) {
        let _ = key.set_string("Velo", capabilities);
    }
}

/// Remove only what [`register_whatsapp_handler`] wrote, and only the
/// RegisteredApplications value while it still points at Velo.
fn unregister_whatsapp_handler() {
    let _ = CURRENT_USER.remove_tree(format!(r"Software\Classes\{WHATSAPP_PROGID}"));
    let _ = CURRENT_USER.remove_tree(r"Software\Velo\Capabilities");
    if let Ok(key) = CURRENT_USER.create(REGISTERED_APPS)
        && key
            .get_string("Velo")
            .is_ok_and(|value| value.contains(r"Software\Velo\Capabilities"))
    {
        let _ = key.remove_value("Velo");
    }
}

fn start_menu_link() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Start Menu\Programs\Velo.lnk")
}

/// On the desktop Windows shows. OneDrive's backup and company policies move it
/// out of the profile folder, where a shortcut would never be seen.
fn desktop_link() -> PathBuf {
    match shown_desktop() {
        Some(desktop) => desktop.join("Velo.lnk"),
        None => profile_desktop_link(),
    }
}

/// Where versions up to 1.8.0 put the shortcut, whatever Windows showed.
fn profile_desktop_link() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
        .join("Desktop")
        .join("Velo.lnk")
}

fn shown_desktop() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is read before it is freed, and freed once.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let desktop = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        desktop
    }
}

/// A taskbar pin made from 1.0's running window is named after that program
/// and aimed at it, and the update deletes it. Each such pin is aimed at the
/// new window in place, under the same file name, so the pin keeps its spot.
fn repoint_pins(dir: &Path, window: &Path) {
    let pins = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let Ok(read) = std::fs::read_dir(pins) else {
        return;
    };
    for link in read.flatten().map(|entry| entry.path()) {
        let is_old = link_target(&link).is_some_and(|target| {
            target.parent().is_some_and(|parent| same_path(parent, dir))
                && target.file_name().is_some_and(|name| {
                    LEGACY_EXES.iter().any(|old| name.eq_ignore_ascii_case(old))
                })
        });
        if is_old {
            let _ = shortcut(&link, window);
        }
    }
}

/// Remove a shortcut only if it is ours: a "Velo.lnk" the user made to
/// something else is left alone.
fn remove_link_into(link: &Path, dir: &Path) {
    if link.is_file() && link_target(link).is_some_and(|target| target.starts_with(dir)) {
        let _ = std::fs::remove_file(link);
    }
}

fn link_target(link: &Path) -> Option<PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface as _};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link_object: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link_object.cast().ok()?;
        file.Load(&HSTRING::from(link.as_os_str()), STGM_READ)
            .ok()?;
        let mut buffer = [0u16; 1024];
        link_object
            .GetPath(&mut buffer, std::ptr::null_mut(), 0)
            .ok()?;
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
    }
}

/// A shortcut to `target`, carrying Velo's app ID so the taskbar groups the
/// pinned icon with the running window instead of showing two.
fn shortcut(link: &Path, target: &Path) -> Result<(), String> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{
        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface as _, PWSTR};

    let fail = |e: windows::core::Error| format!("Could not create {}: {e}", link.display());
    if let Some(parent) = link.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link_object: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(fail)?;
        link_object
            .SetPath(&HSTRING::from(target.as_os_str()))
            .map_err(fail)?;
        if let Some(dir) = target.parent() {
            link_object
                .SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))
                .map_err(fail)?;
        }
        link_object
            .SetDescription(&HSTRING::from("Velo: WhatsApp for Windows"))
            .map_err(fail)?;
        link_object
            .SetIconLocation(&HSTRING::from(target.as_os_str()), 0)
            .map_err(fail)?;

        let store: IPropertyStore = link_object.cast().map_err(fail)?;
        let mut id: Vec<u16> = APP_ID.encode_utf16().chain(std::iter::once(0)).collect();
        let value = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_LPWSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 {
                        pwszVal: PWSTR(id.as_mut_ptr()),
                    },
                }),
            },
        };
        store
            .SetValue(&PKEY_AppUserModel_ID, &value)
            .map_err(fail)?;
        store.Commit().map_err(fail)?;
        // The string is ours, not the variant's: nothing to clear.
        std::mem::forget(value);

        let file: IPersistFile = link_object.cast().map_err(fail)?;
        file.Save(&HSTRING::from(link.as_os_str()), true)
            .map_err(fail)?;
    }
    Ok(())
}

/// Tell Explorer icons and shortcuts changed, so the Start menu and taskbar
/// show the new ones without a sign-out.
fn refresh_shell() {
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
mod tests {
    use super::is_velo_data_folder;

    #[test]
    fn cleanup_waits_for_unlock_and_respects_a_reinstall() {
        use std::fs;
        use std::os::windows::fs::OpenOptionsExt as _;
        let dir =
            std::env::temp_dir().join(format!("Velo cleanup & [test] {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join(super::UNINSTALLER);
        let lock = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        let mut child = super::schedule_cleanup(&dir).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1200));
        assert!(child.try_wait().unwrap().is_none());
        drop(lock);
        assert!(child.wait().unwrap().success());
        assert!(!dir.exists());

        fs::create_dir(&dir).unwrap();
        fs::write(&file, b"new setup").unwrap();
        let app = dir.join(super::WINDOW_EXE);
        fs::write(&app, b"new app").unwrap();
        assert!(
            super::schedule_cleanup(&dir)
                .unwrap()
                .wait()
                .unwrap()
                .success()
        );
        assert_eq!(fs::read(&file).unwrap(), b"new setup");
        fs::remove_file(app).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn only_velos_own_folders_are_data_folders() {
        assert!(is_velo_data_folder("velo", || false));
        assert!(is_velo_data_folder("oxidezap", || false));
        assert!(is_velo_data_folder("velo.before-upgrade-2", || false));
        assert!(is_velo_data_folder("velo-work", || true), "a named profile");
        assert!(
            !is_velo_data_folder("velo-work", || false),
            "same prefix, not a store"
        );
        assert!(!is_velo_data_folder("velocity", || true));
        assert!(!is_velo_data_folder("velo-", || true));
    }
}
