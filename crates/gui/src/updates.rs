//! In-app updates: is there a newer Velo, and installing it.
//!
//! Velo asks GitHub's public API for the project's latest release, the same
//! page anyone downloads from, and compares its version with this build's.
//! Nothing about the person or their account is sent: the request carries a
//! generic user agent and nothing else.
//!
//! Installing downloads the file this machine needs, checks its SHA-256
//! against the checksums published beside it, and installs it the way that
//! machine installs things:
//!
//! - **Windows:** the ordinary installer, which updates in place and keeps
//!   the sign-in, exactly as when run by hand.
//! - **Linux, from a .deb, .rpm, or .pkg.tar.zst:** the new package through
//!   the system's own password prompt (`pkexec`), the same as `apt install`,
//!   `dnf install`, or `pacman -U` would.
//! - **Linux, unpacked from the .tar.gz:** the three programs replaced in
//!   their folder.
//!
//! A page is updated by its server, and other systems not at all.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

/// Where releases are published.
pub const RELEASES_API: &str = "https://api.github.com/repos/Ruchin-Audichya/velo/releases/latest";
/// Every download must come from here, whatever the API answers.
const DOWNLOADS: &str = "https://github.com/Ruchin-Audichya/velo/releases/download/";

/// Which file of a release this installation updates from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    WindowsInstaller,
    Deb,
    Rpm,
    Pacman,
    LinuxTarball,
}

impl Package {
    /// Whether `name` is this kind's file for this processor.
    fn matches(self, name: &str) -> bool {
        match self {
            Self::WindowsInstaller => name.starts_with("Velo-Setup-") && name.ends_with("-x64.exe"),
            Self::Deb => {
                name.starts_with("velo_") && name.ends_with(&format!("_{}.deb", deb_arch()))
            }
            Self::Rpm => {
                name.starts_with("velo-")
                    && name.ends_with(&format!(".{}.rpm", std::env::consts::ARCH))
            }
            Self::Pacman => {
                name.starts_with("velo-")
                    && name.ends_with(&format!("-{}.pkg.tar.zst", std::env::consts::ARCH))
            }
            Self::LinuxTarball => {
                name.starts_with("velo-")
                    && name.ends_with(&format!("-linux-{}.tar.gz", std::env::consts::ARCH))
            }
        }
    }

    /// The checksum list published for this kind.
    fn checksums(self) -> &'static str {
        match self {
            Self::WindowsInstaller => "SHA256SUMS.txt",
            _ => "SHA256SUMS-linux.txt",
        }
    }
}

fn deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// A newer release, ready to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Without the leading `v`: `1.4.0`.
    pub version: String,
    /// The release's page, for its notes.
    pub page: String,
    /// The file this machine installs from.
    pub installer: String,
    pub checksums: Option<String>,
    pub package: Package,
}

/// Where an update check got to, for Settings and the side rail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing(Progress),
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub version: String,
    pub bytes: u64,
    pub total: Option<u64>,
    pub speed: u64,
    pub verifying: bool,
}

impl Progress {
    pub fn percent(&self) -> Option<u64> {
        let total = self.total.filter(|&size| size > 0)?;
        Some((self.bytes * 100 / total).min(100))
    }

    pub fn label(&self) -> String {
        use crate::utils::format_size;
        if self.verifying {
            return format!("Verifying update for Velo {}…", self.version);
        }
        let size = format_size(self.bytes);
        let mut label = format!("Downloading Velo {} · {size}", self.version);
        if let Some(total) = self.total
            && let Some(percent) = self.percent()
        {
            label.push_str(&format!(" of {} ({percent}%)", format_size(total)));
        }
        if self.speed > 0 {
            label.push_str(&format!(" · {}/s", format_size(self.speed)));
            if let Some(total) = self.total.filter(|&size| size > self.bytes) {
                let seconds = (total - self.bytes).div_ceil(self.speed);
                label.push_str(&format!(" · ~{seconds}s left"));
            }
        }
        label
    }
}

// Cancellation and the handoff to verification compete for a single claim.
#[derive(Clone, Default)]
pub struct DownloadGate(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl DownloadGate {
    pub fn same_download(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn claim(&self) -> bool {
        !self.0.swap(true, std::sync::atomic::Ordering::AcqRel)
    }

    pub fn closed(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl UpdateState {
    pub fn progress(&self) -> Option<&Progress> {
        match self {
            Self::Installing(progress) => Some(progress),
            _ => None,
        }
    }

    /// The version on offer, while one is.
    pub fn available(&self) -> Option<&Release> {
        match self {
            Self::Available(release) => Some(release),
            _ => None,
        }
    }
}

/// Whether `candidate` is a later version than `current`: numeric parts
/// compared in order with missing parts counted as zero. A stable release
/// supersedes a preview of the same version. Never offer a preview tag.
#[must_use]
pub fn is_newer(candidate: &str, current: &str) -> bool {
    fn parts(version: &str) -> Vec<u64> {
        version
            .trim()
            .trim_start_matches('v')
            .split('-')
            .next()
            .unwrap_or("")
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    }
    if candidate.contains('-') {
        return false;
    }
    let preview = current
        .split_once('-')
        .is_some_and(|(_, suffix)| !suffix.is_empty());
    let (candidate, current) = (parts(candidate), parts(current));
    let len = candidate.len().max(current.len());
    for index in 0..len {
        let a = candidate.get(index).copied().unwrap_or(0);
        let b = current.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    preview
}

/// Read the latest release out of GitHub's answer, when it is newer than
/// `current` and has a `package` file for this machine.
#[must_use]
pub fn release_from(json: &serde_json::Value, current: &str, package: Package) -> Option<Release> {
    if json["draft"].as_bool() == Some(true) || json["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let tag = json["tag_name"].as_str()?;
    if !is_newer(tag, current) {
        return None;
    }
    let assets = json["assets"].as_array()?;
    let url_of = |wanted: &dyn Fn(&str) -> bool| {
        assets.iter().find_map(|asset| {
            let name = asset["name"].as_str()?;
            wanted(name)
                .then(|| asset["browser_download_url"].as_str().map(str::to_string))
                .flatten()
        })
    };
    let installer = url_of(&|name| package.matches(name))?;
    // Only from this project's own releases, whatever the answer says.
    if !installer.starts_with(DOWNLOADS) {
        return None;
    }
    Some(Release {
        version: tag.trim_start_matches('v').to_string(),
        page: json["html_url"].as_str().unwrap_or_default().to_string(),
        installer,
        checksums: url_of(&|name| name == package.checksums())
            .filter(|url| url.starts_with(DOWNLOADS)),
        package,
    })
}

/// The checksum a `SHA256SUMS` file lists for `file`, lowercase hex.
#[must_use]
pub fn expected_sum(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file && hash.len() == 64)
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Ask whether a newer Velo is out. Blocking: run off the UI thread.
///
/// # Errors
///
/// The request failed or the answer could not be read.
pub fn check() -> Result<Option<Release>, String> {
    imp::check()
}

/// Download, verify and install `release`. Blocking. Answers what to tell
/// the person once it is done.
///
/// # Errors
///
/// The download failed, its checksum did not match, or it would not install.
pub fn install(
    release: &Release,
    gate: DownloadGate,
    progress: tokio::sync::watch::Sender<Progress>,
) -> Result<String, String> {
    imp::install(release, gate, progress)
}

/// Whether this build can update itself.
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));

#[cfg(any(windows, target_os = "linux"))]
mod imp {
    use super::{Package, Release};
    use std::io::Read as _;

    const AGENT: &str = concat!("Velo/", env!("CARGO_PKG_VERSION"), " (in-app updater)");
    /// Larger than any package Velo has shipped, by a wide margin, so a
    /// broken or hostile answer cannot fill the disk.
    const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;

    fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
        ureq::get(url)
            .header("User-Agent", AGENT)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|error| format!("the update server could not be reached ({error})"))
    }

    /// Whether `/etc/os-release` identifies Arch Linux or a derivative.
    pub(super) fn is_arch_os_release(os_release: &str) -> bool {
        os_release.lines().any(|line| {
            let Some((key, raw)) = line.trim().split_once('=') else {
                return false;
            };
            let value = raw.trim().trim_matches('"').trim_matches('\'');
            match key.trim() {
                "ID" => value == "arch",
                "ID_LIKE" => value.split_whitespace().any(|word| word == "arch"),
                _ => false,
            }
        })
    }

    /// How this copy of Velo was installed, which decides what updates it.
    pub(super) fn package() -> Package {
        if cfg!(windows) {
            return Package::WindowsInstaller;
        }
        let exe = std::env::current_exe().unwrap_or_default();
        if !exe.starts_with("/usr") {
            return Package::LinuxTarball;
        }
        let owned_by = |tool: &str, args: &[&str]| {
            std::process::Command::new(tool)
                .args(args)
                .arg(&exe)
                .output()
                .is_ok_and(|out| out.status.success())
        };
        if owned_by("dpkg", &["-S"]) {
            Package::Deb
        } else if owned_by("rpm", &["-qf"]) {
            Package::Rpm
        } else if owned_by("pacman", &["-Qo"]) {
            Package::Pacman
        } else if std::path::Path::new("/etc/debian_version").exists() {
            Package::Deb
        } else if std::path::Path::new("/etc/arch-release").exists()
            || std::fs::read_to_string("/etc/os-release")
                .is_ok_and(|contents| is_arch_os_release(&contents))
        {
            Package::Pacman
        } else {
            Package::Rpm
        }
    }

    pub(super) fn check() -> Result<Option<Release>, String> {
        let mut text = String::new();
        get(super::RELEASES_API)?
            .into_body()
            .into_reader()
            .take(2 * 1024 * 1024)
            .read_to_string(&mut text)
            .map_err(|error| format!("the update answer could not be read ({error})"))?;
        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("the update answer was not understood ({error})"))?;
        Ok(super::release_from(
            &json,
            env!("CARGO_PKG_VERSION"),
            package(),
        ))
    }

    /// Fetch and verify the release's file into Velo's updates folder.
    fn download(
        release: &Release,
        gate: super::DownloadGate,
        progress: tokio::sync::watch::Sender<super::Progress>,
    ) -> Result<std::path::PathBuf, String> {
        use sha2::Digest as _;
        let name = release
            .installer
            .rsplit('/')
            .next()
            .filter(|name| release.package.matches(name))
            .ok_or("the update's file name was not recognised")?
            .to_string();
        let expected = match &release.checksums {
            Some(url) => {
                let mut sums = String::new();
                get(url)?
                    .into_body()
                    .into_reader()
                    .take(64 * 1024)
                    .read_to_string(&mut sums)
                    .map_err(|error| format!("the checksums could not be read ({error})"))?;
                Some(
                    super::expected_sum(&sums, &name)
                        .ok_or("the release lists no checksum for its download")?,
                )
            }
            None => None,
        };
        let folder = velo_ipc::state_dir()
            .ok_or("Velo's data folder could not be located")?
            .join("updates");
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let path = folder.join(&name);
        if gate.closed() {
            return Err("Download cancelled".into());
        }
        let response = get(&release.installer)?;
        let total = response
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok()?.parse::<u64>().ok())
            .filter(|&size| size > 0);
        let mut reader = response.into_body().into_reader();
        let mut bytes = Vec::new();
        let mut buffer = vec![0; 64 * 1024];
        let start = wacore::time::Instant::now();
        let mut last = 0;
        progress.send_modify(|p| p.total = total);
        while !gate.closed() {
            let count = reader
                .read(&mut buffer)
                .map_err(|error| format!("the download was interrupted ({error})"))?;
            if count == 0 {
                break;
            }
            if (bytes.len() + count) as u64 > MAX_DOWNLOAD {
                return Err("the update exceeds the download limit".into());
            }
            bytes.extend_from_slice(&buffer[..count]);
            let elapsed = start.elapsed().as_millis() as u64;
            if elapsed.saturating_sub(last) >= 200 {
                last = elapsed;
                progress.send_modify(|p| {
                    p.bytes = bytes.len() as u64;
                    p.speed = p.bytes * 1000 / elapsed;
                });
            }
        }
        if !gate.claim() {
            return Err("Download cancelled".into());
        }
        if bytes.is_empty() || total.is_some_and(|size| size != bytes.len() as u64) {
            return Err("the update download was incomplete".into());
        }
        progress.send_modify(|p| {
            p.bytes = bytes.len() as u64;
            p.verifying = true;
        });
        if let Some(expected) = expected {
            let actual: String = sha2::Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            if actual != expected {
                return Err(
                    "the download did not match its published checksum, so it was not used".into(),
                );
            }
        }
        std::fs::write(&path, &bytes).map_err(|error| error.to_string())?;
        Ok(path)
    }

    pub(super) fn install(
        release: &Release,
        gate: super::DownloadGate,
        progress: tokio::sync::watch::Sender<super::Progress>,
    ) -> Result<String, String> {
        let path = download(release, gate, progress)?;
        match release.package {
            Package::WindowsInstaller => {
                std::process::Command::new(&path)
                    .spawn()
                    .map_err(|error| format!("the installer would not start ({error})"))?;
                Ok("The installer is open. Click Update there; you stay signed in.".into())
            }
            Package::Deb | Package::Rpm | Package::Pacman => {
                let (tool, args): (&str, &[&str]) = match release.package {
                    Package::Deb => ("apt-get", &["install", "-y", "--allow-downgrades"]),
                    Package::Rpm => ("dnf", &["install", "-y"]),
                    Package::Pacman => ("pacman", &["-U", "--noconfirm"]),
                    Package::WindowsInstaller | Package::LinuxTarball => {
                        return Err("unsupported package type".into());
                    }
                };
                let status = std::process::Command::new("pkexec")
                    .arg(tool)
                    .args(args)
                    .arg(&path)
                    .status();
                match status {
                    Ok(status) if status.success() => Ok(format!(
                        "Velo {} is installed. Restart Velo to use it.",
                        release.version
                    )),
                    // Arch desktops typically have no GUI .pkg.tar.zst handler
                    // (xdg-open opens an archive manager instead). Keep the
                    // verified package on disk and give the exact command.
                    status if release.package == Package::Pacman => {
                        let quoted = path.display().to_string().replace('\'', "'\\''");
                        let reason = match status {
                            Ok(s) if s.code() == Some(126) => {
                                "Authentication was cancelled".to_string()
                            }
                            Ok(s) => format!("pacman failed ({s})"),
                            Err(error) => format!("Could not start pkexec ({error})"),
                        };
                        Err(format!(
                            "{reason}. Install the downloaded package with: sudo pacman -U '{quoted}'"
                        ))
                    }
                    // No pkexec, or the prompt was dismissed: hand the
                    // package to the desktop's own installer instead.
                    _ => {
                        std::process::Command::new("xdg-open")
                            .arg(&path)
                            .spawn()
                            .map_err(|error| {
                                format!("the package could not be opened ({error})")
                            })?;
                        Ok("The update opened in your software installer. Install it there, then restart Velo.".into())
                    }
                }
            }
            Package::LinuxTarball => replace_unpacked(&path, &release.version),
        }
    }

    /// Unpack the tarball beside the running copy and move its programs over
    /// the old ones. Replacing a running program's file is safe on Linux: the
    /// old one keeps running until it exits.
    fn replace_unpacked(archive: &std::path::Path, version: &str) -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let folder = exe.parent().ok_or("Velo's folder could not be found")?;
        let staging = archive.with_extension("unpacked");
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
        let unpacked = std::process::Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(&staging)
            .arg("--strip-components=1")
            .status()
            .map_err(|error| format!("the update could not be unpacked ({error})"))?;
        if !unpacked.success() {
            return Err("the update could not be unpacked".into());
        }
        for program in ["velo", "velod", "velo-cli"] {
            let new = staging.join(program);
            if !new.is_file() {
                return Err(format!("the update has no {program}"));
            }
            let target = folder.join(program);
            let beside = folder.join(format!(".{program}.new"));
            std::fs::copy(&new, &beside).map_err(|error| {
                format!("Velo's folder can't be written to ({error}). Download the update by hand.")
            })?;
            std::fs::rename(&beside, &target).map_err(|error| error.to_string())?;
        }
        let _ = std::fs::remove_dir_all(&staging);
        Ok(format!(
            "Velo {version} is installed. Restart Velo to use it."
        ))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::Release;

    pub(super) fn check() -> Result<Option<Release>, String> {
        Ok(None)
    }

    pub(super) fn install(
        _: &Release,
        _: super::DownloadGate,
        _: tokio::sync::watch::Sender<super::Progress>,
    ) -> Result<String, String> {
        Err("updates are installed through your package manager here".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_only_estimates_time_with_a_size_and_rate() {
        let mut p = Progress {
            bytes: 1024,
            speed: 500,
            ..Progress::default()
        };
        assert_eq!(p.percent(), None);
        assert!(!p.label().contains("left"));
        p.total = Some(4096);
        assert_eq!(p.percent(), Some(25));
        assert!(p.label().contains("~7s left"));
        p.speed = 0;
        assert!(!p.label().contains("left"));
        p.verifying = true;
        assert!(p.label().starts_with("Verifying"));
    }

    #[test]
    fn cancellation_excludes_install_and_does_not_affect_a_retry() {
        let cancel = DownloadGate::default();
        let worker = cancel.clone();
        assert!(cancel.claim());
        assert!(worker.closed());
        assert!(!worker.claim());
        let retry = DownloadGate::default();
        assert!(!retry.same_download(&worker));
        assert!(retry.claim());
        assert!(!retry.claim());
    }

    #[test]
    fn versions_compare_by_number_not_text() {
        assert!(is_newer("v1.3.1", "1.3.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("2.0", "1.99.99"));
        assert!(!is_newer("1.3.0", "1.3.0"));
        assert!(!is_newer("v1.2.9", "1.3.0"));
        assert!(!is_newer("1.3.0-beta", "1.3.0"));
        assert!(is_newer("v1.6.0", "1.6.0-dev.1"));
        assert!(!is_newer("v1.5.2", "1.6.0-dev.1"));
        assert!(!is_newer("v1.6.0-rc.1", "1.5.2"));
    }

    fn answer(tag: &str, host: &str) -> serde_json::Value {
        let version = tag.trim_start_matches('v');
        let asset = |name: String| serde_json::json!({"name": name, "browser_download_url": format!("{host}/{name}")});
        serde_json::json!({
            "tag_name": tag,
            "html_url": format!("https://github.com/Ruchin-Audichya/velo/releases/tag/{tag}"),
            "draft": false,
            "prerelease": false,
            "assets": [
                asset(format!("Velo-Setup-{version}-x64.exe")),
                asset("SHA256SUMS.txt".into()),
                asset(format!("velo_{version}_{}.deb", deb_arch())),
                asset(format!("velo-{version}-1.{}.rpm", std::env::consts::ARCH)),
                asset(format!("velo-{version}-1-{}.pkg.tar.zst", std::env::consts::ARCH)),
                asset(format!("velo-{version}-linux-{}.tar.gz", std::env::consts::ARCH)),
                asset("SHA256SUMS-linux.txt".into()),
            ]
        })
    }

    #[test]
    fn stable_161_recognizes_170_installer_and_skips_same_version() {
        let json = answer(
            "v1.7.0",
            "https://github.com/Ruchin-Audichya/velo/releases/download/v1.7.0",
        );
        let update = release_from(&json, "1.6.1", Package::WindowsInstaller).unwrap();
        assert!(update.installer.ends_with("/Velo-Setup-1.7.0-x64.exe"));
        assert!(release_from(&json, "1.7.0", Package::WindowsInstaller).is_none());
    }

    #[test]
    fn each_kind_of_install_finds_its_own_file() {
        let host = "https://github.com/Ruchin-Audichya/velo/releases/download/v9.0.0";
        let json = answer("v9.0.0", host);
        let windows = release_from(&json, "1.3.0", Package::WindowsInstaller).unwrap();
        assert!(windows.installer.ends_with("Velo-Setup-9.0.0-x64.exe"));
        assert!(windows.checksums.unwrap().ends_with("SHA256SUMS.txt"));
        let deb = release_from(&json, "1.3.0", Package::Deb).unwrap();
        assert!(deb.installer.ends_with(".deb"));
        assert!(deb.checksums.unwrap().ends_with("SHA256SUMS-linux.txt"));
        assert!(
            release_from(&json, "1.3.0", Package::Rpm)
                .unwrap()
                .installer
                .ends_with(".rpm")
        );
        let pacman = release_from(&json, "1.3.0", Package::Pacman).unwrap();
        assert!(pacman.installer.ends_with(".pkg.tar.zst"));
        assert!(pacman.checksums.unwrap().ends_with("SHA256SUMS-linux.txt"));
        assert!(
            release_from(&json, "1.3.0", Package::LinuxTarball)
                .unwrap()
                .installer
                .ends_with(".tar.gz")
        );
        assert!(
            release_from(&json, "9.0.0", Package::Deb).is_none(),
            "not newer"
        );
    }

    #[test]
    fn a_download_from_anywhere_else_is_refused() {
        let elsewhere = answer("v9.0.0", "https://example.invalid/download");
        assert!(release_from(&elsewhere, "1.3.0", Package::WindowsInstaller).is_none());
        assert!(release_from(&elsewhere, "1.3.0", Package::Deb).is_none());
        assert!(release_from(&elsewhere, "1.3.0", Package::Pacman).is_none());
    }

    #[test]
    fn checksums_are_read_by_file_name() {
        let sums = "AB12".repeat(16)
            + "  Velo-Setup-1.3.1-x64.exe\n"
            + &"cd".repeat(32)
            + "  velo_1.3.1_amd64.deb\n"
            + &"ef".repeat(32)
            + "  velo-1.3.1-1-x86_64.pkg.tar.zst\n";
        assert_eq!(
            expected_sum(&sums, "Velo-Setup-1.3.1-x64.exe"),
            Some("ab12".repeat(16))
        );
        assert_eq!(
            expected_sum(&sums, "velo_1.3.1_amd64.deb"),
            Some("cd".repeat(32))
        );
        assert_eq!(
            expected_sum(&sums, "velo-1.3.1-1-x86_64.pkg.tar.zst"),
            Some("ef".repeat(32))
        );
        assert_eq!(expected_sum(&sums, "missing.exe"), None);
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn arch_os_release_is_detected() {
        assert!(imp::is_arch_os_release("NAME=\"Arch Linux\"\nID=arch\n"));
        assert!(imp::is_arch_os_release("ID=\"arch\"\n"));
        assert!(imp::is_arch_os_release("ID=endeavouros\nID_LIKE=arch\n"));
        assert!(imp::is_arch_os_release("ID=manjaro\nID_LIKE=\"arch\"\n"));
        assert!(imp::is_arch_os_release(
            "ID=artix\nID_LIKE=\"arch linux\"\n"
        ));
        assert!(!imp::is_arch_os_release("# ID=arch\nID=debian\n"));
        assert!(!imp::is_arch_os_release("ID=ubuntu\nID_LIKE=debian\n"));
        assert!(!imp::is_arch_os_release("ID=fedora\n"));
        assert!(!imp::is_arch_os_release("ID=custom\nID_LIKE=monarch\n"));
    }
}
